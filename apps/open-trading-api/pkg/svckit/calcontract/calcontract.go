// Package calcontract parses and validates the frozen candle-slot contract and
// its boundary proof format. It is pure: callers supply contract source bytes
// through a callback, and no handler or global cache lives here.
package calcontract

import (
	"encoding/json"
	"fmt"
	"os"
	"path/filepath"
	"sort"
	"strconv"
	"strings"
	"time"

	"github.com/fentanest/mytradingdesk/pkg/svckit/hashutil"
)

type BoundaryWindow struct {
	WindowCode string `json:"window_code"`
	Start      string `json:"start"`
	End        string `json:"end"`
}

type BoundaryOverrides struct {
	SuppressedWindows []string         `json:"suppressed_windows,omitempty"`
	Timezone          string           `json:"timezone"`
	Windows           []BoundaryWindow `json:"windows"`
	ContractSHA256    string           `json:"candle_slot_contract_sha256"`
	ProofID           string           `json:"boundary_proof_id"`
}

type SlotWindow struct {
	Code            string `json:"code"`
	StartBoundary   string `json:"start_boundary"`
	EndBoundary     string `json:"end_boundary"`
	Emission        string `json:"emission"`
	Boundary        string `json:"boundary"`
	SourceWindowRef string `json:"source_window_ref"`
	MergeTarget     string `json:"merge_target"`
	AuctionBucket   string `json:"auction_print_bucket"`
	DayOffset       int    `json:"day_offset"`
}

type BoundaryProofCompatibility struct {
	WriteSHA256 string   `json:"write_sha256"`
	ReadSHA256  []string `json:"read_sha256"`
}

type SlotSourceFile struct {
	File   string `json:"file"`
	SHA256 string `json:"sha256"`
}

type SlotSource struct {
	Boundaries        map[string]int            `json:"boundaries"`
	Official          map[string][]SlotOfficial `json:"official_windows"`
	Windows           []SlotSourceWindow        `json:"windows"`
	EffectiveSelector SlotEffectiveSelector     `json:"effective_selector"`
}

type SlotOfficial struct {
	Code     string `json:"code"`
	Activity string `json:"activity"`
	End      string `json:"end_boundary"`
}

type SlotSourceWindow struct {
	Start int `json:"start_min"`
	End   int `json:"end_min"`
}

type SlotEffectiveSelector struct {
	Rules           []SlotEffectiveRule `json:"rules"`
	LegacyOverrides SlotLegacyOverrides `json:"legacy_overrides"`
}

type SlotEffectiveRule struct {
	EffectiveFrom string `json:"effective_from"`
}

type SlotLegacyOverrides struct {
	KRXWindow SlotKRXWindow `json:"krx_window"`
}

type SlotKRXWindow struct {
	Code string `json:"code"`
}

type SlotContract struct {
	Version                    int                        `json:"version"`
	BoundaryProofCompatibility BoundaryProofCompatibility `json:"boundary_proof_compatibility"`
	Sources                    map[string]SlotSourceFile  `json:"sources"`
	Windows                    map[string][]SlotWindow    `json:"candle_slot_windows"`
	Hash                       string                     `json:"-"`
	DomesticEffectiveFrom      string                     `json:"-"`
	LegacyKRXWindows           []SlotWindow               `json:"-"`
}

// Clone returns a deep copy that can be safely cached and handed to callers.
func (c SlotContract) Clone() SlotContract {
	out := c
	out.BoundaryProofCompatibility.ReadSHA256 = append([]string(nil), c.BoundaryProofCompatibility.ReadSHA256...)
	out.Windows = make(map[string][]SlotWindow, len(c.Windows))
	for k, v := range c.Windows {
		out.Windows[k] = append([]SlotWindow(nil), v...)
	}
	out.Sources = make(map[string]SlotSourceFile, len(c.Sources))
	for k, v := range c.Sources {
		out.Sources[k] = v
	}
	out.LegacyKRXWindows = append([]SlotWindow(nil), c.LegacyKRXWindows...)
	return out
}

