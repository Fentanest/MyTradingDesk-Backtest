package pricing

import (
	"encoding/json"
	"errors"
	"os"
	"path/filepath"
	"reflect"
	"strings"
	"sync"
	"testing"
	"time"
)

const fixtureAccountRef = "acct_abcdefghijklmnopqrstuvwx"

func TestStoreSparseOverlayMergeRestoreAndRevision(t *testing.T) {
	contract := loadFixtureContract(t)
	store := newFixtureStore(t, contract, bytesOf('a'))
	store.SetKnownAccounts(map[string]string{fixtureAccountRef: "kiwoom"})
	baseRevision, err := store.Revision(fixtureAccountRef)
	if err != nil {
		t.Fatal(err)
	}
	overlay, err := store.SavePatch(fixtureAccountRef, "kiwoom", "kiwoom.kr.stock.krx", map[string]string{"/notional_rate": "0.0002"})
	if err != nil {
		t.Fatal(err)
	}
	if len(overlay.Overrides) != 1 || len(overlay.Overrides[0].Patch) != 1 {
		t.Fatalf("overlay is not sparse: %#v", overlay)
	}
	resolved, warnings, err := store.ResolvedContract(fixtureAccountRef)
	if err != nil || len(warnings) != 0 {
		t.Fatalf("resolved warnings=%v err=%v", warnings, err)
	}
	row := brokerRow(t, resolved, "kiwoom.kr.stock.krx")
	if stringValue(row.NotionalRate) != "0.0002" || row.Resolution != "user_asserted" || !row.ResolverEligible {
		t.Fatalf("resolved row=%#v", row)
	}
	changedRevision, _ := store.Revision(fixtureAccountRef)
	if changedRevision == baseRevision {
		t.Fatal("content revision did not change after sparse patch")
	}
	overlay, err = store.RestoreRow(fixtureAccountRef, "kiwoom", "kiwoom.kr.stock.krx")
	if err != nil || len(overlay.Overrides) != 0 {
		t.Fatalf("row restore=%#v err=%v", overlay, err)
	}
	restoredRevision, _ := store.Revision(fixtureAccountRef)
	if restoredRevision != baseRevision {
		t.Fatalf("restore did not recover canonical revision: %s != %s", restoredRevision, baseRevision)
	}
	_, err = store.SavePatch(fixtureAccountRef, "kiwoom", "kiwoom.kr.stock.krx", map[string]string{"/notional_rate": "0.00021"})
	if err != nil {
		t.Fatal(err)
	}
	overlay, err = store.RestoreAll(fixtureAccountRef, "kiwoom")
	if err != nil || len(overlay.Overrides) != 0 {
		t.Fatalf("all restore=%#v err=%v", overlay, err)
	}
}

func TestStorePatchWhitelistAndOrderedRuleLeafPaths(t *testing.T) {
	contract := loadFixtureContract(t)
	store := newFixtureStore(t, contract, bytesOf('b'))
	store.SetKnownAccounts(map[string]string{fixtureAccountRef: "toss"})
	for _, patch := range []map[string]string{
		{"/row_id": "other"},
		{"/component_id": "other"},
		{"/effective_from": "2020-01-01"},
		{"/resolution_status": "verified"},
		{"/rules/9/charge/fixed": "1"},
		{"/rules/0/charge/notional_rate": "0.5"},
	} {
		if _, err := store.SavePatch(fixtureAccountRef, "toss", "toss.us.stock", patch); err == nil {
			t.Fatalf("forbidden patch accepted: %#v", patch)
		}
	}
	valid := map[string]string{
		"/rules/0/when/notional_lte":    "12",
		"/rules/0/charge/fixed":         "0.01",
		"/rules/1/charge/notional_rate": "0.0012",
	}
	if _, err := store.SavePatch(fixtureAccountRef, "toss", "toss.us.stock", valid); err != nil {
		t.Fatal(err)
	}
	resolved, _, err := store.ResolvedContract(fixtureAccountRef)
	if err != nil {
		t.Fatal(err)
	}
	row := brokerRow(t, resolved, "toss.us.stock")
	if row.Rules[0].When.NotionalLTE != "12" || stringValue(row.Rules[0].Charge.Fixed) != "0.01" || stringValue(row.Rules[1].Charge.NotionalRate) != "0.0012" {
		t.Fatalf("ordered rules=%#v", row.Rules)
	}
	if _, err := store.SavePatch(fixtureAccountRef, "toss", "kr.kospi.transaction_tax", map[string]string{"/notional_rate": "0"}); err == nil {
		t.Fatal("read-only tax row accepted a patch")
	}
}

