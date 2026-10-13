package handlers

// U2 automation acceptance tests.
//
// These fixtures prove civil-time DST scheduling, restart catch-up, durable
// per-day dedupe, holiday completion, and a secret-free automation ledger.
// Real broker endpoints and order methods are deliberately absent.

import (
	"bytes"
	"context"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"sync"
	"testing"
	"time"

	"github.com/koreainvestment/open-trading-api/api-gateway-go/config"
	portfoliomodel "github.com/koreainvestment/open-trading-api/api-gateway-go/portfolio"
	"github.com/koreainvestment/open-trading-api/api-gateway-go/toss"
)

type fixedPortfolioAutomationClock struct{ now time.Time }

func (clock fixedPortfolioAutomationClock) Now() time.Time { return clock.now }
func (clock fixedPortfolioAutomationClock) After(time.Duration) <-chan time.Time {
	return make(chan time.Time)
}

type automationFixtureSource struct {
	mu          sync.Mutex
	calls       int
	lastRequest portfoliomodel.Request
}

func (*automationFixtureSource) Broker() string { return "fixture" }

func (source *automationFixtureSource) Fetch(_ context.Context, request portfoliomodel.Request) (portfoliomodel.SourceAccount, error) {
	source.mu.Lock()
	source.calls++
	source.lastRequest = request
	source.mu.Unlock()
	return portfoliomodel.SourceAccount{
		Identity: "private-account-number",
		Account: portfoliomodel.Account{
			BrokerLabel: "Fixture", AsOf: time.Date(2026, 7, 15, 20, 10, 30, 0, time.UTC),
			ValuationStatus: "complete", Cash: []portfoliomodel.CashBalance{{Currency: "KRW", Amount: 1_000_000}},
			Holdings: []portfoliomodel.Holding{}, Transactions: []portfoliomodel.Transaction{},
			CashFlows: []portfoliomodel.CashFlow{}, ReturnAdjustment: "adjusted",
		},
	}, nil
}

func (source *automationFixtureSource) callCount() int {
	source.mu.Lock()
	defer source.mu.Unlock()
	return source.calls
}

func (source *automationFixtureSource) request() portfoliomodel.Request {
	source.mu.Lock()
	defer source.mu.Unlock()
	return source.lastRequest
}

func TestPortfolioAutomationDueAtUsesETCivilTimeAcrossDSTAndCatchup(t *testing.T) {
	location := portfolioAutomationET()
	springNow := time.Date(2026, 3, 7, 17, 0, 0, 0, location)
	springDue := portfolioAutomationDueAt(springNow, "2026-03-07")
	if springDue.In(location).Format(time.RFC3339) != "2026-03-08T16:10:00-04:00" || springDue.Sub(springNow) != 22*time.Hour+10*time.Minute {
		t.Fatalf("spring due=%s wait=%s", springDue.In(location), springDue.Sub(springNow))
	}

	fallNow := time.Date(2026, 10, 31, 17, 0, 0, 0, location)
	fallDue := portfolioAutomationDueAt(fallNow, "2026-10-31")
	if fallDue.In(location).Format(time.RFC3339) != "2026-11-01T16:10:00-05:00" || fallDue.Sub(fallNow) != 24*time.Hour+10*time.Minute {
		t.Fatalf("fall due=%s wait=%s", fallDue.In(location), fallDue.Sub(fallNow))
	}

	catchupNow := time.Date(2026, 9, 4, 17, 0, 0, 0, location)
	catchupDue := portfolioAutomationDueAt(catchupNow, "2026-09-03")
	if catchupDue.After(catchupNow) || catchupDue.In(location).Format("2006-01-02 15:04") != "2026-09-04 16:10" {
		t.Fatalf("catchup due=%s now=%s", catchupDue, catchupNow)
	}
}

func TestPortfolioDailyLedgerDefaultsToBoundedThirtyFiveDayWindow(t *testing.T) {
	start, end := portfolioRequestDates(portfoliomodel.Request{DateTo: "2026-07-15"})
	if start != "20260610" || end != "20260715" {
		t.Fatalf("ledger window=%s..%s", start, end)
	}
}

