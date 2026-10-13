package portfolio

import (
	"bytes"
	"encoding/json"
	"errors"
	"os"
	"path/filepath"
	"testing"
	"time"
)

const (
	n14GOldRef = "acct_abcdefghijklmnopqrstuvwx"
	n14GNewRef = "acct_ABCDEFGHIJKLMNOPQRSTUVWX"
)

func n14GGeneration(id string) RotationGeneration {
	return RotationGeneration{ID: id, KeySelector: "fixture-" + id, KeyFingerprint: "sha256:" + id, SourceManifestHash: "sha256:manifest"}
}

func TestN14GGenerationAdaptersPreserveV1TransformV2KeepOverviewModesAndAutomationBytes(t *testing.T) {
	source, candidate := t.TempDir(), t.TempDir()
	store := NewStore(source)
	v1 := twrSnapshot("2026-09-01", 900)
	v1.SchemaVersion, v1.NAVBasis, v1.AccountRef = 1, "", n14GOldRef
	v1Raw, _ := json.Marshal(v1)
	v1Raw = append(v1Raw, '\n')
	v1Path := filepath.Join(source, "portfolio", "snapshots", v1.Broker, v1.AccountRef, v1.Scope, v1.LogicalDate+".json")
	if err := os.MkdirAll(filepath.Dir(v1Path), 0o750); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(v1Path, v1Raw, 0o640); err != nil {
		t.Fatal(err)
	}
	v2 := twrSnapshot("2026-09-02", 1_000)
	v2.AccountRef = n14GOldRef
	if _, _, err := store.Write(v2); err != nil {
		t.Fatal(err)
	}
	now := time.Date(2026, 9, 20, 1, 2, 3, 0, time.UTC)
	overviewStore := NewOverviewStore(source)
	for index, mode := range []RefreshMode{RefreshFastBalance, RefreshDailyFull} {
		cache := OverviewCache{SchemaVersion: SchemaVersion, Mode: mode, StartedAt: now, CompletedAt: now.Add(time.Duration(index) * time.Second), NextRefreshAt: now.Add(time.Hour), Overview: Overview{SchemaVersion: SchemaVersion, AsOf: now, Accounts: []Account{{Broker: v2.Broker, AccountRef: n14GOldRef}}, Errors: []AccountError{}}}
		if err := overviewStore.Write(cache); err != nil {
			t.Fatal(err)
		}
	}
	stateRaw := []byte("{\"schema_version\":2,\"last_success_date\":\"2026-09-19\"}\n")
	ledgerRaw := []byte("{\"schema_version\":2,\"phase\":\"intent\"}\n")
	for name, raw := range map[string][]byte{"state.json": stateRaw, "ledger.jsonl": ledgerRaw} {
		path := filepath.Join(source, "portfolio", "automation", name)
		if err := os.MkdirAll(filepath.Dir(path), 0o750); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(path, raw, 0o640); err != nil {
			t.Fatal(err)
		}
	}
	triplet := []Snapshot{}
	for _, scope := range SnapshotScopes {
		row := twrSnapshot("2026-09-03", 1_100)
		row.AccountRef, row.Scope = n14GOldRef, scope
		triplet = append(triplet, row)
	}
	capture, err := store.CaptureTriplet(triplet)
	if err != nil {
		t.Fatal(err)
	}
	inputGeneration := capture.InputGeneration
	registration := Registration{Broker: v2.Broker, AccountRef: n14GOldRef}
	_, configurationGeneration, err := bindRegistration(nil, []Registration{registration})
	if err != nil {
		t.Fatal(err)
	}
	day := CaptureDayState{
		SchemaVersion: 2, LogicalDate: "2026-09-03", Expected: []Registration{registration},
		ConfigurationGeneration: configurationGeneration,
		Accounts:                []CaptureAccountState{{Registration: registration, State: "complete", InputGeneration: inputGeneration}},
		Plan:                    EvaluationPlan{LogicalDate: "2026-09-03", Status: "ready"}, UpdatedAt: now, Status: "complete",
	}
	if err := writeCaptureAtomic(filepath.Join(store.dayRoot(), "2026-09-03.json"), day); err != nil {
		t.Fatal(err)
	}
	manifest, err := PreparePortfolioGeneration(source, candidate, []AccountRefMapping{{OldRef: n14GOldRef, NewRef: n14GNewRef, Broker: v2.Broker}}, n14GGeneration("candidate"))
	if err != nil {
		t.Fatal(err)
	}
	if _, err := PreparePortfolioGeneration(source, candidate, []AccountRefMapping{{OldRef: n14GOldRef, NewRef: n14GNewRef, Broker: v2.Broker}}, n14GGeneration("candidate")); err != nil {
		t.Fatalf("candidate copy did not resume idempotently: %v", err)
	}
	if len(manifest.LegacyAliases) != 1 || manifest.LegacyAliases[0].PhysicalRef != n14GOldRef || manifest.LegacyAliases[0].LogicalRef != n14GNewRef {
		t.Fatalf("legacy aliases=%#v", manifest.LegacyAliases)
	}
	candidateStore := NewStore(candidate)
	preserved, alias, err := candidateStore.ReadLegacyV1(v1.Broker, n14GNewRef, v1.Scope, v1.LogicalDate)
	if err != nil || alias != n14GNewRef || !bytes.Equal(preserved, v1Raw) {
		t.Fatalf("legacy alias=%s bytes_equal=%v err=%v", alias, bytes.Equal(preserved, v1Raw), err)
	}
	history, err := candidateStore.History(v2.Broker, n14GNewRef, v2.Scope)
	if err != nil || len(history) != 2 || history[0].AccountRef != n14GNewRef || history[0].NAVKRW != v2.NAVKRW {
		t.Fatalf("candidate history=%#v err=%v", history, err)
	}
	candidateOverview := NewOverviewStore(candidate)
	for _, mode := range []RefreshMode{RefreshFastBalance, RefreshDailyFull} {
		cache, err := candidateOverview.Read(mode)
		if err != nil || cache.Mode != mode || len(cache.Overview.Accounts) != 1 || cache.Overview.Accounts[0].AccountRef != n14GNewRef {
			t.Fatalf("mode=%s cache=%#v err=%v", mode, cache, err)
		}
	}
	for name, want := range map[string][]byte{"state.json": stateRaw, "ledger.jsonl": ledgerRaw} {
		got, err := os.ReadFile(filepath.Join(candidate, "portfolio", "automation", name))
		if err != nil || !bytes.Equal(got, want) {
			t.Fatalf("automation %s bytes_equal=%v err=%v", name, bytes.Equal(got, want), err)
		}
	}
	copiedDay, err := candidateStore.ReadCaptureDay("2026-09-03")
	if err != nil || len(copiedDay.Expected) != 1 || copiedDay.Expected[0].AccountRef != n14GNewRef || copiedDay.Accounts[0].InputGeneration == inputGeneration || !candidateStore.VerifyDay(copiedDay) {
		t.Fatalf("capture day=%#v verified=%v err=%v", copiedDay, candidateStore.VerifyDay(copiedDay), err)
	}
}

