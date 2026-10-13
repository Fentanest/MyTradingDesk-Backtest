package handlers

import (
	"encoding/json"
	"io"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"strconv"
	"strings"
	"sync/atomic"
	"testing"
	"time"

	"github.com/gofiber/fiber/v2"
	"github.com/koreainvestment/open-trading-api/api-gateway-go/marketdata"
	"github.com/koreainvestment/open-trading-api/api-gateway-go/ussession"
)

func n14BRequest(t *testing.T, deps *Deps, path string) map[string]any {
	t.Helper()
	app := fiber.New()
	RegisterMarketRedis(app.Group("/api/markets/realtime"), deps)
	response, err := app.Test(httptest.NewRequest(http.MethodGet, path, nil))
	if err != nil {
		t.Fatal(err)
	}
	defer response.Body.Close()
	var body map[string]any
	if err := json.NewDecoder(response.Body).Decode(&body); err != nil {
		t.Fatal(err)
	}
	if response.StatusCode != http.StatusOK {
		t.Fatalf("status=%d body=%v", response.StatusCode, body)
	}
	return body
}

func n14BQuote(t *testing.T, body map[string]any) map[string]any {
	t.Helper()
	quotes, ok := body["quotes"].([]any)
	if !ok || len(quotes) != 1 {
		t.Fatalf("quotes=%#v", body["quotes"])
	}
	quote, ok := quotes[0].(map[string]any)
	if !ok {
		t.Fatalf("quote=%#v", quotes[0])
	}
	return quote
}

func n14BWriteRecords(t *testing.T, records ...marketdata.LastKnownRecord) *marketdata.LastKnownReader {
	t.Helper()
	root := t.TempDir()
	var lines []byte
	for _, record := range records {
		raw, err := json.Marshal(record)
		if err != nil {
			t.Fatal(err)
		}
		lines = append(lines, raw...)
		lines = append(lines, '\n')
	}
	if err := os.WriteFile(filepath.Join(root, "journal.jsonl"), lines, 0o640); err != nil {
		t.Fatal(err)
	}
	return marketdata.NewLastKnownReader(root)
}

func n14BRecord(market, symbol, axis, date, quoted string, price float64) marketdata.LastKnownRecord {
	return marketdata.LastKnownRecord{
		SchemaVersion: marketdata.LastKnownSchema, AssetKind: "equity", Market: market,
		Symbol: symbol, QuoteAxis: axis, RecordKind: "trade", OriginalMarket: market,
		PriceDate: date, QuotedAt: &quoted, ObservedAt: quoted, DurableAt: quoted,
		Payload: map[string]string{
			"shcode": symbol,
			"kind":   "trade",
			"price":  strconv.FormatFloat(price, 'f', -1, 64),
		},
	}
}

func TestN14BIncludeStaleIsExplicitExactAxisAndColdComplete(t *testing.T) {
	root := t.TempDir()
	record := marketdata.LastKnownRecord{SchemaVersion: marketdata.LastKnownSchema, AssetKind: "equity", Market: "kr", Symbol: "005930", QuoteAxis: "nxt", RecordKind: "trade", OriginalMarket: "kospi", PriceDate: "2026-09-19", ObservedAt: "2026-09-19T01:00:00Z", DurableAt: "2026-09-19T01:00:01Z", Payload: map[string]string{"shcode": "005930", "kind": "trade", "price": "81200"}}
	raw, _ := json.Marshal(record)
	if err := os.WriteFile(filepath.Join(root, "journal.jsonl"), append(raw, '\n'), 0o640); err != nil {
		t.Fatal(err)
	}
	app := fiber.New()
	RegisterMarketRedis(app.Group("/api/markets/realtime"), &Deps{LastKnownQuotes: marketdata.NewLastKnownReader(root)})
	response, err := app.Test(httptest.NewRequest("GET", "/api/markets/realtime/prices?codes=005930,000660&market=kr&venue=nxt&include_stale=true", nil))
	if err != nil {
		t.Fatal(err)
	}
	body, _ := io.ReadAll(response.Body)
	response.Body.Close()
	text := string(body)
	if response.StatusCode != 200 || !strings.Contains(text, `"kind":"snapshot"`) || !strings.Contains(text, `"price":81200`) || !strings.Contains(text, `"symbol":"000660"`) || !strings.Contains(text, `"price":null`) {
		t.Fatalf("status=%d body=%s", response.StatusCode, text)
	}
	wrong, _ := app.Test(httptest.NewRequest("GET", "/api/markets/realtime/prices?codes=005930&market=kr&venue=krx&include_stale=true", nil))
	wrongBody, _ := io.ReadAll(wrong.Body)
	wrong.Body.Close()
	if strings.Contains(string(wrongBody), "81200") {
		t.Fatal("wrong-axis fallback leaked a price")
	}
}

