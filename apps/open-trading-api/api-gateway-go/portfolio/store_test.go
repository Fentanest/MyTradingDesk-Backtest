package portfolio

import (
	"bytes"
	"encoding/json"
	"math"
	"os"
	"path/filepath"
	"testing"
	"time"
)

func TestMaskedSnapshotFixtureIsPhysicalSchemaWithoutAccountNumber(t *testing.T) {
	path := filepath.Join("..", "..", "tests", "fixtures", "portfolio", "snapshots", "masked-global.json")
	payload, err := os.ReadFile(path)
	if err != nil {
		t.Fatal(err)
	}
	var snapshot Snapshot
	if err := json.Unmarshal(payload, &snapshot); err != nil {
		t.Fatal(err)
	}
	if snapshot.SchemaVersion != SchemaVersion || snapshot.Scope != "global" || !refPattern.MatchString(snapshot.AccountRef) {
		t.Fatalf("masked fixture=%#v", snapshot)
	}
	if bytes.Contains(payload, []byte("account_no")) || bytes.Contains(payload, []byte("12345678")) {
		t.Fatal("raw account identity leaked into masked snapshot fixture")
	}
}

func TestSnapshotStoreAtomicWriteAndIdempotencyPreserveOriginalAsOf(t *testing.T) {
	root := t.TempDir()
	store := NewStore(root)
	original := twrSnapshot("2026-09-02", 123456)
	original.AsOf = time.Date(2026, 9, 2, 20, 10, 0, 0, time.UTC)
	written, duplicate, err := store.Write(original)
	if err != nil || duplicate {
		t.Fatalf("first write duplicate=%v err=%v", duplicate, err)
	}
	replacement := original
	replacement.AsOf = original.AsOf.Add(time.Hour)
	replacement.NAVKRW = 999
	again, duplicate, err := store.Write(replacement)
	if err != nil || !duplicate {
		t.Fatalf("second write duplicate=%v err=%v", duplicate, err)
	}
	if !again.AsOf.Equal(written.AsOf) || again.NAVKRW != written.NAVKRW {
		t.Fatalf("idempotent write replaced original: first=%#v second=%#v", written, again)
	}
	path := filepath.Join(root, "portfolio", "snapshots", original.Broker, original.AccountRef, original.Scope, original.LogicalDate+".v2.json")
	payload, err := os.ReadFile(path)
	if err != nil {
		t.Fatal(err)
	}
	var decoded Snapshot
	if err := json.Unmarshal(payload, &decoded); err != nil {
		t.Fatalf("atomic target is not JSON: %v", err)
	}
	temps, err := filepath.Glob(filepath.Join(filepath.Dir(path), ".snapshot-*.tmp"))
	if err != nil || len(temps) != 0 {
		t.Fatalf("temporary files remain: %v %v", temps, err)
	}
	info, err := os.Stat(path)
	if err != nil {
		t.Fatal(err)
	}
	if info.Mode().Perm() != 0o640 {
		t.Fatalf("snapshot mode=%v", info.Mode().Perm())
	}
}

func TestSnapshotV1IsPreservedAndFirstV2StartsNewNAVBasisChain(t *testing.T) {
	root := t.TempDir()
	store := NewStore(root)
	legacy := twrSnapshot("2026-09-01", 9_999)
	legacy.SchemaVersion = 1
	legacy.NAVBasis = ""
	directory := filepath.Join(root, "portfolio", "snapshots", legacy.Broker, legacy.AccountRef, legacy.Scope)
	if err := os.MkdirAll(directory, 0o750); err != nil {
		t.Fatal(err)
	}
	legacyPath := filepath.Join(directory, legacy.LogicalDate+".json")
	payload, _ := json.Marshal(legacy)
	if err := os.WriteFile(legacyPath, payload, 0o640); err != nil {
		t.Fatal(err)
	}
	originalLegacy, err := os.ReadFile(legacyPath)
	if err != nil {
		t.Fatal(err)
	}

	corrected := twrSnapshot("2026-09-01", 1_000)
	written, duplicate, err := store.Write(corrected)
	if err != nil || duplicate || !written.BreakBefore || written.NAVBasis != NAVBasisCorrectedGross {
		t.Fatalf("v2 cutover=%#v duplicate=%v err=%v", written, duplicate, err)
	}
	afterLegacy, err := os.ReadFile(legacyPath)
	if err != nil || !bytes.Equal(originalLegacy, afterLegacy) {
		t.Fatalf("legacy v1 was not preserved: err=%v", err)
	}
	if _, err := os.Stat(filepath.Join(directory, "2026-09-01.v2.json")); err != nil {
		t.Fatalf("same-date v2 missing: %v", err)
	}
	second := twrSnapshot("2026-09-02", 1_100)
	written, _, err = store.Write(second)
	if err != nil || written.BreakBefore {
		t.Fatalf("second v2=%#v err=%v", written, err)
	}
	history, err := store.History(legacy.Broker, legacy.AccountRef, legacy.Scope)
	if err != nil || len(history) != 2 || !history[0].BreakBefore || history[0].NAVKRW != 1_000 || history[1].NAVKRW != 1_100 {
		t.Fatalf("isolated history=%#v err=%v", history, err)
	}
	points := CalculateTWR(history)
	if points[0].Reason != "nav_basis_changed" || points[1].DailyReturn == nil || math.Abs(*points[1].DailyReturn-0.1) > 1e-12 {
		t.Fatalf("v2 TWR=%#v", points)
	}
}

func TestSnapshotStoreHistoryStartsAtFirstPhysicalSnapshot(t *testing.T) {
	store := NewStore(t.TempDir())
	for _, date := range []string{"2026-09-03", "2026-09-01", "2026-09-02"} {
		if _, _, err := store.Write(twrSnapshot(date, 100)); err != nil {
			t.Fatal(err)
		}
	}
	history, err := store.History("kiwoom", "acct_123456789012345678901234", "global")
	if err != nil {
		t.Fatal(err)
	}
	if len(history) != 3 || history[0].LogicalDate != "2026-09-01" || history[2].LogicalDate != "2026-09-03" {
		t.Fatalf("history=%#v", history)
	}
}

func TestSnapshotStoreEnumeratesPersistedGlobalHistoriesWithoutUnknownPaths(t *testing.T) {
	root := t.TempDir()
	store := NewStore(root)
	secondAccount := "acct_abcdefghijklmnopqrstuvwx"
	for _, snapshot := range []Snapshot{
		twrSnapshot("2026-09-02", 100),
		twrSnapshot("2026-09-03", 110),
		func() Snapshot {
			value := twrSnapshot("2026-09-03", 220)
			value.Broker = "kis"
			value.AccountRef = secondAccount
			return value
		}(),
	} {
		if _, _, err := store.Write(snapshot); err != nil {
			t.Fatal(err)
		}
	}
	unknown := filepath.Join(root, "portfolio", "snapshots", "NOT-A-BROKER", "raw-account", "global")
	if err := os.MkdirAll(unknown, 0o750); err != nil {
		t.Fatal(err)
	}

	histories, err := store.Histories("global")
	if err != nil {
		t.Fatal(err)
	}
	if len(histories) != 2 || histories[0].Broker != "kis" || histories[1].Broker != "kiwoom" {
		t.Fatalf("histories=%#v", histories)
	}
	if len(histories[1].Snapshots) != 2 || histories[1].Snapshots[1].NAVKRW != 110 {
		t.Fatalf("kiwoom history=%#v", histories[1])
	}
}