// ParseSlotContract parses and validates the contract bytes. Source files are
// read only through readSource, and the filename is the already-validated base
// name from the contract.
func ParseSlotContract(raw []byte, readSource func(filename string) ([]byte, error)) (SlotContract, error) {
	var c SlotContract
	if e := json.Unmarshal(raw, &c); e != nil {
		return c, e
	}
	c.Hash = hashutil.SHA256Hex(raw)
	if c.Version != 1 {
		return c, fmt.Errorf("unsupported slot contract")
	}
	compatible := map[string]bool{c.Hash: true}
	for _, revision := range c.BoundaryProofCompatibility.ReadSHA256 {
		if len(revision) != 64 {
			return c, fmt.Errorf("invalid boundary proof compatibility")
		}
		for _, digit := range revision {
			if !strings.ContainsRune("0123456789abcdefABCDEF", digit) {
				return c, fmt.Errorf("invalid boundary proof compatibility")
			}
		}
		compatible[revision] = true
	}
	writeRevision := c.BoundaryProofCompatibility.WriteSHA256
	if len(writeRevision) != 64 || !compatible[writeRevision] {
		return c, fmt.Errorf("invalid boundary proof compatibility")
	}
	for _, digit := range writeRevision {
		if !strings.ContainsRune("0123456789abcdefABCDEF", digit) {
			return c, fmt.Errorf("invalid boundary proof compatibility")
		}
	}
	c.BoundaryProofCompatibility.ReadSHA256 = c.BoundaryProofCompatibility.ReadSHA256[:0]
	for revision := range compatible {
		c.BoundaryProofCompatibility.ReadSHA256 = append(c.BoundaryProofCompatibility.ReadSHA256, revision)
	}
	sort.Strings(c.BoundaryProofCompatibility.ReadSHA256)
	sources := map[string]SlotSource{}
	for key, source := range c.Sources {
		if filepath.Base(source.File) != source.File {
			return c, fmt.Errorf("invalid source path")
		}
		if readSource == nil {
			return c, fmt.Errorf("missing source reader")
		}
		raw, e := readSource(source.File)
		if e != nil {
			return c, e
		}
		if hashutil.SHA256Hex(raw) != source.SHA256 {
			return c, fmt.Errorf("contract_mismatch")
		}
		var s SlotSource
		if e = json.Unmarshal(raw, &s); e != nil {
			return c, e
		}
		sources[key] = s
	}
	if len(c.Windows) != 3 || c.Windows["krx"] == nil || c.Windows["nxt"] == nil || c.Windows["us"] == nil {
		return c, fmt.Errorf("missing slot axis")
	}
	domestic := sources["kr"]
	if len(domestic.EffectiveSelector.Rules) != 1 {
		return c, fmt.Errorf("unsupported domestic effective rules")
	}
	c.DomesticEffectiveFrom = strings.ReplaceAll(domestic.EffectiveSelector.Rules[0].EffectiveFrom, "-", "")
	if len(c.DomesticEffectiveFrom) != 8 {
		return c, fmt.Errorf("invalid domestic effective date")
	}
	if _, e := time.Parse("20060102", c.DomesticEffectiveFrom); e != nil {
		return c, fmt.Errorf("invalid domestic effective date")
	}
	legacyCode := domestic.EffectiveSelector.LegacyOverrides.KRXWindow.Code
	if legacyCode == "" {
		return c, fmt.Errorf("missing legacy KRX window code")
	}
	c.LegacyKRXWindows = append([]SlotWindow(nil), c.Windows["krx"]...)
	foundCurrentAftermarket := false
	for i := range c.LegacyKRXWindows {
		if c.LegacyKRXWindows[i].Code == "krx_aftermarket" {
			c.LegacyKRXWindows[i].Code = legacyCode
			foundCurrentAftermarket = true
		}
	}
	if !foundCurrentAftermarket {
		return c, fmt.Errorf("missing current KRX aftermarket window")
	}
	for axis, windows := range c.Windows {
		source := sources["kr"]
		if axis == "us" {
			source = sources["us"]
		}
		boundary := func(w SlotWindow, name string) (int, error) {
			if axis != "us" {
				n, ok := source.Boundaries[name]
				if !ok {
					return 0, fmt.Errorf("unknown boundary")
				}
				return n, nil
			}
			p := strings.Split(name, ":")
			if len(p) != 3 || p[0] != "window" {
				return 0, fmt.Errorf("US boundary ref")
			}
			i, e := strconv.Atoi(p[1])
			if e != nil || i < 0 || i >= len(source.Windows) {
				return 0, fmt.Errorf("US boundary index")
			}
			n := source.Windows[i].Start
			if p[2] == "end" {
				n = source.Windows[i].End
			} else if p[2] != "start" {
				return 0, fmt.Errorf("US boundary edge")
			}
			return n*60 + w.DayOffset*86400, nil
		}
		codes := map[string]bool{}
		merged := map[string]bool{}
		intervals := map[string][2]int{}
		for _, w := range windows {
			if codes[w.Code] || w.Code == "" {
				return c, fmt.Errorf("duplicate window code")
			}
			codes[w.Code] = true
			start, e := boundary(w, w.StartBoundary)
			if e != nil {
				return c, e
			}
			end, e := boundary(w, w.EndBoundary)
			if e != nil {
				return c, e
			}
			if start >= end {
				return c, fmt.Errorf("invalid interval")
			}
			switch w.Emission {
			case "Continuous", "None":
			case "SinglePrintAtBoundary":
				point, e := boundary(w, w.Boundary)
				if e != nil {
					return c, e
				}
				found := false
				for _, a := range source.Official[axis] {
					if a.Code == w.SourceWindowRef && a.Activity == "order_entry_and_single_price_auction" && a.End == w.Boundary {
						found = true
					}
				}
				if !found {
					return c, fmt.Errorf("invalid auction source")
				}
				if w.MergeTarget != "" {
					found = false
					for _, t := range windows {
						if t.Code == w.MergeTarget && t.Emission == "Continuous" && t.StartBoundary == w.Boundary {
							found = true
						}
					}
					if !found {
						return c, fmt.Errorf("invalid merge target")
					}
					merged[w.Code] = true
				} else {
					bucket, e := BoundaryClock(w.AuctionBucket)
					if e != nil || bucket != point {
						return c, fmt.Errorf("auction bucket mismatch")
					}
				}
				start = point
				end = point + 1
			default:
				return c, fmt.Errorf("unknown emission")
			}
			intervals[w.Code] = [2]int{start, end}
		}
		for _, step := range []int{60, 180, 300, 900, 1800} {
			labels := map[int]bool{}
			floor := func(n int) int {
				if n < 0 {
					return (n - step + 1) / step
				}
				return n / step
			}
			for _, w := range windows {
				if w.Emission == "None" || merged[w.Code] {
					continue
				}
				v := intervals[w.Code]
				for label := floor(v[0]); label <= floor(v[1]-1); label++ {
					if labels[label] {
						return c, fmt.Errorf("duplicate generated slot %s/%d/%d", axis, step, label)
					}
					labels[label] = true
				}
			}
		}
	}
	return c, nil
}

