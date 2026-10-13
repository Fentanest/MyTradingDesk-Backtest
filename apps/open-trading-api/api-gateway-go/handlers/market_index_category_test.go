package handlers

import (
	"encoding/json"
	"net/http"
	"net/http/httptest"
	"sync/atomic"
	"testing"

	"github.com/gofiber/fiber/v2"
)

func TestLSIndexCatalogContainsAndRevalidatedRanges(t *testing.T) {
	categories := []any{
		map[string]any{"upcode": "001", "name": "코스피"},
		map[string]any{"upcode": "002", "name": "대형주"},
		map[string]any{"upcode": "111", "name": "KP200 건설"},
		map[string]any{"upcode": "301", "name": "코스닥"},
		map[string]any{"upcode": "303", "name": "기타 서비스"},
	}
	if !lsIndexCatalogContains(categories, "301") {
		t.Fatal("catalog must contain the exact LS upcode")
	}
	if lsIndexCatalogContains(categories, "101") {
		t.Fatal("catalog must not infer an unlisted upcode")
	}

	cases := []struct {
		upcode string
		root   string
	}{
		{"001", ""}, {"002", "001"}, {"030", "001"}, {"031", ""},
		{"101", ""}, {"110", ""}, {"111", "101"}, {"122", "101"}, {"123", ""},
		{"301", ""}, {"302", ""}, {"303", "301"}, {"346", "301"}, {"347", ""},
		{"0002", ""}, {"A02", ""},
	}
	for _, tc := range cases {
		if got := lsCategoryRoot(tc.upcode); got != tc.root {
			t.Errorf("lsCategoryRoot(%q)=%q, want %q", tc.upcode, got, tc.root)
		}
	}
}

func TestMarketIndexCategoryCatalogNeverTurnsRootIntoPriceRow(t *testing.T) {
	var catalogCalls atomic.Int32
	var quoteCalls atomic.Int32
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		switch r.URL.Path {
		case "/api/ls/index-category":
			catalogCalls.Add(1)
			_ = json.NewEncoder(w).Encode(map[string]any{
				"categories": []any{
					map[string]any{"upcode": "001", "name": "종합"},
					map[string]any{"upcode": "002", "name": "대형주"},
					map[string]any{"upcode": "003", "name": "중형주"},
					map[string]any{"upcode": "101", "name": "KOSPI200"},
				},
			})
		default:
			quoteCalls.Add(1)
			http.Error(w, "t1511 must not be called by catalog", http.StatusInternalServerError)
		}
	}))
	defer server.Close()

	cacheKey := marketCacheKey("index-category-catalog-v1c", "001")
	marketDataCache.mu.Lock()
	delete(marketDataCache.items, cacheKey)
	marketDataCache.mu.Unlock()

	app := fiber.New()
	app.Get("/catalog", marketIndexCategoryPrice(&Deps{RustEngine: server.URL}))
	request := httptest.NewRequest(http.MethodGet,
		"/catalog?FID_COND_MRKT_DIV_CODE=U&FID_INPUT_ISCD=0001&FID_COND_SCR_DIV_CODE=20214&FID_MRKT_CLS_CODE=K&FID_BLNG_CLS_CODE=3", nil)
	response, err := app.Test(request)
	if err != nil {
		t.Fatal(err)
	}
	defer response.Body.Close()
	var body map[string]any
	if err := json.NewDecoder(response.Body).Decode(&body); err != nil {
		t.Fatal(err)
	}
	if response.StatusCode != http.StatusOK || body["detail_price_status"] != "unimplemented" || body["source"] != "ls-t8424" {
		t.Fatalf("unexpected catalog response: status=%d body=%#v", response.StatusCode, body)
	}
	if rows := asArray(body["output2"]); len(rows) != 0 {
		t.Fatalf("root must not appear in price output: %#v", rows)
	}
	catalog := asArray(body["catalog"])
	if len(catalog) != 2 || asString(asMap(catalog[0])["upcode"]) != "002" {
		t.Fatalf("unexpected non-root catalog: %#v", catalog)
	}
	if catalogCalls.Load() != 1 || quoteCalls.Load() != 0 {
		t.Fatalf("catalog calls=%d quote calls=%d", catalogCalls.Load(), quoteCalls.Load())
	}
}

func TestMarketIndexCategoryQuoteFetchesOneSelectedNonRoot(t *testing.T) {
	var paths []string
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		paths = append(paths, r.URL.Path)
		switch r.URL.Path {
		case "/api/ls/index-category":
			_ = json.NewEncoder(w).Encode(map[string]any{"categories": []any{
				map[string]any{"upcode": "001", "name": "종합"},
				map[string]any{"upcode": "002", "name": "대형주"},
			}})
		case "/api/ls/index-quote/002":
			_ = json.NewEncoder(w).Encode(map[string]any{
				"name": "대형주", "index_value": 3200.5, "change": 2.5, "diff_pct": 0.08,
			})
		default:
			http.NotFound(w, r)
		}
	}))
	defer server.Close()

	cacheKey := marketCacheKey("index-category-quote-v1c", "002")
	marketDataCache.mu.Lock()
	delete(marketDataCache.items, cacheKey)
	marketDataCache.mu.Unlock()

	app := fiber.New()
	app.Get("/quote/:upcode", marketIndexCategoryQuote(&Deps{RustEngine: server.URL}))
	response, err := app.Test(httptest.NewRequest(http.MethodGet, "/quote/002", nil))
	if err != nil {
		t.Fatal(err)
	}
	defer response.Body.Close()
	var body map[string]any
	if err := json.NewDecoder(response.Body).Decode(&body); err != nil {
		t.Fatal(err)
	}
	rows := asArray(body["output2"])
	if response.StatusCode != http.StatusOK || body["source"] != "ls-t1511" || len(rows) != 1 || asString(asMap(rows[0])["bstp_cls_code"]) != "002" {
		t.Fatalf("unexpected selected quote: status=%d body=%#v", response.StatusCode, body)
	}
	if len(paths) != 2 || paths[0] != "/api/ls/index-category" || paths[1] != "/api/ls/index-quote/002" {
		t.Fatalf("unexpected calls: %#v", paths)
	}

	rootResponse, err := app.Test(httptest.NewRequest(http.MethodGet, "/quote/001", nil))
	if err != nil {
		t.Fatal(err)
	}
	defer rootResponse.Body.Close()
	if rootResponse.StatusCode != http.StatusServiceUnavailable || len(paths) != 2 {
		t.Fatalf("root quote status=%d calls=%#v", rootResponse.StatusCode, paths)
	}
}
