package kis

import (
	"context"
	"crypto/sha256"
	"encoding/json"
	"errors"
	"fmt"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"sync"
	"testing"
	"time"

	"github.com/koreainvestment/open-trading-api/api-gateway-go/auth"
	"github.com/koreainvestment/open-trading-api/api-gateway-go/config"
)

func TestN14DKISFinalBoundaryRunsAfterTokenWait(t *testing.T) {
	var tokenRequests, businessRequests int
	expiresAt := time.Now().In(time.FixedZone("KST", 9*60*60)).Add(2 * time.Hour).Format("2006-01-02 15:04:05")
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		switch r.URL.Path {
		case "/oauth2/tokenP":
			tokenRequests++
			_, _ = w.Write([]byte(`{"access_token":"TOK","access_token_token_expired":"` + expiresAt + `"}`))
		case "/uapi/overseas-price/v1/quotations/dailyprice":
			businessRequests++
			_, _ = w.Write([]byte(`{"rt_cd":"0","output2":[]}`))
		default:
			t.Fatalf("unexpected path: %s", r.URL.Path)
		}
	}))
	defer server.Close()
	manager := auth.NewManager(&config.Config{MyApp: "app", MySec: "secret", ProdUrl: server.URL})
	client := NewClient(manager)
	want := errors.New("queued_outside_window")
	_, _, err := client.CallWithHeadersLimitBeforeSend(
		auth.WithKISOrigin(context.Background(), "ingestion"),
		"alice", "prod", http.MethodGet,
		"/uapi/domestic-stock/v1/quotations/inquire-daily-itemchartprice", "FHKST03010100",
		map[string]string{"FID_PERIOD_DIV_CODE": "W"},
		nil, nil, 1,
		func() error { return want },
	)
	if !errors.Is(err, want) {
		t.Fatalf("final boundary error=%v, want queued_outside_window", err)
	}
	if tokenRequests != 1 || businessRequests != 0 {
		t.Fatalf("token=%d business=%d, want token wait followed by zero business sends", tokenRequests, businessRequests)
	}
}

func TestCallWithHeadersRefreshesExpiredTokenAndRetriesOnce(t *testing.T) {
	t.Parallel()

	var mu sync.Mutex
	tokenRequests := 0
	apiRequests := 0

	expiresAt := time.Now().In(time.FixedZone("KST", 9*60*60)).Add(2 * time.Hour).Format("2006-01-02 15:04:05")
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		mu.Lock()
		defer mu.Unlock()

		switch r.URL.Path {
		case "/oauth2/tokenP":
			tokenRequests++
			w.Header().Set("Content-Type", "application/json")
			_, _ = w.Write([]byte(`{"access_token":"TOK-NEW","access_token_token_expired":"` + expiresAt + `"}`))
		case "/uapi/domestic-stock/v1/quotations/inquire-price":
			apiRequests++
			w.Header().Set("Content-Type", "application/json")
			switch got := r.Header.Get("authorization"); got {
			case "Bearer TOK-OLD":
				w.WriteHeader(http.StatusInternalServerError)
				_, _ = w.Write([]byte(`{"rt_cd":"1","msg_cd":"EGW00123","msg1":"기간이 만료된 token 입니다."}`))
			case "Bearer TOK-NEW":
				_, _ = w.Write([]byte(`{"rt_cd":"0","msg_cd":"MCA00000","msg1":"정상처리"}`))
			default:
				t.Fatalf("unexpected authorization header: %s", got)
			}
		default:
			t.Fatalf("unexpected path: %s", r.URL.Path)
		}
	}))
	defer server.Close()

	cfg := &config.Config{
		MyApp:   "prod-app",
		MySec:   "prod-sec",
		ProdUrl: server.URL,
	}
	// A token issued over a minute ago may be refreshed on EGW00123. A
	// just-issued token is covered separately by the MK-4 cooldown tests.
	dir := t.TempDir()
	cached, _ := json.Marshal(map[string]any{"version": 1, "app_key_fingerprint": fmt.Sprintf("%x", sha256.Sum256([]byte(cfg.MyApp))), "token": map[string]any{"access_token": "TOK-OLD", "access_token_token_expired": expiresAt}})
	if err := os.WriteFile(filepath.Join(dir, "api-gateway-prod.json"), cached, 0600); err != nil {
		t.Fatal(err)
	}
	manager := auth.NewManagerWithTokenCache(cfg, dir)
	client := NewClient(manager)

	raw, headers, err := client.CallWithHeaders(
		auth.WithKISOrigin(context.Background(), "manual"),
		"alice",
		"prod",
		http.MethodGet,
		"/uapi/domestic-stock/v1/quotations/inquire-price",
		"FHKST01010100",
		map[string]string{"FID_INPUT_ISCD": "005930"},
		nil,
		nil,
	)
	if err != nil {
		t.Fatalf("CallWithHeaders returned error: %v", err)
	}
	if string(raw) != `{"rt_cd":"0","msg_cd":"MCA00000","msg1":"정상처리"}` {
		t.Fatalf("unexpected response body: %s", string(raw))
	}
	if headers.Get("Content-Type") != "application/json" {
		t.Fatalf("unexpected headers: %#v", headers)
	}

	mu.Lock()
	defer mu.Unlock()
	if tokenRequests != 1 {
		t.Fatalf("expected 1 refresh token request, got %d", tokenRequests)
	}
	if apiRequests != 2 {
		t.Fatalf("expected 2 api requests, got %d", apiRequests)
	}
}