func TestStoreKnownAccountAndAccountRefFailClosed(t *testing.T) {
	store := newFixtureStore(t, loadFixtureContract(t), bytesOf('c'))
	for _, accountRef := range []string{"", "acct_short", "../escape", fixtureAccountRef} {
		if _, err := store.SavePatch(accountRef, "kiwoom", "kiwoom.kr.stock.krx", map[string]string{"/notional_rate": "0.1"}); err == nil {
			t.Fatalf("unknown/invalid account accepted: %q", accountRef)
		}
	}
	store.SetKnownAccounts(map[string]string{fixtureAccountRef: "kiwoom"})
	if _, err := store.SavePatch(fixtureAccountRef, "toss", "toss.kr.stock.krx", map[string]string{"/notional_rate": "0.1"}); err == nil {
		t.Fatal("broker/account mismatch accepted")
	}
}

func TestStoreFingerprintMismatchLocksWritesButAllowsReads(t *testing.T) {
	root := t.TempDir()
	contract := loadFixtureContract(t)
	first, err := NewStore(root, contract, bytesOf('d'), func() time.Time { return time.Date(2026, 9, 5, 1, 2, 3, 0, time.UTC) })
	if err != nil {
		t.Fatal(err)
	}
	first.SetKnownAccounts(map[string]string{fixtureAccountRef: "kiwoom"})
	if _, err := first.SavePatch(fixtureAccountRef, "kiwoom", "kiwoom.kr.stock.krx", map[string]string{"/notional_rate": "0.1"}); err != nil {
		t.Fatal(err)
	}
	metadataPayload, err := os.ReadFile(filepath.Join(root, "settings", keyFingerprintFilename))
	if err != nil {
		t.Fatal(err)
	}
	var metadata keyFingerprintMetadata
	if err := json.Unmarshal(metadataPayload, &metadata); err != nil || metadata.Domain != keyFingerprintDomain || metadata.CreatedAt != "2026-09-05T01:02:03Z" {
		t.Fatalf("metadata=%#v err=%v", metadata, err)
	}

	second, err := NewStore(root, contract, bytesOf('e'), time.Now)
	if err != nil {
		t.Fatal(err)
	}
	if !second.WritesLocked() {
		t.Fatal("fingerprint mismatch did not lock writes")
	}
	second.SetKnownAccounts(map[string]string{fixtureAccountRef: "kiwoom"})
	if _, _, err := second.Read(fixtureAccountRef); err != nil {
		t.Fatalf("read was locked: %v", err)
	}
	if _, err := second.SavePatch(fixtureAccountRef, "kiwoom", "kiwoom.kr.stock.krx", map[string]string{"/notional_rate": "0.2"}); !errors.Is(err, ErrKeyFingerprintMismatch) {
		t.Fatalf("write error=%v", err)
	}
}