// ReadSlotContract reads the contract and its source files from dir without
// caching. Callers that need a cache own it themselves.
func ReadSlotContract(dir string) (SlotContract, error) {
	raw, e := os.ReadFile(filepath.Join(dir, "candle-slot-contract.json"))
	if e != nil {
		return SlotContract{}, e
	}
	return ParseSlotContract(raw, func(filename string) ([]byte, error) {
		return os.ReadFile(filepath.Join(dir, filename))
	})
}

func BoundaryClock(s string) (int, error) {
	if len(s) != 8 || s[2] != ':' || s[5] != ':' {
		return 0, fmt.Errorf("HH:MM:SS required")
	}
	for i, b := range []byte(s) {
		if i != 2 && i != 5 && (b < '0' || b > '9') {
			return 0, fmt.Errorf("clock digit")
		}
	}
	h, _ := strconv.Atoi(s[:2])
	m, _ := strconv.Atoi(s[3:5])
	sec, _ := strconv.Atoi(s[6:])
	if h > 24 || m > 59 || sec > 59 || h == 24 && (m != 0 || sec != 0) {
		return 0, fmt.Errorf("invalid clock")
	}
	return h*3600 + m*60 + sec, nil
}

func BoundaryProofID(market, venue, date string, b *BoundaryOverrides, refs, hashes []string) string {
	windows := append([]BoundaryWindow(nil), b.Windows...)
	sort.Slice(windows, func(i, j int) bool {
		a, z := windows[i], windows[j]
		if a.WindowCode != z.WindowCode {
			return a.WindowCode < z.WindowCode
		}
		if a.Start != z.Start {
			return a.Start < z.Start
		}
		return a.End < z.End
	})
	var encoded strings.Builder
	for _, w := range windows {
		fmt.Fprintf(&encoded, "%s:%s-%s;", w.WindowCode, w.Start, w.End)
	}
	pairs := [][2]string{}
	for i, r := range refs {
		if i >= len(hashes) {
			return ""
		}
		pairs = append(pairs, [2]string{r, hashes[i]})
	}
	sort.Slice(pairs, func(i, j int) bool {
		if pairs[i][0] != pairs[j][0] {
			return pairs[i][0] < pairs[j][0]
		}
		return pairs[i][1] < pairs[j][1]
	})
	var proof strings.Builder
	for _, p := range pairs {
		fmt.Fprintf(&proof, "%s=%s;", p[0], p[1])
	}
	version, windowText := "1", encoded.String()
	if len(b.SuppressedWindows) > 0 {
		suppressed := append([]string(nil), b.SuppressedWindows...)
		sort.Strings(suppressed)
		version = "2"
		windowText += "|suppressed:" + strings.Join(suppressed, ",")
	}
	return hashutil.SHA256Hex([]byte(strings.Join([]string{"boundary-proof", version, market, venue, date, b.Timezone, b.ContractSHA256, windowText, proof.String()}, "\x00")))
}

