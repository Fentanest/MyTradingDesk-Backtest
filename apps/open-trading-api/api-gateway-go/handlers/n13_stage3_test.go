package handlers

// Actual HTTP/cache/intent fixtures: no external broker or credential access.
import (
	"bytes"
	"encoding/json"
	"fmt"
	"github.com/gofiber/fiber/v2"
	p "github.com/koreainvestment/open-trading-api/api-gateway-go/portfolio"
	"math"
	"math/big"
	"net/http"
	"net/http/httptest"
	"strings"
	"testing"
	"time"
)

func n13SourceCoverage() []p.NativeSourceCoverage {
	return []p.NativeSourceCoverage{{Currency: "KRW", HoldingsStatus: "complete", CashStatus: "complete", CashBasis: "fixture"}, {Currency: "USD", HoldingsStatus: "complete", CashStatus: "complete", CashBasis: "fixture"}}
}
func n13Stage3Projection(t *testing.T, deps *Deps, request any) (projectionResponse, int) {
	t.Helper()
	app := fiber.New()
	RegisterPortfolioPublic(app.Group("/api/portfolio"), deps)
	raw, _ := json.Marshal(request)
	r := httptest.NewRequest(http.MethodPost, "/api/portfolio/projection", bytes.NewReader(raw))
	r.Header.Set("Content-Type", "application/json")
	response, e := app.Test(r)
	if e != nil {
		t.Fatal(e)
	}
	defer response.Body.Close()
	var envelope struct {
		Data projectionResponse `json:"data"`
	}
	if e = json.NewDecoder(response.Body).Decode(&envelope); e != nil {
		t.Fatal(e)
	}
	return envelope.Data, response.StatusCode
}
func TestN13U8BatchActualHTTPUsesOneVectorAndSameAccountCoordinates(t *testing.T) {
	deps, source, ref := pricingFixtureDeps(t)
	cache, _ := deps.PortfolioRefresh.Latest()
	a := cache.Overview.Accounts[0]
	a.NativeCoverage = n13SourceCoverage()
	a.Holdings = []p.Holding{{Market: "kr", Symbol: "005930", Currency: "KRW", InstrumentType: "stock", ListingBoard: "KOSPI", Quantity: 1, AveragePrice: 100, CurrentPrice: 105, PurchaseAmount: 999}}
	b := a
	b.AccountRef = "acct_123456789012345678901234"
	b.Holdings = append([]p.Holding(nil), a.Holdings...)
	b.Holdings[0].AveragePrice = 900
	b.Holdings[0].Quantity = 1
	cache.Overview.Accounts = []p.Account{a, b}
	if e := deps.PortfolioOverview.Write(cache); e != nil {
		t.Fatal(e)
	}
	deps.PortfolioRefresh = p.NewRefreshCoordinator(nil, deps.PortfolioOverview, nil)
	before := source.calls.Load()
	at := time.Now().UTC().Format(time.RFC3339Nano)
	request := projectionRequest{HoldingGeneration: portfolioOverviewGeneration(cache.Overview), VenueAxis: "UN", Accounts: []projectionAccountRequest{{ref, []projectionPriceRequest{{Market: "kr", Symbol: "005930", Price: "110", QuotedAt: &at}}}, {b.AccountRef, []projectionPriceRequest{{Market: "kr", Symbol: "005930", Price: "900", QuotedAt: &at}}}}}
	result, status := n13Stage3Projection(t, deps, request)
	if status != 200 || len(result.Projections) != 2 || len(result.AccountValuations) != 2 || source.calls.Load() != before {
		t.Fatal(status, result, source.calls.Load())
	}
	kr := result.NativeTotals[0]
	if kr.PurchaseAmount.Amount == nil || *kr.PurchaseAmount.Amount != "1000" || *kr.EvaluationAmount.Amount != "1010" || *kr.GrossReturnPct.ValuePct != "1.000000000000" {
		t.Fatal(kr)
	}
	if result.Projections[0].Native.PurchaseAmount.Amount == nil || *result.Projections[0].Native.PurchaseAmount.Amount != "100" {
		t.Fatal(result)
	}
	if result.ValuationGeneration == "" || result.HoldingGeneration != request.HoldingGeneration {
		t.Fatal(result)
	}
	// RFC3339 fractional strings do not sort like instants (".1Z" vs "Z").
	earlier := time.Now().UTC().Truncate(time.Second)
	earlierA := earlier.Format(time.RFC3339Nano)
	earlierB := earlier.Add(100 * time.Millisecond).Format(time.RFC3339Nano)
	request.Accounts[0].Prices[0].QuotedAt = &earlierA
	request.Accounts[1].Prices[0].QuotedAt = &earlierB
	result, status = n13Stage3Projection(t, deps, request)
	if status != 200 || result.ProjectionAsOf == nil || *result.ProjectionAsOf != earlier.Format(time.RFC3339Nano) {
		t.Fatal(status, result.ProjectionAsOf)
	}
	first := result.ValuationGeneration
	request.Accounts[0].Prices[0].Price = "111"
	result, status = n13Stage3Projection(t, deps, request)
	if status != 200 || result.ValuationGeneration == first || *result.NativeTotals[0].EvaluationAmount.Amount != "1011" {
		t.Fatal(status, result)
	}
	request.HoldingGeneration = "old"
	if _, status = n13Stage3Projection(t, deps, request); status != 409 {
		t.Fatal(status)
	}
	request.HoldingGeneration = portfolioOverviewGeneration(cache.Overview)
	request.Accounts = request.Accounts[:1]
	if _, status = n13Stage3Projection(t, deps, request); status != 422 {
		t.Fatal(status)
	}
}
func TestN13U8ProjectionMetricFailuresAreIndependent(t *testing.T) {
	at := time.Now().UTC()
	a := p.Account{AccountRef: "acct_abcdefghijklmnopqrstuvwx", NativeCoverage: n13SourceCoverage(), Holdings: []p.Holding{{Market: "us", Symbol: "A", Currency: "USD", Quantity: 1, AveragePrice: 0, CurrentPrice: 0}}}
	row := projectionHoldingDTO{AccountRef: a.AccountRef, Market: "us", Symbol: "A", Native: p.NativeHoldingValue(a.Holdings[0], big.NewRat(10, 1), at, "fixture")}
	totals := projectionNativeTotals([]p.Account{a}, false, []projectionHoldingDTO{row}, at)
	v := totals[1]
	if v.PurchaseAmount.Amount != nil || v.EvaluationAmount.Amount == nil || *v.EvaluationAmount.Amount != "10" || v.GrossReturnPct.ValuePct != nil || v.ProjectedAfterCostReturnPct.ValuePct != nil {
		t.Fatal(v)
	}
	a.Holdings[0].AveragePrice = 5
	row.Native = p.NativeHoldingValue(a.Holdings[0], big.NewRat(10, 1), at, "fixture")
	v = projectionNativeTotals([]p.Account{a}, false, []projectionHoldingDTO{row}, at)[1]
	if v.GrossReturnPct.ValuePct == nil || *v.GrossReturnPct.ValuePct != "100.000000000000" || v.ProjectedAfterCostReturnPct.ValuePct != nil {
		t.Fatal(v)
	}
}
func TestN13U1KISStrictUSDAndSafeLSPrivateDiagnostics(t *testing.T) {
	for _, raw := range []string{`{}`, `{"output2":{}}`, `{"output2":[]}`, `{"output2":[{"crcy_cd":"EUR","frcr_dncl_amt_2":"0"}]}`, `{"output2":[{"crcy_cd":"USD","frcr_dncl_amt":"0"}]}`, `{"output2":[{"crcy_cd":"USD","frcr_dncl_amt_2":"bad"}]}`, `{"output2":[{"crcy_cd":"USD","frcr_dncl_amt_2":"0"},{"crcy_cd":"USD","frcr_dncl_amt_2":"1"}]}`} {
		var v map[string]any
		_ = json.Unmarshal([]byte(raw), &v)
		if x, ok := portfolioKISUSDCash(v); ok {
			t.Fatal(raw, x)
		}
	}
	var zero map[string]any
	_ = json.Unmarshal([]byte(`{"output2":[{"crcy_cd":"USD","frcr_dncl_amt_2":"0"}]}`), &zero)
	if v, ok := portfolioKISUSDCash(zero); !ok || v != 0 {
		t.Fatal(v, ok)
	}
	raw := map[string]any{"rsp_cd": "IGW40011", "rsp_msg": "private-account-token-sentinel"}
	d := portfolioLSDiagnostic("COSOQ00201", raw, fmt.Errorf("private-error-secret-sentinel"))
	encoded, _ := json.Marshal(d)
	if bytes.Contains(encoded, []byte("sentinel")) || d.BusinessStatus != "no_data_unverified" || d.Retryable {
		t.Fatal(string(encoded))
	}
	raw["rsp_cd"] = "private-account-token-sentinel"
	d = portfolioLSDiagnostic("COSOQ00201", raw, nil)
	if d.ResponseCode != "" {
		t.Fatal(d)
	}
}
func TestN13U1AllPerformanceRequiresFrozenExpectedComposition(t *testing.T) {
	store := p.NewStore(t.TempDir())
	refs := []string{"acct_abcdefghijklmnopqrstuvwx", "acct_123456789012345678901234"}
	for index, date := range []string{"2026-09-01", "2026-09-02"} {
		day, _ := p.LogicalUTCDate(date)
		at := day.Add(20*time.Hour + 11*time.Minute)
		accounts := []p.Account{}
		for i, ref := range refs {
			accounts = append(accounts, p.Account{Broker: []string{"kis", "ls"}[i], AccountRef: ref, AsOf: at, ValuationStatus: "complete", Cash: []p.CashBalance{{Currency: "KRW", Amount: 100 + float64(index)*10}}, ReturnAdjustment: "unadjusted"})
		}
		cache := p.OverviewCache{SchemaVersion: 2, Mode: p.RefreshDailyFull, StartedAt: at, CompletedAt: at, Overview: p.Overview{SchemaVersion: 2, AsOf: at, Accounts: accounts}}
		plan := p.EvaluationPlan{LogicalDate: date, Cutoff: day.Add(20 * time.Hour), Eligible: true, Status: "final"}
		if out, e := store.CaptureDay(cache, plan, p.ExchangeRate{MidRate: 1400}, []string{"kis", "ls"}, at); e != nil || out.Day.Status != "complete" {
			t.Fatal(out, e)
		}
	}
	histories, _ := store.Histories("global")
	days, _ := store.PerformanceDays()
	result := projectPublicPortfolioPerformance(histories, days)
	if result.Status != "available_unadjusted" || result.PeriodReturnsPct.OneDay == nil || *result.PeriodReturnsPct.OneDay < 9.99 {
		t.Fatal(result)
	}
	missing := append([]p.CaptureDayState(nil), days...)
	missing[1].Status = "partial"
	missing[1].Expected = append(missing[1].Expected, p.Registration{Broker: "toss"})
	missing[1].ConfigurationGeneration = ""
	result = projectPublicPortfolioPerformance(histories, missing)
	if result.Status != "unavailable" || result.PeriodReturnsPct.OneDay != nil {
		t.Fatal(result)
	}
	changed := append([]p.CaptureDayState(nil), days...)
	changed[1].ConfigurationGeneration = "new"
	result = projectPublicPortfolioPerformance(histories, changed)
	if result.PeriodReturnsPct.OneDay != nil || len(result.Curve) != 1 {
		t.Fatal(result)
	}
	encoded, _ := json.Marshal(result)
	if strings.Contains(string(encoded), "acct_") {
		t.Fatal(string(encoded))
	}
}

