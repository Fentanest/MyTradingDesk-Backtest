package handlers

import (
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"net/http"
	"net/http/httptest"
	"strconv"
	"strings"
	"sync/atomic"
	"testing"
	"time"

	"github.com/gofiber/fiber/v2"
	"github.com/koreainvestment/open-trading-api/api-gateway-go/auth"
	"github.com/koreainvestment/open-trading-api/api-gateway-go/config"
	"github.com/koreainvestment/open-trading-api/api-gateway-go/kis"
)

func TestPrivateBondSecurityUsesOfficialParamsAndContinuation(t *testing.T) {
	t.Parallel()

	page := 0
	expiresAt := time.Now().In(time.FixedZone("KST", 9*60*60)).Add(2 * time.Hour).Format("2006-01-02 15:04:05")
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		switch r.URL.Path {
		case "/oauth2/tokenP":
			_, _ = w.Write([]byte(`{"access_token":"TOK","access_token_token_expired":"` + expiresAt + `"}`))
		case bondSecurityChartPath:
			page++
			if got := r.URL.Query(); len(got) != 2 || got.Get("FID_COND_MRKT_DIV_CODE") != "B" || got.Get("FID_INPUT_ISCD") != "KR2033022D33" {
				t.Fatalf("official query pair changed: %v", got)
			}
			if page == 1 {
				if got := r.Header.Get("tr_cont"); got != "" {
					t.Fatalf("first page tr_cont=%q, want empty", got)
				}
				w.Header().Set("tr_cont", "M")
				_, _ = w.Write([]byte(`{"rt_cd":"0","output":[{"stck_bsop_date":"20260902"}]}`))
				return
			}
			if got := r.Header.Get("tr_cont"); got != "N" {
				t.Fatalf("continued page tr_cont=%q, want N", got)
			}
			_, _ = w.Write([]byte(`{"rt_cd":"0","output":[{"stck_bsop_date":"20260901"}]}`))
		default:
			t.Fatalf("unexpected path: %s", r.URL.Path)
		}
	}))
	defer server.Close()

	manager := auth.NewManager(&config.Config{MyApp: "app", MySec: "secret", ProdUrl: server.URL})
	app := fiber.New()
	RegisterCandleIngestion(app.Group("/internal/candle-ingestion"), &Deps{KIS: kis.NewClient(manager)})
	response, err := app.Test(httptest.NewRequest(http.MethodGet, "/internal/candle-ingestion/bond-security/KR2033022D33", nil))
	if err != nil {
		t.Fatal(err)
	}
	if response.StatusCode != http.StatusOK {
		t.Fatalf("status=%d", response.StatusCode)
	}
	var payload map[string]any
	if err := json.NewDecoder(response.Body).Decode(&payload); err != nil {
		t.Fatal(err)
	}
	rows := asArray(payload["output"])
	if len(rows) != 2 || page != 2 {
		t.Fatalf("merged rows=%d pages=%d", len(rows), page)
	}
	encoded, _ := json.Marshal(payload)
	if strings.Contains(string(encoded), "output2") {
		t.Fatalf("official output key changed: %s", encoded)
	}
}