func TestCallWithHeadersRejectsUnclassifiedOriginBeforeNetwork(t *testing.T) {
	t.Parallel()
	requests := 0
	server := httptest.NewServer(http.HandlerFunc(func(http.ResponseWriter, *http.Request) {
		requests++
	}))
	defer server.Close()
	manager := auth.NewManager(&config.Config{MyApp: "app", MySec: "secret", ProdUrl: server.URL})
	client := NewClient(manager)
	_, _, err := client.CallWithHeaders(
		context.Background(), "alice", "prod", http.MethodGet, "/uapi/test", "TEST", nil, nil, nil,
	)
	if err == nil {
		t.Fatal("unclassified KIS request must fail closed")
	}
	if requests != 0 {
		t.Fatalf("unclassified request reached network: %d", requests)
	}
}

func TestCallWithHeadersRejectsUnallowlistedAutomaticMarketDataOriginBeforeNetwork(t *testing.T) {
	t.Parallel()
	requests := 0
	server := httptest.NewServer(http.HandlerFunc(func(http.ResponseWriter, *http.Request) {
		requests++
	}))
	defer server.Close()
	manager := auth.NewManager(&config.Config{MyApp: "app", MySec: "secret", ProdUrl: server.URL})
	client := NewClient(manager)
	_, _, err := client.CallWithHeaders(
		auth.WithKISOrigin(context.Background(), "market_data"),
		"alice", "prod", http.MethodGet, "/uapi/test", "TEST", nil, nil, nil,
	)
	if err == nil {
		t.Fatal("automatic KIS market-data origin must fail closed")
	}
	if requests != 0 {
		t.Fatalf("automatic market-data request reached network: %d", requests)
	}
}

