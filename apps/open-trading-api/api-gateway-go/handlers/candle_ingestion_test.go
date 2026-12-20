package handlers

import (
	"encoding/json"
	"fmt"
	"io"
	"net/http"
	"net/http/httptest"
	"path/filepath"
	"strings"
	"sync"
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
	response, err := app.Test(httptest.NewRequest(http.MethodGet, "/internal/candle-ingestion/bond-security/KR2033022D33", nil), -1)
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
	), -1)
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

func TestUnifiedKISPeriodWithoutWindowUsesOnePhysicalRequest(t *testing.T) {
	var requests atomic.Int64
	expiresAt := time.Now().In(time.FixedZone("KST", 9*60*60)).Add(2 * time.Hour).Format("2006-01-02 15:04:05")
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		requests.Add(1)
		if r.URL.Path == "/oauth2/tokenP" {
			_, _ = w.Write([]byte(`{"access_token":"TOK","access_token_token_expired":"` + expiresAt + `"}`))
			return
		}
		_, _ = w.Write([]byte(`{"rt_cd":"0","output2":[]}`))
	}))
	defer server.Close()
	manager := auth.NewManager(&config.Config{MyApp: "app", MySec: "secret", ProdUrl: server.URL})
	app := fiber.New()
	RegisterCandleIngestion(app.Group("/internal/candle-ingestion"), &Deps{KIS: kis.NewClient(manager)})
	response, err := app.Test(httptest.NewRequest(
		http.MethodGet,
		"/internal/candle-ingestion/domestic-equity/012170?venue=UN&period=W&from=20260601&to=20260905",
		nil,
	), -1)
	if err != nil {
		t.Fatal(err)
	}
	defer response.Body.Close()
	if response.StatusCode != http.StatusOK || requests.Load() != 2 {
		t.Fatalf("status=%d network_requests=%d", response.StatusCode, requests.Load())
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
		response, err := app.Test(httptest.NewRequest("GET", path, nil), -1)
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
	response, err := app.Test(httptest.NewRequest(http.MethodGet, "/internal/candle-ingestion/dq/overseas-index/spx?period=D&target=20080929", nil), -1)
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
	), -1)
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
	response, err := app.Test(httptest.NewRequest("GET", "/api/candle-ingestion/bond-yield/KR_BOND_10Y", nil), -1)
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
}