func TestN14GLegacyAliasKeepsBreakBeforeForFirstNewRefV2(t *testing.T) {
	source, candidate := t.TempDir(), t.TempDir()
	v1 := twrSnapshot("2026-09-01", 900)
	v1.SchemaVersion, v1.NAVBasis, v1.AccountRef = 1, "", n14GOldRef
	raw, _ := json.Marshal(v1)
	path := filepath.Join(source, "portfolio", "snapshots", v1.Broker, n14GOldRef, v1.Scope, v1.LogicalDate+".json")
	if err := os.MkdirAll(filepath.Dir(path), 0o750); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(path, append(raw, '\n'), 0o640); err != nil {
		t.Fatal(err)
	}
	if _, err := PreparePortfolioGeneration(source, candidate, []AccountRefMapping{{OldRef: n14GOldRef, NewRef: n14GNewRef, Broker: v1.Broker}}, n14GGeneration("candidate")); err != nil {
		t.Fatal(err)
	}
	first := twrSnapshot("2026-09-02", 1_000)
	first.AccountRef = n14GNewRef
	stored, _, err := NewStore(candidate).Write(first)
	if err != nil || !stored.BreakBefore {
		t.Fatalf("break_before=%v err=%v", stored.BreakBefore, err)
	}
}

func TestN14GGenerationAdapterRejectsConflictingSameDayV2Amount(t *testing.T) {
	source, candidate := t.TempDir(), t.TempDir()
	snapshot := twrSnapshot("2026-09-02", 1_000)
	snapshot.AccountRef = n14GOldRef
	if _, _, err := NewStore(source).Write(snapshot); err != nil {
		t.Fatal(err)
	}
	conflict := snapshot
	conflict.AccountRef, conflict.NAVKRW = n14GNewRef, 2_000
	if _, _, err := NewStore(candidate).Write(conflict); err != nil {
		t.Fatal(err)
	}
	_, err := PreparePortfolioGeneration(source, candidate, []AccountRefMapping{{OldRef: n14GOldRef, NewRef: n14GNewRef, Broker: snapshot.Broker}}, n14GGeneration("candidate"))
	if err == nil {
		t.Fatal("conflicting same-day amount reached Ready candidate")
	}
}