func TestN13U1AutomaticLedgerKSTWindowAcrossETDST(t *testing.T) {
	for _, date := range []string{"2026-03-06", "2026-03-09", "2026-10-30", "2026-11-02"} {
		cutoff, e := p.GlobalCutoff(date)
		if e != nil {
			t.Fatal(e)
		}
		at := cutoff.Add(10 * time.Minute)
		request := portfolioAutomationLedgerRequest(at)
		start, end := portfolioRequestDates(request)
		from, _ := time.ParseInLocation("20060102", start, kstZone)
		to, _ := time.ParseInLocation("20060102", end, kstZone)
		if to.Format("2006-01-02") != at.In(kstZone).Format("2006-01-02") || to.Sub(from) != 35*24*time.Hour || !to.AddDate(0, 0, 1).After(at) {
			t.Fatal(date, start, end, at)
		}
		previous := p.Snapshot{LogicalDate: cutoff.AddDate(0, 0, -1).In(portfolioAutomationET()).Format("2006-01-02"), AsOf: at.Add(-24 * time.Hour), NAVKRW: 100}
		current := p.Snapshot{LogicalDate: date, AsOf: at, NAVKRW: 101, AdjustmentStatus: "adjusted", FlowCoverage: &p.FlowCoverage{Status: "complete", From: from.Format("2006-01-02"), To: to.Format("2006-01-02")}}
		if points := p.CalculateTWR([]p.Snapshot{previous, current}); len(points) != 2 || points[1].DailyReturn == nil {
			t.Fatal(points)
		}
		current.FlowCoverage.To = date
		if points := p.CalculateTWR([]p.Snapshot{previous, current}); points[1].DailyReturn != nil || points[1].Reason != "cash_flow_coverage_unavailable" {
			t.Fatal(points)
		}
	}
}