func TestPublicCandleIngestionHasNoControlMutations(t *testing.T) {
	app := fiber.New()
	RegisterCandleIngestionPublic(app.Group("/api/candles/ingestion"), &Deps{})
	for _, action := range []string{"start", "pause", "resume", "restart"} {
		response, err := app.Test(httptest.NewRequest("POST", "/api/candles/ingestion/"+action, nil), -1)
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
		response, err := app.Test(httptest.NewRequest(http.MethodGet, "/internal/candle-ingestion/us-equity/AAPL?exchange=NAS&period="+period+"&target=20260903", nil), -1)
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
		res, err := app.Test(httptest.NewRequest("GET", "/internal/candle-ingestion/domestic-equity/005930?venue=J&period=D&from=20000101&to="+tc.end, nil), -1)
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
	var calls atomic.Int32
	var wantCode atomic.Value
	wantCode.Store("005930")
	expires := time.Now().In(time.FixedZone("KST", 9*3600)).Add(time.Hour).Format("2006-01-02 15:04:05")
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if r.URL.Path == "/oauth2/tokenP" {
			fmt.Fprintf(w, `{"access_token":"fixture","access_token_token_expired":%q}`, expires)
			return
		}
		calls.Add(1)
		q := r.URL.Query()
		expectedCode, _ := wantCode.Load().(string)
		if r.Method != http.MethodGet || r.Header.Get("tr_id") != "FHPTJ04160001" || r.URL.Path != "/uapi/domestic-stock/v1/quotations/investor-trade-by-stock-daily" || q.Get("FID_INPUT_ISCD") != expectedCode || q.Get("FID_INPUT_DATE_1") != "20261006" || q.Get("FID_ETC_CLS_CODE") != "1" || q.Get("FID_ORG_ADJ_PRC") != "" || q.Get("FID_COND_MRKT_DIV_CODE") != "J" || r.Header.Get("tr_cont") != "N" {
			t.Errorf("incorrect official request: %s", r.URL)
		}
		w.Header().Set("tr_cont", "M")
		_, _ = w.Write([]byte(`{"rt_cd":"0","output2":[{"stck_bsop_date":"20261006","frgn_ntby_tr_pbmn":"-123","etc_orgt_ntby_vol":"7"}]}`))
	}))
	defer server.Close()
	app := fiber.New()
	RegisterCandleIngestion(app.Group("/internal/candle-ingestion"), &Deps{KIS: kis.NewClient(auth.NewManager(&config.Config{MyApp: "fixture", MySec: "fixture", ProdUrl: server.URL}))})
	for i, code := range []string{"005930", "0000D0"} {
		wantCode.Store(code)
		// Disable Fiber's 1s default Test timeout: KIS collection pacing + -race
		// under host load can exceed 1s without any product bug.
		response, err := app.Test(httptest.NewRequest(http.MethodGet, "/internal/candle-ingestion/investor-flow/"+code+"?venue=J&date=20261006&cont=N", nil), -1)
		if err != nil {
			t.Fatal(err)
		}
		var payload map[string]any
		err = json.NewDecoder(response.Body).Decode(&payload)
		response.Body.Close()
		if err != nil {
			t.Fatal(err)
		}
		if response.StatusCode != 200 || int(calls.Load()) != i+1 || payload["tr_cont"] != "M" || payload["source"] != "kis" || !strings.Contains(fmt.Sprint(payload["raw_response"]), `"etc_orgt_ntby_vol":"7"`) {
			t.Fatalf("code=%s status=%d sends=%d response=%v", code, response.StatusCode, calls.Load(), payload)
		}
	}
	t.Run("reject invalid symbols", func(t *testing.T) {
		for _, code := range []string{"0000D00", "0000D!"} {
			response, err := app.Test(httptest.NewRequest(http.MethodGet, "/internal/candle-ingestion/investor-flow/"+code+"?venue=J&date=20261006&cont=N", nil), -1)
			if err != nil {
				t.Fatal(err)
			}
			response.Body.Close()
			if response.StatusCode != http.StatusBadRequest || calls.Load() != 2 {
				t.Fatalf("code=%s status=%d sends=%d", code, response.StatusCode, calls.Load())
			}
		}
	})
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
			res, err := app.Test(httptest.NewRequest("GET", "/internal/candle-ingestion/domestic-index/"+code+"?"+query, nil), -1)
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
	res, err := app.Test(httptest.NewRequest("GET", "/internal/candle-ingestion/domestic-index/001?period=D&from=20260901&to=20260902", nil), -1)
	if err != nil {
		t.Fatal(err)
	}
	res.Body.Close()
	if res.StatusCode != 400 || calls != 6 {
		t.Fatalf("status %d, calls %d", res.StatusCode, calls)
	}
}

