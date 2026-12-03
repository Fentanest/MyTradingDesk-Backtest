package handlers

import (
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"net/http"
	"net/http/httptest"
	"net/url"
	"os"
	"path/filepath"
	"strings"
	"sync/atomic"
	"testing"
	"time"

	"github.com/gofiber/fiber/v2"
	"github.com/koreainvestment/open-trading-api/api-gateway-go/config"
	"github.com/koreainvestment/open-trading-api/api-gateway-go/ls"
)

type fakeLSOverseasSymbolClient struct {
	tickerCalls int
	masterCalls int
}

func (f *fakeLSOverseasSymbolClient) Call(
	ctx context.Context,
	profile string,
	resourceURL string,
	trCD string,
	body map[string]any,
) ([]byte, map[string]any, error) {
	f.tickerCalls++
	payload := map[string]any{
		"rsp_cd":  "00000",
		"rsp_msg": "조회완료",
		"g3104OutBlock": map[string]any{
			"keysymbol":     "82TSLA",
			"exchcd":        "82",
			"exchange":      "NAS",
			"exchange_name": "NASDAQ",
			"symbol":        "TSLA",
			"korname":       "테슬라",
			"engname":       "TESLA INC",
			"currency":      "USD",
		},
	}
	raw, _ := json.Marshal(payload)
	return raw, payload, nil
}

func (f *fakeLSOverseasSymbolClient) CallWithContinuation(
	ctx context.Context,
	profile string,
	resourceURL string,
	trCD string,
	body map[string]any,
	continuationKey string,
) ([]byte, map[string]any, error) {
	f.masterCalls++
	payload := map[string]any{
		"rsp_cd":  "00000",
		"rsp_msg": "조회완료",
		"g3190OutBlock": map[string]any{
			"delaygb":   "R",
			"natcode":   "US",
			"exgubun":   "2",
			"cts_value": "",
			"rec_count": 2,
		},
		"g3190OutBlock1": []any{
			map[string]any{
				"keysymbol": "82TSLA",
				"natcode":   "US",
				"exchcd":    "82",
				"symbol":    "TSLA",
				"korname":   "테슬라",
				"engname":   "TESLA INC",
				"currency":  "USD",
			},
			map[string]any{
				"keysymbol": "82MSFT",
				"natcode":   "US",
				"exchcd":    "82",
				"symbol":    "MSFT",
				"korname":   "마이크로소프트",
				"engname":   "MICROSOFT CORP",
				"currency":  "USD",
			},
		},
	}
	raw, _ := json.Marshal(payload)
	return raw, payload, nil
}

func TestLSOverseasSymbolSearchUsesLSMasterAndTickerProbe(t *testing.T) {
	client := &fakeLSOverseasSymbolClient{}
	store := &lsOverseasSymbolStore{root: t.TempDir(), client: client}
	rows, err := store.fetch(context.Background(), "prod", "US", "2")
	if err != nil || len(rows) != 2 || rows[0].Symbol != "TSLA" {
		t.Fatalf("fixture master=%+v err=%v", rows, err)
	}
	// Simulate a ticker omitted by g3190; it must come from g3104.
	store.storeMemory("US:2", rows[1:], time.Now())
	app := fiber.New()
	app.Get("/api/symbols/overseas/search", lsOverseasSymbolSearchHandler(store))

	req := httptest.NewRequest(http.MethodGet, "/api/symbols/overseas/search?q=TSLA&exchange=nasdaq&limit=5", nil)
	resp, err := app.Test(req, -1)
	if err != nil {
		t.Fatalf("request failed: %v", err)
	}
	defer resp.Body.Close()
	if resp.StatusCode != http.StatusOK {
		t.Fatalf("unexpected status: %d", resp.StatusCode)
	}

	var payload map[string]any
	if err := json.NewDecoder(resp.Body).Decode(&payload); err != nil {
		t.Fatalf("decode response: %v", err)
	}
	if payload["source"] != "ls" {
		t.Fatalf("source = %v, want ls", payload["source"])
	}
	items, ok := payload["items"].([]any)
	if !ok || len(items) == 0 {
		t.Fatalf("items missing: %#v", payload["items"])
	}
	first, ok := items[0].(map[string]any)
	if !ok {
		t.Fatalf("first item type = %T", items[0])
	}
	if first["symbol"] != "TSLA" || first["exchange"] != "NAS" {
		t.Fatalf("first item = %#v", first)
	}
	if client.tickerCalls == 0 || client.masterCalls == 0 {
		t.Fatalf("expected ticker and master LS calls, got ticker=%d master=%d", client.tickerCalls, client.masterCalls)
	}
}