func TestN13U1MalformedLedgerCannotClaimAdjustedCoverage(t *testing.T) {
	valid := map[string]any{"trst_ovrl_trde_prps_array": []any{map[string]any{"trde_ocr_tp": "1", "rmrk_nm": "입금", "trde_dt": "20260903", "proc_tm": "04:30:00", "crnc_cd": "KRW", "exct_amt": "100", "trde_no": "1"}}}
	if !portfolioKiwoomFlowCoverageValid(valid) {
		t.Fatal("valid transfer rejected")
	}
	for _, key := range []string{"trde_dt", "proc_tm", "crnc_cd", "exct_amt", "trde_no", "trde_ocr_tp"} {
		b, _ := json.Marshal(valid)
		var bad map[string]any
		_ = json.Unmarshal(b, &bad)
		delete(bad["trst_ovrl_trde_prps_array"].([]any)[0].(map[string]any), key)
		if portfolioKiwoomFlowCoverageValid(bad) {
			t.Fatal(key)
		}
	}
	rows := valid["trst_ovrl_trde_prps_array"].([]any)
	valid["trst_ovrl_trde_prps_array"] = append(rows, rows[0])
	if portfolioKiwoomFlowCoverageValid(valid) {
		t.Fatal("duplicate transfer accepted")
	}
}