func TestAutomaticMarketDataAllowlistIsExact(t *testing.T) {
	t.Parallel()
	tests := []struct {
		name    string
		method  string
		path    string
		trID    string
		allowed bool
	}{
		{"0403", http.MethodGet, "/uapi/domestic-stock/v1/quotations/inquire-investor-time-by-market", "FHPTJ04030000", true},
		{"0433", http.MethodGet, "/uapi/domestic-stock/v1/quotations/frgnmem-pchs-trend", "FHKST644400C0", true},
		{"0416", http.MethodGet, "/uapi/domestic-stock/v1/quotations/investor-trend-estimate", "HHPTJ04160200", true},
		{"0440", http.MethodGet, "/uapi/domestic-stock/v1/quotations/foreign-institution-total", "FHPTJ04400000", true},
		{"wrong method", http.MethodPost, "/uapi/domestic-stock/v1/quotations/investor-trend-estimate", "HHPTJ04160200", false},
		{"wrong path", http.MethodGet, "/uapi/domestic-stock/v1/quotations/inquire-price", "HHPTJ04160200", false},
		{"wrong tr", http.MethodGet, "/uapi/domestic-stock/v1/quotations/investor-trend-estimate", "FHKST01010100", false},
	}
	for _, tc := range tests {
		t.Run(tc.name, func(t *testing.T) {
			if got := allowedAutomaticMarketData(tc.method, tc.path, tc.trID); got != tc.allowed {
				t.Fatalf("allowedAutomaticMarketData() = %v, want %v", got, tc.allowed)
			}
		})
	}
}

func TestIngestionAllowlistIsExact(t *testing.T) {
	t.Parallel()
	for _, fixture := range []struct {
		method, path, trID string
		allowed            bool
	}{
		{http.MethodGet, "/uapi/domestic-bond/v1/quotations/inquire-daily-itemchartprice", "FHKBJ773701C0", true},
		{http.MethodGet, "/uapi/overseas-price/v1/quotations/inquire-daily-chartprice", "FHKST03030100", true},
		{http.MethodGet, "/uapi/domestic-stock/v1/quotations/inquire-daily-itemchartprice", "FHKST03010100", true},
		{http.MethodPost, "/uapi/domestic-stock/v1/quotations/inquire-daily-itemchartprice", "FHKST03010100", false},
		{http.MethodGet, "/uapi/domestic-stock/v1/quotations/inquire-daily-itemchartprice", "FHKST01010100", false},
		{http.MethodPost, "/uapi/domestic-bond/v1/quotations/inquire-daily-itemchartprice", "FHKBJ773701C0", false},
		{http.MethodPost, "/uapi/overseas-price/v1/quotations/inquire-daily-chartprice", "FHKST03030100", false},
		{http.MethodGet, "/uapi/domestic-bond/v1/quotations/inquire-daily-itemchartprice", "FHKST01010100", false},
		{http.MethodGet, "/uapi/overseas-price/v1/quotations/inquire-daily-chartprice", "FHKBJ773701C0", false},
		{http.MethodGet, "/uapi/domestic-stock/v1/quotations/inquire-price", "FHKBJ773701C0", false},
	} {
		if got := allowedIngestion(fixture.method, fixture.path, fixture.trID); got != fixture.allowed {
			t.Fatalf("allowedIngestion(%s,%s,%s)=%v want=%v", fixture.method, fixture.path, fixture.trID, got, fixture.allowed)
		}
	}
}

func TestCalendarAllowlistContainsOnlyTheTwoCanonicalGETTuples(t *testing.T) {
	t.Parallel()
	for _, fixture := range []struct {
		method, path, trID string
		allowed            bool
	}{
		{http.MethodGet, "/uapi/domestic-stock/v1/quotations/chk-holiday", "CTCA0903R", true},
		{http.MethodGet, "/uapi/overseas-price/v1/quotations/inquire-daily-chartprice", "FHKST03030100", true},
		{http.MethodPost, "/uapi/domestic-stock/v1/quotations/chk-holiday", "CTCA0903R", false},
		{http.MethodGet, "/uapi/domestic-stock/v1/quotations/chk-holiday", "FHKST03030100", false},
		{http.MethodGet, "/uapi/domestic-stock/v1/quotations/inquire-price", "FHKST01010100", false},
	} {
		if got := allowedCalendar(fixture.method, fixture.path, fixture.trID); got != fixture.allowed {
			t.Fatalf("allowedCalendar(%s,%s,%s)=%v want=%v", fixture.method, fixture.path, fixture.trID, got, fixture.allowed)
		}
	}
}