type fakeLSOverseasBlankVerifiedTickerClient struct{}

func (f *fakeLSOverseasBlankVerifiedTickerClient) Call(
	ctx context.Context,
	profile string,
	resourceURL string,
	trCD string,
	body map[string]any,
) ([]byte, map[string]any, error) {
	symbol := ""
	if block, ok := body["g3104InBlock"].(map[string]any); ok {
		symbol, _ = block["symbol"].(string)
	}
	payload := map[string]any{
		"rsp_cd":  "",
		"rsp_msg": "",
	}
	switch symbol {
	case "IBM", "SPCX":
	default:
		payload["rsp_cd"] = "00000"
		payload["rsp_msg"] = "[g3104] 해당종목이 없습니다."
	}
	raw, _ := json.Marshal(payload)
	return raw, payload, nil
}

func (f *fakeLSOverseasBlankVerifiedTickerClient) CallWithContinuation(
	ctx context.Context,
	profile string,
	resourceURL string,
	trCD string,
	body map[string]any,
	continuationKey string,
) ([]byte, map[string]any, error) {
	payload := map[string]any{
		"rsp_cd":         "",
		"rsp_msg":        "",
		"g3190OutBlock1": []any{},
		"g3190OutBlock":  map[string]any{"cts_value": ""},
	}
	raw, _ := json.Marshal(payload)
	return raw, payload, nil
}

func TestLSOverseasSymbolSearchKeepsBlankVerifiedTicker(t *testing.T) {
	app := fiber.New()
	store := &lsOverseasSymbolStore{root: t.TempDir(), client: &fakeLSOverseasBlankVerifiedTickerClient{}}
	store.storeMemory("US:0", nil, time.Now())
	app.Get("/api/symbols/overseas/search", lsOverseasSymbolSearchHandler(store))

	req := httptest.NewRequest(http.MethodGet, "/api/symbols/overseas/search?q=IBM&exchange=nyse&limit=5", nil)
	resp, err := app.Test(req, -1)
	if err != nil {
		t.Fatalf("request failed: %v", err)
	}
	defer resp.Body.Close()
	if resp.StatusCode != http.StatusOK {
		t.Fatalf("unexpected status: %d", resp.StatusCode)
	}

	var payload map[string]any
	if err := json.NewDecoder(resp.Body).Decode(&payload); err != nil {
		t.Fatalf("decode response: %v", err)
	}
	if payload["partial"] != true || payload["master_fetched_at"] == nil {
		t.Fatalf("blank g3104 reply must leave the search unconfirmed: %+v", payload)
	}
	items, ok := payload["items"].([]any)
	if !ok || len(items) == 0 {
		t.Fatalf("items missing: %#v", payload["items"])
	}
	first, ok := items[0].(map[string]any)
	if !ok {
		t.Fatalf("first item type = %T", items[0])
	}
	if first["symbol"] != "IBM" || first["exchange"] != "NYS" || first["exchange_name"] != "NYSE" || first["english_name"] != "International Business Machines Corp" {
		t.Fatalf("first item = %#v", first)
	}
}

