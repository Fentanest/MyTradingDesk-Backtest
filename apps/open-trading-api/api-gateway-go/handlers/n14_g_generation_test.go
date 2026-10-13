package handlers

import (
	"bytes"
	"context"
	"encoding/json"
	"fmt"
	"io"
	"net/http/httptest"
	"os"
	"path/filepath"
	"strings"
	"testing"
	"time"

	"github.com/gofiber/fiber/v2"
	"github.com/koreainvestment/open-trading-api/api-gateway-go/config"
	portfoliomodel "github.com/koreainvestment/open-trading-api/api-gateway-go/portfolio"
	pricingmodel "github.com/koreainvestment/open-trading-api/api-gateway-go/pricing"
	"github.com/koreainvestment/open-trading-api/api-gateway-go/toss"
)

func TestN14GRequestBundleSeesOnlyOldOrNewProjectionSelectionAndTWRGeneration(t *testing.T) {
	deps, source, oldRef := pricingFixtureDeps(t)
	oldKey := []byte("0123456789abcdef0123456789abcdef")
	newKey := []byte("fedcba9876543210fedcba9876543210")
	mappings, err := portfoliomodel.BuildAccountRefMappings(oldKey, newKey, map[string][]string{"kiwoom": {"fixture-account"}}, map[string]bool{oldRef: true})
	if err != nil || len(mappings) != 1 {
		t.Fatalf("mappings=%#v err=%v", mappings, err)
	}
	newRef := mappings[0].NewRef
	now := time.Date(2026, 9, 19, 21, 0, 0, 0, time.UTC)
	snapshot := portfoliomodel.Snapshot{
		SchemaVersion: portfoliomodel.SchemaVersion, Broker: "kiwoom", AccountRef: oldRef, Scope: "global",
		LogicalDate: "2026-09-19", TS: now, AsOf: now, NAVKRW: 1_000,
		NAVBasis: portfoliomodel.NAVBasisCorrectedGross, Components: []portfoliomodel.Component{}, CashFlows: []portfoliomodel.CashFlow{},
	}
	if _, _, err := deps.PortfolioSnapshots.Write(snapshot); err != nil {
		t.Fatal(err)
	}
	auditBytes := []byte("{\"idempotency_key_digest\":\"fixed\",\"sanitized_scope_ref\":\"fixed\"}\n")
	auditPath := filepath.Join(deps.DataRoot, "audit", "operator-ledger-202609.jsonl")
	if err := os.MkdirAll(filepath.Dir(auditPath), 0o750); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(auditPath, auditBytes, 0o640); err != nil {
		t.Fatal(err)
	}
	oldGeneration := portfoliomodel.RotationGeneration{ID: "old", KeySelector: "fixture-old", KeyFingerprint: deps.PricingSettings.KeyFingerprint(), SourceManifestHash: "sha256:manifest"}
	oldBundle := PortfolioGenerationBundle{
		Generation: oldGeneration, DataRoot: deps.DataRoot, Service: deps.Portfolio, Snapshots: deps.PortfolioSnapshots,
		Overview: deps.PortfolioOverview, Refresh: deps.PortfolioRefresh, PricingContract: deps.PricingContract,
		PricingSettings: deps.PricingSettings, KnownAccounts: map[string]string{oldRef: "kiwoom"},
		AutomationStore: newPortfolioAutomationStore(deps.DataRoot), AuditRoot: deps.DataRoot,
	}
	manager, err := NewPortfolioGeneration(deps, oldBundle)
	if err != nil {
		t.Fatal(err)
	}
	deps.PortfolioGeneration = manager
	app := fiber.New()
	RegisterPortfolioPublic(app.Group("/portfolio"), deps)
	request := func(method, path, body string) string {
		t.Helper()
		req := httptest.NewRequest(method, path, strings.NewReader(body))
		if body != "" {
			req.Header.Set("Content-Type", "application/json")
		}
		response, err := app.Test(req, -1)
		if err != nil {
			t.Errorf("request %s %s: %v", method, path, err)
			return ""
		}
		defer response.Body.Close()
		raw, err := io.ReadAll(response.Body)
		if err != nil || response.StatusCode >= 400 {
			t.Errorf("request %s %s status=%d body=%s err=%v", method, path, response.StatusCode, raw, err)
			return ""
		}
		return string(raw)
	}
	for _, body := range []string{
		request("GET", "/portfolio/performance", ""),
		request("GET", "/portfolio/pricing/settings?account_ref="+oldRef, ""),
		request("POST", "/portfolio/projection", fmt.Sprintf(`{"account_ref":%q,"venue_axis":"KRX","prices":[]}`, oldRef)),
	} {
		if !strings.Contains(body, oldRef) || strings.Contains(body, newRef) {
			t.Fatalf("old HTTP generation mixed: %s", body)
		}
	}
	candidateGeneration := portfoliomodel.RotationGeneration{ID: "candidate", KeySelector: "fixture-new", KeyFingerprint: pricingmodel.KeyFingerprint(newKey), SourceManifestHash: "sha256:manifest"}
	candidateRoot := t.TempDir()
	rotationRoot := t.TempDir()
	rotation, err := portfoliomodel.OpenAccountRefRotation(rotationRoot, oldGeneration, candidateGeneration)
	if err != nil {
		t.Fatal(err)
	}
	defer rotation.Close()
	source.calls.Store(0)
	automationNow := time.Date(2026, 7, 15, 20, 10, 30, 0, time.UTC)
	automationServer := newPortfolioAutomationTossServer(t, true)
	defer automationServer.Close()
	deps.Toss = toss.NewClient(&config.Config{TossProdAppKey: "fixture-key", TossProdSecretKey: "fixture-secret", TossProdURL: automationServer.URL})
	copyStarted := make(chan struct{})
	continueCopy := make(chan struct{})
	manager.beforeCandidateCopy = func() {
		close(copyStarted)
		<-continueCopy
	}
	type prepareResult struct {
		bundle PortfolioGenerationBundle
		err    error
	}
	prepared := make(chan prepareResult, 1)
	go func() {
		bundle, prepareErr := manager.PrepareRotation(rotation, candidateRoot, candidateGeneration, mappings, newKey)
		prepared <- prepareResult{bundle: bundle, err: prepareErr}
	}()
	<-copyStarted
	if err := NewPortfolioAutomation(deps, fixedPortfolioAutomationClock{now: automationNow}).RunOnce(context.Background()); err != nil {
		t.Fatalf("automation RunOnce during candidate copy: %v", err)
	}
	oldAutomationLedger, err := os.ReadFile(filepath.Join(deps.DataRoot, "portfolio", "automation", "ledger.jsonl"))
	if err != nil || bytes.Count(oldAutomationLedger, []byte{'\n'}) != 2 {
		t.Fatalf("old automation ledger=%s err=%v", oldAutomationLedger, err)
	}
	close(continueCopy)
	prepare := <-prepared
	manager.beforeCandidateCopy = nil
	candidateBundle, err := prepare.bundle, prepare.err
	if err != nil {
		t.Fatal(err)
	}
	if source.calls.Load() != 0 {
		t.Fatalf("candidate preparation called Fetch %d times", source.calls.Load())
	}
	copiedAudit, err := os.ReadFile(filepath.Join(candidateRoot, "audit", "operator-ledger-202609.jsonl"))
	if err != nil || !bytes.Equal(copiedAudit, auditBytes) {
		t.Fatalf("audit bytes_equal=%v err=%v", bytes.Equal(copiedAudit, auditBytes), err)
	}
	if rotation.State().Phase != portfoliomodel.RotationCopying {
		t.Fatalf("state=%s err=%v", rotation.State().Phase, err)
	}
	walPath := filepath.Join(rotationRoot, "migration.wal.jsonl")
	walBeforeInvalid, err := os.ReadFile(walPath)
	if err != nil {
		t.Fatal(err)
	}
	if _, err := oldBundle.PricingSettings.SavePatch(oldRef, "kiwoom", "kiwoom.kr.stock.krx", map[string]string{"/invalid": "1"}); err == nil {
		t.Fatal("invalid patch entered generation admission")
	}
	if walAfterInvalid, err := os.ReadFile(walPath); err != nil || !bytes.Equal(walAfterInvalid, walBeforeInvalid) {
		t.Fatalf("invalid patch changed WAL: before=%q after=%q err=%v", walBeforeInvalid, walAfterInvalid, err)
	}
	if _, err := oldBundle.PricingSettings.SavePatch(oldRef, "kiwoom", "kiwoom.kr.stock.krx", map[string]string{"/notional_rate": "0.0003"}); err != nil {
		t.Fatal(err)
	}
	walSnapshot := snapshot
	walSnapshot.LogicalDate = "2026-09-20"
	if _, _, err := oldBundle.Snapshots.Write(walSnapshot); err != nil {
		t.Fatal(err)
	}
	oldHandle, releaseOld, err := manager.Acquire(context.Background())
	if err != nil {
		t.Fatal(err)
	}
	drained := make(chan error, 1)
	go func() { drained <- manager.AdvanceRotation(rotation) }()
	select {
	case err := <-drained:
		t.Fatalf("CatchingUp did not drain old request: %v", err)
	case <-time.After(25 * time.Millisecond):
	}
	duringPublish := map[string]chan string{
		"twr":        make(chan string, 1),
		"selection":  make(chan string, 1),
		"projection": make(chan string, 1),
	}
	go func() { duringPublish["twr"] <- request("GET", "/portfolio/performance", "") }()
	go func() {
		duringPublish["selection"] <- request("GET", "/portfolio/pricing/settings?account_ref="+newRef, "")
	}()
	go func() {
		duringPublish["projection"] <- request("POST", "/portfolio/projection", fmt.Sprintf(`{"account_ref":%q,"venue_axis":"KRX","prices":[]}`, newRef))
	}()
	for name, response := range duringPublish {
		select {
		case body := <-response:
			t.Fatalf("%s HTTP request crossed CatchingUp drain: %s", name, body)
		case <-time.After(25 * time.Millisecond):
		}
	}
	assertN14GHandleGeneration(t, oldHandle, oldRef, "old")
	releaseOld()
	if err := <-drained; err != nil || rotation.State().Phase != portfoliomodel.RotationCatchingUp {
		t.Fatalf("catching-up state=%s err=%v", rotation.State().Phase, err)
	}
	if err := manager.AdvanceRotation(rotation); err != nil || rotation.State().Phase != portfoliomodel.RotationReady {
		t.Fatalf("ready state=%s err=%v", rotation.State().Phase, err)
	}
	if err := manager.PublishRotation(rotation, candidateBundle); err != nil {
		t.Fatal(err)
	}
	for name, response := range duringPublish {
		body := <-response
		if !strings.Contains(body, newRef) || strings.Contains(body, oldRef) {
			t.Fatalf("published %s HTTP response mixed generations: %s", name, body)
		}
		if name == "twr" && !strings.Contains(body, `"daily_return_pct":0`) {
			t.Fatalf("published TWR response lacks numeric return: %s", body)
		}
	}
	for _, body := range []string{
		request("GET", "/portfolio/pricing/settings?account_ref="+newRef, ""),
		request("POST", "/portfolio/projection", fmt.Sprintf(`{"account_ref":%q,"venue_axis":"KRX","prices":[]}`, newRef)),
	} {
		if !strings.Contains(body, newRef) || strings.Contains(body, oldRef) {
			t.Fatalf("new HTTP generation mixed: %s", body)
		}
	}
	if _, err := oldBundle.PricingSettings.SavePatch(oldRef, "kiwoom", "kiwoom.kr.stock.krx", map[string]string{"/notional_rate": "0.0003"}); err == nil {
		t.Fatal("retired pricing writer crossed generation admission")
	}
	lateSnapshot := snapshot
	lateSnapshot.LogicalDate = "2026-09-21"
	if _, _, err := oldBundle.Snapshots.Write(lateSnapshot); err == nil {
		t.Fatal("retired snapshot writer crossed generation admission")
	}
	if cache, ok := oldBundle.Refresh.Latest(); !ok {
		t.Fatal("retired overview fixture is unavailable")
	} else if err := oldBundle.Overview.Write(cache); err == nil {
		t.Fatal("retired overview writer crossed generation admission")
	}
	if err := oldBundle.AutomationStore.writeState(portfolioAutomationState{SchemaVersion: 2, UpdatedAt: now}); err == nil {
		t.Fatal("retired automation writer crossed generation admission")
	}
	source.calls.Store(0)
	if _, err := oldBundle.Refresh.Refresh(context.Background(), portfoliomodel.RefreshDailyFull, portfoliomodel.Request{}); err == nil {
		t.Fatal("retired refresh writer crossed generation admission")
	}
	if source.calls.Load() != 0 {
		t.Fatalf("retired refresh reached Fetch %d times", source.calls.Load())
	}
	newHandle, releaseNew, err := manager.Acquire(context.Background())
	if err != nil {
		t.Fatal(err)
	}
	assertN14GHandleGeneration(t, newHandle, newRef, "candidate")
	publishedLSN := newHandle.Generation.AppliedLSN
	if publishedLSN < 5 {
		t.Fatalf("published applied_lsn=%d", newHandle.Generation.AppliedLSN)
	}
	if overlay, _, err := newHandle.PricingSettings.Read(newRef); err != nil || len(overlay.Overrides) != 1 {
		t.Fatalf("candidate pricing=%#v err=%v", overlay, err)
	}
	if history, err := newHandle.Snapshots.History("kiwoom", newRef, "global"); err != nil || len(history) != 2 || history[1].LogicalDate != "2026-09-20" {
		t.Fatalf("candidate WAL history=%#v err=%v", history, err)
	}
	if state, err := newHandle.AutomationStore.readState(); err != nil || state.ResultClass != "market_closed" || state.LastSuccessDate != "2026-07-15" {
		t.Fatalf("candidate automation state=%#v err=%v", state, err)
	}
	if ledger, err := os.ReadFile(filepath.Join(newHandle.DataRoot, "portfolio", "automation", "ledger.jsonl")); err != nil || !bytes.Equal(ledger, oldAutomationLedger) {
		t.Fatalf("candidate automation ledger=%s old=%s err=%v", ledger, oldAutomationLedger, err)
	} else {
		assertN14GAutomationLedgerSequence(t, ledger)
	}
	afterPublish := snapshot
	afterPublish.AccountRef, afterPublish.LogicalDate = newRef, "2026-09-21"
	if _, _, err := newHandle.Snapshots.Write(afterPublish); err != nil {
		t.Fatal(err)
	}
	forwardKey := []byte("00112233445566778899aabbccddeeff")
	forwardMappings, err := portfoliomodel.BuildAccountRefMappings(newKey, forwardKey, map[string][]string{"kiwoom": {"fixture-account"}}, map[string]bool{newRef: true})
	if err != nil || len(forwardMappings) != 1 {
		t.Fatalf("forward mappings=%#v err=%v", forwardMappings, err)
	}
	forwardRef := forwardMappings[0].NewRef
	forwardGeneration := portfoliomodel.RotationGeneration{ID: "forward", KeySelector: "fixture-forward", KeyFingerprint: pricingmodel.KeyFingerprint(forwardKey), SourceManifestHash: "sha256:manifest", AppliedLSN: publishedLSN}
	exported := make(chan struct{})
	finishForward := make(chan struct{})
	manager.afterForwardExport = func() {
		close(exported)
		<-finishForward
	}
	type forwardResult struct {
		bundle PortfolioGenerationBundle
		err    error
	}
	forwardDone := make(chan forwardResult, 1)
	forwardRoot := t.TempDir()
	go func() {
		bundle, err := manager.PublishForwardCompatibility(rotation, forwardRoot, forwardGeneration, forwardMappings, forwardKey)
		forwardDone <- forwardResult{bundle: bundle, err: err}
	}()
	select {
	case result := <-forwardDone:
		t.Fatalf("forward did not drain active handle: %v", result.err)
	case <-time.After(25 * time.Millisecond):
	}
	duringForward := afterPublish
	duringForward.LogicalDate = "2026-09-22"
	if _, _, err := newHandle.Snapshots.Write(duringForward); err != nil {
		t.Fatalf("write admitted before forward export: %v", err)
	}
	staleSnapshots := newHandle.Snapshots
	releaseNew()
	<-exported
	staleWrite := make(chan error, 1)
	go func() {
		afterExport := duringForward
		afterExport.LogicalDate = "2026-09-23"
		_, _, err := staleSnapshots.Write(afterExport)
		staleWrite <- err
	}()
	select {
	case err := <-staleWrite:
		t.Fatalf("post-export stale writer escaped publication drain: %v", err)
	case <-time.After(25 * time.Millisecond):
	}
	close(finishForward)
	result := <-forwardDone
	manager.afterForwardExport = nil
	if result.err != nil || result.bundle.Generation.ID != "forward" {
		t.Fatalf("forward bundle=%s err=%v", result.bundle.Generation.ID, result.err)
	}
	if err := <-staleWrite; err == nil {
		t.Fatal("post-export stale writer was acknowledged")
	}
	forwardHandle, releaseForward, err := manager.Acquire(context.Background())
	if err != nil {
		t.Fatal(err)
	}
	defer releaseForward()
	if forwardHandle.Generation.ID != "forward" {
		t.Fatalf("forward generation=%s", forwardHandle.Generation.ID)
	}
	if history, err := forwardHandle.Snapshots.History("kiwoom", forwardRef, "global"); err != nil || len(history) != 4 || history[3].LogicalDate != "2026-09-22" {
		t.Fatalf("forward history=%#v err=%v", history, err)
	}
	afterForward := duringForward
	afterForward.AccountRef, afterForward.LogicalDate = forwardRef, "2026-09-23"
	if _, _, err := forwardHandle.Snapshots.Write(afterForward); err != nil {
		t.Fatalf("forward generation write: %v", err)
	}
	if history, err := forwardHandle.Snapshots.History("kiwoom", forwardRef, "global"); err != nil || len(history) != 5 || history[4].LogicalDate != "2026-09-23" {
		t.Fatalf("post-forward history=%#v err=%v", history, err)
	}
	releaseForward()
	forward2Key := []byte("ffeeddccbbaa99887766554433221100")
	forward2Mappings, err := portfoliomodel.BuildAccountRefMappings(forwardKey, forward2Key, map[string][]string{"kiwoom": {"fixture-account"}}, map[string]bool{forwardRef: true})
	if err != nil || len(forward2Mappings) != 1 {
		t.Fatalf("second forward mappings=%#v err=%v", forward2Mappings, err)
	}
	forward2Generation := portfoliomodel.RotationGeneration{ID: "forward-2", KeySelector: "fixture-forward-2", KeyFingerprint: pricingmodel.KeyFingerprint(forward2Key), SourceManifestHash: "sha256:manifest", AppliedLSN: publishedLSN}
	blockedStateTemp := filepath.Join(rotationRoot, "rotation-state.json.tmp")
	if err := os.Mkdir(blockedStateTemp, 0o700); err != nil {
		t.Fatal(err)
	}
	forward2Root := t.TempDir()
	if _, err := manager.PublishForwardCompatibility(rotation, forward2Root, forward2Generation, forward2Mappings, forward2Key); err == nil {
		t.Fatal("forward state persistence failure was not reported")
	}
	pointerHandle, releasePointer, err := manager.Acquire(context.Background())
	if err != nil {
		t.Fatal(err)
	}
	if pointerHandle.Generation.ID != "forward-2" {
		t.Fatalf("runtime did not follow durable forward pointer: %s", pointerHandle.Generation.ID)
	}
	releasePointer()
	if err := os.Remove(blockedStateTemp); err != nil {
		t.Fatal(err)
	}
	if bundle, err := manager.PublishForwardCompatibility(rotation, forward2Root, forward2Generation, forward2Mappings, forward2Key); err != nil {
		t.Fatalf("forward pointer-truth retry: %v", err)
	} else if bundle.DataRoot != forward2Root || bundle.Generation.ID != forward2Generation.ID {
		t.Fatalf("forward pointer-truth retry bundle root=%s generation=%s", bundle.DataRoot, bundle.Generation.ID)
	}
}