func TestPrivateDomesticEquityFallbackFixesApprovedTuple(t *testing.T) {
	t.Parallel()

	expiresAt := time.Now().In(time.FixedZone("KST", 9*60*60)).Add(2 * time.Hour).Format("2006-01-02 15:04:05")
	calls := 0
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		switch r.URL.Path {
		case "/oauth2/tokenP":
			_, _ = w.Write([]byte(`{"access_token":"TOK","access_token_token_expired":"` + expiresAt + `"}`))
		case domesticEquityChartPath:
			calls++
			if r.Method != http.MethodGet || r.Header.Get("tr_id") != domesticEquityChartTR {
				t.Fatalf("unexpected KIS tuple: %s %s %s", r.Method, r.URL.Path, r.Header.Get("tr_id"))
			}
			want := map[string]string{
				"FID_COND_MRKT_DIV_CODE": "NX",
				"FID_INPUT_ISCD":         "012170",
				"FID_INPUT_DATE_1":       "20260820",
				"FID_INPUT_DATE_2":       "20260905",
				"FID_PERIOD_DIV_CODE":    "D",
				"FID_ORG_ADJ_PRC":        "0",
			}
			if got := r.URL.Query(); len(got) != len(want) {
				t.Fatalf("query keys=%v, want=%v", got, want)
			} else {
				for key, value := range want {
					if got.Get(key) != value {
						t.Fatalf("%s=%q, want %q", key, got.Get(key), value)
					}
				}
			}
			_, _ = w.Write([]byte(`{"rt_cd":"0","output2":[{"stck_bsop_date":"20260904","stck_oprc":"100","stck_hgpr":"110","stck_lwpr":"90","stck_clpr":"105","acml_vol":"123"}]}`))
		default:
			t.Fatalf("unexpected path: %s", r.URL.Path)
		}
	}))
	defer server.Close()

	manager := auth.NewManager(&config.Config{MyApp: "app", MySec: "secret", ProdUrl: server.URL})
	app := fiber.New()
	RegisterCandleIngestion(app.Group("/internal/candle-ingestion"), &Deps{KIS: kis.NewClient(manager)})
	response, err := app.Test(httptest.NewRequest(
		http.MethodGet,
		"/internal/candle-ingestion/domestic-equity/012170?venue=NX&period=D&from=20260820&to=20260905",
		nil,
	))
	if err != nil {
		t.Fatal(err)
	}
	if response.StatusCode != http.StatusOK || calls != 1 {
		t.Fatalf("status=%d calls=%d", response.StatusCode, calls)
	}
	var payload map[string]any
	if err := json.NewDecoder(response.Body).Decode(&payload); err != nil {
		t.Fatal(err)
	}
	if hash, _ := payload["response_sha256"].(string); len(hash) != 64 {
		t.Fatalf("response proof hash=%q", hash)
	}
}

func TestN14DIngestionWindowContractAndBoundary(t *testing.T) {
	location, err := time.LoadLocation("America/New_York")
	if err != nil {
		t.Fatal(err)
	}
	start := time.Date(2026, time.March, 6, 20, 10, 0, 0, location).UTC()
	window, err := parseIngestionExecutionWindow("W", strconv.FormatInt(start.Unix(), 10), strconv.FormatInt(start.Add(5*time.Hour).Unix(), 10))
	if err != nil {
		t.Fatal(err)
	}
	if err := window.allowsAt(start); err != nil {
		t.Fatalf("window start rejected: %v", err)
	}
	if err := window.allowsAt(start.Add(5 * time.Hour)); err == nil {
		t.Fatal("half-open window end was admitted")
	}
	if _, err := parseIngestionExecutionWindow("M", "", ""); err == nil {
		t.Fatal("confirmed period without execution headers was admitted")
	}
	if daily, err := parseIngestionExecutionWindow("D", "", ""); err != nil || daily != nil {
		t.Fatalf("daily path unexpectedly required a weekend window: window=%v err=%v", daily, err)
	}
}

func TestN14DParsedKISWindowExpiresDuringTokenWaitBeforeBusinessSend(t *testing.T) {
	location, err := time.LoadLocation("America/New_York")
	if err != nil {
		t.Fatal(err)
	}
	start := time.Date(2026, time.March, 6, 20, 10, 0, 0, location).UTC()
	window, err := parseIngestionExecutionWindow(
		"W",
		strconv.FormatInt(start.Unix(), 10),
		strconv.FormatInt(start.Add(5*time.Hour).Unix(), 10),
	)
	if err != nil {
		t.Fatal(err)
	}
	var clock atomic.Int64
	clock.Store(start.Unix())
	var tokenRequests, businessRequests atomic.Int32
	expiresAt := time.Now().In(time.FixedZone("KST", 9*60*60)).Add(2 * time.Hour).Format("2006-01-02 15:04:05")
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		switch r.URL.Path {
		case "/oauth2/tokenP":
			tokenRequests.Add(1)
			clock.Store(start.Add(5 * time.Hour).Unix())
			_, _ = w.Write([]byte(`{"access_token":"TOK","access_token_token_expired":"` + expiresAt + `"}`))
		case "/uapi/overseas-price/v1/quotations/dailyprice":
			businessRequests.Add(1)
			_, _ = w.Write([]byte(`{"rt_cd":"0","output2":[]}`))
		default:
			t.Fatalf("unexpected path: %s", r.URL.Path)
		}
	}))
	defer server.Close()

	manager := auth.NewManager(&config.Config{MyApp: "app", MySec: "secret", ProdUrl: server.URL})
	client := kis.NewClient(manager)
	_, _, err = client.CallWithHeadersLimitBeforeSend(
		auth.WithKISOrigin(context.Background(), "ingestion"),
		"alice", "prod", http.MethodGet,
		"/uapi/domestic-stock/v1/quotations/inquire-daily-itemchartprice", "FHKST03010100",
		map[string]string{"FID_PERIOD_DIV_CODE": "W"},
		nil, nil, 1,
		func() error { return window.allowsAt(time.Unix(clock.Load(), 0)) },
	)
	var expired *queuedOutsideWindowError
	if !errors.As(err, &expired) {
		t.Fatalf("final boundary error=%T %v, want typed queued_outside_window", err, err)
	}
	if tokenRequests.Load() != 1 || businessRequests.Load() != 0 {
		t.Fatalf("token=%d business=%d, want parser -> token wait -> clock expiry -> zero business sends", tokenRequests.Load(), businessRequests.Load())
	}
}

