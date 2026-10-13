package handlers

import (
	"context"
	"fmt"
	"net/http"
	"net/http/httptest"
	"path/filepath"
	"strings"
	"testing"
	"time"

	"github.com/gofiber/fiber/v2"
	"github.com/koreainvestment/open-trading-api/api-gateway-go/auth"
	"github.com/koreainvestment/open-trading-api/api-gateway-go/config"
	"github.com/koreainvestment/open-trading-api/api-gateway-go/kis"
)

func TestKISInvestorRecorderPersistsAndReloadsSameDayHistory(t *testing.T) {
	server := newKISInvestorFixtureServer(t)
	defer server.Close()
	deps := fixtureKISInvestorDeps(server.URL, t.TempDir())
	recorder := NewKISInvestorRecorder(deps)
	kst := kisInvestorKST()
	first := time.Date(2026, 9, 1, 10, 1, 25, 0, kst)
	second := time.Date(2026, 9, 1, 10, 2, 15, 0, kst)

	recorder.mu.Lock()
	if err := recorder.recordMarketLocked(context.Background(), "kospi", first); err != nil {
		t.Fatal(err)
	}
	if err := recorder.recordMarketLocked(context.Background(), "kospi", second); err != nil {
		t.Fatal(err)
	}
	recorder.mu.Unlock()

	// A new recorder proves that the baseline comes from the atomic file rather
	// than process memory; this is the restart/backfill contract.
	reloaded := NewKISInvestorRecorder(deps)
	snapshot := reloaded.snapshotAt(context.Background(), "kospi", time.Date(2026, 9, 1, 17, 0, 0, 0, kst))
	if !parseBoolLoose(snapshot["available"]) || parseInt64Loose(snapshot["count"]) != 2 {
		t.Fatalf("unexpected reloaded snapshot: %#v", snapshot)
	}
	rows, ok := snapshot["rows"].([]kisInvestorTimeRow)
	if !ok || len(rows) != 2 || rows[0].Label != "10:01" || rows[1].Label != "10:02" {
		t.Fatalf("unexpected persisted rows: %#v", snapshot["rows"])
	}
	if rows[1].Investors.ForeignTotal != -123 || rows[1].Investors.InstitutionTotal != 234 {
		t.Fatalf("unexpected normalized breakdown: %+v", rows[1].Investors)
	}
	if got := reloaded.path("kospi", "20260901"); !strings.HasSuffix(got, filepath.Join("investor-kis", "kospi", "20260901.json")) {
		t.Fatalf("unexpected persistence path: %s", got)
	}
}

func TestKISInvestorSurfaceNormalizes0433And0416Fixtures(t *testing.T) {
	server := newKISInvestorFixtureServer(t)
	defer server.Close()
	deps := fixtureKISInvestorDeps(server.URL, t.TempDir())
	resetInvestorFlowRateLimiterForTest()

	app := fiber.New()
	var trend []fiber.Map
	var estimate fiber.Map
	var callErr error
	app.Get("/fixture", func(c *fiber.Ctx) error {
		trend, callErr = fetchKISForeignMemberTrend(deps, c, "005930")
		if callErr != nil {
			return callErr
		}
		estimate, callErr = fetchInvestorTrendEstimate(deps, c, "005930")
		return callErr
	})
	response, err := app.Test(httptest.NewRequest(http.MethodGet, "/fixture", nil), 5_000)
	if err != nil {
		t.Fatal(err)
	}
	defer response.Body.Close()
	if response.StatusCode != http.StatusOK || callErr != nil {
		t.Fatalf("fixture handler status=%d err=%v", response.StatusCode, callErr)
	}
	if len(trend) != 2 || trend[0]["label"] != "09:30" || parseInt64Loose(trend[1]["global_net_buy_qty"]) != 321 {
		t.Fatalf("unexpected 0433 trend: %#v", trend)
	}
	slots, ok := estimate["slots"].([]fiber.Map)
	if !ok || len(slots) != 2 || slots[0]["slot"] != "1" || parseInt64Loose(slots[1]["combinedNetQty"]) != 33 {
		t.Fatalf("unexpected 0416 estimate: %#v", estimate)
	}
}

func TestKISInvestorRecordingWindowUsesAsiaSeoulBoundaries(t *testing.T) {
	kst := kisInvestorKST()
	for _, tc := range []struct {
		name string
		at   time.Time
		want bool
	}{
		{"before", time.Date(2026, 9, 1, 8, 59, 59, 0, kst), false},
		{"open", time.Date(2026, 9, 1, 9, 0, 0, 0, kst), true},
		{"last", time.Date(2026, 9, 1, 15, 35, 59, 0, kst), true},
		{"after", time.Date(2026, 9, 1, 15, 36, 0, 0, kst), false},
		{"weekend", time.Date(2026, 9, 5, 10, 0, 0, 0, kst), false},
		// Same instant expressed in UTC must still enter through the KST wall clock.
		{"utc instant", time.Date(2026, 9, 1, 0, 0, 0, 0, time.UTC), true},
	} {
		t.Run(tc.name, func(t *testing.T) {
			if got := kisInvestorRecordingWindow(tc.at); got != tc.want {
				t.Fatalf("kisInvestorRecordingWindow(%s)=%v want %v", tc.at, got, tc.want)
			}
		})
	}
}