func TestLSOverseasSymbolSearchFindsAssistCatalogByNameAndAlias(t *testing.T) {
	app := fiber.New()
	store := &lsOverseasSymbolStore{root: t.TempDir(), client: &fakeLSOverseasBlankVerifiedTickerClient{}}
	store.storeMemory("US:0", nil, time.Now())
	app.Get("/api/symbols/overseas/search", lsOverseasSymbolSearchHandler(store))

	for _, query := range []string{"SpaceX", "space", "스페이스"} {
		req := httptest.NewRequest(http.MethodGet, "/api/symbols/overseas/search?q="+url.QueryEscape(query)+"&exchange=all&limit=5", nil)
		resp, err := app.Test(req, -1)
		if err != nil {
			t.Fatalf("request failed for %q: %v", query, err)
		}
		var payload map[string]any
		if err := json.NewDecoder(resp.Body).Decode(&payload); err != nil {
			resp.Body.Close()
			t.Fatalf("decode response for %q: %v", query, err)
		}
		resp.Body.Close()
		items, ok := payload["items"].([]any)
		if !ok || len(items) == 0 {
			t.Fatalf("items missing for %q: %#v", query, payload["items"])
		}
		first, ok := items[0].(map[string]any)
		if !ok {
			t.Fatalf("first item type for %q = %T", query, items[0])
		}
		if first["symbol"] != "SPCX" || first["name"] != "스페이스X" || first["exchange"] != "NAS" {
			t.Fatalf("first item for %q = %#v", query, first)
		}
	}

	for _, query := range []string{"SanDisk", "sandisk", "샌디스크"} {
		req := httptest.NewRequest(http.MethodGet, "/api/symbols/overseas/search?q="+url.QueryEscape(query)+"&exchange=all&limit=5", nil)
		resp, err := app.Test(req, -1)
		if err != nil {
			t.Fatalf("request failed for %q: %v", query, err)
		}
		var payload map[string]any
		if err := json.NewDecoder(resp.Body).Decode(&payload); err != nil {
			resp.Body.Close()
			t.Fatalf("decode response for %q: %v", query, err)
		}
		resp.Body.Close()
		items, ok := payload["items"].([]any)
		if !ok || len(items) == 0 {
			t.Fatalf("items missing for %q: %#v", query, payload["items"])
		}
		first, ok := items[0].(map[string]any)
		if !ok {
			t.Fatalf("first item type for %q = %T", query, items[0])
		}
		if first["symbol"] != "SNDK" || first["name"] != "샌디스크" || first["exchange"] != "NAS" {
			t.Fatalf("first item for %q = %#v", query, first)
		}
	}
}

type fakeLSOverseasArcaProbeClient struct {
	fakeLSOverseasSymbolClient
}

func (f *fakeLSOverseasArcaProbeClient) Call(ctx context.Context, profile, resourceURL, trCD string, body map[string]any) ([]byte, map[string]any, error) {
	block, _ := body["g3104InBlock"].(map[string]any)
	payload := map[string]any{"rsp_cd": "00000", "rsp_msg": "해당자료가 없습니다."}
	if block["keysymbol"] == "81SPY" {
		payload = map[string]any{"rsp_cd": "00000", "rsp_msg": "조회완료", "g3104OutBlock": map[string]any{
			"keysymbol": "81SPY", "exchcd": "81", "exchange_name": "아멕스", "symbol": "SPY", "engname": "STATE STREET SPDR S&P 500 ETF",
		}}
	}
	raw, _ := json.Marshal(payload)
	return raw, payload, nil
}