func TestN14DUnifiedKISFallbackWithoutWindowSendsNothing(t *testing.T) {
	requests := 0
	server := httptest.NewServer(http.HandlerFunc(func(http.ResponseWriter, *http.Request) { requests++ }))
	defer server.Close()
	manager := auth.NewManager(&config.Config{MyApp: "app", MySec: "secret", ProdUrl: server.URL})
	app := fiber.New()
	RegisterCandleIngestion(app.Group("/internal/candle-ingestion"), &Deps{KIS: kis.NewClient(manager)})
	response, err := app.Test(httptest.NewRequest(
		http.MethodGet,
		"/internal/candle-ingestion/domestic-equity/012170?venue=UN&period=W&from=20260601&to=20260905",
		nil,
	))
	if err != nil {
		t.Fatal(err)
	}
	defer response.Body.Close()
	if response.StatusCode != http.StatusServiceUnavailable || requests != 0 {
		t.Fatalf("status=%d network_requests=%d", response.StatusCode, requests)
	}
}

func TestPrivateCandleIngestionRejectsOutsideContractBeforeClients(t *testing.T) {
	app := fiber.New()
	RegisterCandleIngestion(app.Group("/internal/candle-ingestion"), &Deps{})
	for _, path := range []string{
		"/internal/candle-ingestion/domestic-equity/012170?venue=BAD&period=W&from=20260601&to=20260905",
		"/internal/candle-ingestion/domestic-equity/../../order?venue=J&period=D&from=20260601&to=20260905",
		"/internal/candle-ingestion/domestic-equity/012170?venue=J&period=1m&from=20260601&to=20260905",
		"/internal/candle-ingestion/bond-security/../../order",
		"/internal/candle-ingestion/bond-yield/KOSPI",
		"/internal/candle-ingestion/bond-yield/KR_BOND_10Y?count=201",
		"/internal/candle-ingestion/dq/overseas-index/nasdaq?period=D&target=20150408",
		"/internal/candle-ingestion/dq/overseas-index/spx?period=M&target=20080929",
	} {
		response, err := app.Test(httptest.NewRequest("GET", path, nil))
		if err != nil {
			t.Fatalf("request %s: %v", path, err)
		}
		if response.StatusCode < 400 || response.StatusCode >= 500 {
			t.Fatalf("%s status=%d, want contract rejection", path, response.StatusCode)
		}
	}
}

