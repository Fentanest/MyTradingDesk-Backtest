package handlers

import (
	"encoding/json"
	"io"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"sync"
	"testing"
	"time"

	"github.com/gofiber/fiber/v2"
)

// Readiness must judge from the validated generation's metadata: its response
// size and work stay bounded when the calendar history grows, and a second
// probe reuses the same service/generation instead of reading the ledger again.
func TestHealthReadinessDoesNotScaleWithCalendarHistory(t *testing.T) {
	now := importF1Time("2026-12-31T06:00:00Z")
	build := func(entries int) (int, string) {
		root := t.TempDir()
		svc := NewMarketCalendarService(&Deps{DataRoot: root})
		b := importF1Bundle(t, svc, [][2]string{{"krx", "20261230"}}, now.Format(time.RFC3339Nano))
		imported := importF1Entry(t, b, "kr", "krx", "20261230", now)
		ledger := marketCalendarLedger{SchemaVersion: 3, WriterRevision: "b52-test", GeneratedAt: now.Format(time.RFC3339Nano), Entries: []marketCalendarLedgerEntry{imported}}
		start := time.Date(1985, 1, 1, 0, 0, 0, 0, time.UTC)
		for i := 0; i < entries; i++ {
			day := start.AddDate(0, 0, i).Format("20060102")
			ledger.Entries = append(ledger.Entries, marketCalendarLedgerEntry{
				Market: "us", Venue: "regular", Date: day, State: calendarConfirmedOpen, Source: "test",
				Proof: marketCalendarProof{ProofID: "legacy-" + day, Kind: "legacy"},
			})
		}
		importF1Write(t, filepath.Join(svc.root, "market-ledger.json"), oj(ledger))
		_ = calendarReaderReadinessFor(&Deps{DataRoot: root})
		shared := readinessCalendarService(nil, root)
		deadline := time.Now().Add(30 * time.Second)
		for shared.ready.Load() == nil && time.Now().Before(deadline) {
			time.Sleep(10 * time.Millisecond)
		}
		if shared.ready.Load() == nil {
			t.Fatal("readiness generation was not built through the shared service")
		}
		readiness := calendarReaderReadinessFor(&Deps{DataRoot: root})
		raw, err := json.Marshal(readiness)
		if err != nil {
			t.Fatal(err)
		}
		return len(raw), root
	}

	const cap = 32 * 1024
	small, smallRoot := build(250)
	large, largeRoot := build(40000)
	if small > cap || large > cap {
		t.Fatalf("readiness response not bounded: one-year=%d forty-year=%d cap=%d", small, large, cap)
	}
	if large-small > 1024 {
		t.Fatalf("readiness grew with history: one-year=%d forty-year=%d", small, large)
	}
	for _, root := range []string{smallRoot, largeRoot} {
		svc := readinessCalendarService(nil, root)
		deadline := time.Now().Add(30 * time.Second)
		for svc.ready.Load() == nil && time.Now().Before(deadline) {
			time.Sleep(10 * time.Millisecond)
		}
		if svc.ready.Load() == nil {
			t.Fatal("readiness generation was not built")
		}
		_ = calendarReaderReadinessFor(&Deps{DataRoot: root})
		_ = calendarReaderReadinessFor(&Deps{DataRoot: root})
		if got := svc.buildCount.Load(); got != 1 {
			t.Fatalf("health calls built the calendar %d times; want one shared generation", got)
		}
		if got := svc.ledgerReads.Load(); got != 0 {
			t.Fatalf("health calls read the ledger %d times; want zero", got)
		}
		if cached, ok := readinessCalendarServices.Load(root); !ok || cached.(*MarketCalendarService) != svc {
			t.Fatal("health calls did not reuse the shared readiness service")
		}
	}
}

// Time-dependent values must be evaluated at each call, not frozen at
// generation build. One snapshot is queried at three different now values.
func TestImportReadinessRendersTimeDependentValuesAtCallTime(t *testing.T) {
	base := time.Date(2026, 11, 9, 0, 0, 0, 0, time.UTC)
	svc := NewMarketCalendarService(&Deps{DataRoot: t.TempDir()})
	entry, err := importEntry(officialObject{
		"kind":                  calendarImport,
		"last_valid_checked_at": base.Format(time.RFC3339Nano),
		"projection":            officialObject{"market": "kr", "venue": "krx", "date": "20261230", "state": "confirmed_closed", "windows": []any{}},
	}, "generation")
	if err != nil {
		t.Fatal(err)
	}
	snap := svc.buildImportReadiness(&marketCalendarLedger{
		SchemaVersion: 3, WriterRevision: "b52-test", GeneratedAt: "b52-test",
		Entries: []marketCalendarLedgerEntry{entry},
	})
	at := func(t time.Time) officialObject { return snap.output(t) }
	early := at(base)
	if early["unverified"] != 0 || early["warnings"] != 0 {
		t.Fatalf("base: %s", oj(early))
	}
	warn := at(base.Add(49 * time.Hour))
	if warn["warnings"] != 1 || warn["unverified"] != 0 {
		t.Fatalf("49h: %s", oj(warn))
	}
	expired := at(base.Add(8 * 24 * time.Hour))
	if expired["unverified"] != 1 || expired["warnings"] != 1 {
		t.Fatalf("8d: %s", oj(expired))
	}
}

