package handlers

import (
	"bytes"
	"encoding/json"
	"net/http"
	"net/http/httptest"
	"testing"
	"time"

	"github.com/gofiber/fiber/v2"
	portfoliomodel "github.com/koreainvestment/open-trading-api/api-gateway-go/portfolio"
)

func TestPortfolioPublicPerformanceIsNoTokenStoreOnlyProjection(t *testing.T) {
	control, _ := newTestOperatorControl(t)
	root := t.TempDir()
	store := portfoliomodel.NewStore(root)
	refs := []string{"acct_123456789012345678901234", "acct_abcdefghijklmnopqrstuvwx"}
	for accountIndex, accountRef := range refs {
		for dateIndex, date := range []string{"2025-12-31", "2026-01-31", "2026-09-01"} {
			ts, err := portfoliomodel.LogicalUTCDate(date)
			if err != nil {
				t.Fatal(err)
			}
			base := float64((accountIndex + 1) * 1_000)
			nav := base * []float64{1, 1.1, 1.21}[dateIndex]
			snapshot := portfoliomodel.Snapshot{
				SchemaVersion: portfoliomodel.SchemaVersion,
				Broker:        []string{"kiwoom", "kis"}[accountIndex],
				AccountRef:    accountRef,
				Scope:         "global",
				LogicalDate:   date,
				TS:            ts,
				AsOf:          ts.Add(20 * time.Hour),
				NAVKRW:        nav,
				NAVBasis:      portfoliomodel.NAVBasisCorrectedGross,
				ExchangeRate: portfoliomodel.ExchangeRate{
					Source: "sentinel_fx_source", Base: "USD", Quote: "KRW", MidRate: 9876.54321,
				},
				AdjustmentStatus: "adjusted",
			}
			if _, _, err := store.Write(snapshot); err != nil {
				t.Fatal(err)
			}
		}
	}

	completedAt := time.Date(2026, 9, 1, 21, 0, 0, 0, time.UTC)
	overviewStore := portfoliomodel.NewOverviewStore(root)
	if err := overviewStore.Write(portfoliomodel.OverviewCache{
		SchemaVersion: portfoliomodel.SchemaVersion,
		Mode:          portfoliomodel.RefreshFastBalance,
		StartedAt:     completedAt.Add(-time.Second),
		CompletedAt:   completedAt,
		NextRefreshAt: completedAt.Add(portfoliomodel.FastBalanceCooldown),
		Overview: portfoliomodel.Overview{
			SchemaVersion: portfoliomodel.SchemaVersion,
			AsOf:          completedAt,
			Accounts: []portfoliomodel.Account{{
				Broker: "kiwoom", BrokerLabel: "키움증권", AccountRef: refs[0],
				Profile: "real-account-12345678", AsOf: completedAt, ValuationStatus: "complete",
				Cash: []portfoliomodel.CashBalance{{Currency: "KRW", Amount: 500}},
				Holdings: []portfoliomodel.Holding{{
					Market: "KR", Symbol: "005930", Name: "삼성전자", Currency: "KRW",
					Quantity: 2, AveragePrice: 70000, CurrentPrice: 75000,
					PurchaseAmount: 140000, EvaluationAmount: 150000, ProfitLoss: 10000,
				}},
				Transactions:     []portfoliomodel.Transaction{{Description: "private-transaction-sentinel"}},
				CashFlows:        []portfoliomodel.CashFlow{{TransactionID: "private-cash-flow-sentinel"}},
				ReturnAdjustment: "adjusted",
			}},
			Errors: []portfoliomodel.AccountError{{Broker: "kis", ErrorClass: "timeout", Message: "raw-upstream-error-sentinel"}},
		},
	}); err != nil {
		t.Fatal(err)
	}
	// The coordinator restores the durable cache but has no service. This proves
	// each GET stays available without credentials even when a refresh cannot run.
	coordinator := portfoliomodel.NewRefreshCoordinator(nil, overviewStore, nil)
	deps := &Deps{Operator: control, PortfolioSnapshots: store, PortfolioOverview: overviewStore, PortfolioRefresh: coordinator}
	app := fiber.New()
	RegisterPortfolioPublic(app.Group("/api/portfolio"), deps)
	RegisterPortfolio(app.Group("/api/portfolio", control.RequireOperator), deps)

	response, err := app.Test(httptest.NewRequest(http.MethodGet, "/api/portfolio/public-performance", nil))
	if err != nil {
		t.Fatal(err)
	}
	defer response.Body.Close()
	payload := new(bytes.Buffer)
	if _, err := payload.ReadFrom(response.Body); err != nil {
		t.Fatal(err)
	}
	if response.StatusCode != http.StatusOK || response.Header.Get(fiber.HeaderCacheControl) != "no-store" {
		t.Fatalf("status=%d cache-control=%q body=%s", response.StatusCode, response.Header.Get(fiber.HeaderCacheControl), payload.Bytes())
	}
	for _, forbidden := range [][]byte{
		[]byte(`"nav_krw"`), []byte(`"broker"`), []byte(`"account_ref"`),
		[]byte(`"holdings"`), []byte(`"cash"`), []byte(`"transactions"`),
		[]byte(`"exchange_rate"`), []byte("sentinel_fx_source"), []byte(refs[0]),
	} {
		if bytes.Contains(payload.Bytes(), forbidden) {
			t.Fatalf("public projection leaked sentinel/key %q: %s", forbidden, payload.Bytes())
		}
	}

	var body map[string]any
	if err := json.Unmarshal(payload.Bytes(), &body); err != nil {
		t.Fatal(err)
	}
	assertExactJSONKeys(t, body, "schema_version", "as_of_date", "status", "curve", "period_returns_pct")
	if body["status"] != "unavailable" || body["as_of_date"] != "" {
		t.Fatalf("unexpected public status: %#v", body)
	}
	curve := asArray(body["curve"])
	if len(curve) != 0 {
		t.Fatalf("curve=%#v", curve)
	}
	for _, item := range curve {
		assertExactJSONKeys(t, asMap(item), "date", "cumulative_return_pct")
	}
	periods := asMap(body["period_returns_pct"])
	assertExactJSONKeys(t, periods, "one_day", "one_month", "ytd", "all")
	if periods["all"] != nil {
		t.Fatal("legacy directory intersection promoted to proven composition", periods)
	}

	for _, path := range []string{"snapshots", "overview", "performance"} {
		response, err := app.Test(httptest.NewRequest(http.MethodGet, "/api/portfolio/"+path, nil))
		if err != nil {
			t.Fatal(err)
		}
		pagePayload := new(bytes.Buffer)
		_, readErr := pagePayload.ReadFrom(response.Body)
		_ = response.Body.Close()
		if readErr != nil {
			t.Fatal(readErr)
		}
		if response.StatusCode != http.StatusOK || response.Header.Get(fiber.HeaderCacheControl) != "no-store" {
			t.Fatalf("GET %s status=%d cache-control=%q body=%s", path, response.StatusCode, response.Header.Get(fiber.HeaderCacheControl), pagePayload.Bytes())
		}
		for _, forbidden := range [][]byte{
			[]byte(`"cash"`), []byte(`"transactions"`), []byte(`"cash_flows"`),
			[]byte("private-transaction-sentinel"), []byte("private-cash-flow-sentinel"),
			[]byte("raw-upstream-error-sentinel"), []byte("real-account-12345678"),
		} {
			if bytes.Contains(pagePayload.Bytes(), forbidden) {
				t.Fatalf("GET %s leaked sentinel/key %q: %s", path, forbidden, pagePayload.Bytes())
			}
		}
		var envelope map[string]any
		if err := json.Unmarshal(pagePayload.Bytes(), &envelope); err != nil {
			t.Fatal(err)
		}
		assertExactJSONKeys(t, envelope, "status", "tr_id", "data", "warnings")
		page := asMap(envelope["data"])
		assertExactJSONKeys(t, page, "schema_version", "as_of", "next_refresh_at", "stale", "holdings", "valuations", "twr", "period_returns_pct", "broker_errors", "holding_generation", "valuation_generation", "native_currency_totals", "performance_state")
		for _, item := range asArray(page["holdings"]) {
			assertExactJSONKeys(t, asMap(item), "broker", "broker_label", "account_ref", "market", "symbol", "name", "exchange", "currency", "quantity", "average_price", "current_price", "evaluation_amount", "profit_loss", "unrealized_price_return_pct", "return_unavailable", "native", "broker_purchase_amount", "quantity_decimal", "average_price_decimal")
		}
		for _, item := range asArray(page["valuations"]) {
			assertExactJSONKeys(t, asMap(item), "broker", "broker_label", "account_ref", "nav_krw", "status", "holding_count", "return_adjustment", "native_currency_totals")
		}
		for _, item := range asArray(page["twr"]) {
			row := asMap(item)
			assertExactJSONKeys(t, row, "broker", "account_ref", "points")
			for _, point := range asArray(row["points"]) {
				assertExactJSONKeys(t, asMap(point), "date", "daily_return_pct", "cumulative_return_pct", "status", "adjusted", "reason")
			}
		}
		assertExactJSONKeys(t, asMap(page["period_returns_pct"]), "one_day", "one_month", "ytd", "all")
		for _, item := range asArray(page["broker_errors"]) {
			assertExactJSONKeys(t, asMap(item), "broker", "error_class")
		}
	}
}

