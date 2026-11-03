package handlers

import (
	"encoding/json"
	"os"
	"path/filepath"
	"reflect"
	"strings"
	"testing"
)

type weekendParityBundle struct {
	Cases []struct {
		NxtFixture bool                       `json:"nxt_fixture"`
		ID         string                     `json:"id"`
		Entry      marketCalendarLedgerEntry  `json:"entry"`
		Expected   *marketCalendarLedgerEntry `json:"expected"`
		Files      map[string]string          `json:"files"`
	} `json:"cases"`
}

func TestCAL0aSharedWeekendReaderParity(t *testing.T) {
	// The same measured sample used by Python and Rust, without adding another
	// scenario suite. Two active rows must invalidate the raw response.
	sample, err := os.ReadFile(filepath.Join("..", "..", "..", "..", "scripts", "tests", "fixtures", "nxt-calendar-duplicates.json"))
	if err != nil {
		t.Fatal(err)
	}
	var rows []map[string]any
	if err := json.Unmarshal(sample, &rows); err != nil {
		t.Fatal(err)
	}
	encodeRows := func(rows []map[string]any) []byte {
		raw, err := json.Marshal(map[string]any{"dailyInfoList": rows})
		if err != nil {
			t.Fatal(err)
		}
		return raw
	}
	if dates, err := nxtPageDates(encodeRows(rows)); err != nil || len(dates) != 3 {
		t.Fatalf("empty duplicate sample: %v %v", dates, err)
	}
	conflicting := map[string]any{}
	for key, value := range rows[0] {
		conflicting[key] = value
	}
	conflicting["totalAccTdQty"] = 94887716
	if _, err := nxtPageDates(encodeRows([]map[string]any{rows[0], conflicting})); err == nil {
		t.Fatal("accepted two nonzero rows")
	}
	t.Run("only_zero_trade_duplicate_rows_rejected", func(t *testing.T) {
		secondEmpty := map[string]any{}
		for key, value := range rows[3] {
			secondEmpty[key] = value
		}
		secondEmpty["registDt"] = rows[3]["registDt"].(float64) + 1
		if _, err := nxtPageDates(encodeRows([]map[string]any{rows[3], secondEmpty})); err == nil {
			t.Fatal("accepted two zero-trade rows without an active row")
		}
	})
	raw, err := os.ReadFile(filepath.Join("..", "..", "contracts", "fixtures", "market-calendar", "weekend-rule-parity.json"))
	if err != nil {
		t.Fatal(err)
	}
	var bundle weekendParityBundle
	if err = json.Unmarshal(raw, &bundle); err != nil {
		t.Fatal(err)
	}
	if len(bundle.Cases) != 22 {
		t.Fatal(len(bundle.Cases))
	}
	for _, c := range bundle.Cases {
		t.Run(c.ID, func(t *testing.T) {
			root := t.TempDir()
			if c.NxtFixture {
				for _, dir := range []string{"calendar-raw", "calendar-proofs"} {
					source := filepath.Join("..", "..", "contracts", "fixtures", "nxt-calendar", dir)
					items, err := os.ReadDir(source)
					if err != nil {
						t.Fatal(err)
					}
					dest := filepath.Join(root, "nxt-archiver", dir)
					if err := os.MkdirAll(dest, 0755); err != nil {
						t.Fatal(err)
					}
					for _, item := range items {
						b, err := os.ReadFile(filepath.Join(source, item.Name()))
						if err != nil {
							t.Fatal(err)
						}
						if err := os.WriteFile(filepath.Join(dest, item.Name()), b, 0644); err != nil {
							t.Fatal(err)
						}
					}
				}
			}
			for path, raw := range c.Files {
				p := filepath.Join(root, path)
				if err := os.MkdirAll(filepath.Dir(p), 0755); err != nil {
					t.Fatal(err)
				}
				if err := os.WriteFile(p, []byte(raw), 0644); err != nil {
					t.Fatal(err)
				}
			}
			s := &MarketCalendarService{root: filepath.Join(root, "shared", "market-calendar")}
			ledger := marketCalendarLedger{SchemaVersion: 2, WriterRevision: finnhubHolidayWriterRevision, Entries: []marketCalendarLedgerEntry{c.Entry}}
			if err := s.validateLedgerHolidayObservations(&ledger); err != nil {
				t.Fatal(err)
			}
			got := ledger.Entries[0]
			if c.Expected == nil {
				if got.State != calendarUnverified || got.Proof.Kind != "invalid_holiday_observation" {
					t.Fatalf("accepted invalid rule: %#v", got)
				}
			} else if !reflect.DeepEqual(got, *c.Expected) {
				t.Fatalf("got %#v want %#v", got, *c.Expected)
			}
			if c.Entry.Venue == "nxt" {
				ledgerRaw, err := json.Marshal(ledger)
				if err != nil {
					t.Fatal(err)
				}
				if err := writeCalendarBytesAtomic(filepath.Join(s.root, "market-ledger.json"), ledgerRaw); err != nil {
					t.Fatal(err)
				}
				if _, err := s.MarketDateEntry("kr", "nxt", c.Entry.Date); err == nil || err.Error() != "nxt_calendar_unready" {
					t.Fatalf("watermark bypass: %v", err)
				}
			}
		})
	}
}

