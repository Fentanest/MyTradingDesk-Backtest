package handlers

import (
	"bytes"
	"context"
	"encoding/json"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"strings"
	"testing"
	"time"

	"github.com/gofiber/fiber/v2"
	"github.com/koreainvestment/open-trading-api/api-gateway-go/config"
	portfoliomodel "github.com/koreainvestment/open-trading-api/api-gateway-go/portfolio"
	"github.com/koreainvestment/open-trading-api/api-gateway-go/toss"
)

func TestPortfolioCaptureAloneUsesOperatorAuthChallengeAndDurableLedger(t *testing.T) {
	control, _ := newTestOperatorControl(t)
	root := t.TempDir()
	overviewStore := portfoliomodel.NewOverviewStore(root)
	service := portfoliomodel.NewService(nil, []byte("0123456789abcdef0123456789abcdef"), nil)
	deps := &Deps{
		Operator:           control,
		Portfolio:          service,
		PortfolioOverview:  overviewStore,
		PortfolioRefresh:   portfoliomodel.NewRefreshCoordinator(service, overviewStore, nil),
		PortfolioSnapshots: portfoliomodel.NewStore(root),
	}
	app := fiber.New()
	RegisterPortfolioPublic(app.Group("/api/portfolio"), deps)
	RegisterPortfolio(app.Group("/api/portfolio", control.RequireOperator), deps)

	unauthenticated, err := app.Test(httptest.NewRequest(http.MethodPost, "/api/portfolio/snapshots/capture", nil))
	if err != nil {
		t.Fatal(err)
	}
	_ = unauthenticated.Body.Close()
	if unauthenticated.StatusCode != http.StatusUnauthorized {
		t.Fatalf("capture without operator token status=%d", unauthenticated.StatusCode)
	}

	binding := OperatorBinding{
		OperationClass: "portfolio_snapshot_capture",
		Scope:          OperatorScope{Asset: "portfolio-global"},
		IdempotencyKey: "portfolio-test-001",
	}
	challenge, err := control.IssueChallenge(operatorPrincipal, binding)
	if err != nil {
		t.Fatal(err)
	}
	payload, _ := json.Marshal(operatorActionBody{IdempotencyKey: binding.IdempotencyKey, ChallengeID: challenge.ID})
	request := httptest.NewRequest(http.MethodPost, "/api/portfolio/snapshots/capture?date_from=invalid", bytes.NewReader(payload))
	request.Header.Set(fiber.HeaderAuthorization, "Bearer "+strings.Repeat("a", 64))
	request.Header.Set(fiber.HeaderContentType, fiber.MIMEApplicationJSON)
	request.Header.Set("X-User-Id", "spoofed-token-cache-owner")
	response, err := app.Test(request)
	if err != nil {
		t.Fatal(err)
	}
	defer response.Body.Close()
	if response.StatusCode != http.StatusBadRequest {
		t.Fatalf("capture validation status=%d", response.StatusCode)
	}

	ledgerFiles, err := filepath.Glob(filepath.Join(control.dataRoot, "audit", "operator-ledger-*.jsonl"))
	if err != nil || len(ledgerFiles) != 1 {
		t.Fatalf("portfolio operator ledger=%v err=%v", ledgerFiles, err)
	}
	ledger, err := os.ReadFile(ledgerFiles[0])
	if err != nil {
		t.Fatal(err)
	}
	if bytes.Count(ledger, []byte("\n")) != 2 || !bytes.Contains(ledger, []byte(`"operation_class":"portfolio_snapshot_capture"`)) || bytes.Contains(ledger, []byte("spoofed-token-cache-owner")) {
		t.Fatalf("portfolio ledger contract=%s", ledger)
	}
}

