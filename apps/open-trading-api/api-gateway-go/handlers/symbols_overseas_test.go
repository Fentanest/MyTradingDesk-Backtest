package handlers

import (
	"context"
	"encoding/json"
	"fmt"
	"net/http"
	"net/http/httptest"
	"net/url"
	"testing"
	"time"

	"github.com/gofiber/fiber/v2"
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