// Supplemental, master and probe rows obey the requested listing venue.
func TestLSOverseasSearchSupplementalRowsObeyExchangeFilter(t *testing.T) {
	store := &lsOverseasSymbolStore{root: t.TempDir(), client: &fakeLSOverseasArcaProbeClient{}}
	store.storeMemory("US:0", []lsOverseasSymbol{
		{Symbol: "F1NY", Exchange: "NYS", EnglishName: "F1 fixture"},
		{Symbol: "F1AM", Exchange: "AMS", EnglishName: "F1 fixture"},
	}, time.Now())
	app := fiber.New()
	app.Get("/search", lsOverseasSymbolSearchHandler(store))
	exchanges := func(query, exchange, venue string) map[string]string {
		t.Helper()
		resp, err := app.Test(httptest.NewRequest(http.MethodGet, "/search?q="+url.QueryEscape(query)+"&exchange="+exchange+"&limit=50", nil), -1)
		if err != nil {
			t.Fatal(err)
		}
		defer resp.Body.Close()
		var body struct {
			Items []struct{ Symbol, Exchange string } `json:"items"`
		}
		if err := json.NewDecoder(resp.Body).Decode(&body); err != nil || resp.StatusCode != http.StatusOK {
			t.Fatalf("%s/%s status=%d err=%v", query, exchange, resp.StatusCode, err)
		}
		out := map[string]string{}
		for _, item := range body.Items {
			if venue != "" && item.Exchange != venue {
				t.Fatalf("q=%s exchange=%s leaked %s on %s", query, exchange, item.Symbol, item.Exchange)
			}
			out[item.Symbol] = item.Exchange
		}
		return out
	}
	for _, tc := range []struct{ query, exchange, symbol, want, venue string }{
		{"KO", "nasdaq", "KO", "", "NAS"},
		{"SPY", "nasdaq", "SPY", "", "NAS"},
		{"애플", "nyse", "AAPL", "", "NYS"},
		{"KO", "all", "KO", "NYS", ""},
		{"SPY", "nyse", "SPY", "", "NYS"},
		{"SPY", "amex", "SPY", "AMS", "AMS"},
		{"SPY", "81", "SPY", "AMS", ""},
		{"KO", "amex", "KO", "", "AMS"},
		{"KO", "nyse", "KO", "NYS", "NYS"},
		{"애플", "nasdaq", "AAPL", "NAS", "NAS"},
		{"F1 fixture", "nyse", "F1NY", "NYS", "NYS"},
		{"F1 fixture", "amex", "F1AM", "AMS", "AMS"},
	} {
		got := exchanges(tc.query, tc.exchange, tc.venue)
		if got[tc.symbol] != tc.want {
			t.Fatalf("q=%s exchange=%s %s=%q want %q (all=%v)", tc.query, tc.exchange, tc.symbol, got[tc.symbol], tc.want, got)
		}
	}
}

type pagedLSSymbolClient struct {
	fakeLSOverseasBlankVerifiedTickerClient
	groups     []string
	incomplete bool
}

func (f *pagedLSSymbolClient) CallWithContinuation(_ context.Context, _, _, _ string, body map[string]any, cursor string) ([]byte, map[string]any, error) {
	group := body["g3190InBlock"].(map[string]any)["exgubun"].(string)
	if group != "2" && group != "1" {
		return nil, nil, fmt.Errorf("unexpected LS group %s", group)
	}
	f.groups = append(f.groups, group)
	page := len(f.groups)
	next := fmt.Sprint(page)
	cont := "Y"
	if !f.incomplete && (page >= 11 || group == "1") {
		cont, next = "N", "1"
	}
	return nil, map[string]any{
		"_ls_transport":  map[string]any{"tr_cont": cont},
		"g3190OutBlock":  map[string]any{"cts_value": next},
		"g3190OutBlock1": []any{map[string]any{"symbol": fmt.Sprintf("P%d", page)}},
	}, nil
}

func TestLSOverseasSymbolFetchRequiresCompleteMaster(t *testing.T) {
	client := &pagedLSSymbolClient{}
	store := &lsOverseasSymbolStore{client: client}
	rows, err := store.fetch(context.Background(), "prod", "US", "0")
	if err != nil || len(rows) != 12 || len(client.groups) != 12 || client.groups[10] != "2" || client.groups[11] != "1" {
		t.Fatalf("rows=%d LS groups=%v err=%v", len(rows), client.groups, err)
	}
	client.groups, client.incomplete = nil, true
	rows, err = store.fetch(context.Background(), "prod", "US", "2")
	if err == nil || rows != nil || len(client.groups) != lsOverseasMaxPages {
		t.Fatalf("incomplete master accepted: rows=%d pages=%d err=%v", len(rows), len(client.groups), err)
	}
}