func TestKISInvestorQueryAllowlistRejectsWidening(t *testing.T) {
	valid := map[string]string{
		"FID_COND_MRKT_DIV_CODE": "J",
		"FID_INPUT_ISCD":         "005930",
		"FID_INPUT_ISCD_2":       "99999",
	}
	if !validKISInvestorQuery(kisForeignMemberTrendPath, kisForeignMemberTrendTRID, valid) {
		t.Fatal("official 0433 query must be allowed")
	}
	for _, query := range []map[string]string{
		{"FID_COND_MRKT_DIV_CODE": "NX", "FID_INPUT_ISCD": "005930", "FID_INPUT_ISCD_2": "99999"},
		{"FID_COND_MRKT_DIV_CODE": "J", "FID_INPUT_ISCD": "AAPL", "FID_INPUT_ISCD_2": "99999"},
		{"FID_COND_MRKT_DIV_CODE": "J", "FID_INPUT_ISCD": "005930", "FID_INPUT_ISCD_2": "99999", "extra": "1"},
	} {
		if validKISInvestorQuery(kisForeignMemberTrendPath, kisForeignMemberTrendTRID, query) {
			t.Fatalf("widened 0433 query was allowed: %#v", query)
		}
	}
	if err := ensureKISInvestorResult(map[string]any{"output": []any{}}); err == nil {
		t.Fatal("investor response without rt_cd must fail closed")
	}
}

func newKISInvestorFixtureServer(t *testing.T) *httptest.Server {
	t.Helper()
	expires := time.Now().In(kisInvestorKST()).Add(2 * time.Hour).Format("2006-01-02 15:04:05")
	return httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		w.Header().Set("Content-Type", "application/json")
		switch r.URL.Path {
		case "/oauth2/tokenP":
			_, _ = fmt.Fprintf(w, `{"access_token":"FIXTURE","access_token_token_expired":%q}`, expires)
		case kisInvestorMarketPath:
			if r.Header.Get("tr_id") != kisInvestorMarketTRID || r.URL.Query().Get("FID_INPUT_ISCD") != "999" || r.URL.Query().Get("FID_INPUT_ISCD_2") != "S001" {
				t.Errorf("unexpected 0403 request: header=%s query=%s", r.Header.Get("tr_id"), r.URL.RawQuery)
			}
			_, _ = w.Write([]byte(`{"rt_cd":"0","output":[{"prsn_ntby_tr_pbmn":"100","frgn_ntby_tr_pbmn":"-123","orgn_ntby_tr_pbmn":"234","scrt_ntby_tr_pbmn":"11","ivtr_ntby_tr_pbmn":"22","pe_fund_ntby_tr_pbmn":"33","bank_ntby_tr_pbmn":"44","insu_ntby_tr_pbmn":"55","mrbn_ntby_tr_pbmn":"66","fund_ntby_tr_pbmn":"77","etc_corp_ntby_tr_pbmn":"88","etc_orgt_ntby_tr_pbmn":"99"}]}`))
		case kisForeignMemberTrendPath:
			if r.Header.Get("tr_id") != kisForeignMemberTrendTRID || r.URL.Query().Get("FID_COND_MRKT_DIV_CODE") != "J" || r.URL.Query().Get("FID_INPUT_ISCD_2") != "99999" {
				t.Errorf("unexpected 0433 request: header=%s query=%s", r.Header.Get("tr_id"), r.URL.RawQuery)
			}
			_, _ = w.Write([]byte(`{"rt_cd":"0","output":[{"bsop_hour":"100000","stck_prpr":"70000","prdy_vrss":"100","prdy_vrss_sign":"2","prdy_ctrt":"0.14","acml_vol":"1000","frgn_seln_vol":"20","frgn_shnu_vol":"30","glob_ntby_qty":"321","frgn_ntby_qty_icdc":"5"},{"bsop_hour":"093000","stck_prpr":"69900","prdy_vrss":"0","prdy_vrss_sign":"3","prdy_ctrt":"0","acml_vol":"500","frgn_seln_vol":"10","frgn_shnu_vol":"11","glob_ntby_qty":"1","frgn_ntby_qty_icdc":"1"}]}`))
		case kisInvestorEstimatePath:
			if r.Header.Get("tr_id") != investorTrendEstimateTRID || r.URL.Query().Get("MKSC_SHRN_ISCD") != "005930" {
				t.Errorf("unexpected 0416 request: header=%s query=%s", r.Header.Get("tr_id"), r.URL.RawQuery)
			}
			_, _ = w.Write([]byte(`{"rt_cd":"0","output2":[{"bsop_hour_gb":"2","frgn_fake_ntby_qty":"11","orgn_fake_ntby_qty":"22","sum_fake_ntby_qty":"33"},{"bsop_hour_gb":"1","frgn_fake_ntby_qty":"1","orgn_fake_ntby_qty":"2","sum_fake_ntby_qty":"3"}]}`))
		default:
			t.Errorf("unexpected fixture path: %s", r.URL.Path)
			w.WriteHeader(http.StatusNotFound)
		}
	}))
}

func fixtureKISInvestorDeps(baseURL, root string) *Deps {
	manager := auth.NewManager(&config.Config{MyApp: "app", MySec: "secret", ProdUrl: baseURL})
	return &Deps{Auth: manager, KIS: kis.NewClient(manager), DataRoot: root}
}

func resetInvestorFlowRateLimiterForTest() {
	investorFlowRateLimiter.mu.Lock()
	investorFlowRateLimiter.nextRun = time.Time{}
	investorFlowRateLimiter.mu.Unlock()
}