func TestPrivateOverseasIndexEvidenceFixesExactTupleAndNarrowWindow(t *testing.T) {
	t.Parallel()

	expiresAt := time.Now().In(time.FixedZone("KST", 9*60*60)).Add(2 * time.Hour).Format("2006-01-02 15:04:05")
	requests := 0
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		requests++
		switch r.URL.Path {
		case "/oauth2/tokenP":
			_, _ = w.Write([]byte(`{"access_token":"TOK","access_token_token_expired":"` + expiresAt + `"}`))
		case overseasIndexEvidencePath:
			if r.Method != http.MethodGet || r.Header.Get("tr_id") != overseasIndexEvidenceTR {
				t.Fatalf("unexpected KIS tuple: %s %s %s", r.Method, r.URL.Path, r.Header.Get("tr_id"))
			}
			want := map[string]string{
				"FID_COND_MRKT_DIV_CODE": "N",
				"FID_INPUT_ISCD":         "SPX",
				"FID_INPUT_DATE_1":       "20080926",
				"FID_INPUT_DATE_2":       "20081002",
				"FID_PERIOD_DIV_CODE":    "D",
			}
			if got := r.URL.Query(); len(got) != len(want) {
				t.Fatalf("query keys=%v, want=%v", got, want)
			} else {
				for key, value := range want {
					if got.Get(key) != value {
						t.Fatalf("%s=%q, want %q", key, got.Get(key), value)
					}
				}
			}
			_, _ = w.Write([]byte(`{"rt_cd":"0","msg_cd":"MCA00000","output2":[{"stck_bsop_date":"20080929","ovrs_nmix_prpr":"1106.39"}]}`))
		default:
			t.Fatalf("unexpected path: %s", r.URL.Path)
		}
	}))
	defer server.Close()

	manager := auth.NewManager(&config.Config{MyApp: "app", MySec: "secret", ProdUrl: server.URL})
	app := fiber.New()
	RegisterCandleIngestion(app.Group("/internal/candle-ingestion"), &Deps{KIS: kis.NewClient(manager)})
	response, err := app.Test(httptest.NewRequest(http.MethodGet, "/internal/candle-ingestion/dq/overseas-index/spx?period=D&target=20080929", nil))
	if err != nil {
		t.Fatal(err)
	}
	if response.StatusCode != http.StatusOK || requests != 2 {
		t.Fatalf("status=%d requests=%d", response.StatusCode, requests)
	}
	var payload map[string]any
	if err := json.NewDecoder(response.Body).Decode(&payload); err != nil {
		t.Fatal(err)
	}
	request := payload["request"].(map[string]any)
	if request["logical_symbol"] != "spx" || request["target_date"] != "20080929" {
		t.Fatalf("evidence metadata=%v", request)
	}
}

func TestPrivateOverseasIndexEvidenceRegistryIsExactAndSOXXDoesNotSend(t *testing.T) {
	if len(overseasIndexEvidenceTuples) != 27 {
		t.Fatalf("evidence tuple count=%d, want 27", len(overseasIndexEvidenceTuples))
	}
	for key, tuple := range overseasIndexEvidenceTuples {
		parts := strings.Split(key, ":")
		if len(parts) != 3 {
			t.Fatalf("malformed logical key=%q", key)
		}
		wantKey := strings.Join([]string{parts[0], tuple.Period, tuple.Target}, ":")
		if key != wantKey {
			t.Fatalf("logical key=%q tuple=%+v", key, tuple)
		}
		if tuple.Disposition == "" && tuple.KISSymbol == "" {
			t.Fatalf("sending tuple has empty KIS symbol: %s", key)
		}
	}

	app := fiber.New()
	RegisterCandleIngestion(app.Group("/internal/candle-ingestion"), &Deps{})
	response, err := app.Test(httptest.NewRequest(
		http.MethodGet,
		"/internal/candle-ingestion/dq/overseas-index/soxx?period=D&target=20130415",
		nil,
	))
	if err != nil {
		t.Fatal(err)
	}
	if response.StatusCode != http.StatusOK {
		t.Fatalf("status=%d, want local provider_no_data", response.StatusCode)
	}
	var payload map[string]any
	if err := json.NewDecoder(response.Body).Decode(&payload); err != nil {
		t.Fatal(err)
	}
	if payload["disposition"] != evidenceProviderNoData {
		t.Fatalf("disposition=%v", payload["disposition"])
	}
	encoded, _ := json.Marshal(payload)
	if strings.Contains(string(encoded), "FID_INPUT_ISCD") {
		t.Fatalf("SOXX response contains a KIS query: %s", encoded)
	}
}

func TestPrivateCandleIngestionIsNotRegisteredOnPublicAPI(t *testing.T) {
	app := fiber.New()
	RegisterCandleIngestion(app.Group("/internal/candle-ingestion"), &Deps{})
	response, err := app.Test(httptest.NewRequest("GET", "/api/candle-ingestion/bond-yield/KR_BOND_10Y", nil))
	if err != nil {
		t.Fatal(err)
	}
	if response.StatusCode != fiber.StatusNotFound {
		t.Fatalf("public mutation/provider surface leaked: %d", response.StatusCode)
	}
}

