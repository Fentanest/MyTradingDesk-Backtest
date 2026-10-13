package handlers

// CAL-0b: the same content-addressed rule schedule as Rust calendar_rules.
// This read-only overlay neither confirms dates nor publishes ledger entries.
import (
	"bytes"
	"encoding/json"
	"fmt"
	"os"
	"path/filepath"
)

// Rust's serde_json::Value uses sorted keys and a trailing newline here;
// the canonical ledger proof serializer is a different hash domain.
func ruleJSONHash(value any) (string, error) {
	var b bytes.Buffer
	e := json.NewEncoder(&b)
	e.SetEscapeHTML(false)
	if err := e.Encode(value); err != nil {
		return "", err
	}
	return calendarHash(b.Bytes()), nil
}

// A generation owns fully validated entries only. Every hit stats the projection
// and each distinct raw dependency; unchanged files are never read or rehashed.
// os.SameFile covers inode/device changes, including atomic same-size replacement.
// Failed generations are not cached: missing/corrupt sources can recover on the
// next read without retaining a partially validated map or poisoning other markets.
type krxRuleGeneration struct {
	files   map[string]os.FileInfo
	entries map[string]marketCalendarLedgerEntry
}

func (g *krxRuleGeneration) unchanged() bool {
	for path, before := range g.files {
		after, err := os.Stat(path)
		if err != nil || !os.SameFile(before, after) || before.Size() != after.Size() || !before.ModTime().Equal(after.ModTime()) || before.Mode() != after.Mode() {
			return false
		}
	}
	return true
}

func (g *krxRuleGeneration) readFile(path string) ([]byte, error) {
	info, err := os.Stat(path)
	if err != nil {
		return nil, err
	}
	g.files[path] = info
	return os.ReadFile(path)
}

func (s *MarketCalendarService) krxLiveRule(date string) (*marketCalendarLedgerEntry, error) {
	s.ruleMu.Lock()
	defer s.ruleMu.Unlock()
	if s.ruleCache == nil || !s.ruleCache.unchanged() {
		s.ruleCache = nil
		g, err := s.readKRXRuleGeneration()
		if err != nil || g == nil {
			return nil, err
		}
		// Do not publish a mixture if an input changed during validation.
		if !g.unchanged() {
			return nil, fmt.Errorf("rule projection changed during validation")
		}
		s.ruleCache = g
	}
	entry, ok := s.ruleCache.entries[date]
	if !ok {
		return nil, nil
	}
	// Keep the cached value private, including its nested proof/boundary slices.
	raw, err := json.Marshal(entry)
	if err != nil {
		return nil, err
	}
	var copy marketCalendarLedgerEntry
	if err = json.Unmarshal(raw, &copy); err != nil {
		return nil, err
	}
	return &copy, nil
}

func (s *MarketCalendarService) readKRXRuleGeneration() (*krxRuleGeneration, error) {
	root := filepath.Dir(filepath.Dir(s.root))
	g := &krxRuleGeneration{files: map[string]os.FileInfo{}, entries: map[string]marketCalendarLedgerEntry{}}
	raw, err := g.readFile(filepath.Join(root, "nxt-archiver/calendar-rule-projection.json"))
	if os.IsNotExist(err) {
		return nil, nil // Optional projection, as in Rust; no invented schedule.
	}
	if err != nil {
		return nil, err
	}
	var document map[string]any
	decoder := json.NewDecoder(bytes.NewReader(raw))
	decoder.UseNumber()
	if err = decoder.Decode(&document); err != nil {
		return nil, err
	}
	revision := document["projection_revision"]
	delete(document, "projection_revision")
	hash, err := ruleJSONHash(document)
	if err != nil || hash != revision || document["schema_version"] != json.Number("1") {
		return nil, fmt.Errorf("rule projection hash/schema mismatch")
	}
	var packet struct {
		Cutoff  string                      `json:"confirmed_through"`
		Horizon string                      `json:"horizon"`
		Source  string                      `json:"source_revision"`
		Entries []marketCalendarLedgerEntry `json:"entries"`
	}
	if err = json.Unmarshal(raw, &packet); err != nil {
		return nil, err
	}
	verifiedRaw := map[string]bool{}
	readRaw := func(hash string) error {
		if !validCalendarHash(hash) {
			return fmt.Errorf("rule source hash")
		}
		if verifiedRaw[hash] {
			return nil
		}
		b, err := g.readFile(filepath.Join(root, "nxt-archiver/calendar-raw", hash+".json"))
		if err != nil {
			return err
		}
		if calendarHash(b) != hash {
			return fmt.Errorf("rule source hash mismatch")
		}
		verifiedRaw[hash] = true
		return nil
	}
	if err = readRaw(packet.Source); err != nil {
		return nil, err
	}
	if packet.Cutoff == "" || packet.Horizon == "" || len(packet.Entries) > 7320 {
		return nil, fmt.Errorf("rule projection range/cap")
	}
	c, err := loadSlotContract()
	if err != nil {
		return nil, err
	}
	seen := map[[3]string]bool{}
	for _, entry := range packet.Entries {
		key := [3]string{entry.Market, entry.Venue, entry.Date}
		if seen[key] {
			return nil, fmt.Errorf("rule projection duplicate")
		}
		seen[key] = true
		if entry.Proof.Kind == weekendRuleKind {
			if _, err = restoreWeekendRules(entry); err != nil {
				return nil, err
			}
			if entry.Date > packet.Horizon {
				return nil, fmt.Errorf("weekend projection coordinate mismatch")
			}
			continue
		}
		if entry.Market != "kr" || (entry.Venue != "krx" && entry.Venue != "nxt") || entry.Date <= packet.Cutoff || entry.Date > packet.Horizon {
			return nil, fmt.Errorf("rule projection coordinate mismatch")
		}
		if (entry.State != calendarRuleOpen && entry.State != calendarRuleClosed && entry.State != calendarUnverified) || entry.Basis != calendarBasis(entry.State) {
			return nil, fmt.Errorf("rule projection basis mismatch")
		}
		p := entry.Proof
		if p.ProofID == "" || len(p.SourceRefs) != len(p.SourceRowHashes) || !containsString(p.SourceRowHashes, packet.Source) {
			return nil, fmt.Errorf("rule projection source missing")
		}
		for i, h := range p.SourceRowHashes {
			if p.SourceRefs[i] != "nxt-archiver/calendar-raw/"+h+".json" {
				return nil, fmt.Errorf("rule source path mismatch")
			}
			if err = readRaw(h); err != nil {
				return nil, err
			}
		}
		p.ProofID = ""
		encoded, _ := json.Marshal(p)
		var value map[string]any
		if err = json.Unmarshal(encoded, &value); err != nil {
			return nil, err
		}
		proofHash, err := ruleJSONHash(value)
		if err != nil || proofHash != entry.Proof.ProofID {
			return nil, fmt.Errorf("rule proof identity mismatch")
		}
		if err = c.validate(entry); err != nil {
			return nil, err
		}
		if entry.Venue == "krx" && entry.State == calendarRuleOpen {
			g.entries[entry.Date] = entry
		}
	}
	return g, nil
}

func validCalendarHash(hash string) bool {
	if len(hash) != 64 {
		return false
	}
	for _, b := range []byte(hash) {
		if !(b >= '0' && b <= '9' || b >= 'a' && b <= 'f') {
			return false
		}
	}
	return true
}
