package handlers

import (
	"encoding/json"
	"os"
	"path/filepath"
	"reflect"
	"strings"
	"testing"
)

func TestCAL0fProductionAndReplayParity(t *testing.T) {
	path := filepath.Join("..", "..", "contracts", "fixtures", "market-calendar", "cal0f-kr-exact.json")
	raw, err := os.ReadFile(path)
	if err != nil {
		t.Fatal(err)
	}
	var bundle struct {
		Schema int    `json:"schema_version"`
		Note   string `json:"note"`
		Cases  []struct {
			ID     string                     `json:"id"`
			Date   string                     `json:"date"`
			Ref    string                     `json:"record_ref"`
			Before string                     `json:"before_state"`
			State  string                     `json:"expected_state"`
			Files  map[string]string          `json:"files"`
			Index  bool                       `json:"index_open,omitempty"`
			Entry  *marketCalendarLedgerEntry `json:"entry,omitempty"`
		} `json:"cases"`
	}
	if err := json.Unmarshal(raw, &bundle); err != nil {
		t.Fatal(err)
	}
	for i := range bundle.Cases {
		c := &bundle.Cases[i]
		t.Run(c.ID, func(t *testing.T) {
			root := t.TempDir()
			for ref, raw := range c.Files {
				p := filepath.Join(root, ref)
				if err := os.MkdirAll(filepath.Dir(p), 0700); err != nil {
					t.Fatal(err)
				}
				if err := os.WriteFile(p, []byte(raw), 0600); err != nil {
					t.Fatal(err)
				}
			}
			var r calendarProviderRecord
			if err := json.Unmarshal([]byte(c.Files[c.Ref]), &r); err != nil {
				t.Fatal(err)
			}
			if strings.HasPrefix(c.ID, "prod-") {
				if r.SchemaOK || r.Completed || r.ErrorClass != "incomplete_continuation" {
					t.Fatal("not original before-repair failure")
				}
				parsed := r
				parseKRCalendarResponse(&parsed, []byte(c.Files[r.RawResponseRef]))
				if !parsed.SchemaOK || !parsed.Completed || parsed.EndProof != "exact_date_first_page" {
					t.Fatalf("exact parser rejected: %+v", parsed)
				}
				for _, day := range parsed.Days {
					if day.Date != c.Date {
						t.Fatal("borrowed another date")
					}
				}
			}
			entries, err := krProviderEntries(root, c.Ref, r)
			if err != nil {
				t.Fatal(err)
			}
			for _, e := range entries {
				if e.Date != c.Date {
					t.Fatal("borrowed another date")
				}
			}
			if c.Index {
				refs := []string{}
				hashes := []string{}
				for _, symbol := range []string{"001", "101", "301"} {
					ref := "candle-store/index/krx/D/" + symbol + ".csv"
					refs = append(refs, ref)
					hashes = append(hashes, calendarHash([]byte(strings.TrimSuffix(c.Files[ref], "\n"))))
				}
				entries = append(entries, marketCalendarLedgerEntry{Market: "kr", Venue: "krx", Date: c.Date, State: calendarConfirmedOpen, Basis: "confirmed", Source: "ls:kr-index-three-way-intersection", Proof: canonicalCalendarProof(marketCalendarProof{Kind: "ls_kr_index_three_way_intersection", SourceRefs: refs, SourceRowHashes: hashes})})
			}
			got := resolveCalendarEvidence(entries)
			if got.State != c.State {
				t.Fatalf("state=%s want=%s", got.State, c.State)
			}
			for l, h := 0, len(entries)-1; l < h; l, h = l+1, h-1 {
				entries[l], entries[h] = entries[h], entries[l]
			}
			if reversed := resolveCalendarEvidence(entries); !reflect.DeepEqual(got, reversed) {
				t.Fatal("order dependent")
			}
			if os.Getenv("CAL0F_WRITE_FIXTURE") == "1" {
				c.Entry = &got
			} else if c.Entry == nil || !reflect.DeepEqual(got, *c.Entry) {
				t.Fatalf("shared entry mismatch: %+v", got)
			}
			service := &MarketCalendarService{root: filepath.Join(root, "shared/market-calendar")}
			ledger := marketCalendarLedger{SchemaVersion: 2, Entries: []marketCalendarLedgerEntry{got}}
			if err := service.validateLedgerHolidayObservations(&ledger); err != nil {
				t.Fatal(err)
			}
			if !reflect.DeepEqual(ledger.Entries[0], got) {
				t.Fatalf("replay changed: %+v -> %+v", got, ledger.Entries[0])
			}
			if got.State == calendarConfirmedClosed || c.Index {
				if err := os.Remove(filepath.Join(root, r.RawResponseRef)); err != nil {
					t.Fatal(err)
				}
				if err := service.validateLedgerHolidayObservations(&ledger); err != nil {
					t.Fatal(err)
				}
				if ledger.Entries[0].State != calendarUnverified {
					t.Fatal("missing raw promoted surviving evidence")
				}
			}
			for ref, raw := range c.Files {
				if b, err := os.ReadFile(filepath.Join(root, ref)); err == nil && string(b) != raw {
					t.Fatal("fixture bytes changed")
				}
			}
		})
	}
	if os.Getenv("CAL0F_WRITE_FIXTURE") == "1" {
		raw, err := json.MarshalIndent(bundle, "", "  ")
		if err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(path, append(raw, '\n'), 0644); err != nil {
			t.Fatal(err)
		}
	}
}