func TestPortfolioAutomationPersistsSuccessAndDeduplicatesRestart(t *testing.T) {
	now := time.Date(2026, 7, 15, 20, 10, 30, 0, time.UTC)
	server := newPortfolioAutomationTossServer(t, false)
	defer server.Close()
	root := t.TempDir()
	source := &automationFixtureSource{}
	service := portfoliomodel.NewService([]portfoliomodel.Source{source}, []byte("0123456789abcdef0123456789abcdef"), func() time.Time { return now })
	overviewStore := portfoliomodel.NewOverviewStore(root)
	deps := &Deps{
		DataRoot:           root,
		Toss:               toss.NewClient(&config.Config{TossProdAppKey: "key", TossProdSecretKey: "secret", TossProdURL: server.URL}),
		PortfolioSnapshots: portfoliomodel.NewStore(root),
		PortfolioOverview:  overviewStore,
		PortfolioRefresh:   portfoliomodel.NewRefreshCoordinator(service, overviewStore, func() time.Time { return now }),
	}
	automation := NewPortfolioAutomation(deps, fixedPortfolioAutomationClock{now: now})
	if err := automation.RunOnce(context.Background()); err != nil {
		t.Fatal(err)
	}
	// A new automation object simulates a process restart and must use durable
	// state rather than refreshing the real account again.
	restarted := NewPortfolioAutomation(deps, fixedPortfolioAutomationClock{now: now.Add(time.Minute)})
	if err := restarted.RunOnce(context.Background()); err != nil {
		t.Fatal(err)
	}
	if source.callCount() != 1 {
		t.Fatalf("daily_full source calls=%d, want 1", source.callCount())
	}
	if request := source.request(); request.Mode != portfoliomodel.RefreshDailyFull || request.DateTo != "2026-07-16" {
		t.Fatalf("daily_full request=%#v", request)
	}
	historyCount := 0
	for _, scope := range portfoliomodel.SnapshotScopes {
		histories, err := deps.PortfolioSnapshots.Histories(scope)
		if err != nil {
			t.Fatal(err)
		}
		historyCount += len(histories)
	}
	if historyCount != 3 {
		t.Fatalf("snapshot scope histories=%d, want 3", historyCount)
	}
	state, err := restarted.store.readState()
	if err != nil || state.LastSuccessDate != "2026-07-15" || state.ResultClass != "success" {
		t.Fatalf("state=%#v err=%v", state, err)
	}
	ledger, err := os.ReadFile(filepath.Join(root, "portfolio", "automation", "ledger.jsonl"))
	if err != nil {
		t.Fatal(err)
	}
	if bytes.Count(ledger, []byte("\n")) != 2 || !bytes.Contains(ledger, []byte(`"result_class":"success"`)) {
		t.Fatalf("ledger=%s", ledger)
	}
	for _, forbidden := range [][]byte{[]byte("operator"), []byte("challenge"), []byte("token"), []byte("private-account-number")} {
		if bytes.Contains(bytes.ToLower(ledger), forbidden) {
			t.Fatalf("automation ledger leaked %q: %s", forbidden, ledger)
		}
	}
}

func TestPortfolioAutomationRecordsBothMarketsClosedAsCompletedDay(t *testing.T) {
	now := time.Date(2026, 7, 15, 20, 10, 30, 0, time.UTC)
	server := newPortfolioAutomationTossServer(t, true)
	defer server.Close()
	root := t.TempDir()
	deps := &Deps{
		DataRoot:           root,
		Toss:               toss.NewClient(&config.Config{TossProdAppKey: "key", TossProdSecretKey: "secret", TossProdURL: server.URL}),
		PortfolioSnapshots: portfoliomodel.NewStore(root),
		PortfolioRefresh: portfoliomodel.NewRefreshCoordinator(
			portfoliomodel.NewService(nil, []byte("0123456789abcdef0123456789abcdef"), func() time.Time { return now }),
			portfoliomodel.NewOverviewStore(root), func() time.Time { return now },
		),
	}
	automation := NewPortfolioAutomation(deps, fixedPortfolioAutomationClock{now: now})
	if err := automation.RunOnce(context.Background()); err != nil {
		t.Fatal(err)
	}
	state, err := automation.store.readState()
	if err != nil || state.LastSuccessDate != "2026-07-15" || state.ResultClass != "market_closed" {
		t.Fatalf("state=%#v err=%v", state, err)
	}
}

