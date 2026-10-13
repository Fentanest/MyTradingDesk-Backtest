package handlers

// N17: 실제 등록 handler의 시계를 fetch/lock 경계에서 전진시킨다. 벽시계 sleep이나
// helper의 가짜 양성 권위로 지연 성공을 대신하지 않는다. 원본 OHLCV는 독립 보존한다.
import (
	"bytes"
	"encoding/json"
	"github.com/gofiber/fiber/v2"
	"github.com/koreainvestment/open-trading-api/api-gateway-go/intraday"
	"net/http"
	"net/http/httptest"
	"os"
	"reflect"
	"strings"
	"sync/atomic"
	"testing"
	"time"
)

func n17Clock(t *testing.T, at time.Time) *atomic.Int64 {
	t.Helper()
	var clock atomic.Int64
	clock.Store(at.UnixNano())
	old := overseasChartNow
	overseasChartNow = func() time.Time { return time.Unix(0, clock.Load()).UTC() }
	t.Cleanup(func() { overseasChartNow = old })
	return &clock
}
func n17Body(t *testing.T, base time.Time, state string) string {
	t.Helper()
	var body map[string]any
	if err := json.Unmarshal([]byte(overseasChartStoreBody), &body); err != nil {
		t.Fatal(err)
	}
	body["current_bar_state"] = state
	body["current_bar_ts"] = 1786109400
	body["current_bar_finality"] = "final"
	body["current_bar_capture_coverage"] = "complete"
	body["expected_bucket"] = "2026-08-04T10:00:00-04:00"
	body["state_as_of"] = base.Format(time.RFC3339)
	body["retry_at"] = base.Add(20 * time.Second).Format(time.RFC3339)
	body["trading_date"] = "2026-08-04"
	body["current_bar_source"] = "ls_g3203"
	body["expected_source_axis"] = "NAS"
	body["live_leg_outcome"] = "bars"
	body["live_leg_rows"] = 1
	b, err := json.Marshal(body)
	if err != nil {
		t.Fatal(err)
	}
	return string(b)
}
func n17Expired(t *testing.T, out map[string]any) {
	t.Helper()
	if out["current_bar_state"] != "missing_retryable" || out["current_bar_finality"] != nil || out["current_bar_capture_coverage"] != nil || out["current_bar_ts"] != nil || out["expected_bucket"] != "" || out["stale"] != true {
		t.Errorf("expired current authority survived: %#v", out)
	}
	cache := out["cache"].(map[string]any)
	if cache["client_ttl_sec"] != float64(0) {
		t.Errorf("positive expired TTL: %#v", cache)
	}
	if _, ok := out["intraday_evidence"]; ok {
		t.Error("expired positive wire survived")
	}
	result, ok := out["intraday_evidence_result"].(map[string]any)
	if !ok || result["error"] != "cache_authority_expired" {
		t.Errorf("missing typed withdrawal: %#v", out["intraday_evidence_result"])
	}
	if len(out["candles"].([]any)) != 2 || out["live_leg_outcome"] != "bars" || out["live_leg_rows"] != float64(1) {
		t.Error("acquisition facts lost")
	}
	coverage, ok := out["persistence_coverage"].(map[string]any)
	if !ok || coverage["status"] != "unavailable" || coverage["reason"] != "old_server_or_not_supported" || coverage["evaluated_range"] != nil || coverage["observed_at"] != nil {
		t.Errorf("persistence coverage fallback contract changed: %#v", out["persistence_coverage"])
	}
	if out["provider_finality"] != "unknown" {
		t.Errorf("provider finality fallback changed: %#v", out["provider_finality"])
	}
	if capturedAt, exists := out["provider_captured_at"]; !exists || capturedAt != nil {
		t.Errorf("provider captured-at null contract changed: exists=%v value=%#v", exists, capturedAt)
	}
}
func TestN17CacheDelayedSuccessWithdrawsAuthority(t *testing.T) {
	for _, state := range []string{"present", "not_expected", "seeded"} {
		t.Run(state, func(t *testing.T) {
			base := etTime(t, "2026-08-04", 10, 0)
			clock := n17Clock(t, base)
			body := n17Body(t, base, state)
			server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
				clock.Store(base.Add(20 * time.Second).UnixNano())
				_, _ = w.Write([]byte(body))
			}))
			defer server.Close()
			symbol := "N17" + state
			target := "/api/markets/overseas/candles/" + symbol + "?period=1m&days=1&limit=5091"
			out := callOverseasChart(t, &Deps{RustEngine: server.URL}, target)
			n17Expired(t, out)
			key := marketCacheKey("ls-overseas-chart", overseasChartPayloadVersion, overseasChartExchangeAuto, "N17"+map[string]string{"present": "PRESENT", "not_expected": "NOT_EXPECTED", "seeded": "SEEDED"}[state], "1m", "all", "1", "5091", "", "", "true")
			marketDataCache.mu.RLock()
			_, stored := marketDataCache.items[key]
			marketDataCache.mu.RUnlock()
			if stored {
				t.Error("expired delayed success was stored")
			}
		})
	}
}