func TestBondIngestionValidatorsAreExact(t *testing.T) {
	if !validBondSecuritySymbol("KR2033022D33") || validBondSecuritySymbol("KR/2033") {
		t.Fatal("bond security validator contract changed")
	}
	if !validBondYieldSymbol("KR_BOND_30Y") || validBondYieldSymbol("US_BOND_30Y") {
		t.Fatal("bond yield allowlist contract changed")
	}
}

func TestPublicCandleIngestionHasNoControlMutations(t *testing.T) {
	app := fiber.New()
	RegisterCandleIngestionPublic(app.Group("/api/candles/ingestion"), &Deps{})
	for _, action := range []string{"start", "pause", "resume", "restart"} {
		response, err := app.Test(httptest.NewRequest("POST", "/api/candles/ingestion/"+action, nil))
		if err != nil {
			t.Fatal(err)
		}
		if response.StatusCode != fiber.StatusNotFound {
			t.Fatalf("control mutation %s leaked: %d", action, response.StatusCode)
		}
	}
}

// N7-B uses a local transport fixture; no real credential/provider endpoint.
// U5 replaces the retired approved-tuple transport test with zero sends.
func TestPrivateUSEquityFallbackAllowsOnlyApprovedTuple(t *testing.T) {
	calls := 0
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) { calls++; t.Error("retired provider called") }))
	defer server.Close()
	app := fiber.New()
	RegisterCandleIngestion(app.Group("/internal/candle-ingestion"), &Deps{KIS: kis.NewClient(auth.NewManager(&config.Config{MyApp: "fixture", MySec: "fixture", ProdUrl: server.URL}))})
	for _, period := range []string{"D", "W", "M", "Y", "1m"} {
		response, err := app.Test(httptest.NewRequest(http.MethodGet, "/internal/candle-ingestion/us-equity/AAPL?exchange=NAS&period="+period+"&target=20260903", nil))
		if err != nil {
			t.Fatal(err)
		}
		response.Body.Close()
		if response.StatusCode != http.StatusGone || calls != 0 {
			t.Fatalf("status=%d sends=%d", response.StatusCode, calls)
		}
	}
}

func TestKH1CorePageRangeAndOldTarget(t *testing.T) {
	var calls int
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if r.URL.Path == "/oauth2/tokenP" {
			fmt.Fprintf(w, `{"access_token":"mock","access_token_token_expired":%q}`, time.Now().In(time.FixedZone("KST", 9*3600)).Add(2*time.Hour).Format("2006-01-02 15:04:05"))
			return
		}
		calls++
		q := r.URL.Query()
		if q.Get("FID_INPUT_DATE_1") != "20000101" || (q.Get("FID_INPUT_DATE_2") != "20000131" && q.Get("FID_INPUT_DATE_2") != "20000201") {
			t.Error("old range rewritten")
		}
		_, _ = w.Write([]byte(`{"rt_cd":"0","output2":[]}`))
	}))
	defer server.Close()
	app := fiber.New()
	RegisterCandleIngestion(app.Group("/internal/candle-ingestion"), &Deps{KIS: kis.NewClient(auth.NewManager(&config.Config{MyApp: "prod", MySec: "sec", KISApp2: "extra", KISSec2: "sec", ProdUrl: server.URL}))})
	for _, tc := range []struct {
		end    string
		status int
	}{{"20000131", 200}, {"20000201", 200}} {
		res, err := app.Test(httptest.NewRequest("GET", "/internal/candle-ingestion/domestic-equity/005930?venue=J&period=D&from=20000101&to="+tc.end, nil))
		if err != nil {
			t.Fatal(err)
		}
		res.Body.Close()
		if res.StatusCode != tc.status {
			t.Fatalf("end=%s status=%d", tc.end, res.StatusCode)
		}
	}
	if calls != 2 {
		t.Fatalf("physical sends=%d", calls)
	}
}