func TestN13U1CalendarMissingObjectIsNotConfirmedHoliday(t *testing.T) {
	cases := []struct {
		market, raw   string
		closed, valid bool
	}{
		{"kr", `{"result":{}}`, false, false}, {"us", `{"result":{"today":{"date":"2026-09-02","regularMarket":null}}}`, false, false},
		{"kr", `{"result":{"today":{"date":"2026-09-02","integrated":null}}}`, true, true},
		{"us", `{"result":{"today":{"date":"2026-09-02","dayMarket":null,"preMarket":null,"regularMarket":null,"afterMarket":null}}}`, true, true},
		{"kr", `{"result":{"today":{"date":"2026-09-01","integrated":null}}}`, false, false},
		{"us", `{"result":{"today":{"date":"2026-09-01","dayMarket":null,"preMarket":null,"regularMarket":null,"afterMarket":null}}}`, false, false},
		{"kr", `{"result":{"today":{"date":"2026-09-02","integrated":{"preMarket":null,"regularMarket":null,"afterMarket":null}}}}`, false, false},
	}
	for _, tc := range cases {
		var raw map[string]any
		_ = json.Unmarshal([]byte(tc.raw), &raw)
		closed, valid := tossPortfolioCalendarClosed(tc.market, raw, "2026-09-02")
		if closed != tc.closed || valid != tc.valid {
			t.Fatal(tc, closed, valid)
		}
	}
}

func TestN13U8LegacyDisplayOverflowCannotRejectDecimalPage(t *testing.T) {
	deps, cache, at := n13GoldenCache(t)
	value := 1000.0
	cache.Overview.Accounts[0].Holdings[0].UnrealizedPriceLogReturn = &value
	page := portfolioPageFromCache(deps.PortfolioSnapshots, cache, true, nil, at)
	if _, e := json.Marshal(page); e != nil {
		t.Fatal("legacy return overflow rejected otherwise valid native page", e)
	}
	if page.Holdings[0].UnrealizedPriceReturnPct != nil || page.Holdings[0].Native.PurchaseAmount.Amount == nil || *page.Holdings[0].Native.PurchaseAmount.Amount != "99.99" {
		t.Fatal(page.Holdings[0])
	}
	if finitePortfolioPointer(math.Inf(1)) != nil {
		t.Fatal("nonfinite scalar")
	}
}