// The official cache key must cover the binding input used to choose
// ready/binding_required.
func TestOfficialReadinessKeyCoversNxtCutover(t *testing.T) {
	root := t.TempDir()
	dir := filepath.Join(root, "shared/market-calendar")
	if err := os.MkdirAll(dir, 0755); err != nil {
		t.Fatal(err)
	}
	path := filepath.Join(dir, "nxt-cutover.json")
	if err := os.WriteFile(path, []byte(`{"schema_version":4}`), 0644); err != nil {
		t.Fatal(err)
	}
	first := officialReadinessKey(root)
	if err := os.WriteFile(path, []byte(`{"schema_version":4,"changed":"yes"}`), 0644); err != nil {
		t.Fatal(err)
	}
	if officialReadinessKey(root) == first {
		t.Fatal("nxt-cutover.json is not part of the official readiness key")
	}
}

// Before the first generation exists, health must return immediately instead
// of waiting for the replay lock.
func TestReadinessDoesNotWaitForGenerationBuild(t *testing.T) {
	root := t.TempDir()
	svc := NewMarketCalendarService(&Deps{DataRoot: root})
	svc.ledgerMu.Lock()
	defer svc.ledgerMu.Unlock()
	done := make(chan map[string]any, 1)
	go func() { done <- calendarReaderReadinessFor(&Deps{DataRoot: root, MarketCalendar: svc}) }()
	select {
	case out := <-done:
		if out["status"] != "healthy" || out["calendar_generation"] != "building" {
			t.Fatalf("unexpected building response: %v", out)
		}
		if oo(out["import_calendar"])["reason"] != "calendar_generation_building" {
			t.Fatalf("import calendar not marked building: %v", out["import_calendar"])
		}
	case <-time.After(2 * time.Second):
		t.Fatal("readiness waited for the generation build")
	}
}

// The no-ledger error path must share the ledger lock; run with -race.
func TestImportReadinessErrorPathSharesLedgerLock(t *testing.T) {
	root := t.TempDir()
	svc := NewMarketCalendarService(&Deps{DataRoot: root})
	importF1Write(t, filepath.Join(svc.root, "market-ledger.json"), []byte("{"))
	var wg sync.WaitGroup
	for i := 0; i < 4; i++ {
		wg.Add(1)
		go func() {
			defer wg.Done()
			for n := 0; n < 50; n++ {
				_ = svc.importReadiness(time.Now())
				_, _ = svc.readMarketLedger()
			}
		}()
	}
	wg.Wait()
}

// A configured gateway returns 503 immediately while the first generation is
// building, without waiting for the replay lock.
func TestHealthReadyIsNotReadyWhileFirstGenerationBuilds(t *testing.T) {
	root := t.TempDir()
	svc := NewMarketCalendarService(&Deps{DataRoot: root})
	svc.ledgerMu.Lock()
	defer svc.ledgerMu.Unlock()
	upstream := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		_, _ = w.Write([]byte(`{"status":"ready"}`))
	}))
	defer upstream.Close()
	app := fiber.New()
	RegisterHealth(app, &Deps{RustEngine: upstream.URL, LeanBacktest: upstream.URL, LSCoordinator: upstream.URL, DataRoot: root, MarketCalendar: svc}, true)
	start := time.Now()
	resp, err := app.Test(httptest.NewRequest(http.MethodGet, "/health/ready", nil), -1)
	if err != nil {
		t.Fatal(err)
	}
	defer resp.Body.Close()
	if time.Since(start) > 2*time.Second {
		t.Fatal("health waited for the generation build")
	}
	if resp.StatusCode != http.StatusOK {
		t.Fatalf("status=%d", resp.StatusCode)
	}
	body, _ := io.ReadAll(resp.Body)
	var payload struct {
		Status         string         `json:"status"`
		CalendarReader map[string]any `json:"calendar_reader"`
	}
	if err := json.Unmarshal(body, &payload); err != nil {
		t.Fatal(err)
	}
	if payload.Status != "healthy" || payload.CalendarReader["status"] != "healthy" ||
		payload.CalendarReader["calendar_generation"] != "building" {
		t.Fatalf("unexpected body: %s", body)
	}
}