func TestP5BInvestorFlowUsesOfficialTupleAndRawFields(t *testing.T) {
	calls := 0
	wantCode := "005930"
	expires := time.Now().In(time.FixedZone("KST", 9*3600)).Add(time.Hour).Format("2006-01-02 15:04:05")
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if r.URL.Path == "/oauth2/tokenP" {
			fmt.Fprintf(w, `{"access_token":"fixture","access_token_token_expired":%q}`, expires)
			return
		}
		calls++
		q := r.URL.Query()
		if r.Method != http.MethodGet || r.Header.Get("tr_id") != "FHPTJ04160001" || r.URL.Path != "/uapi/domestic-stock/v1/quotations/investor-trade-by-stock-daily" || q.Get("FID_INPUT_ISCD") != wantCode || q.Get("FID_INPUT_DATE_1") != "20261006" || q.Get("FID_ETC_CLS_CODE") != "1" || q.Get("FID_ORG_ADJ_PRC") != "" || q.Get("FID_COND_MRKT_DIV_CODE") != "J" || r.Header.Get("tr_cont") != "N" {
			t.Errorf("incorrect official request: %s", r.URL)
		}
		w.Header().Set("tr_cont", "M")
		_, _ = w.Write([]byte(`{"rt_cd":"0","output2":[{"stck_bsop_date":"20261006","frgn_ntby_tr_pbmn":"-123","etc_orgt_ntby_vol":"7"}]}`))
	}))
	defer server.Close()
	app := fiber.New()
	RegisterCandleIngestion(app.Group("/internal/candle-ingestion"), &Deps{KIS: kis.NewClient(auth.NewManager(&config.Config{MyApp: "fixture", MySec: "fixture", ProdUrl: server.URL}))})
	for i, code := range []string{"005930", "0000D0"} {
		wantCode = code
		response, err := app.Test(httptest.NewRequest(http.MethodGet, "/internal/candle-ingestion/investor-flow/"+code+"?venue=J&date=20261006&cont=N", nil))
		if err != nil {
			t.Fatal(err)
		}
		var payload map[string]any
		err = json.NewDecoder(response.Body).Decode(&payload)
		response.Body.Close()
		if err != nil {
			t.Fatal(err)
		}
		if response.StatusCode != 200 || calls != i+1 || payload["tr_cont"] != "M" || payload["source"] != "kis" || !strings.Contains(fmt.Sprint(payload["raw_response"]), `"etc_orgt_ntby_vol":"7"`) {
			t.Fatalf("code=%s status=%d sends=%d response=%v", code, response.StatusCode, calls, payload)
		}
	}
	t.Run("reject invalid symbols", func(t *testing.T) {
		for _, code := range []string{"0000D00", "0000D!"} {
			response, err := app.Test(httptest.NewRequest(http.MethodGet, "/internal/candle-ingestion/investor-flow/"+code+"?venue=J&date=20261006&cont=N", nil))
			if err != nil {
				t.Fatal(err)
			}
			response.Body.Close()
			if response.StatusCode != http.StatusBadRequest || calls != 2 {
				t.Fatalf("code=%s status=%d sends=%d", code, response.StatusCode, calls)
			}
		}
	})
}

func TestP5BInvestorReaderPreservesSeparateRawSeries(t *testing.T) {
	calls := 0
	core := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		calls++
		if r.URL.Query().Get("unit") != "value" {
			t.Errorf("unexpected quantity merge: %s", r.URL)
		}
		fmt.Fprint(w, `{"series":[{"source":"ls","rows":[{"date":"20261002","close":100,"investors":{"foreign_total":5}}]},{"source":"kis","equivalence_verified":false,"rows":{"20261005":{"frgn_ntby_tr_pbmn":"007","etc_orgt_ntby_vol":"3"}}}]}`)
	}))
	defer core.Close()
	app := fiber.New()
	app.Get("/fixture", func(c *fiber.Ctx) error {
		history, _, series, err := fetchInvestorTradeHistory(&Deps{RustEngine: core.URL}, c, "005930", "J")
		if err != nil {
			t.Fatal(err)
		}
		if len(history) != 1 || history[0]["source"] != "ls" || len(series) != 2 {
			t.Fatalf("source partition lost: %v %v", history, series)
		}
		raw := series[1].(map[string]any)["rows"].(map[string]any)["20261005"].(map[string]any)
		if raw["frgn_ntby_tr_pbmn"] != "007" || raw["etc_orgt_ntby_vol"] != "3" {
			t.Fatalf("KIS raw fields normalized: %v", raw)
		}
		return c.SendStatus(http.StatusOK)
	})
	response, err := app.Test(httptest.NewRequest(http.MethodGet, "/fixture", nil))
	if err != nil {
		t.Fatal(err)
	}
	response.Body.Close()
	if response.StatusCode != http.StatusOK || calls != 1 {
		t.Fatalf("status=%d calls=%d", response.StatusCode, calls)
	}
}