func n17Key(limit string) string {
	return marketCacheKey("ls-overseas-chart", overseasChartPayloadVersion, "auto", "AAPL", "1m", "all", "1", limit, "", "", "true")
}
func n17Entry(key string) (marketCacheEntry, bool) {
	marketDataCache.mu.RLock()
	defer marketDataCache.mu.RUnlock()
	e, ok := marketDataCache.items[key]
	return e, ok
}

func TestN17CacheFirstHitAndEqualityKeepOneDeadline(t *testing.T) {
	base := etTime(t, "2026-08-04", 10, 0)
	clock := n17Clock(t, base)
	body := n17Body(t, base, "present")
	var calls atomic.Int32
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if calls.Add(1) == 1 {
			clock.Store(base.Add(5 * time.Second).UnixNano())
		} else {
			clock.Store(base.Add(40 * time.Second).UnixNano())
		}
		_, _ = w.Write([]byte(body))
	}))
	defer server.Close()
	target := "/api/markets/overseas/candles/AAPL?period=1m&days=1&limit=5101"
	deps := &Deps{RustEngine: server.URL}
	first := callOverseasChart(t, deps, target)
	entry, ok := n17Entry(n17Key("5101"))
	if !ok {
		t.Fatal("first not stored")
	}
	want := base.Add(20 * time.Second)
	if !entry.expiresAt.Equal(want) || first["cache"].(map[string]any)["expires_at"] != float64(want.Unix()) || first["cache"].(map[string]any)["client_ttl_sec"] != float64(15) {
		t.Fatalf("first deadline restarted: %#v %+v", first["cache"], entry)
	}
	clock.Store(want.Add(-time.Nanosecond).UnixNano())
	hit := callOverseasChart(t, deps, target)
	if calls.Load() != 1 || hit["cache"].(map[string]any)["expires_at"] != first["cache"].(map[string]any)["expires_at"] || hit["current_bar_state"] != "present" {
		t.Fatal("just-before hit changed deadline/authority")
	}
	clock.Store(want.UnixNano())
	expired := callOverseasChart(t, deps, target)
	n17Expired(t, expired)
	after, _ := n17Entry(n17Key("5101"))
	if calls.Load() != 2 || !after.expiresAt.Equal(entry.expiresAt) {
		t.Fatal("equality accepted fresh cache or delayed response overwrote old entry")
	}
}