func TestPortfolioPublicPerformanceWithoutStoreFailsClosedInsideAllowlist(t *testing.T) {
	app := fiber.New()
	RegisterPortfolioPublic(app.Group("/api/portfolio"), &Deps{})
	response, err := app.Test(httptest.NewRequest(http.MethodGet, "/api/portfolio/public-performance", nil))
	if err != nil {
		t.Fatal(err)
	}
	defer response.Body.Close()
	var body map[string]any
	if err := json.NewDecoder(response.Body).Decode(&body); err != nil {
		t.Fatal(err)
	}
	assertExactJSONKeys(t, body, "schema_version", "as_of_date", "status", "curve", "period_returns_pct")
	if body["status"] != "unavailable" || len(asArray(body["curve"])) != 0 {
		t.Fatalf("unexpected unavailable projection: %#v", body)
	}
	assertExactJSONKeys(t, asMap(body["period_returns_pct"]), "one_day", "one_month", "ytd", "all")
}

func TestCommonPortfolioSnapshotsPropagatesAnyAccountNAVBasisBreak(t *testing.T) {
	left := portfoliomodel.SnapshotHistory{Broker: "kis", AccountRef: "acct_abcdefghijklmnopqrstuvwx", Scope: "global", Snapshots: []portfoliomodel.Snapshot{
		{SchemaVersion: portfoliomodel.SchemaVersion, LogicalDate: "2026-09-01", NAVKRW: 100, NAVBasis: portfoliomodel.NAVBasisCorrectedGross},
		{SchemaVersion: portfoliomodel.SchemaVersion, LogicalDate: "2026-09-02", NAVKRW: 110, NAVBasis: portfoliomodel.NAVBasisCorrectedGross, BreakBefore: true},
	}}
	right := portfoliomodel.SnapshotHistory{Broker: "ls", AccountRef: "acct_123456789012345678901234", Scope: "global", Snapshots: []portfoliomodel.Snapshot{
		{SchemaVersion: portfoliomodel.SchemaVersion, LogicalDate: "2026-09-01", NAVKRW: 200, NAVBasis: portfoliomodel.NAVBasisCorrectedGross},
		{SchemaVersion: portfoliomodel.SchemaVersion, LogicalDate: "2026-09-02", NAVKRW: 220, NAVBasis: portfoliomodel.NAVBasisCorrectedGross},
	}}
	combined, _ := commonPortfolioSnapshots([]portfoliomodel.SnapshotHistory{left, right})
	if len(combined) != 2 || !combined[1].BreakBefore {
		t.Fatalf("combined break=%#v", combined)
	}
	points := portfoliomodel.CalculateTWR(combined)
	if points[1].Reason != "nav_basis_changed" || points[1].DailyReturn != nil {
		t.Fatalf("combined TWR=%#v", points)
	}
	projection := projectPublicPortfolioPerformance([]portfoliomodel.SnapshotHistory{left, right})
	if len(projection.Curve) != 1 || projection.Curve[0].Date != "2026-09-02" || projection.Status != "insufficient_data" {
		t.Fatalf("public cutover projection=%#v", projection)
	}
}

func assertExactJSONKeys(t *testing.T, value map[string]any, expected ...string) {
	t.Helper()
	if len(value) != len(expected) {
		t.Fatalf("keys=%v, want exactly %v", mapKeys(value), expected)
	}
	for _, key := range expected {
		if _, ok := value[key]; !ok {
			t.Fatalf("missing key %q in %v", key, mapKeys(value))
		}
	}
}

func mapKeys(value map[string]any) []string {
	keys := make([]string, 0, len(value))
	for key := range value {
		keys = append(keys, key)
	}
	return keys
}