func TestTossPortfolioEvaluationUsesCalendarAndMidRateAtETCutoff(t *testing.T) {
	var exchangeDateTime string
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		w.Header().Set("Content-Type", "application/json")
		switch r.URL.Path {
		case "/oauth2/token":
			_, _ = w.Write([]byte(`{"access_token":"fixture-token","expires_in":3600}`))
		case "/api/v1/market-calendar/KR":
			_, _ = w.Write([]byte(`{"result":{"today":{"date":"2026-07-15","integrated":{"regularMarket":{"startTime":"2026-07-15T09:00:00+09:00","endTime":"2026-07-15T15:30:00+09:00"}}}}}`))
		case "/api/v1/market-calendar/US":
			_, _ = w.Write([]byte(`{"result":{"today":{"date":"2026-07-15","regularMarket":{"startTime":"2026-07-15T22:30:00+09:00","endTime":"2026-07-16T05:00:00+09:00"}}}}`))
		case "/api/v1/exchange-rate":
			exchangeDateTime = r.URL.Query().Get("dateTime")
			_, _ = w.Write([]byte(`{"result":{"baseCurrency":"USD","quoteCurrency":"KRW","rate":"1390","midRate":"1382.5","validFrom":"2026-07-16T05:00:00+09:00","validUntil":"2026-07-16T05:01:00+09:00"}}`))
		default:
			http.NotFound(w, r)
		}
	}))
	defer server.Close()
	client := toss.NewClient(&config.Config{TossProdAppKey: "key", TossProdSecretKey: "secret", TossProdURL: server.URL})
	now := time.Date(2026, 7, 15, 20, 15, 0, 0, time.UTC)
	plan, rate, err := tossPortfolioEvaluation(context.Background(), &Deps{Toss: client}, now, "2026-07-15")
	if err != nil {
		t.Fatal(err)
	}
	if !plan.Eligible || plan.Status != "final" || rate.MidRate != 1382.5 || rate.Fallback {
		t.Fatalf("plan=%#v rate=%#v", plan, rate)
	}
	if exchangeDateTime != "2026-07-15T16:00:00-04:00" {
		t.Fatalf("dateTime=%q", exchangeDateTime)
	}
}

func TestTossPortfolioEvaluationKeepsUnconfirmedUSCloseStale(t *testing.T) {
	var exchangeCalled bool
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		w.Header().Set("Content-Type", "application/json")
		switch r.URL.Path {
		case "/oauth2/token":
			_, _ = w.Write([]byte(`{"access_token":"fixture-token","expires_in":3600}`))
		case "/api/v1/market-calendar/KR":
			_, _ = w.Write([]byte(`{"result":{"today":{"date":"2026-07-15","integrated":{"regularMarket":{"endTime":"2026-07-15T15:30:00+09:00"}}}}}`))
		case "/api/v1/market-calendar/US":
			_, _ = w.Write([]byte(`{"result":{"today":{"date":"2026-07-15","regularMarket":{"endTime":"2026-07-16T05:00:00+09:00"}}}}`))
		case "/api/v1/exchange-rate":
			exchangeCalled = true
		default:
			http.NotFound(w, r)
		}
	}))
	defer server.Close()
	client := toss.NewClient(&config.Config{TossProdAppKey: "key", TossProdSecretKey: "secret", TossProdURL: server.URL})
	plan, _, err := tossPortfolioEvaluation(context.Background(), &Deps{Toss: client}, time.Date(2026, 7, 15, 20, 5, 0, 0, time.UTC), "2026-07-15")
	if err != nil {
		t.Fatal(err)
	}
	if plan.Eligible || plan.Status != "stale" || exchangeCalled {
		t.Fatalf("unconfirmed plan=%#v exchangeCalled=%v", plan, exchangeCalled)
	}
}

func TestPortfolioHMACKeyRejectsSymlinkAndShortFile(t *testing.T) {
	root := t.TempDir()
	short := filepath.Join(root, "short")
	if err := os.WriteFile(short, []byte("too-short"), 0o640); err != nil {
		t.Fatal(err)
	}
	if _, err := readPortfolioHMACKey(short); err == nil || !strings.Contains(err.Error(), "at least 32") {
		t.Fatalf("short key err=%v", err)
	}
	link := filepath.Join(root, "link")
	if err := os.Symlink(short, link); err != nil {
		t.Fatal(err)
	}
	if _, err := readPortfolioHMACKey(link); err == nil || !strings.Contains(err.Error(), "symlink") {
		t.Fatalf("symlink err=%v", err)
	}
}