func TestN17CacheDelayedFailureRechecksStaleAndRetainsFacts(t *testing.T) {
	base := etTime(t, "2026-08-04", 10, 0)
	clock := n17Clock(t, base)
	var calls atomic.Int32
	body, raw := n160aBound(t, []byte(n17Body(t, base, "present")), "us_chart", "US", "AAPL", "us")
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if calls.Add(1) == 1 {
			_, _ = w.Write(body)
			return
		}
		clock.Store(base.Add(35 * time.Second).UnixNano())
		w.WriteHeader(503)
		_, _ = w.Write([]byte(`{"error":"synthetic provider timeout"}`))
	}))
	defer server.Close()
	deps := &Deps{RustEngine: server.URL}
	target := "/api/markets/overseas/candles/AAPL?period=1m&days=1&limit=5102"
	app := fiber.New()
	RegisterOverseasChart(app.Group("/api/markets/overseas"), deps)
	firstRaw := n160aRequest(t, app, target)
	firstBase, _, extractErr := intraday.Extract(firstRaw)
	if extractErr != nil || !bytes.Contains(firstRaw, raw) {
		t.Fatal("first raw changed", extractErr)
	}
	var first map[string]any
	if err := json.Unmarshal(firstBase, &first); err != nil {
		t.Fatal(err)
	}
	entry, _ := n17Entry(n17Key("5102"))
	original, _ := intraday.MarshalPayload(entry.payload)
	clock.Store(base.Add(21 * time.Second).UnixNano())
	expiredRaw := n160aRequest(t, app, target)
	var out map[string]any
	if err := json.Unmarshal(expiredRaw, &out); err != nil {
		t.Fatal(err)
	}
	t.Logf("N17_EXPIRED_HTTP=%s", expiredRaw)
	golden, err := os.ReadFile("testdata/n17-expired-overseas.json")
	if err != nil || !bytes.Equal(golden, expiredRaw) {
		t.Fatal("actual handler/consumer golden mismatch", err)
	}
	n17Expired(t, out)
	if out["cache"].(map[string]any)["age_sec"] != float64(35) || out["cache"].(map[string]any)["expires_at"] != first["cache"].(map[string]any)["expires_at"] || !strings.Contains(out["error"].(string), "synthetic provider timeout") {
		t.Fatal("failure used pre-fetch time or lost error/deadline")
	}
	if !reflect.DeepEqual(first["candles"], out["candles"]) || first["state_as_of"] != out["state_as_of"] || first["retry_at"] != out["retry_at"] {
		t.Fatal("original acquisition facts changed")
	}
	after, _ := n17Entry(n17Key("5102"))
	wire, _ := intraday.MarshalPayload(after.payload)
	if !bytes.Equal(original, wire) || !bytes.Equal(intraday.FromPayload(after.payload).Wire, raw) || !reflect.DeepEqual(entry, after) {
		t.Fatal("stored payload/nested cache/raw mutated")
	}
}

func TestN17CacheStaleDeadlineEqualityIsNotServed(t *testing.T) {
	for _, state := range []string{"present", "not_expected"} {
		t.Run(state, func(t *testing.T) {
			base := etTime(t, "2026-08-04", 10, 0)
			clock := n17Clock(t, base)
			var calls atomic.Int32
			body := n17Body(t, base, state)
			limit := "5103"
			if state == "not_expected" {
				limit = "5104"
			}
			deadline := base.Add(overseasChartLiveMinuteStale)
			if state == "not_expected" {
				deadline = base.Add(20 * time.Second)
			}
			server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
				if calls.Add(1) == 1 {
					_, _ = w.Write([]byte(body))
					return
				}
				clock.Store(deadline.UnixNano())
				w.WriteHeader(503)
			}))
			defer server.Close()
			deps := &Deps{RustEngine: server.URL}
			target := "/api/markets/overseas/candles/AAPL?period=1m&days=1&limit=" + limit
			callOverseasChart(t, deps, target)
			entry, _ := n17Entry(n17Key(limit))
			if !entry.staleUntil.Equal(deadline) {
				t.Fatalf("hard deadline not bound: %v %v", entry.staleUntil, deadline)
			}
			clock.Store(base.Add(20 * time.Second).UnixNano())
			out := callOverseasChart(t, deps, target)
			if len(out["candles"].([]any)) != 0 || out["cache"].(map[string]any)["client_ttl_sec"] != float64(0) || out["current_bar_state"] != "missing_retryable" {
				t.Fatal("stale deadline equality accepted old authority/entry")
			}
		})
	}
}

func TestN17CacheHandlerLockWaitCannotRestartDeadline(t *testing.T) {
	base := etTime(t, "2026-08-04", 10, 0)
	clock := n17Clock(t, base)
	body := n17Body(t, base, "present")
	locked := make(chan struct{})
	var held atomic.Bool
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		marketDataCache.mu.Lock()
		held.Store(true)
		close(locked)
		_, _ = w.Write([]byte(body))
	}))
	defer server.Close()
	defer func() {
		if held.Swap(false) {
			marketDataCache.mu.Unlock()
		}
	}()
	done := make(chan map[string]any, 1)
	go func() {
		done <- callOverseasChart(t, &Deps{RustEngine: server.URL}, "/api/markets/overseas/candles/AAPL?period=1m&days=1&limit=5105")
	}()
	<-locked
	select {
	case <-done:
		t.Fatal("handler did not wait for store lock")
	case <-time.After(20 * time.Millisecond):
	}
	clock.Store(base.Add(20 * time.Second).UnixNano())
	held.Store(false)
	marketDataCache.mu.Unlock()
	select {
	case out := <-done:
		n17Expired(t, out)
	case <-time.After(5 * time.Second):
		t.Fatal("handler did not finish")
	}
	if _, ok := n17Entry(n17Key("5105")); ok {
		t.Fatal("lock-delayed expired response stored")
	}
}