func TestN14GRotationResumesEveryDurablePhaseAndFailedOldApplyReplays(t *testing.T) {
	for _, stopAt := range []RotationPhase{RotationPrepared, RotationCopying, RotationCatchingUp, RotationReady, RotationPublished, RotationRetiring} {
		root := t.TempDir()
		rotation, err := OpenAccountRefRotation(root, n14GGeneration("old"), n14GGeneration("candidate"))
		if err != nil {
			t.Fatal(err)
		}
		for rotation.State().Phase != stopAt {
			if err := rotation.Advance(); err != nil {
				t.Fatalf("advance to %s: %v", stopAt, err)
			}
		}
		if err := rotation.Close(); err != nil {
			t.Fatal(err)
		}
		resumed, err := ResumeAccountRefRotation(root)
		if err != nil || resumed.State().Phase != stopAt {
			t.Fatalf("resume phase=%s state=%#v err=%v", stopAt, resumed.State(), err)
		}
		_ = resumed.Close()
	}

	root := t.TempDir()
	rotation, err := OpenAccountRefRotation(root, n14GGeneration("old"), n14GGeneration("candidate"))
	if err != nil {
		t.Fatal(err)
	}
	if err := rotation.Advance(); err != nil {
		t.Fatal(err)
	}
	wantErr := errors.New("fixture old apply failure")
	lsn, err := rotation.AppendMutation(n14GOldRef, n14GNewRef, json.RawMessage(`{"value":7}`), func(string, json.RawMessage) error { return wantErr })
	if !errors.Is(err, wantErr) || lsn != 1 {
		t.Fatalf("lsn=%d err=%v", lsn, err)
	}
	_ = rotation.Close()
	resumed, err := ResumeAccountRefRotation(root)
	if err != nil {
		t.Fatal(err)
	}
	applied := 0
	if err := resumed.ReplayOld(func(ref string, payload json.RawMessage) error {
		if ref != n14GOldRef || string(payload) != `{"value":7}` {
			t.Fatalf("ref=%s payload=%s", ref, payload)
		}
		applied++
		return nil
	}); err != nil || applied != 1 {
		t.Fatalf("replay applied=%d err=%v", applied, err)
	}
	_ = resumed.Close()
}

func TestN14GRotationRestartDropsOnlyPartialWALTailAndRejectsCorruptPublishedPointer(t *testing.T) {
	root := t.TempDir()
	rotation, err := OpenAccountRefRotation(root, n14GGeneration("old"), n14GGeneration("candidate"))
	if err != nil {
		t.Fatal(err)
	}
	if err := rotation.Advance(); err != nil {
		t.Fatal(err)
	}
	if _, err := rotation.AppendMutation(n14GOldRef, n14GNewRef, json.RawMessage(`{"value":1}`), func(string, json.RawMessage) error { return nil }); err != nil {
		t.Fatal(err)
	}
	if err := rotation.Close(); err != nil {
		t.Fatal(err)
	}
	wal, err := os.OpenFile(filepath.Join(root, "migration.wal.jsonl"), os.O_APPEND|os.O_WRONLY, 0)
	if err != nil {
		t.Fatal(err)
	}
	if _, err := wal.WriteString(`{"lsn":2`); err != nil {
		t.Fatal(err)
	}
	_ = wal.Close()
	resumed, err := ResumeAccountRefRotation(root)
	if err != nil {
		t.Fatal(err)
	}
	applied := 0
	if err := resumed.ReplayCandidate(func(string, json.RawMessage) error { applied++; return nil }); err != nil || applied != 1 {
		t.Fatalf("candidate replay applied=%d err=%v", applied, err)
	}
	if raw, err := os.ReadFile(filepath.Join(root, "migration.wal.jsonl")); err != nil || bytes.Contains(raw, []byte(`{"lsn":2`)) {
		t.Fatalf("partial tail remained: %s err=%v", raw, err)
	}
	_ = resumed.Close()

	publishedRoot := t.TempDir()
	published, err := OpenAccountRefRotation(publishedRoot, n14GGeneration("old"), n14GGeneration("candidate"))
	if err != nil {
		t.Fatal(err)
	}
	for step := 0; step < 4; step++ {
		if err := published.Advance(); err != nil {
			t.Fatal(err)
		}
	}
	_ = published.Close()
	if err := os.WriteFile(filepath.Join(publishedRoot, "active-generation.json"), []byte("{}\n"), 0o600); err != nil {
		t.Fatal(err)
	}
	if _, err := ResumeAccountRefRotation(publishedRoot); err == nil {
		t.Fatal("corrupt published pointer reopened admission")
	}
}