func TestN14BAbsentOptionPreservesLegacyUnavailableBranch(t *testing.T) {
	app := fiber.New()
	RegisterMarketRedis(app.Group("/api/markets/realtime"), &Deps{})
	response, err := app.Test(httptest.NewRequest("GET", "/api/markets/realtime/prices?codes=005930&market=NX", nil))
	if err != nil {
		t.Fatal(err)
	}
	body, _ := io.ReadAll(response.Body)
	response.Body.Close()
	if response.StatusCode != 503 || !strings.Contains(string(body), "REDIS_URL unset") {
		t.Fatalf("legacy status=%d body=%s", response.StatusCode, body)
	}
	falseResponse, _ := app.Test(httptest.NewRequest("GET", "/api/markets/realtime/prices?codes=005930&market=NX&include_stale=false", nil))
	falseBody, _ := io.ReadAll(falseResponse.Body)
	falseResponse.Body.Close()
	if falseResponse.StatusCode != response.StatusCode || string(falseBody) != string(body) {
		t.Fatalf("include_stale=false changed legacy response: %d %s", falseResponse.StatusCode, falseBody)
	}
	invalid, _ := app.Test(httptest.NewRequest("GET", "/api/markets/realtime/prices?codes=005930&market=NX&include_stale=maybe", nil))
	invalid.Body.Close()
	if invalid.StatusCode != 400 {
		t.Fatalf("invalid include_stale status=%d", invalid.StatusCode)
	}
}

func TestN14BSnapshotAndLiveMergeIsOrderIndependentAndIgnoresObservedAt(t *testing.T) {
	early, late := "2026-09-19T01:00:00Z", "2026-09-19T01:01:00Z"
	observed := "2026-09-19T09:00:00Z"
	snapshot := lastKnownPriceDTO{Kind: "snapshot", Market: "kr", Symbol: "005930", QuoteAxis: "krx", PriceDate: "2026-09-19", QuotedAt: &late, ObservedAt: &observed}
	live := lastKnownPriceDTO{Kind: "live_tick", Market: "kr", Symbol: "005930", QuoteAxis: "krx", PriceDate: "2026-09-19", QuotedAt: &early}
	if lastKnownDTOAfter(live, snapshot) {
		t.Fatal("older SSE frame replaced newer snapshot")
	}
	if !lastKnownDTOAfter(snapshot, live) {
		t.Fatal("newer snapshot did not replace older SSE frame")
	}
	live.QuotedAt = &late
	if !lastKnownDTOAfter(live, snapshot) {
		t.Fatal("equal-time live tick did not win")
	}
	dateOnly := snapshot
	dateOnly.QuotedAt = nil
	dateOnly.ObservedAt = &observed
	if lastKnownDTOAfter(dateOnly, live) {
		t.Fatal("restore/observed time advanced a date-only snapshot")
	}
}