func TestStoreOrphanOverridesAreQuarantinedWithWarning(t *testing.T) {
	root := t.TempDir()
	contract := loadFixtureContract(t)
	store, err := NewStore(root, contract, bytesOf('f'), time.Now)
	if err != nil {
		t.Fatal(err)
	}
	path := store.overlayPath(fixtureAccountRef)
	if err := os.MkdirAll(filepath.Dir(path), 0o750); err != nil {
		t.Fatal(err)
	}
	payload, _ := json.Marshal(Overlay{
		SchemaVersion: SchemaVersion, AccountRef: fixtureAccountRef, Broker: "kiwoom",
		Overrides: []Override{{RowID: "deleted.default.row", Patch: map[string]string{"/notional_rate": "0.1"}}},
	})
	if err := os.WriteFile(path, payload, 0o640); err != nil {
		t.Fatal(err)
	}
	overlay, warnings, err := store.Read(fixtureAccountRef)
	if err != nil || len(overlay.Overrides) != 0 || !reflect.DeepEqual(warnings, []string{"orphan_override:deleted.default.row"}) {
		t.Fatalf("overlay=%#v warnings=%#v err=%v", overlay, warnings, err)
	}
}

func TestStoreConcurrentSparseWritesKeepAllRowsAndUseNoFixedTempName(t *testing.T) {
	contract := loadFixtureContract(t)
	store := newFixtureStore(t, contract, bytesOf('g'))
	store.SetKnownAccounts(map[string]string{fixtureAccountRef: "kiwoom"})
	rowIDs := []string{"kiwoom.kr.stock.krx", "kiwoom.kr.stock.nxt", "kiwoom.kr.etf.krx", "kiwoom.kr.etn.krx", "kiwoom.us.stock", "kiwoom.fx.usdkrw"}
	var wait sync.WaitGroup
	for index, rowID := range rowIDs {
		wait.Add(1)
		go func(index int, rowID string) {
			defer wait.Done()
			_, err := store.SavePatch(fixtureAccountRef, "kiwoom", rowID, map[string]string{"/notional_rate": "0.000" + string(rune('1'+index))})
			if err != nil {
				t.Errorf("save %s: %v", rowID, err)
			}
		}(index, rowID)
	}
	wait.Wait()
	overlay, _, err := store.Read(fixtureAccountRef)
	if err != nil || len(overlay.Overrides) != len(rowIDs) {
		t.Fatalf("overlay rows=%d err=%v", len(overlay.Overrides), err)
	}
	entries, err := os.ReadDir(filepath.Dir(store.overlayPath(fixtureAccountRef)))
	if err != nil {
		t.Fatal(err)
	}
	for _, entry := range entries {
		if strings.HasSuffix(entry.Name(), ".tmp") {
			t.Fatalf("temporary file survived: %s", entry.Name())
		}
	}
}

func TestStorePricingProfileIsServerConstrained(t *testing.T) {
	store := newFixtureStore(t, loadFixtureContract(t), bytesOf('h'))
	store.SetKnownAccounts(map[string]string{fixtureAccountRef: "kis"})
	if _, err := store.SaveProfile(fixtureAccountRef, "kis", PricingProfile{AccountType: "bankis_direct", Source: "user_asserted"}); err != nil {
		t.Fatal(err)
	}
	resolved, _, err := store.ResolvedContract(fixtureAccountRef)
	if err != nil {
		t.Fatal(err)
	}
	row := brokerRow(t, resolved, "kis.kr.stock.krx")
	if row.Resolution != "user_asserted" || !row.ResolverEligible {
		t.Fatalf("confirmed BanKIS profile did not activate its user-provided defaults: %#v", row)
	}
	for _, profile := range []PricingProfile{{AccountType: "branch", Source: "user_asserted"}, {AccountType: "bankis_direct", Source: "client_claimed"}} {
		if _, err := store.SaveProfile(fixtureAccountRef, "kis", profile); err == nil {
			t.Fatalf("invalid profile accepted: %#v", profile)
		}
	}
}

func newFixtureStore(t *testing.T, contract *Contract, key []byte) *Store {
	t.Helper()
	store, err := NewStore(t.TempDir(), contract, key, func() time.Time { return time.Date(2026, 9, 5, 1, 2, 3, 0, time.UTC) })
	if err != nil {
		t.Fatal(err)
	}
	return store
}

func bytesOf(value byte) []byte { return []byte(strings.Repeat(string(value), 32)) }