func TestBT116PrivateDomesticIndexMinuteAllSeedTimeframes(t *testing.T) {
	expiresAt := time.Now().In(time.FixedZone("KST", 9*60*60)).Add(2 * time.Hour).Format("2006-01-02 15:04:05")
	var mu sync.Mutex
	var calls int
	seen := map[string]bool{}
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if r.URL.Path == "/oauth2/tokenP" {
			_, _ = w.Write([]byte(`{"access_token":"TOK","access_token_token_expired":"` + expiresAt + `"}`))
			return
		}
		mu.Lock()
		calls++
		mu.Unlock()
		q := r.URL.Query()
		if r.Method != http.MethodGet || r.URL.Path != domesticIndexMinutePath || r.Header.Get("tr_id") != "FHKUP03500200" {
			t.Errorf("unexpected KIS minute tuple: %s %s %s", r.Method, r.URL.Path, r.Header.Get("tr_id"))
		}
		for key, value := range map[string]string{
			"FID_COND_MRKT_DIV_CODE": "U",
			"FID_ETC_CLS_CODE":       "1",
			"FID_PW_DATA_INCU_YN":    "Y",
		} {
			if q.Get(key) != value {
				t.Errorf("%s=%q, want %q", key, q.Get(key), value)
			}
		}
		if len(q) != 5 {
			t.Errorf("query keys=%v, want the five official minute keys", q)
		}
		code, hour := q.Get("FID_INPUT_ISCD"), q.Get("FID_INPUT_HOUR_1")
		mu.Lock()
		seen[code+"@"+hour] = true
		mu.Unlock()
		_, _ = w.Write([]byte(`{"rt_cd":"0","output1":{"bstp_cls_code":"` + code + `"},"output2":[]}`))
	}))
	defer server.Close()

	manager := auth.NewManager(&config.Config{MyApp: "app", MySec: "secret", ProdUrl: server.URL})
	app := fiber.New()
	RegisterCandleIngestion(app.Group("/internal/candle-ingestion"), &Deps{KIS: kis.NewClient(manager)})
	timeframes := map[string]string{
		"1m": "60", "3m": "180", "5m": "300", "10m": "600", "15m": "900",
		"30m": "1800", "60m": "3600", "120m": "7200", "240m": "14400",
	}
	indexes := map[string]string{"0001": "001", "1001": "301", "2001": "101"}
	for code := range indexes {
		for period := range timeframes {
			response, err := app.Test(httptest.NewRequest(http.MethodGet,
				"/internal/candle-ingestion/domestic-index/"+code+"?period="+period+"&past=Y", nil), -1)
			if err != nil {
				t.Fatal(err)
			}
			var payload map[string]any
			decodeErr := json.NewDecoder(response.Body).Decode(&payload)
			response.Body.Close()
			if response.StatusCode != http.StatusOK || decodeErr != nil {
				t.Fatalf("%s/%s status=%d decode=%v", code, period, response.StatusCode, decodeErr)
			}
			if fmt.Sprint(payload["raw_response"]) == "" || len(fmt.Sprint(payload["response_sha256"])) != 64 {
				t.Fatalf("%s/%s missing raw proof: %v", code, period, payload)
			}
		}
	}
	mu.Lock()
	observed := len(seen)
	mu.Unlock()
	if observed != 27 || calls != 27 {
		t.Fatalf("combinations observed=%d sends=%d, want 27", observed, calls)
	}
	for code := range indexes {
		for _, seconds := range timeframes {
			if !seen[code+"@"+seconds] {
				t.Fatalf("missing official call for %s@%s: %v", code, seconds, seen)
			}
		}
	}
	for _, query := range []string{"period=0m&past=Y", "period=241m&past=Y", "period=bad&past=Y", "period=1m&past=X"} {
		response, err := app.Test(httptest.NewRequest(http.MethodGet,
			"/internal/candle-ingestion/domestic-index/0001?"+query, nil), -1)
		if err != nil {
			t.Fatal(err)
		}
		response.Body.Close()
		if response.StatusCode != http.StatusBadRequest {
			t.Fatalf("%s status=%d, want 400", query, response.StatusCode)
		}
	}
	if calls != 27 {
		t.Fatalf("rejected queries reached upstream: sends=%d", calls)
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
	), -1)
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
	app.Use(StandardizeHTTPErrors)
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
	// Standardized Track 12 envelope: evidence lives under details.page_failure.
	details, _ := payload["details"].(map[string]any)
	failure, _ := details["page_failure"].(map[string]any)
	if failure == nil || payload["code"] != "service_unavailable" {
		t.Fatalf("missing standardized envelope: %v", payload)
	}
	if response.StatusCode != 503 || response.Header.Get("Retry-After") != "17" || failure["http_status"] != float64(500) || failure["msg_cd"] != "EGW00201" || failure["classification"] != "http" || len(failure["body_sha256"].(string)) != 64 {
		t.Fatalf("missing evidence: %v", payload)
	}
}

func TestPublicCandleIngestionRegistrationsFailClosedWithoutOperator(t *testing.T) {
	var calls atomic.Int32
	upstream := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		calls.Add(1)
		_, _ = io.WriteString(w, `{"registered":true}`)
	}))
	defer upstream.Close()

	for _, tc := range []struct {
		name    string
		deps    *Deps
		headers map[string]string
	}{
		{
			name: "nil operator",
			deps: &Deps{RustEngine: upstream.URL},
		},
		{
			name: "missing startup token",
			deps: &Deps{
				RustEngine: upstream.URL,
				Operator:   NewOperatorControl(filepath.Join(t.TempDir(), "missing", "operator-token"), t.TempDir()),
			},
			headers: map[string]string{"Authorization": "Bearer " + testOperatorToken},
		},
	} {
		t.Run(tc.name, func(t *testing.T) {
			app := fiber.New()
			registerOperatorSessionRoutes(app.Group("/api/system"), tc.deps)
			RegisterCandleIngestionPublic(app.Group("/api/candles/ingestion"), tc.deps)
			response, body := doOpsSessionRequest(t, app, http.MethodPost, "/api/candles/ingestion/registrations", "localhost:8081",
				[]byte(`{"asset":"equity_kr"}`), tc.headers)
			if response.StatusCode != http.StatusServiceUnavailable {
				t.Fatalf("status=%d body=%s, want fail-closed 503", response.StatusCode, body)
			}
			if calls.Load() != 0 {
				t.Fatalf("upstream calls=%d, want 0", calls.Load())
			}
		})
	}
}