type blockedLSSymbolProbe struct {
	fakeLSOverseasBlankVerifiedTickerClient
	release chan struct{}
}

func (f *blockedLSSymbolProbe) Call(context.Context, string, string, string, map[string]any) ([]byte, map[string]any, error) {
	<-f.release
	return nil, nil, fmt.Errorf("fixture probe unavailable")
}

func TestLSOverseasSymbolSearchReturnsStaleMasterWhileProbePending(t *testing.T) {
	client := &blockedLSSymbolProbe{release: make(chan struct{})}
	defer close(client.release)
	store := &lsOverseasSymbolStore{root: t.TempDir(), client: client}
	now := time.Now().UTC()
	fetchedAt := now.Add(-2 * lsOverseasSymbolCacheTTL)
	if err := store.storeDisk("US", "1", []lsOverseasSymbol{{Symbol: "F1RESULT", Exchange: "NYS"}}, fetchedAt); err != nil {
		t.Fatal(err)
	}
	// A refresh recently failed; keep serving its previous snapshot.
	store.refresh = map[string]lsOverseasSymbolRefresh{
		"US:1": {retryAt: now.Add(time.Minute), err: fmt.Errorf("fixture refresh unavailable")},
	}
	app := fiber.New()
	app.Get("/search", lsOverseasSymbolSearchHandler(store))
	res, err := app.Test(httptest.NewRequest(http.MethodGet, "/search?q=F1&exchange=nyse", nil), 2000)
	if err != nil {
		t.Fatal(err)
	}
	defer res.Body.Close()
	var body struct {
		Partial   bool                    `json:"partial"`
		Stale     bool                    `json:"stale"`
		FetchedAt string                  `json:"master_fetched_at"`
		Items     []struct{ Code string } `json:"items"`
	}
	if err := json.NewDecoder(res.Body).Decode(&body); err != nil {
		t.Fatal(err)
	}
	if res.StatusCode != 200 || !body.Partial || !body.Stale || body.FetchedAt != fetchedAt.Format(time.RFC3339) ||
		len(body.Items) != 1 || body.Items[0].Code != "F1RESULT" {
		t.Fatalf("status=%d body=%+v", res.StatusCode, body)
	}
}

const lsG3104MissingFixture = `{"rsp_cd":"00000","rsp_msg":"[g3104] 해당종목이 없습니다."}`