func TestN17CacheAbsoluteStoreAndReadExclusiveBoundaries(t *testing.T) {
	base := etTime(t, "2026-08-04", 10, 0)
	clock := n17Clock(t, base)
	key := "n17-absolute-boundary"
	payload := fiber.Map{"value": 1}
	if !storeOverseasChartCacheUntil(key, "test", payload, base.Add(time.Second), base.Add(2*time.Second)) {
		t.Fatal("positive remaining lifetime rejected")
	}
	clock.Store(base.Add(time.Second).UnixNano())
	if _, ok := loadOverseasChartCache(key, false); ok {
		t.Fatal("fresh equality admitted")
	}
	if _, ok := loadOverseasChartCache(key, true); !ok {
		t.Fatal("stale before boundary rejected")
	}
	clock.Store(base.Add(2 * time.Second).UnixNano())
	if _, ok := loadOverseasChartCache(key, true); ok {
		t.Fatal("stale equality admitted")
	}
	if storeOverseasChartCacheUntil("n17-equal-fresh", "test", payload, base.Add(2*time.Second), base.Add(time.Hour)) || storeOverseasChartCacheUntil("n17-equal-stale", "test", payload, base.Add(time.Hour), base.Add(2*time.Second)) {
		t.Fatal("store admitted equality")
	}
}

func TestN17CacheClosedSupplyAndSourceHardDeadline(t *testing.T) {
	base := etTime(t, "2026-08-04", 19, 59)
	n17Clock(t, base)
	var res overseasChartEngineResponse
	_ = json.Unmarshal([]byte(overseasChartOKBody), &res)
	plan := overseasChartCachePlanFor("1m", "", &res, base)
	fresh, stale := overseasChartCacheDeadlines("1m", plan, &res, base)
	hard := base.Add(overseasChartTimeToSupply(base, res.MarketOpenLocal, res.MarketCloseLocal))
	if fresh.After(hard) || stale.After(hard) {
		t.Fatal("closed tier minimum/stale grace crossed supply bound")
	}
	base = etTime(t, "2026-08-04", 10, 0)
	res.Intraday = intraday.Transport{Verdict: intraday.Result{Evidence: intraday.Object{"fresh_until_ts": float64(base.Add(5 * time.Second).Unix())}}}
	plan = overseasChartCachePlanFor("1m", "", &res, base)
	fresh, stale = overseasChartCacheDeadlines("1m", plan, &res, base)
	if !fresh.Equal(base.Add(5*time.Second)) || !stale.Equal(fresh) {
		t.Fatal("source hard deadline ignored")
	}
}

func TestN17CacheGenericDurationCallerUnchanged(t *testing.T) {
	// The pinned overseas clock is deliberately far from the generic wall clock.
	n17Clock(t, time.Date(2001, 1, 1, 0, 0, 0, 0, time.UTC))
	before := time.Now()
	payload := fiber.Map{"value": 7}
	storeMarketCache("n17-generic", "generic", payload, time.Minute, 2*time.Minute)
	entry, ok := loadFreshMarketCache("n17-generic")
	if !ok || entry.expiresAt.Before(before.Add(time.Minute)) || entry.expiresAt.After(time.Now().Add(time.Minute)) {
		t.Fatal("generic duration clock changed")
	}
	if _, ok := loadStaleMarketCache("n17-generic"); !ok {
		t.Fatal("generic stale changed")
	}
}

func TestN17CachePastRetryKeepsOriginalDeadline(t *testing.T) {
	base := etTime(t, "2026-08-04", 10, 0)
	n17Clock(t, base)
	body := strings.Replace(n17Body(t, base, "not_expected"), base.Add(20*time.Second).Format(time.RFC3339), base.Add(-5*time.Second).Format(time.RFC3339), 1)
	server, _ := engineStub(t, 200, body)
	out := callOverseasChart(t, &Deps{RustEngine: server.URL}, "/api/markets/overseas/candles/AAPL?period=1m&days=1&limit=5106")
	n17Expired(t, out)
	if out["cache"].(map[string]any)["expires_at"] != float64(base.Add(-5*time.Second).Unix()) {
		t.Fatal("past retry deadline shifted to request time")
	}
	if _, ok := n17Entry(n17Key("5106")); ok {
		t.Fatal("past retry response stored")
	}
}