func TestPortfolioAutomationRejectsPreFinalityDailyCache(t *testing.T) {
	now := time.Date(2026, 7, 15, 20, 10, 30, 0, time.UTC)
	server := newPortfolioAutomationTossServer(t, false)
	defer server.Close()
	root := t.TempDir()
	overviewStore := portfoliomodel.NewOverviewStore(root)
	if err := overviewStore.Write(portfoliomodel.OverviewCache{
		SchemaVersion: portfoliomodel.SchemaVersion,
		Mode:          portfoliomodel.RefreshDailyFull,
		StartedAt:     now.Add(-90 * time.Second),
		CompletedAt:   now.Add(-60 * time.Second),
		NextRefreshAt: now.Add(4 * time.Minute),
		Overview: portfoliomodel.Overview{
			SchemaVersion: portfoliomodel.SchemaVersion, AsOf: now.Add(-60 * time.Second),
			Accounts: []portfoliomodel.Account{}, Errors: []portfoliomodel.AccountError{},
		},
	}); err != nil {
		t.Fatal(err)
	}
	deps := &Deps{
		DataRoot:           root,
		Toss:               toss.NewClient(&config.Config{TossProdAppKey: "key", TossProdSecretKey: "secret", TossProdURL: server.URL}),
		PortfolioSnapshots: portfoliomodel.NewStore(root),
		PortfolioOverview:  overviewStore,
		PortfolioRefresh: portfoliomodel.NewRefreshCoordinator(
			portfoliomodel.NewService(nil, []byte("0123456789abcdef0123456789abcdef"), func() time.Time { return now }),
			overviewStore, func() time.Time { return now },
		),
	}
	automation := NewPortfolioAutomation(deps, fixedPortfolioAutomationClock{now: now})
	err := automation.RunOnce(context.Background())
	if err == nil || err.Error() != "daily_full refresh is older than finality" {
		t.Fatalf("pre-finality err=%v", err)
	}
	if state, err := automation.store.readState(); err != nil || state.LastSuccessDate != "" || state.ResultClass != "failed" || state.CurrentDay == nil {
		t.Fatalf("pre-finality failure state=%+v err=%v", state, err)
	}
	ledger, err := os.ReadFile(filepath.Join(root, "portfolio", "automation", "ledger.jsonl"))
	if err != nil || !bytes.Contains(ledger, []byte(`"error_class":"pre_finality_refresh"`)) {
		t.Fatalf("ledger=%s err=%v", ledger, err)
	}
}

func newPortfolioAutomationTossServer(t *testing.T, closed bool) *httptest.Server {
	t.Helper()
	return httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, request *http.Request) {
		w.Header().Set("Content-Type", "application/json")
		switch request.URL.Path {
		case "/oauth2/token":
			_, _ = w.Write([]byte(`{"access_token":"fixture-token","expires_in":3600}`))
		case "/api/v1/market-calendar/KR":
			if closed {
				_, _ = w.Write([]byte(`{"result":{"today":{"date":"2026-07-15","integrated":null}}}`))
				return
			}
			_, _ = w.Write([]byte(`{"result":{"today":{"date":"2026-07-15","integrated":{"regularMarket":{"endTime":"2026-07-15T15:30:00+09:00"}}}}}`))
		case "/api/v1/market-calendar/US":
			if closed {
				_, _ = w.Write([]byte(`{"result":{"today":{"date":"2026-07-15","dayMarket":null,"preMarket":null,"regularMarket":null,"afterMarket":null}}}`))
				return
			}
			_, _ = w.Write([]byte(`{"result":{"today":{"date":"2026-07-15","regularMarket":{"endTime":"2026-07-16T05:00:00+09:00"}}}}`))
		case "/api/v1/exchange-rate":
			_, _ = w.Write([]byte(`{"result":{"baseCurrency":"USD","quoteCurrency":"KRW","midRate":"1382.5","validFrom":"2026-07-16T05:00:00+09:00","validUntil":"2026-07-16T05:01:00+09:00"}}`))
		default:
			http.NotFound(w, request)
		}
	}))
}