func TestLSOverseasG3104SearchThroughCoordinator(t *testing.T) {
	const missingWithBlock = `{"rsp_cd":"00000","rsp_msg":"[g3104] 해당종목이 없습니다.","g3104OutBlock":`
	const listing = `{"rsp_cd":"00000","rsp_msg":"조회가 완료되었습니다.","g3104OutBlock":`
	const netListing = listing + `{"symbol":" net ","exchname":"NYSE"}}`
	for _, tc := range []struct {
		name             string
		query            string
		exchange         string
		payload81        string
		upstreamStatus82 int
		upstreamStatus   int
		httpStatus       int
		masterLoading    bool
		masterFailed     bool
		wantBadGateway   bool
		partial          bool
		calls81          int32
		wantSymbol       string
		wantVenue        string
		warning          string
	}{
		{name: "both missing", calls81: 1},
		{name: "NYSE missing", exchange: "nyse", calls81: 1},
		{name: "null block", payload81: missingWithBlock + `null}`, calls81: 1},
		{name: "empty block", payload81: missingWithBlock + `{}}`, calls81: 1},
		{name: "NYSE listing", query: "NET", payload81: netListing, calls81: 1, wantSymbol: "NET", wantVenue: "NYS"},
		{name: "NYSE listing with NASDAQ failure", query: "NET", upstreamStatus82: 502, payload81: netListing, calls81: 1, wantSymbol: "NET", wantVenue: "NYS"},
		{name: "IGW40011", payload81: `{"rsp_cd":"IGW40011","rsp_msg":"[g3104] 해당종목이 없습니다."}`, partial: true, calls81: 2},
		{name: "empty message", payload81: `{"rsp_cd":"00000","rsp_msg":""}`, partial: true, calls81: 2},
		{name: "completed message", payload81: `{"rsp_cd":"00000","rsp_msg":"조회가 완료되었습니다."}`, partial: true, calls81: 2},
		{name: "temporary error message", payload81: `{"rsp_cd":"00000","rsp_msg":"[g3104] 일시 오류"}`, partial: true, calls81: 2},
		{name: "00136", payload81: `{"rsp_cd":"00136","rsp_msg":"[g3104] 해당종목이 없습니다."}`, partial: true, calls81: 2},
		{name: "99999", payload81: `{"rsp_cd":"99999","rsp_msg":"[g3104] 해당종목이 없습니다."}`, partial: true, calls81: 2},
		{name: "upstream 201", upstreamStatus: 201, partial: true, calls81: 2},
		{name: "listing status 201", upstreamStatus: 201, payload81: listing + `{"symbol":"ZZZZZ9","exchname":"NYSE"}}`, partial: true, calls81: 2},
		{name: "listing mismatched symbol", payload81: listing + `{"symbol":"IBM","exchname":"NYSE"}}`, partial: true, calls81: 2},
		{name: "listing numeric symbol", query: "42", payload81: listing + `{"symbol":42,"exchname":"NYSE"}}`, partial: true, calls81: 2},
		{name: "upstream 500", upstreamStatus: 500, partial: true, calls81: 2},
		{name: "upstream 502", upstreamStatus: 502, partial: true, calls81: 2},
		{name: "coordinator HTTP error", httpStatus: 429, partial: true, calls81: 2},
		{name: "blank symbol in populated block", payload81: missingWithBlock + `{"symbol":"","exchname":"NYSE"}}`, partial: true, calls81: 2},
		{name: "malformed block", payload81: missingWithBlock + `[{"symbol":"NET"}]}`, partial: true, calls81: 2},
		{name: "listing with unconfirmed venue", payload81: missingWithBlock + `{"symbol":"ZZZZZ9","exchname":""}}`, partial: true, calls81: 1, wantSymbol: "ZZZZZ9", warning: "거래소 미확인 1건 — 티커로 검색하면 거래소를 확인합니다"},
		{name: "master loading", masterLoading: true, partial: true, calls81: 1, warning: "ls overseas symbol master loading"},
		{name: "master failed with empty results", masterFailed: true, wantBadGateway: true, calls81: 1},
		{name: "master failed with listing", query: "NET", payload81: netListing, masterFailed: true, partial: true, calls81: 1, wantSymbol: "NET", wantVenue: "NYS", warning: "fixture master unavailable"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			query := firstNonEmptyString(tc.query, "ZZZZZ9")
			exchange := firstNonEmptyString(tc.exchange, "all")
			var calls82, calls81 atomic.Int32
			server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
				var req struct {
					RequestID string                       `json:"request_id"`
					TR        string                       `json:"tr"`
					Body      map[string]map[string]string `json:"body"`
				}
				if err := json.NewDecoder(r.Body).Decode(&req); err != nil {
					t.Error(err)
					w.WriteHeader(http.StatusBadRequest)
					return
				}
				block := req.Body["g3104InBlock"]
				exchcd := block["exchcd"]
				if r.Method != http.MethodPost || r.URL.Path != "/v2/execute" || req.TR != "g3104" ||
					(exchcd != "82" && exchcd != "81") || block["symbol"] != query ||
					block["keysymbol"] != exchcd+query || block["delaygb"] != "R" {
					t.Errorf("unexpected LS request: %s %s %+v", r.Method, r.URL.Path, req)
					w.WriteHeader(http.StatusBadRequest)
					return
				}
				payload, status := lsG3104MissingFixture, http.StatusOK
				if exchcd == "82" {
					calls82.Add(1)
					if tc.upstreamStatus82 != 0 {
						status = tc.upstreamStatus82
					}
				} else {
					calls81.Add(1)
					payload = firstNonEmptyString(tc.payload81, lsG3104MissingFixture)
					if tc.upstreamStatus != 0 {
						status = tc.upstreamStatus
					}
					if tc.httpStatus != 0 {
						w.WriteHeader(tc.httpStatus)
						_, _ = w.Write([]byte(payload))
						return
					}
				}
				if err := json.NewEncoder(w).Encode(map[string]any{
					"request_id": req.RequestID, "tr": req.TR, "status": status,
					"result": "success", "attempts": 1, "payload": json.RawMessage(payload),
				}); err != nil {
					t.Error(err)
				}
			}))
			t.Cleanup(server.Close)
			secret := filepath.Join(t.TempDir(), "caller-secret")
			if err := os.WriteFile(secret, []byte(strings.Repeat("s", 32)), 0600); err != nil {
				t.Fatal(err)
			}
			t.Setenv("LS_COORDINATOR_URL", server.URL)
			t.Setenv("LS_COORDINATOR_AUTH_SECRET_FILE", secret)
			client := ls.NewClient(&config.Config{})
			store := &lsOverseasSymbolStore{root: t.TempDir(), client: client}
			now := time.Now()
			switch {
			case tc.masterLoading:
				store.refresh = map[string]lsOverseasSymbolRefresh{"US:0": {loading: true}}
			case tc.masterFailed:
				store.refresh = map[string]lsOverseasSymbolRefresh{"US:0": {
					err: errors.New("fixture master unavailable"), retryAt: now.Add(time.Minute),
				}}
			default:
				store.storeMemory("US:0", []lsOverseasSymbol{{Symbol: "TSLA", Exchange: "NAS"}}, now)
			}

			if tc.name == "both missing" {
				body := map[string]any{"g3104InBlock": map[string]string{
					"exchcd": "82", "symbol": query, "keysymbol": "82" + query, "delaygb": "R",
				}}
				_, raw, err := client.Call(context.Background(), "prod", "/overseas-stock/market-data", "g3104", body)
				if err == nil || err.Error() != "ls response schema: expected g3104 OutBlock is missing" ||
					asString(raw["rsp_msg"]) != "[g3104] 해당종목이 없습니다." ||
					asString(asMap(raw["_ls_transport"])["http_status"]) != "200" {
					t.Fatalf("shared client raw=%v err=%v", raw, err)
				}
				if _, err := store.probeTicker(context.Background(), "prod", "82", query); !errors.Is(err, errLSOverseasSymbolNotFound) {
					t.Fatalf("probeTicker error = %v, want confirmed miss", err)
				}
				calls82.Store(0)
			}

			app := fiber.New()
			app.Get("/search", lsOverseasSymbolSearchHandler(store))
			search := func() {
				t.Helper()
				resp, err := app.Test(httptest.NewRequest(http.MethodGet, "/search?q="+query+"&exchange="+exchange, nil), -1)
				if err != nil {
					t.Fatal(err)
				}
				defer resp.Body.Close()
				var result struct {
					Partial *bool
					Warning string
					Message string
					Items   []struct{ Symbol, Exchange string }
				}
				if err := json.NewDecoder(resp.Body).Decode(&result); err != nil {
					t.Fatal(err)
				}
				if tc.wantBadGateway {
					if resp.StatusCode != http.StatusBadGateway || result.Message != "미국 주식 종목 목록을 불러오지 못했습니다. 잠시 후 다시 시도해 주세요." ||
						result.Items != nil || result.Partial != nil {
						t.Fatalf("status=%d result=%+v, want master failure envelope (502)", resp.StatusCode, result)
					}
					return
				}
				if resp.StatusCode != http.StatusOK || (tc.partial && (result.Partial == nil || !*result.Partial)) ||
					(!tc.partial && result.Partial != nil) || result.Warning != tc.warning {
					t.Fatalf("status=%d result=%+v want partial=%v warning=%q", resp.StatusCode, result, tc.partial, tc.warning)
				}
				if tc.wantSymbol == "" {
					if result.Items == nil || len(result.Items) != 0 {
						t.Fatalf("items=%+v, want empty array", result.Items)
					}
					return
				}
				if len(result.Items) == 0 || result.Items[0].Symbol != tc.wantSymbol || result.Items[0].Exchange != tc.wantVenue {
					t.Fatalf("items=%+v, want first match %s (%s)", result.Items, tc.wantSymbol, tc.wantVenue)
				}
				if tc.wantSymbol == "NET" {
					// The exact ticker ranks ahead of the existing Netflix name match.
					if len(result.Items) != 2 || result.Items[1].Symbol != "NFLX" || result.Items[1].Exchange != "NAS" {
						t.Fatalf("items=%+v, want NET followed by the NFLX assist match", result.Items)
					}
				} else if len(result.Items) != 1 {
					t.Fatalf("unexpected additional items: %+v", result.Items)
				}
			}
			search()
			search()
			var want82 int32 = 1
			if exchange == "nyse" {
				want82 = 0
			} else if tc.upstreamStatus82 != 0 {
				want82 = 2
			}
			if calls82.Load() != want82 || calls81.Load() != tc.calls81 {
				t.Fatalf("calls after two searches: 82=%d 81=%d, want %d/%d", calls82.Load(), calls81.Load(), want82, tc.calls81)
			}
			if tc.name == "both missing" {
				store.mu.Lock()
				store.probes["82"+query].at = now.Add(-lsOverseasProbeTTL)
				store.mu.Unlock()
				search()
				if calls82.Load() != 2 || calls81.Load() != 1 {
					t.Fatalf("calls after 82 expiry: 82=%d 81=%d, want 2/1", calls82.Load(), calls81.Load())
				}
			}
		})
	}
}

