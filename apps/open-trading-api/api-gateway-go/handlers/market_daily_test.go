package handlers

import (
	"net/http"
	"net/http/httptest"
	"sync"
	"sync/atomic"
	"testing"
	"time"
)

func resetDailyStoreNegativeCache() {
	dailyStoreNegativeCache.mu.Lock()
	dailyStoreNegativeCache.items = map[string]time.Time{}
	dailyStoreNegativeCache.mu.Unlock()
}

// Empty store answer must be negative-cached: the second identical request
// within the TTL must not hit the core-engine again.
func TestDailyStoreNegativeCacheSkipsRepeatEmptyLookups(t *testing.T) {
	resetDailyStoreNegativeCache()
	t.Cleanup(resetDailyStoreNegativeCache)

	var hits atomic.Int64
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		hits.Add(1)
		w.Header().Set("Content-Type", "application/json")
		_, _ = w.Write([]byte(`{"candles":[]}`))
	}))
	defer server.Close()

	deps := &Deps{RustEngine: server.URL}
	if rows := fetchDailyChartFromStore(deps, "005930", "J", "D", "", "", 0); rows != nil {
		t.Fatalf("expected nil rows for empty store, got %v", rows)
	}
	if got := hits.Load(); got != 1 {
		t.Fatalf("expected 1 store hit, got %d", got)
	}
	if rows := fetchDailyChartFromStore(deps, "005930", "J", "D", "", "", 0); rows != nil {
		t.Fatalf("expected nil rows from negative cache, got %v", rows)
	}
	if got := hits.Load(); got != 1 {
		t.Fatalf("negative cache should skip the store hop, got %d hits", got)
	}

	// A different query identity (range) must not be blocked by the entry.
	fetchDailyChartFromStore(deps, "005930", "J", "D", "20240101", "20240131", 0)
	if got := hits.Load(); got != 2 {
		t.Fatalf("different range should consult the store, got %d hits", got)
	}
}

// Once the TTL lapses (e.g. backfill has run), the store is consulted again and
// a successful answer clears the negative entry immediately.
func TestDailyStoreNegativeCacheExpiresAndClearsOnSuccess(t *testing.T) {
	resetDailyStoreNegativeCache()
	t.Cleanup(resetDailyStoreNegativeCache)

	var hits atomic.Int64
	var payload atomic.Value
	payload.Store(`{"candles":[]}`)
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		hits.Add(1)
		w.Header().Set("Content-Type", "application/json")
		_, _ = w.Write([]byte(payload.Load().(string)))
	}))
	defer server.Close()

	deps := &Deps{RustEngine: server.URL}
	fetchDailyChartFromStore(deps, "005930", "J", "D", "", "", 0)
	key := dailyStoreNegativeKey("005930", "J", "D", "", "", 0)
	if !dailyStoreNegativeActive(key) {
		t.Fatal("expected negative entry after empty store answer")
	}

	// Backfill "fills" the store; force-expire the entry instead of sleeping.
	payload.Store(`{"candles":[{"date":"20240102","open":1,"high":2,"low":1,"close":2,"volume":10}]}`)
	dailyStoreNegativeCache.mu.Lock()
	dailyStoreNegativeCache.items[key] = time.Now().Add(-time.Second)
	dailyStoreNegativeCache.mu.Unlock()

	rows := fetchDailyChartFromStore(deps, "005930", "J", "D", "", "", 0)
	if len(rows) != 1 {
		t.Fatalf("expected 1 row after backfill, got %d", len(rows))
	}
	if got := hits.Load(); got != 2 {
		t.Fatalf("expected store re-consulted after expiry, got %d hits", got)
	}
	if dailyStoreNegativeActive(key) {
		t.Fatal("successful store answer must clear the negative entry")
	}
}

// Transient failures (non-2xx) must not be negative-cached — the next request
// retries the store so a recovered engine is picked up immediately.
func TestDailyStoreTransientFailureNotNegativeCached(t *testing.T) {
	resetDailyStoreNegativeCache()
	t.Cleanup(resetDailyStoreNegativeCache)

	var hits atomic.Int64
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		hits.Add(1)
		w.WriteHeader(http.StatusInternalServerError)
	}))
	defer server.Close()

	deps := &Deps{RustEngine: server.URL}
	fetchDailyChartFromStore(deps, "005930", "J", "D", "", "", 0)
	fetchDailyChartFromStore(deps, "005930", "J", "D", "", "", 0)
	if got := hits.Load(); got != 2 {
		t.Fatalf("transient failure must not be cached, got %d hits", got)
	}
	if dailyStoreNegativeActive(dailyStoreNegativeKey("005930", "J", "D", "", "", 0)) {
		t.Fatal("non-2xx must not create a negative entry")
	}
}

// Concurrent requests over the same and distinct keys must be race-free
// (validated under -race) and converge on a skipped store hop.
func TestDailyStoreNegativeCacheConcurrentAccess(t *testing.T) {
	resetDailyStoreNegativeCache()
	t.Cleanup(resetDailyStoreNegativeCache)

	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		w.Header().Set("Content-Type", "application/json")
		_, _ = w.Write([]byte(`{"candles":[]}`))
	}))
	defer server.Close()

	deps := &Deps{RustEngine: server.URL}
	var wg sync.WaitGroup
	codes := []string{"005930", "000660", "035420", "005380"}
	for i := 0; i < 32; i++ {
		wg.Add(1)
		go func(i int) {
			defer wg.Done()
			fetchDailyChartFromStore(deps, codes[i%len(codes)], "J", "D", "", "", 0)
		}(i)
	}
	wg.Wait()
	for _, code := range codes {
		if !dailyStoreNegativeActive(dailyStoreNegativeKey(code, "J", "D", "", "", 0)) {
			t.Fatalf("expected negative entry for %s", code)
		}
	}
}

func TestDailyStoreLimitIsForwardedAndBoundsRows(t *testing.T) {
	resetDailyStoreNegativeCache()
	t.Cleanup(resetDailyStoreNegativeCache)

	var seenLimit string
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		seenLimit = r.URL.Query().Get("limit")
		w.Header().Set("Content-Type", "application/json")
		_, _ = w.Write([]byte(`{"candles":[
			{"date":"20240101","open":1,"high":1,"low":1,"close":1,"volume":1},
			{"date":"20240102","open":2,"high":2,"low":2,"close":2,"volume":2}
		]}`))
	}))
	defer server.Close()

	rows := fetchDailyChartFromStore(&Deps{RustEngine: server.URL}, "005930", "UN", "D", "", "", 1)
	if seenLimit != "1" {
		t.Fatalf("expected core-engine limit=1, got %q", seenLimit)
	}
	if len(rows) != 1 {
		t.Fatalf("limit must bound mapped rows, got %d", len(rows))
	}
	if got := asString(asMap(rows[0])["stck_bsop_date"]); got != "20240102" {
		t.Fatalf("expected newest row, got %q", got)
	}
}

func TestNormalizeDailyChartLimit(t *testing.T) {
	for raw, want := range map[string]int{
		"": 0, "0": 0, "-1": 0, "bad": 0, " 1 ": 1, "200001": 200000,
	} {
		if got := normalizeDailyChartLimit(raw); got != want {
			t.Fatalf("normalizeDailyChartLimit(%q) = %d, want %d", raw, got, want)
		}
	}
}