func TestN14GRotationFsyncRenameFailuresResumeAndPointerIsPublicationTruth(t *testing.T) {
	fixtureErr := errors.New("injected durable failure")
	for _, failStep := range []string{"state:fsync", "state:rename"} {
		for _, start := range []RotationPhase{RotationPrepared, RotationCopying, RotationCatchingUp, RotationPublished} {
			t.Run(string(start)+"/"+failStep, func(t *testing.T) {
				root := t.TempDir()
				rotation, err := OpenAccountRefRotation(root, n14GGeneration("old"), n14GGeneration("candidate"))
				if err != nil {
					t.Fatal(err)
				}
				for rotation.State().Phase != start {
					if err := rotation.Advance(); err != nil {
						t.Fatal(err)
					}
				}
				fired := false
				rotation.failpoint = func(step string) error {
					if !fired && step == failStep {
						fired = true
						return fixtureErr
					}
					return nil
				}
				if err := rotation.Advance(); !errors.Is(err, fixtureErr) || !fired {
					t.Fatalf("advance err=%v fired=%v", err, fired)
				}
				rotation.failpoint = nil
				_ = rotation.Close()
				resumed, err := ResumeAccountRefRotation(root)
				if err != nil {
					t.Fatal(err)
				}
				defer resumed.Close()
				want := start
				if start == RotationPublished {
					want = RotationPublished
				}
				if resumed.State().Phase != want {
					t.Fatalf("resumed=%s want=%s", resumed.State().Phase, want)
				}
			})
		}
	}

	for _, failStep := range []string{"pointer:fsync", "pointer:rename", "pointer:dir_fsync", "state:fsync"} {
		t.Run("publish/"+failStep, func(t *testing.T) {
			root := t.TempDir()
			rotation, err := OpenAccountRefRotation(root, n14GGeneration("old"), n14GGeneration("candidate"))
			if err != nil {
				t.Fatal(err)
			}
			for rotation.State().Phase != RotationReady {
				if err := rotation.Advance(); err != nil {
					t.Fatal(err)
				}
			}
			fired := false
			rotation.failpoint = func(step string) error {
				if !fired && step == failStep {
					fired = true
					return fixtureErr
				}
				return nil
			}
			if err := rotation.Advance(); !errors.Is(err, fixtureErr) || !fired {
				t.Fatalf("publish err=%v fired=%v", err, fired)
			}
			rotation.failpoint = nil
			_ = rotation.Close()
			resumed, err := ResumeAccountRefRotation(root)
			if err != nil {
				t.Fatal(err)
			}
			defer resumed.Close()
			want := RotationReady
			if failStep == "pointer:dir_fsync" || failStep == "state:fsync" {
				want = RotationPublished
			}
			if resumed.State().Phase != want {
				t.Fatalf("resumed=%s want=%s", resumed.State().Phase, want)
			}
		})
	}
}

func TestN14GWALFsyncFailureDoesNotApplyOrAdvance(t *testing.T) {
	rotation, err := OpenAccountRefRotation(t.TempDir(), n14GGeneration("old"), n14GGeneration("candidate"))
	if err != nil {
		t.Fatal(err)
	}
	defer rotation.Close()
	if err := rotation.Advance(); err != nil {
		t.Fatal(err)
	}
	fixtureErr := errors.New("injected WAL fsync failure")
	rotation.failpoint = func(step string) error {
		if step == "wal:fsync" {
			return fixtureErr
		}
		return nil
	}
	applied := false
	if lsn, err := rotation.AppendMutation(n14GOldRef, n14GNewRef, json.RawMessage(`{"value":1}`), func(string, json.RawMessage) error { applied = true; return nil }); !errors.Is(err, fixtureErr) || lsn != 1 {
		t.Fatalf("lsn=%d err=%v", lsn, err)
	}
	if applied || rotation.State().NextLSN != 1 || rotation.State().Old.AppliedLSN != 0 {
		t.Fatalf("applied=%v state=%#v", applied, rotation.State())
	}
	if _, err := rotation.AppendMutation(n14GOldRef, n14GNewRef, json.RawMessage(`{"value":2}`), func(string, json.RawMessage) error { return nil }); err == nil {
		t.Fatal("indeterminate WAL failure reopened admission without restart")
	}
}