type lsG3104FixtureClient struct {
	fakeLSOverseasSymbolClient
	raw map[string]any
	err error
}

func (f *lsG3104FixtureClient) Call(context.Context, string, string, string, map[string]any) ([]byte, map[string]any, error) {
	return nil, f.raw, f.err
}

func TestLSOverseasG3104ProbeRejectsTransportFailures(t *testing.T) {
	for _, tc := range []struct {
		name      string
		err       error
		transport map[string]any
		nilRaw    bool
		wantMiss  bool
	}{
		{name: "no transport metadata", wantMiss: true},
		{name: "missing block schema error", err: errors.New("ls response schema: expected g3104 OutBlock is missing"), wantMiss: true},
		{name: "nil raw", nilRaw: true},
		{name: "network error", err: errors.New("connection refused")},
		{name: "HTTP error with raw", err: errors.New("ls request failed: status=500")},
		{name: "timeout with raw", err: context.DeadlineExceeded},
		{name: "canceled with HTTP 200 metadata", err: context.Canceled, transport: map[string]any{"http_status": 200}},
		{name: "HTTP status missing", transport: map[string]any{}},
		{name: "HTTP status fractional", transport: map[string]any{"http_status": 200.5}},
	} {
		t.Run(tc.name, func(t *testing.T) {
			client := &lsG3104FixtureClient{err: tc.err}
			if !tc.nilRaw {
				client.raw = map[string]any{"rsp_cd": " 00000 ", "rsp_msg": " [g3104] 해당종목이 없습니다.\n"}
			}
			if tc.transport != nil {
				client.raw["_ls_transport"] = tc.transport
			}
			store := &lsOverseasSymbolStore{client: client}
			_, err := store.probeTicker(context.Background(), "prod", "81", "ZZZZZ9")
			if err == nil || errors.Is(err, errLSOverseasSymbolNotFound) != tc.wantMiss {
				t.Fatalf("error = %v, want confirmed miss=%v", err, tc.wantMiss)
			}
			if tc.err != nil && !tc.wantMiss && !errors.Is(err, tc.err) {
				t.Fatalf("error = %v, want preserved %v", err, tc.err)
			}
		})
	}
}
