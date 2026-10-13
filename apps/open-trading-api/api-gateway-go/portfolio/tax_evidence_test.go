package portfolio

// Synthetic preservation fixtures prove shape and isolation, not tax meanings.
import (
	"encoding/json"
	"reflect"
	"strings"
	"testing"
	"time"
)

func TestN4ETFRawTaxEvidencePresenceAndUTC(t *testing.T) {
	received := time.Date(2026, 9, 9, 10, 0, 0, 123456789, time.FixedZone("KST", 9*3600))
	for _, tc := range []struct {
		name     string
		row      map[string]any
		presence string
		raw      *string
	}{
		{"missing", map[string]any{}, "missing", nil}, {"null", map[string]any{"field": nil}, "null", nil},
		{"number", map[string]any{"field": 1.23}, "invalid_type", nil}, {"bool", map[string]any{"field": true}, "invalid_type", nil},
		{"object", map[string]any{"field": map[string]any{"private": "never copy"}}, "invalid_type", nil}, {"array", map[string]any{"field": []any{"private"}}, "invalid_type", nil},
	} {
		t.Run(tc.name, func(t *testing.T) {
			e := PreserveRawTaxEvidence("kiwoom", "kt00015", "field", tc.row, received)
			if e.Presence != tc.presence || e.RawValue != nil || e.BasisAt != nil || e.UnitStatus != "unknown" {
				t.Fatalf("evidence=%#v", e)
			}
			payload, _ := json.Marshal(e)
			if !strings.Contains(string(payload), `"observed_at":"2026-09-09T01:00:00.123456789Z"`) || strings.Contains(string(payload), "private") {
				t.Fatalf("payload=%s", payload)
			}
		})
	}
	for _, value := range []string{"", " ", "0", "-001.2300", "+000.000000000000000001", "unknown-code", "비과세/보유기간과세"} {
		t.Run("string:"+value, func(t *testing.T) {
			e := PreserveRawTaxEvidence("ls", "t1901", "taxgubun", map[string]any{"taxgubun": value}, received)
			if e.Presence != "string" || e.RawValue == nil || *e.RawValue != value || e.Provider != "ls" || e.Selector != "t1901" || e.Field != "taxgubun" || e.BasisAt != nil || e.UnitStatus != "unknown" || e.ObservedAt.Location() != time.UTC {
				t.Fatalf("evidence=%#v", e)
			}
		})
	}
}
func TestN4ETFDailyFullRestartOldCacheAndFastBalanceIsolation(t *testing.T) {
	root := t.TempDir()
	store := NewOverviewStore(root)
	now := time.Date(2026, 9, 9, 1, 0, 0, 0, time.UTC)
	tx := Transaction{ID: "synthetic-transaction", Symbol: "069500", OccurredAt: now.Add(-24 * time.Hour), TaxBasisEvidence: PreserveRawTaxEvidence("kiwoom", "kt00015", "txon_base_pric", map[string]any{"txon_base_pric": "-001.2300"}, now)}
	cache := OverviewCache{SchemaVersion: SchemaVersion, Mode: RefreshDailyFull, StartedAt: now, CompletedAt: now, NextRefreshAt: now.Add(time.Hour), Overview: Overview{SchemaVersion: SchemaVersion, AsOf: now, Accounts: []Account{{Broker: "kiwoom", AccountRef: "account-A", Transactions: []Transaction{tx}}, {Broker: "kiwoom", AccountRef: "account-B", Transactions: []Transaction{}}}}}
	if err := store.Write(cache); err != nil {
		t.Fatal(err)
	}
	restarted := NewOverviewStore(root)
	loaded, err := restarted.Read(RefreshDailyFull)
	if err != nil {
		t.Fatal(err)
	}
	if !reflect.DeepEqual(loaded, cache) || len(loaded.Overview.Accounts[1].Transactions) != 0 {
		t.Fatalf("restart changed account/transaction evidence: %#v %v", loaded, err)
	}
	// An old optional-field-free transaction reads as absent, not a zero basis.
	old := `{"id":"old","occurred_at":"2026-08-01T01:00:00Z","symbol":"069500"}`
	var oldTx Transaction
	if err := json.Unmarshal([]byte(old), &oldTx); err != nil || oldTx.TaxBasisEvidence != nil {
		t.Fatalf("old transaction=%#v %v", oldTx, err)
	}
	cache.Overview.Accounts[0].Transactions = []Transaction{oldTx}
	if err := store.Write(cache); err != nil {
		t.Fatal(err)
	}
	loaded, err = restarted.Read(RefreshDailyFull)
	if err != nil || loaded.Overview.Accounts[0].Transactions[0].TaxBasisEvidence != nil {
		t.Fatal("old disk cache must retain missing/unknown evidence")
	}
	// Restore daily raw evidence, then advance balance cache: Latest never merges.
	cache.Overview.Accounts[0].Transactions = []Transaction{tx}
	if err := store.Write(cache); err != nil {
		t.Fatal(err)
	}
	cache.Mode = RefreshFastBalance
	cache.CompletedAt = now.Add(time.Minute)
	cache.Overview.Accounts[0].Transactions = []Transaction{}
	if err := store.Write(cache); err != nil {
		t.Fatal(err)
	}
	latest, err := restarted.Latest()
	if err != nil || latest.Mode != RefreshFastBalance || len(latest.Overview.Accounts[0].Transactions) != 0 {
		t.Fatalf("fast balance merged ledger: %#v %v", latest, err)
	}
	daily, err := restarted.Read(RefreshDailyFull)
	if err != nil || !reflect.DeepEqual(daily.Overview.Accounts[0].Transactions[0], tx) {
		t.Fatal("fast balance overwrote daily evidence")
	}
	// Raw evidence is deliberately absent from durable valuation snapshots.
	typ := reflect.TypeOf(Snapshot{})
	for i := 0; i < typ.NumField(); i++ {
		if typ.Field(i).Type == reflect.TypeOf(tx) || strings.Contains(strings.ToLower(typ.Field(i).Name), "tax") || strings.Contains(strings.ToLower(typ.Field(i).Name), "transaction") {
			t.Fatalf("snapshot evidence leak: %s", typ.Field(i).Name)
		}
	}
}