func TestPublicCandleIngestionRegistrationsRejectUnauthenticatedAndInvalidCredentials(t *testing.T) {
	withLocalAutoOpsMode(t)
	control, _ := newTestOperatorControl(t)
	var calls atomic.Int32
	upstream := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		calls.Add(1)
		_, _ = io.WriteString(w, `{"registered":true}`)
	}))
	defer upstream.Close()

	deps := &Deps{Operator: control, RustEngine: upstream.URL}
	app := fiber.New()
	registerOperatorSessionRoutes(app.Group("/api/system"), deps)
	RegisterCandleIngestionPublic(app.Group("/api/candles/ingestion"), deps)

	tampered := "v1.9999999999." + strings.Repeat("0", 32) + "." + strings.Repeat("0", 64)
	for _, tc := range []struct {
		name    string
		headers map[string]string
	}{
		{"unauthenticated", nil},
		{"invalid bearer", map[string]string{"Authorization": "Bearer " + strings.Repeat("b", 64)}},
		{"malformed authorization", map[string]string{"Authorization": "Basic abc"}},
		{"tampered cookie with csrf", map[string]string{
			"Cookie":           operatorSessionCookieName + "=" + tampered,
			operatorCSRFHeader: "1",
		}},
	} {
		t.Run(tc.name, func(t *testing.T) {
			response, body := doOpsSessionRequest(t, app, http.MethodPost, "/api/candles/ingestion/registrations", "localhost:8081",
				[]byte(`{"asset":"equity_kr"}`), tc.headers)
			if response.StatusCode != http.StatusUnauthorized {
				t.Fatalf("status=%d body=%s, want 401", response.StatusCode, body)
			}
			if calls.Load() != 0 {
				t.Fatalf("upstream calls=%d, want 0", calls.Load())
			}
		})
	}
}

func TestPublicCandleIngestionRegistrationsSessionRequiresCSRFAndSameOrigin(t *testing.T) {
	withLocalAutoOpsMode(t)
	control, _ := newTestOperatorControl(t)
	var calls atomic.Int32
	upstream := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		calls.Add(1)
		_, _ = io.WriteString(w, `{"registered":true}`)
	}))
	defer upstream.Close()

	deps := &Deps{Operator: control, RustEngine: upstream.URL}
	app := fiber.New()
	registerOperatorSessionRoutes(app.Group("/api/system"), deps)
	RegisterCandleIngestionPublic(app.Group("/api/candles/ingestion"), deps)
	cookie, _ := issueOpsSessionCookie(t, app, nil)
	cookieHeader := operatorSessionCookieName + "=" + cookie.Value

	for _, tc := range []struct {
		name    string
		headers map[string]string
	}{
		{"missing csrf", map[string]string{"Cookie": cookieHeader}},
		{"wrong csrf", map[string]string{"Cookie": cookieHeader, operatorCSRFHeader: "0"}},
		{"cross-origin", map[string]string{
			"Cookie":           cookieHeader,
			operatorCSRFHeader: "1",
			"Origin":           "https://evil.example",
		}},
		{"cross-site", map[string]string{
			"Cookie":           cookieHeader,
			operatorCSRFHeader: "1",
			"Sec-Fetch-Site":   "cross-site",
		}},
	} {
		t.Run(tc.name, func(t *testing.T) {
			response, body := doOpsSessionRequest(t, app, http.MethodPost, "/api/candles/ingestion/registrations", "localhost:8081",
				[]byte(`{"asset":"equity_kr"}`), tc.headers)
			if response.StatusCode != http.StatusForbidden {
				t.Fatalf("status=%d body=%s, want 403", response.StatusCode, body)
			}
			if calls.Load() != 0 {
				t.Fatalf("upstream calls=%d, want 0", calls.Load())
			}
		})
	}
}