func TestN14BClosedDomesticAxesPreferTheirConfirmedDailyClose(t *testing.T) {
	resetDailyStoreNegativeCache()
	t.Cleanup(resetDailyStoreNegativeCache)
	prices := map[string]float64{"krx": 71_100, "nxt": 71_200, "unified": 71_300}
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		venue := r.URL.Query().Get("venue")
		price, ok := prices[venue]
		if r.URL.Path != "/api/candles/005930" || !ok || r.URL.Query().Get("period") != "D" || r.URL.Query().Get("limit") != "1" {
			t.Errorf("unexpected core request %s", r.URL.RequestURI())
			w.WriteHeader(http.StatusBadRequest)
			return
		}
		_ = json.NewEncoder(w).Encode(map[string]any{"candles": []map[string]any{{
			"date": "20260918", "open": price - 100, "high": price + 100,
			"low": price - 200, "close": price, "volume": 1000,
		}}})
	}))
	defer server.Close()
	now := time.Date(2026, 9, 18, 20, 30, 0, 0, kstZone)
	deps := &Deps{RustEngine: server.URL, OrderAuthority: &OrderAuthority{
		Calendar: n6Calendar{state: map[string]string{"krx": "KnownOpen", "nxt": "KnownOpen"}},
		Now:      func() time.Time { return now },
	}}
	for _, tc := range []struct{ market, venue string }{{"J", "krx"}, {"NX", "nxt"}, {"UN", "unified"}} {
		quote := n14BQuote(t, n14BRequest(t, deps, "/api/markets/realtime/prices?codes=005930&market=kr&venue="+tc.venue+"&include_stale=true"))
		if quote["kind"] != "snapshot" || quote["source"] != "daily_close" || quote["quote_axis"] != tc.venue || quote["price_date"] != "2026-09-18" || quote["quoted_at"] != nil || quote["price"] != prices[tc.venue] {
			t.Fatalf("%s daily close mismatch: %#v", tc.market, quote)
		}
	}
}

func TestN14BUnconfirmedDailyCloseFallsBackToFeedLastKnown(t *testing.T) {
	resetDailyStoreNegativeCache()
	t.Cleanup(resetDailyStoreNegativeCache)
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, _ *http.Request) {
		_, _ = w.Write([]byte(`{"candles":[{"date":"20260917","open":70000,"high":71000,"low":69000,"close":70500,"volume":1000}]}`))
	}))
	defer server.Close()
	quoted := "2026-09-18T06:29:59Z"
	now := time.Date(2026, 9, 18, 15, 31, 0, 0, kstZone)
	deps := &Deps{
		RustEngine:      server.URL,
		LastKnownQuotes: n14BWriteRecords(t, n14BRecord("kr", "005930", "krx", "2026-09-18", quoted, 70_900)),
		OrderAuthority:  &OrderAuthority{Calendar: n6Calendar{state: map[string]string{"krx": "KnownOpen", "nxt": "KnownOpen"}}, Now: func() time.Time { return now }},
	}
	quote := n14BQuote(t, n14BRequest(t, deps, "/api/markets/realtime/prices?codes=005930&market=kr&venue=krx&include_stale=true"))
	if quote["source"] != "feed_snapshot" || quote["price"] != float64(70_900) || quote["quoted_at"] != quoted {
		t.Fatalf("unconfirmed close did not fall back to feed: %#v", quote)
	}
}

func TestN14BOpenDomesticAxisKeepsFeedBehavior(t *testing.T) {
	var coreHits atomic.Int64
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, _ *http.Request) {
		coreHits.Add(1)
		_, _ = w.Write([]byte(`{"candles":[]}`))
	}))
	defer server.Close()
	quoted := "2026-09-18T01:00:00Z"
	now := time.Date(2026, 9, 18, 10, 0, 0, 0, kstZone)
	deps := &Deps{
		RustEngine:      server.URL,
		LastKnownQuotes: n14BWriteRecords(t, n14BRecord("kr", "005930", "krx", "2026-09-18", quoted, 70_500)),
		OrderAuthority:  &OrderAuthority{Calendar: n6Calendar{state: map[string]string{"krx": "KnownOpen", "nxt": "KnownOpen"}}, Now: func() time.Time { return now }},
	}
	quote := n14BQuote(t, n14BRequest(t, deps, "/api/markets/realtime/prices?codes=005930&market=kr&venue=krx&include_stale=true"))
	if coreHits.Load() != 0 || quote["source"] != "feed_snapshot" || quote["price"] != float64(70_500) {
		t.Fatalf("open axis changed behavior: hits=%d quote=%#v", coreHits.Load(), quote)
	}
}