type BoundaryEntry struct {
	Market            string
	Venue             string
	Date              string
	State             string
	BoundaryOverrides *BoundaryOverrides
	SourceRefs        []string
	SourceRowHashes   []string
}

func (c SlotContract) ValidateBoundary(e BoundaryEntry) error {
	b := e.BoundaryOverrides
	if b == nil {
		return nil
	}
	if e.State != "confirmed_open" && e.State != "rule_projected_open" || !(e.Market == "kr" && (e.Venue == "krx" || e.Venue == "nxt") || e.Market == "us" && e.Venue == "regular") {
		return fmt.Errorf("invalid boundary axis/state")
	}
	compatible := b.ContractSHA256 == c.Hash
	for _, revision := range c.BoundaryProofCompatibility.ReadSHA256 {
		compatible = compatible || b.ContractSHA256 == revision
	}
	if !compatible {
		return fmt.Errorf("contract_mismatch")
	}
	axis := e.Venue
	zone := "Asia/Seoul"
	if e.Market == "us" && e.Venue == "regular" {
		axis = "us"
		zone = "America/New_York"
	}
	allowed := c.Windows[axis]
	compactDate := strings.ReplaceAll(e.Date, "-", "")
	if axis == "krx" && compactDate < c.DomesticEffectiveFrom {
		allowed = c.LegacyKRXWindows
	}
	if b.Timezone != zone || len(b.Windows) == 0 || len(b.Windows) > len(allowed) {
		return fmt.Errorf("invalid boundary timezone/windows")
	}
	suppressed := map[string]bool{}
	for _, code := range b.SuppressedWindows {
		valid := false
		for _, a := range allowed {
			if a.Code == code && a.Emission == "None" {
				valid = true
			}
		}
		if !valid || suppressed[code] {
			return fmt.Errorf("invalid suppressed order window")
		}
		suppressed[code] = true
	}
	previous := -1
	seen := map[string]bool{}
	for _, w := range b.Windows {
		valid := false
		for _, a := range allowed {
			if a.Code == w.WindowCode && a.Emission != "None" {
				valid = true
			}
		}
		start, e := BoundaryClock(w.Start)
		if e != nil {
			return e
		}
		end, e := BoundaryClock(w.End)
		if e != nil {
			return e
		}
		if suppressed[w.WindowCode] || !valid || seen[w.WindowCode] || start >= end || start < previous {
			return fmt.Errorf("overlapping/unsorted/invalid boundary windows")
		}
		seen[w.WindowCode] = true
		previous = end
	}
	if len(e.SourceRefs) == 0 || len(e.SourceRefs) != len(e.SourceRowHashes) {
		return fmt.Errorf("missing boundary sources")
	}
	for i, r := range e.SourceRefs {
		if r == "" || len(e.SourceRowHashes[i]) != 64 {
			return fmt.Errorf("missing boundary source hash")
		}
	}
	if BoundaryProofID(e.Market, e.Venue, e.Date, b, e.SourceRefs, e.SourceRowHashes) != b.ProofID {
		return fmt.Errorf("boundary_proof_mismatch")
	}
	return nil
}