func TestPublicCandleIngestionRegistrationsAllowBearerAndSameOriginSession(t *testing.T) {
	withLocalAutoOpsMode(t)
	control, _ := newTestOperatorControl(t)
	const upstreamBody = `{"registered":true,"marker":"registration-response-preserved"}`
	var calls atomic.Int32
	var mu sync.Mutex
	var gotBodies, gotMethods, gotPaths []string
	upstream := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		body, _ := io.ReadAll(r.Body)
		mu.Lock()
		calls.Add(1)
		gotBodies = append(gotBodies, string(body))
		gotMethods = append(gotMethods, r.Method)
		gotPaths = append(gotPaths, r.URL.Path)
		mu.Unlock()
		w.Header().Set("Content-Type", "application/json")
		_, _ = io.WriteString(w, upstreamBody)
	}))
	defer upstream.Close()

	deps := &Deps{Operator: control, RustEngine: upstream.URL}
	app := fiber.New()
	registerOperatorSessionRoutes(app.Group("/api/system"), deps)
	RegisterCandleIngestionPublic(app.Group("/api/candles/ingestion"), deps)

	bearerBody := []byte(`{"asset":"equity_kr","symbol":"005930"}`)
	response, body := doOpsSessionRequest(t, app, http.MethodPost, "/api/candles/ingestion/registrations", "localhost:8081",
		bearerBody, map[string]string{"Authorization": "Bearer " + testOperatorToken})
	if response.StatusCode != http.StatusOK || string(body) != upstreamBody {
		t.Fatalf("bearer status=%d body=%s, want 200 with preserved body", response.StatusCode, body)
	}

	cookie, _ := issueOpsSessionCookie(t, app, nil)
	sessionBody := []byte(`{"asset":"equity_us","symbol":"AAPL"}`)
	response, body = doOpsSessionRequest(t, app, http.MethodPost, "/api/candles/ingestion/registrations", "localhost:8081",
		sessionBody, map[string]string{
			"Cookie":           operatorSessionCookieName + "=" + cookie.Value,
			operatorCSRFHeader: "1",
			"Origin":           "http://localhost:8081",
			"Sec-Fetch-Site":   "same-origin",
		})
	if response.StatusCode != http.StatusOK || string(body) != upstreamBody {
		t.Fatalf("session status=%d body=%s, want 200 with preserved body", response.StatusCode, body)
	}

	mu.Lock()
	defer mu.Unlock()
	if calls.Load() != 2 {
		t.Fatalf("upstream calls=%d, want 2", calls.Load())
	}
	wantBodies := []string{string(bearerBody), string(sessionBody)}
	for i := range wantBodies {
		if gotMethods[i] != http.MethodPost || gotPaths[i] != "/api/candles/ingestion/registrations" {
			t.Fatalf("upstream request %d: %s %s", i, gotMethods[i], gotPaths[i])
		}
		if gotBodies[i] != wantBodies[i] {
			t.Fatalf("upstream request %d body=%q, want %q", i, gotBodies[i], wantBodies[i])
		}
	}
}

func TestPublicCandleIngestionStatusStaysPubliclyReadable(t *testing.T) {
	control, _ := newTestOperatorControl(t)
	var calls atomic.Int32
	var mu sync.Mutex
	var gotMethod, gotPath string
	upstream := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		mu.Lock()
		calls.Add(1)
		gotMethod, gotPath = r.Method, r.URL.Path
		mu.Unlock()
		_, _ = io.WriteString(w, `{"status":"running"}`)
	}))
	defer upstream.Close()

	deps := &Deps{Operator: control, RustEngine: upstream.URL}
	app := fiber.New()
	RegisterCandleIngestionPublic(app.Group("/api/candles/ingestion"), deps)
	response, body := doOpsSessionRequest(t, app, http.MethodGet, "/api/candles/ingestion/status", "localhost:8081", nil, nil)
	if response.StatusCode != http.StatusOK {
		t.Fatalf("status=%d body=%s, want unauthenticated 200", response.StatusCode, body)
	}
	mu.Lock()
	defer mu.Unlock()
	if calls.Load() != 1 || gotMethod != http.MethodGet || gotPath != "/api/candles/ingestion/status" {
		t.Fatalf("upstream calls=%d method=%s path=%s", calls.Load(), gotMethod, gotPath)
	}
}