func TestPortfolioReadAllowlistIsExactThreeGETTuples(t *testing.T) {
	t.Parallel()
	for _, fixture := range []struct {
		method, path, trID string
		allowed            bool
	}{
		{http.MethodGet, "/uapi/domestic-stock/v1/trading/inquire-balance", "TTTC8434R", true},
		{http.MethodGet, "/uapi/overseas-stock/v1/trading/inquire-balance", "TTTS3012R", true},
		{http.MethodGet, "/uapi/overseas-stock/v1/trading/inquire-present-balance", "CTRP6504R", true},
		{http.MethodPost, "/uapi/domestic-stock/v1/trading/inquire-balance", "TTTC8434R", false},
		{http.MethodGet, "/uapi/domestic-stock/v1/trading/inquire-balance", "TTTS3012R", false},
		{http.MethodGet, "/uapi/domestic-stock/v1/quotations/inquire-price", "FHKST01010100", false},
	} {
		if got := allowedPortfolioRead(fixture.method, fixture.path, fixture.trID); got != fixture.allowed {
			t.Fatalf("allowedPortfolioRead(%s,%s,%s)=%v want=%v", fixture.method, fixture.path, fixture.trID, got, fixture.allowed)
		}
	}
}

func TestPortfolioReadOriginCannotUseManualOrOrderTuple(t *testing.T) {
	requests := 0
	server := httptest.NewServer(http.HandlerFunc(func(http.ResponseWriter, *http.Request) {
		requests++
	}))
	defer server.Close()
	manager := auth.NewManager(&config.Config{MyApp: "app", MySec: "secret", ProdUrl: server.URL})
	client := NewClient(manager)
	_, _, err := client.CallWithHeaders(
		auth.WithKISOrigin(context.Background(), "portfolio_read"),
		"portfolio-page", "prod", http.MethodPost,
		"/uapi/domestic-stock/v1/trading/order-cash", "TTTC0802U", nil, nil, nil,
	)
	if err == nil {
		t.Fatal("portfolio_read order tuple must fail closed")
	}
	if requests != 0 {
		t.Fatalf("rejected portfolio tuple reached network: %d", requests)
	}
}

func TestIngestionOriginAndExactBondTupleReachNetwork(t *testing.T) {
	t.Parallel()

	requests := 0
	expiresAt := time.Now().In(time.FixedZone("KST", 9*60*60)).Add(2 * time.Hour).Format("2006-01-02 15:04:05")
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		requests++
		switch r.URL.Path {
		case "/oauth2/tokenP":
			_, _ = w.Write([]byte(`{"access_token":"TOK","access_token_token_expired":"` + expiresAt + `"}`))
		case "/uapi/domestic-bond/v1/quotations/inquire-daily-itemchartprice":
			if got := r.Header.Get("tr_id"); got != "FHKBJ773701C0" {
				t.Fatalf("tr_id = %q", got)
			}
			_, _ = w.Write([]byte(`{"rt_cd":"0","output2":[]}`))
		default:
			t.Fatalf("unexpected path: %s", r.URL.Path)
		}
	}))
	defer server.Close()

	manager := auth.NewManager(&config.Config{MyApp: "app", MySec: "secret", ProdUrl: server.URL})
	client := NewClient(manager)
	_, _, err := client.CallWithHeaders(
		auth.WithKISOrigin(context.Background(), "ingestion"),
		"alice", "prod", http.MethodGet,
		"/uapi/domestic-bond/v1/quotations/inquire-daily-itemchartprice",
		"FHKBJ773701C0", nil, nil, nil,
	)
	if err != nil {
		t.Fatalf("exact ingestion tuple: %v", err)
	}
	if requests != 2 {
		t.Fatalf("token+bond requests = %d, want 2", requests)
	}
}