// ValidateBoundaryFields validates boundary overrides from flat entry fields.
func (c SlotContract) ValidateBoundaryFields(market, venue, date, state string, overrides *BoundaryOverrides, sourceRefs, sourceRowHashes []string) error {
	return c.ValidateBoundary(BoundaryEntry{
		Market:            market,
		Venue:             venue,
		Date:              date,
		State:             state,
		BoundaryOverrides: overrides,
		SourceRefs:        sourceRefs,
		SourceRowHashes:   sourceRowHashes,
	})
}

// DefaultSlotContractDir resolves the candle-slot contract directory from
// CANDLE_SLOT_CONTRACT_DIR or standard container/workspace relative paths.
func DefaultSlotContractDir() string {
	if dir := os.Getenv("CANDLE_SLOT_CONTRACT_DIR"); dir != "" {
		return dir
	}
	for _, dir := range []string{"/app/contracts", "../contracts", "../../contracts"} {
		if _, e := os.Stat(filepath.Join(dir, "candle-slot-contract.json")); e == nil {
			return dir
		}
	}
	return "/app/contracts"
}

// NXTCutover represents the verified NXT calendar cutover metadata.
type NXTCutover struct {
	Watermark       string   `json:"watermark"`
	VerifiedAt      string   `json:"verified_at"`
	WalkIDs         []string `json:"walk_ids"`
	SchemaVersion   int      `json:"schema_version"`
	ContractSHA256  string   `json:"candle_slot_contract_sha256"`
	ReaderRevisions struct {
		Rust string `json:"rust"`
		Go   string `json:"go"`
	} `json:"reader_revisions"`
}

// ReadNXTCutover loads and validates nxt-cutover.json under root against
// IMAGE_REVISION and the active slot contract hash provided by loadContractHash.
func ReadNXTCutover(root string, loadContractHash func() (string, error)) (*NXTCutover, error) {
	raw, e := os.ReadFile(filepath.Join(root, "nxt-cutover.json"))
	if e != nil {
		return nil, e
	}
	var c NXTCutover
	if e = json.Unmarshal(raw, &c); e != nil {
		return nil, e
	}
	rev := os.Getenv("IMAGE_REVISION")
	contractHash, contractErr := "", fmt.Errorf("missing contract loader")
	if loadContractHash != nil {
		contractHash, contractErr = loadContractHash()
	}
	if _, e = time.Parse("20060102", c.Watermark); e != nil || c.Watermark < "20250304" || rev == "" || rev == "unversioned" || c.SchemaVersion != 3 || contractErr != nil || len(c.ContractSHA256) != 64 || c.ContractSHA256 != contractHash || c.ReaderRevisions.Rust != rev || c.ReaderRevisions.Go != rev || len(c.WalkIDs) == 0 || c.VerifiedAt == "" {
		return nil, fmt.Errorf("nxt_calendar_unready")
	}
	return &c, nil
}
