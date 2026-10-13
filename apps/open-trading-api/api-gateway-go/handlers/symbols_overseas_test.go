package handlers

import (
	"context"
	"encoding/json"
	"net/http"
	"net/http/httptest"
	"net/url"
	"testing"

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
	app := fiber.New()
	app.Get("/api/symbols/overseas/search", lsOverseasSymbolSearchHandler(&lsOverseasSymbolStore{
		root:   t.TempDir(),
		client: client,
	}))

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
	app.Get("/api/symbols/overseas/search", lsOverseasSymbolSearchHandler(&lsOverseasSymbolStore{
		root:   t.TempDir(),
		client: &fakeLSOverseasBlankVerifiedTickerClient{},
	}))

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
	app.Get("/api/symbols/overseas/search", lsOverseasSymbolSearchHandler(&lsOverseasSymbolStore{
		root:   t.TempDir(),
		client: &fakeLSOverseasBlankVerifiedTickerClient{},
	}))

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