func assertN14GAutomationLedgerSequence(t *testing.T, raw []byte) {
	t.Helper()
	lines := bytes.Split(bytes.TrimSpace(raw), []byte{'\n'})
	if len(lines) != 2 {
		t.Fatalf("automation ledger row count=%d ledger=%s", len(lines), raw)
	}
	seen := map[string]bool{}
	for index, line := range lines {
		var record portfolioAutomationLedgerRecord
		if err := json.Unmarshal(line, &record); err != nil {
			t.Fatalf("automation ledger row %d: %v", index, err)
		}
		wantPhase := []string{"intent", "result"}[index]
		if record.Phase != wantPhase || record.EventID == "" || seen[record.EventID] {
			t.Fatalf("automation ledger row %d phase=%s event_id=%s", index, record.Phase, record.EventID)
		}
		seen[record.EventID] = true
	}
}

func TestN14GCatchingUpRestartRebindsDrainAndPublishes(t *testing.T) {
	deps, _, oldRef := pricingFixtureDeps(t)
	oldKey := []byte("0123456789abcdef0123456789abcdef")
	newKey := []byte("fedcba9876543210fedcba9876543210")
	mappings, err := portfoliomodel.BuildAccountRefMappings(oldKey, newKey, map[string][]string{"kiwoom": {"fixture-account"}}, map[string]bool{oldRef: true})
	if err != nil || len(mappings) != 1 {
		t.Fatalf("mappings=%#v err=%v", mappings, err)
	}
	oldGeneration := portfoliomodel.RotationGeneration{ID: "restart-old", KeySelector: "fixture-old", KeyFingerprint: deps.PricingSettings.KeyFingerprint(), SourceManifestHash: "sha256:restart"}
	oldBundle := PortfolioGenerationBundle{
		Generation: oldGeneration, DataRoot: deps.DataRoot, Service: deps.Portfolio, Snapshots: deps.PortfolioSnapshots,
		Overview: deps.PortfolioOverview, Refresh: deps.PortfolioRefresh, PricingContract: deps.PricingContract,
		PricingSettings: deps.PricingSettings, KnownAccounts: map[string]string{oldRef: "kiwoom"},
		AutomationStore: newPortfolioAutomationStore(deps.DataRoot), AuditRoot: deps.DataRoot,
	}
	manager, err := NewPortfolioGeneration(deps, oldBundle)
	if err != nil {
		t.Fatal(err)
	}
	deps.PortfolioGeneration = manager
	candidateGeneration := portfoliomodel.RotationGeneration{ID: "restart-candidate", KeySelector: "fixture-new", KeyFingerprint: pricingmodel.KeyFingerprint(newKey), SourceManifestHash: "sha256:restart"}
	rotationRoot := t.TempDir()
	rotation, err := portfoliomodel.OpenAccountRefRotation(rotationRoot, oldGeneration, candidateGeneration)
	if err != nil {
		t.Fatal(err)
	}
	candidateBundle, err := manager.PrepareRotation(rotation, t.TempDir(), candidateGeneration, mappings, newKey)
	if err != nil {
		t.Fatal(err)
	}
	if err := manager.AdvanceRotation(rotation); err != nil || rotation.State().Phase != portfoliomodel.RotationCatchingUp {
		t.Fatalf("catching-up state=%s err=%v", rotation.State().Phase, err)
	}
	if err := rotation.Close(); err != nil {
		t.Fatal(err)
	}

	restartedManager, err := NewPortfolioGeneration(deps, oldBundle)
	if err != nil {
		t.Fatal(err)
	}
	deps.PortfolioGeneration = restartedManager
	resumed, err := portfoliomodel.ResumeAccountRefRotation(rotationRoot)
	if err != nil {
		t.Fatal(err)
	}
	defer resumed.Close()
	if err := restartedManager.BeginRotation(resumed, candidateBundle, mappings); err != nil {
		t.Fatalf("bind CatchingUp restart: %v", err)
	}
	if err := restartedManager.ReplayRotation(resumed); err != nil {
		t.Fatal(err)
	}
	if err := restartedManager.AdvanceRotation(resumed); err != nil || resumed.State().Phase != portfoliomodel.RotationReady {
		t.Fatalf("ready state=%s err=%v", resumed.State().Phase, err)
	}
	if err := resumed.Close(); err != nil {
		t.Fatal(err)
	}
	readyManager, err := NewPortfolioGeneration(deps, oldBundle)
	if err != nil {
		t.Fatal(err)
	}
	deps.PortfolioGeneration = readyManager
	readyResume, err := portfoliomodel.ResumeAccountRefRotation(rotationRoot)
	if err != nil {
		t.Fatal(err)
	}
	if err := readyManager.BeginRotation(readyResume, candidateBundle, mappings); err != nil {
		t.Fatalf("bind Ready restart: %v", err)
	}
	if err := readyManager.PublishRotation(readyResume, candidateBundle); err != nil {
		t.Fatal(err)
	}
	handle, release, err := readyManager.Acquire(context.Background())
	if err != nil {
		t.Fatal(err)
	}
	if handle.Generation.ID != "restart-candidate" || handle.KnownAccounts[mappings[0].NewRef] != "kiwoom" {
		t.Fatalf("resumed generation=%s known=%#v", handle.Generation.ID, handle.KnownAccounts)
	}
	release()
	if err := readyResume.Close(); err != nil {
		t.Fatal(err)
	}

	publishedManager, err := NewPortfolioGeneration(deps, oldBundle)
	if err != nil {
		t.Fatal(err)
	}
	deps.PortfolioGeneration = publishedManager
	publishedResume, err := portfoliomodel.ResumeAccountRefRotation(rotationRoot)
	if err != nil {
		t.Fatal(err)
	}
	defer publishedResume.Close()
	if publishedResume.State().Phase != portfoliomodel.RotationPublished {
		t.Fatalf("published restart phase=%s", publishedResume.State().Phase)
	}
	if err := publishedManager.BeginRotation(publishedResume, candidateBundle, mappings); err != nil {
		t.Fatalf("bind Published restart: %v", err)
	}
	if err := publishedManager.PublishRotation(publishedResume, candidateBundle); err != nil {
		t.Fatalf("publish pointer-truth bundle after restart: %v", err)
	}
	publishedHandle, releasePublished, err := publishedManager.Acquire(context.Background())
	if err != nil {
		t.Fatal(err)
	}
	defer releasePublished()
	if publishedHandle.Generation.ID != "restart-candidate" || publishedHandle.KnownAccounts[mappings[0].NewRef] != "kiwoom" {
		t.Fatalf("published resumed generation=%s known=%#v", publishedHandle.Generation.ID, publishedHandle.KnownAccounts)
	}
}

func assertN14GHandleGeneration(t *testing.T, handle *PortfolioGenerationHandle, accountRef, generation string) {
	t.Helper()
	if handle.Generation.ID != generation || len(handle.KnownAccounts) != 1 || handle.KnownAccounts[accountRef] != "kiwoom" {
		t.Fatalf("generation=%s known=%#v", handle.Generation.ID, handle.KnownAccounts)
	}
	cache, ok := handle.Refresh.Latest()
	if !ok || len(cache.Overview.Accounts) != 1 || cache.Overview.Accounts[0].AccountRef != accountRef {
		t.Fatalf("overview=%#v ok=%v", cache.Overview, ok)
	}
	if _, _, err := handle.PricingSettings.Read(accountRef); err != nil {
		t.Fatalf("pricing ref=%s err=%v", accountRef, err)
	}
	histories, err := handle.Snapshots.Histories("global")
	if err != nil || len(histories) != 1 || histories[0].AccountRef != accountRef {
		t.Fatalf("histories=%#v err=%v", histories, err)
	}
	points := portfoliomodel.CalculateTWR(histories[0].Snapshots)
	if len(points) == 0 || points[0].NAVKRW != 1_000 {
		t.Fatalf("TWR=%#v", points)
	}
}