func TestP5IPrivateDomesticIndexUsesOfficialCollectionTuples(t *testing.T) {
	calls := 0
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if r.URL.Path == "/oauth2/tokenP" {
			fmt.Fprintf(w, `{"access_token":"TOK","access_token_token_expired":%q}`, time.Now().In(time.FixedZone("KST", 9*3600)).Add(time.Hour).Format("2006-01-02 15:04:05"))
			return
		}
		calls++
		q := r.URL.Query()
		if r.Method != "GET" || r.Header.Get("tr_cont") != "" || q.Get("FID_COND_MRKT_DIV_CODE") != "U" || len(q) != 5 {
			t.Errorf("unexpected request: %s %s %v", r.Method, r.URL, r.Header)
		}
		if lsUpcodeForKISIndexCode(q.Get("FID_INPUT_ISCD")) == "" {
			t.Error("unmapped symbol")
		}
		switch r.URL.Path {
		case domesticIndexPeriodPath:
			if r.Header.Get("tr_id") != "FHKUP03500100" || q.Get("FID_PERIOD_DIV_CODE") != "D" || q.Get("FID_INPUT_DATE_1") != "20260901" || q.Get("FID_INPUT_DATE_2") != "20260902" {
				t.Error("period tuple")
			}
		case domesticIndexMinutePath:
			if r.Header.Get("tr_id") != "FHKUP03500200" || q.Get("FID_INPUT_HOUR_1") != "60" || q.Get("FID_PW_DATA_INCU_YN") != "Y" || q.Get("FID_ETC_CLS_CODE") != "1" {
				t.Error("minute tuple")
			}
		default:
			t.Errorf("unexpected path %s", r.URL.Path)
		}
		fmt.Fprint(w, `{"rt_cd":"0","output2":[]}`)
	}))
	defer server.Close()
	client := kis.NewClient(auth.NewManager(&config.Config{MyApp: "app", MySec: "secret", ProdUrl: server.URL}))
	app := fiber.New()
	RegisterCandleIngestion(app.Group("/internal/candle-ingestion"), &Deps{KIS: client})
	for _, code := range []string{"0001", "1001", "2001"} {
		for _, query := range []string{"period=D&from=20260901&to=20260902", "period=1m&past=Y"} {
			res, err := app.Test(httptest.NewRequest("GET", "/internal/candle-ingestion/domestic-index/"+code+"?"+query, nil))
			if err != nil {
				t.Fatal(err)
			}
			if res.StatusCode != 200 {
				t.Fatalf("status %d", res.StatusCode)
			}
			var body map[string]any
			if err := json.NewDecoder(res.Body).Decode(&body); err != nil {
				t.Fatal(err)
			}
			res.Body.Close()
			if len(body["response_sha256"].(string)) != 64 || body["raw_response"] == "" {
				t.Fatal("missing raw proof")
			}
		}
	}
	res, err := app.Test(httptest.NewRequest("GET", "/internal/candle-ingestion/domestic-index/001?period=D&from=20260901&to=20260902", nil))
	if err != nil {
		t.Fatal(err)
	}
	res.Body.Close()
	if res.StatusCode != 400 || calls != 6 {
		t.Fatalf("status %d, calls %d", res.StatusCode, calls)
	}
}