func TestWrongIngestionTupleIsRejectedBeforeNetwork(t *testing.T) {
	requests := 0
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		requests++
		w.WriteHeader(http.StatusOK)
	}))
	defer server.Close()
	manager := auth.NewManager(&config.Config{MyApp: "app", MySec: "secret", ProdUrl: server.URL})
	client := NewClient(manager)
	_, _, err := client.CallWithHeaders(
		auth.WithKISOrigin(context.Background(), "ingestion"),
		"alice", "prod", http.MethodGet, "/uapi/domestic-stock/v1/quotations/inquire-price", "FHKBJ773701C0", nil, nil, nil,
	)
	if err == nil {
		t.Fatal("wrong ingestion tuple must fail closed")
	}
	if requests != 0 {
		t.Fatalf("wrong ingestion tuple reached network: %d", requests)
	}
}

func TestNonIngestionAutomaticOriginCannotUseBondTuple(t *testing.T) {
	t.Parallel()

	requests := 0
	server := httptest.NewServer(http.HandlerFunc(func(http.ResponseWriter, *http.Request) {
		requests++
	}))
	defer server.Close()
	manager := auth.NewManager(&config.Config{MyApp: "app", MySec: "secret", ProdUrl: server.URL})
	client := NewClient(manager)
	_, _, err := client.CallWithHeaders(
		auth.WithKISOrigin(context.Background(), "market_data"),
		"alice", "prod", http.MethodGet,
		"/uapi/domestic-bond/v1/quotations/inquire-daily-itemchartprice",
		"FHKBJ773701C0", nil, nil, nil,
	)
	if err == nil {
		t.Fatal("market_data origin must not use the ingestion bond tuple")
	}
	if requests != 0 {
		t.Fatalf("wrong origin reached network: %d", requests)
	}
}

func TestShouldRetryExpiredToken(t *testing.T) {
	t.Parallel()

	if !shouldRetryExpiredToken(1, []byte(`{"msg_cd":"EGW00123"}`)) {
		t.Fatal("expected EGW00123 to trigger retry")
	}
	if shouldRetryExpiredToken(4, []byte(`{"msg_cd":"EGW00123"}`)) {
		t.Fatal("did not expect retry after refresh budget is exhausted")
	}
	if shouldRetryExpiredToken(1, []byte(`{"msg_cd":"MCA00000"}`)) {
		t.Fatal("did not expect success msg_cd to trigger retry")
	}
}

func TestKISBusinessResponseRequiresProviderCodeAndJSONSchema(t *testing.T) {
	t.Parallel()
	for name, body := range map[string][]byte{
		"invalid json":  []byte(`not-json`),
		"array":         []byte(`[]`),
		"missing rt_cd": []byte(`{"output":{}}`),
		"wrong type":    []byte(`{"rt_cd":0}`),
		"broker error":  []byte(`{"rt_cd":"1","msg_cd":"E","msg1":"failed"}`),
	} {
		t.Run(name, func(t *testing.T) {
			if err := validateKISBusinessResponse(body); err == nil {
				t.Fatalf("response unexpectedly accepted: %s", body)
			}
		})
	}
	if err := validateKISBusinessResponse([]byte(`{"rt_cd":"0","output":{}}`)); err != nil {
		t.Fatalf("valid response rejected: %v", err)
	}
}

func TestN7BIngestionTupleRemainsGetOnly(t *testing.T) {
	const path = "/uapi/overseas-price/v1/quotations/dailyprice"
	if allowedIngestion(http.MethodGet, path, "HHDFS76240000") {
		t.Fatal("retired US ingestion tuple admitted")
	}
	for _, method := range []string{http.MethodPost, http.MethodPut, http.MethodDelete} {
		if allowedIngestion(method, path, "HHDFS76240000") {
			t.Fatalf("non-read admitted: %s", method)
		}
	}
	if allowedIngestion(http.MethodGet, path, "TTTT1002U") || allowedIngestion(http.MethodGet, path+"/order", "HHDFS76240000") {
		t.Fatal("cross tuple admitted")
	}
}