func TestN14BUSNonRegularCardsNeverReceiveRegularDailyClose(t *testing.T) {
	var coreHits atomic.Int64
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, _ *http.Request) {
		coreHits.Add(1)
		_, _ = w.Write([]byte(`{"symbol":"AAPL","period":"D","candles":[{"local_date":"20260918","close":251}]}`))
	}))
	defer server.Close()
	quoted := "2026-09-18T20:59:00Z"
	records := []marketdata.LastKnownRecord{
		n14BRecord("us", "AAPL", "daytime", "2026-09-18", quoted, 248),
		n14BRecord("us", "AAPL", "premarket", "2026-09-18", quoted, 249),
		n14BRecord("us", "AAPL", "after", "2026-09-18", quoted, 250),
	}
	now := time.Date(2026, 9, 18, 17, 0, 0, 0, ussession.Location())
	deps := &Deps{
		RustEngine:      server.URL,
		LastKnownQuotes: n14BWriteRecords(t, records...),
		OrderAuthority:  &OrderAuthority{Calendar: n6Calendar{state: map[string]string{"regular": "KnownOpen"}}, Now: func() time.Time { return now }},
	}
	for _, session := range []string{"daytime", "premarket", "after"} {
		quote := n14BQuote(t, n14BRequest(t, deps, "/api/markets/realtime/prices?codes=AAPL&market=us&session="+session+"&include_stale=true"))
		if quote["source"] == "daily_close" || quote["quote_axis"] != session {
			t.Fatalf("regular daily close leaked into %s: %#v", session, quote)
		}
	}
	if coreHits.Load() != 0 {
		t.Fatalf("non-regular cards queried regular daily close %d times", coreHits.Load())
	}
}

func TestN14BClosedUSRegularAxisUsesConfirmedDailyClose(t *testing.T) {
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if r.URL.Path != "/api/ls/overseas/candles/AAPL" || r.URL.Query().Get("period") != "D" || r.URL.Query().Get("session") != "all" || r.URL.Query().Get("include_today") != "0" {
			t.Errorf("unexpected core request %s", r.URL.RequestURI())
			w.WriteHeader(http.StatusBadRequest)
			return
		}
		_, _ = w.Write([]byte(`{"symbol":"AAPL","exchange":"NAS","period":"D","source":"store","timezone":"America/New_York","candles":[{"ts":1789786800,"local_date":"20260918","trading_date":"2026-09-18","session":"regular","open":249,"high":252,"low":248,"close":251,"volume":1000}]}`))
	}))
	defer server.Close()
	now := time.Date(2026, 9, 18, 17, 0, 0, 0, ussession.Location())
	deps := &Deps{
		RustEngine: server.URL,
		OrderAuthority: &OrderAuthority{
			Calendar: n6Calendar{state: map[string]string{"regular": "KnownOpen"}},
			Now:      func() time.Time { return now },
		},
	}
	quote := n14BQuote(t, n14BRequest(t, deps, "/api/markets/realtime/prices?codes=AAPL&market=us&session=regular&include_stale=true"))
	if quote["source"] != "daily_close" || quote["quote_axis"] != "regular" || quote["price_date"] != "2026-09-18" || quote["price"] != float64(251) {
		t.Fatalf("US regular daily close mismatch: %#v", quote)
	}
}