func TestU10AlphanumericSymbolReachesOfficialKISRequest(t *testing.T) {
	t.Parallel()

	expiresAt := time.Now().In(time.FixedZone("KST", 9*60*60)).Add(2 * time.Hour).Format("2006-01-02 15:04:05")
	calls := 0
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		switch r.URL.Path {
		case "/oauth2/tokenP":
			_, _ = w.Write([]byte(`{"access_token":"TOK","access_token_token_expired":"` + expiresAt + `"}`))
		case domesticEquityChartPath:
			calls++
			if r.Method != http.MethodGet || r.Header.Get("tr_id") != domesticEquityChartTR {
				t.Fatalf("unexpected KIS tuple: %s %s %s", r.Method, r.URL.Path, r.Header.Get("tr_id"))
			}
			want := map[string]string{
				"FID_COND_MRKT_DIV_CODE": "NX",
				"FID_INPUT_ISCD":         "0000D0",
				"FID_INPUT_DATE_1":       "20260820",
				"FID_INPUT_DATE_2":       "20260905",
				"FID_PERIOD_DIV_CODE":    "D",
				"FID_ORG_ADJ_PRC":        "0",
			}
			if got := r.URL.Query(); len(got) != len(want) {
				t.Fatalf("query keys=%v, want=%v", got, want)
			} else {
				for key, value := range want {
					if got.Get(key) != value {
						t.Fatalf("%s=%q, want %q", key, got.Get(key), value)
					}
				}
			}
			_, _ = w.Write([]byte(`{"rt_cd":"0","output2":[{"stck_bsop_date":"20260904","stck_oprc":"100","stck_hgpr":"110","stck_lwpr":"90","stck_clpr":"105","acml_vol":"123"}]}`))
		default:
			t.Fatalf("unexpected path: %s", r.URL.Path)
		}
	}))
	defer server.Close()

	manager := auth.NewManager(&config.Config{MyApp: "app", MySec: "secret", ProdUrl: server.URL})
	app := fiber.New()
	RegisterCandleIngestion(app.Group("/internal/candle-ingestion"), &Deps{KIS: kis.NewClient(manager)})
	response, err := app.Test(httptest.NewRequest(
		http.MethodGet,
		"/internal/candle-ingestion/domestic-equity/0000D0?venue=NX&period=D&from=20260820&to=20260905",
		nil,
	))
	if err != nil {
		t.Fatal(err)
	}
	if response.StatusCode != http.StatusOK || calls != 1 {
		t.Fatalf("status=%d calls=%d", response.StatusCode, calls)
	}
	var payload map[string]any
	if err := json.NewDecoder(response.Body).Decode(&payload); err != nil {
		t.Fatal(err)
	}
	if hash, _ := payload["response_sha256"].(string); len(hash) != 64 {
		t.Fatalf("response proof hash=%q", hash)
	}
}

func TestU10F6PublicPageFailureEvidence(t *testing.T) {
	raw := `{"rt_cd":"1","msg_cd":"EGW00201","msg1":"synthetic-private-message","account":"synthetic-private-account"}`
	expires := time.Now().In(time.FixedZone("KST", 9*3600)).Add(time.Hour).Format("2006-01-02 15:04:05")
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if r.URL.Path == "/oauth2/tokenP" {
			fmt.Fprintf(w, `{"access_token":"synthetic-private-token","access_token_token_expired":"%s"}`, expires)
			return
		}
		w.Header().Set("Retry-After", "17")
		w.Header().Set("Authorization", "synthetic-private-header")
		w.WriteHeader(500)
		fmt.Fprint(w, raw)
	}))
	defer server.Close()
	manager := auth.NewManager(&config.Config{MyApp: "app", MySec: "secret", ProdUrl: server.URL})
	app := fiber.New()
	RegisterCandleIngestion(app.Group("/internal/candle-ingestion"), &Deps{KIS: kis.NewClient(manager)})
	request := httptest.NewRequest(http.MethodGet,
		"/internal/candle-ingestion/domestic-equity/001440?venue=J&period=D&from=19860219&to=19860224", nil)
	request.Header.Set("X-MTD-Page-Failure-Evidence", "1")
	response, err := app.Test(request, -1)
	if err != nil {
		t.Fatal(err)
	}
	defer response.Body.Close()
	var payload map[string]any
	if err := json.NewDecoder(response.Body).Decode(&payload); err != nil {
		t.Fatal(err)
	}
	encoded, _ := json.Marshal(payload)
	if strings.Contains(string(encoded), "synthetic-private") || response.Header.Get("Authorization") != "" {
		t.Fatal("private evidence leaked")
	}
	failure := payload["page_failure"].(map[string]any)
	if response.StatusCode != 503 || response.Header.Get("Retry-After") != "17" || failure["http_status"] != float64(500) || failure["msg_cd"] != "EGW00201" || failure["classification"] != "http" || len(failure["body_sha256"].(string)) != 64 {
		t.Fatalf("missing evidence: %v", payload)
	}
}