func TestCAL0aWeekendConflictCacheDeletedStaysUnverified(t *testing.T) {
	testWeekendConflictCacheChanged(t, false)
}

func TestCAL0aWeekendConflictCacheReplacedStaysUnverified(t *testing.T) {
	testWeekendConflictCacheChanged(t, true)
}

func testWeekendConflictCacheChanged(t *testing.T, replace bool) {
	t.Helper()
	raw, err := os.ReadFile(filepath.Join("..", "..", "contracts", "fixtures", "market-calendar", "weekend-rule-parity.json"))
	if err != nil {
		t.Fatal(err)
	}
	var bundle weekendParityBundle
	if err := json.Unmarshal(raw, &bundle); err != nil {
		t.Fatal(err)
	}
	for _, id := range []string{"us-conflict", "kr-conflict"} {
		t.Run(id, func(t *testing.T) {
			root := t.TempDir()
			var entry *marketCalendarLedgerEntry
			replacements := map[string]string{}
			for _, c := range bundle.Cases {
				if c.ID == strings.Replace(id, "conflict", "agreement", 1) {
					replacements = c.Files
				}
				if c.ID != id {
					continue
				}
				value := c.Entry
				entry = &value
				for ref, raw := range c.Files {
					path := filepath.Join(root, ref)
					if err := os.MkdirAll(filepath.Dir(path), 0755); err != nil {
						t.Fatal(err)
					}
					if err := os.WriteFile(path, []byte(raw), 0644); err != nil {
						t.Fatal(err)
					}
				}
			}
			if entry == nil || entry.State != calendarUnverified || len(replacements) == 0 {
				t.Fatal("missing conflict/agreement fixture")
			}
			s := &MarketCalendarService{root: filepath.Join(root, "shared", "market-calendar")}
			replay := func() marketCalendarLedgerEntry {
				ledger := marketCalendarLedger{SchemaVersion: 2, WriterRevision: finnhubHolidayWriterRevision, Entries: []marketCalendarLedgerEntry{*entry}}
				if err := s.validateLedgerHolidayObservations(&ledger); err != nil {
					t.Fatal(err)
				}
				return ledger.Entries[0]
			}
			if got := replay(); !reflect.DeepEqual(got, *entry) {
				t.Fatalf("intact replay: %#v", got)
			}
			if replace {
				// Replace the caches with valid closed records and their raw responses.
				for ref, raw := range replacements {
					if err := os.WriteFile(filepath.Join(root, ref), []byte(raw), 0644); err != nil {
						t.Fatal(err)
					}
				}
			} else {
				for _, ref := range entry.Proof.ProviderRecordRefs {
					if err := os.Remove(filepath.Join(root, ref)); err != nil {
						t.Fatal(err)
					}
				}
			}
			got := replay()
			if got.State != calendarUnverified || got.Proof.Kind != "invalid_holiday_observation" {
				t.Fatalf("lost conflict evidence promoted: %#v", got)
			}
		})
	}
}
