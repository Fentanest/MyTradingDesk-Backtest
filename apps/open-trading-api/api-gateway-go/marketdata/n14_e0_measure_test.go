package marketdata_test

// N14-E0 is an offline, deterministic capacity harness. The pure case has no
// Redis dependency; the transport case requires an explicitly isolated
// REDIS_TEST_URL and exercises Fiber handler -> bounded Redis pipeline.

import (
	"bytes"
	"context"
	"encoding/json"
	"fmt"
	"io"
	"net"
	"net/http/httptest"
	"os"
	"runtime"
	"runtime/debug"
	"sort"
	"strconv"
	"strings"
	"sync"
	"sync/atomic"
	"syscall"
	"testing"
	"time"

	"github.com/gofiber/fiber/v2"
	"github.com/koreainvestment/open-trading-api/api-gateway-go/handlers"
	"github.com/koreainvestment/open-trading-api/api-gateway-go/marketdata"
	"github.com/redis/go-redis/v9"
)

const (
	n14E0Bars       = 50
	n14E0Iterations = 20
	n14E0Universe   = 200
)

func n14E0IsolatedRedisURL(t *testing.T) string {
	t.Helper()
	redisURL := os.Getenv("REDIS_TEST_URL")
	if redisURL == "" {
		t.Skip("REDIS_TEST_URL is required for isolated E0 measurement")
	}
	options, err := redis.ParseURL(redisURL)
	if err != nil {
		t.Fatalf("REDIS_TEST_URL is invalid: %v", err)
	}
	host, _, err := net.SplitHostPort(options.Addr)
	if err != nil {
		t.Fatalf("REDIS_TEST_URL address is invalid: %v", err)
	}
	ip := net.ParseIP(host)
	if options.DB != 15 || (host != "localhost" && (ip == nil || !ip.IsLoopback())) {
		t.Skipf("isolated E0 requires REDIS_TEST_URL on loopback DB 15; got addr=%s db=%d", options.Addr, options.DB)
	}
	return redisURL
}

type n14E0Point struct {
	Batch        int            `json:"batch"`
	Phase        string         `json:"phase"`
	Jobs         int            `json:"jobs"`
	Iterations   int            `json:"iterations"`
	P95Millis    float64        `json:"p95_ms"`
	P99Millis    float64        `json:"p99_ms"`
	CPUUserMs    float64        `json:"cpu_user_ms"`
	CPUSystemMs  float64        `json:"cpu_system_ms"`
	RSSBytes     uint64         `json:"rss_bytes"`
	Bytes        int64          `json:"bytes"`
	HTTPAttempts int64          `json:"http_attempts"`
	Hops         int64          `json:"hops"`
	Missing      int            `json:"missing_cycles"`
	Failures     map[string]int `json:"failure_reasons"`
}

type n14E0CountingReader struct {
	inner handlers.CandleBatchReader
	hops  atomic.Int64
}

func n14E0FailureReason(status int, requestErr, readErr error, raw []byte) string {
	if requestErr != nil {
		if strings.Contains(strings.ToLower(requestErr.Error()), "timeout") {
			return "transport_timeout"
		}
		return "transport_error:" + requestErr.Error()
	}
	if status != 200 {
		var problem struct {
			Reason string `json:"reason"`
			Error  string `json:"error"`
		}
		_ = json.Unmarshal(raw, &problem)
		reason := problem.Reason
		if reason == "" {
			reason = problem.Error
		}
		if reason == "" {
			reason = "unknown"
		}
		return fmt.Sprintf("http_%d:%s", status, reason)
	}
	if readErr != nil {
		return "response_read_error"
	}
	return ""
}

func TestN14E0HarnessRecordsActualHopsAndFailureReasons(t *testing.T) {
	reader := &n14E0CountingReader{inner: (*marketdata.Client)(nil)}
	_ = reader.BatchCandlesBounded(context.Background(), []string{"A"}, 1)
	if reader.hops.Load() != 1 {
		t.Fatalf("actual hops=%d", reader.hops.Load())
	}
	if got := n14E0FailureReason(503, nil, nil, []byte(`{"reason":"batch_concurrency_exhausted"}`)); got != "http_503:batch_concurrency_exhausted" {
		t.Fatalf("reason=%q", got)
	}
	if got := n14E0FailureReason(0, fmt.Errorf("request timeout"), nil, nil); got != "transport_timeout" {
		t.Fatalf("reason=%q", got)
	}
}

func (r *n14E0CountingReader) BatchCandlesBounded(ctx context.Context, codes []string, maxBars int) []marketdata.CandleBatchReadResult {
	r.hops.Add(1)
	return r.inner.BatchCandlesBounded(ctx, codes, maxBars)
}

func n14E0Codes(n int) []string {
	codes := make([]string, n)
	for i := range codes {
		codes[i] = fmt.Sprintf("E%06d", i+1)
	}
	return codes
}

func n14E0Bar(codeIndex, barIndex int) marketdata.MinuteBar {
	observed := "2026-09-21T01:00:00Z"
	price := 1000.0 + float64(codeIndex) + float64(barIndex)/100
	return marketdata.MinuteBar{
		Ts: 1789952400 + int64(barIndex*60), Open: price, High: price + 1,
		Low: price - 1, Cls: price + .5, Vol: float64(100 + barIndex),
		Session: "regular", Source: "n14-e0-fixture", CaptureCoverage: "complete",
		Finality: "forming", ObservedAt: &observed,
	}
}

func n14E0Percentile(values []time.Duration, pct float64) float64 {
	sort.Slice(values, func(i, j int) bool { return values[i] < values[j] })
	index := int(float64(len(values)-1)*pct + .5)
	return float64(values[index].Microseconds()) / 1000
}

func n14E0Usage() (user, system float64, rss uint64) {
	var usage syscall.Rusage
	_ = syscall.Getrusage(syscall.RUSAGE_SELF, &usage)
	user = float64(usage.Utime.Sec)*1000 + float64(usage.Utime.Usec)/1000
	system = float64(usage.Stime.Sec)*1000 + float64(usage.Stime.Usec)/1000
	status, err := os.ReadFile("/proc/self/status")
	if err == nil {
		for _, line := range strings.Split(string(status), "\n") {
			fields := strings.Fields(line)
			if len(fields) == 3 && fields[0] == "VmRSS:" && fields[2] == "kB" {
				if kib, parseErr := strconv.ParseUint(fields[1], 10, 64); parseErr == nil {
					rss = kib * 1024
				}
				break
			}
		}
	}
	return user, system, rss
}

func TestN14E0PureTransformMeasure(t *testing.T) {
	for _, batch := range []int{1, 25, 50, 100, 200} {
		fixture := make(map[string][]marketdata.MinuteBar, batch)
		for i, code := range n14E0Codes(batch) {
			bars := make([]marketdata.MinuteBar, n14E0Bars)
			for j := range bars {
				bars[j] = n14E0Bar(i, j)
			}
			fixture[code] = bars
		}
		startUser, startSystem, _ := n14E0Usage()
		started := time.Now()
		var total int64
		for i := 0; i < n14E0Iterations; i++ {
			raw, err := json.Marshal(fixture)
			if err != nil {
				t.Fatal(err)
			}
			total += int64(len(raw))
			var decoded map[string][]marketdata.MinuteBar
			if err := json.Unmarshal(raw, &decoded); err != nil {
				t.Fatal(err)
			}
			if len(decoded) != batch {
				t.Fatalf("decoded=%d want=%d", len(decoded), batch)
			}
		}
		endUser, endSystem, rss := n14E0Usage()
		result := map[string]any{"batch": batch, "bars_per_code": n14E0Bars,
			"iterations": n14E0Iterations, "elapsed_ms": float64(time.Since(started).Microseconds()) / 1000,
			"cpu_user_ms": endUser - startUser, "cpu_system_ms": endSystem - startSystem,
			"rss_bytes": rss, "bytes_per_response": total / n14E0Iterations}
		raw, _ := json.Marshal(result)
		t.Logf("N14_E0_PURE %s", raw)
	}
	// One full writer-cap series prevents a small fixture from understating the
	// max_bars and response-byte floor required by a single active symbol.
	full := make([]marketdata.MinuteBar, 1560)
	for i := range full {
		full[i] = n14E0Bar(0, i)
	}
	started := time.Now()
	raw, err := json.Marshal(map[string][]marketdata.MinuteBar{"E000001": full})
	if err != nil {
		t.Fatal(err)
	}
	var decoded map[string][]marketdata.MinuteBar
	if err := json.Unmarshal(raw, &decoded); err != nil {
		t.Fatal(err)
	}
	result := map[string]any{"batch": 1, "bars_per_code": 1560, "iterations": 1,
		"elapsed_ms":         float64(time.Since(started).Microseconds()) / 1000,
		"bytes_per_response": len(raw)}
	encoded, _ := json.Marshal(result)
	t.Logf("N14_E0_PURE_MAX %s", encoded)
}

func TestN14E0TransportMeasure(t *testing.T) {
	redisURL := n14E0IsolatedRedisURL(t)
	options, _ := redis.ParseURL(redisURL)
	rdb := redis.NewClient(options)
	t.Cleanup(func() { _ = rdb.Close() })
	ctx := context.Background()
	fixtureKeys := []string{"md:feed:status"}
	for _, code := range n14E0Codes(n14E0Universe) {
		fixtureKeys = append(fixtureKeys, "md:candle:"+code+":1m")
	}
	if err := rdb.Del(ctx, fixtureKeys...).Err(); err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { _ = rdb.Del(context.Background(), fixtureKeys...).Err() })
	if err := rdb.HSet(ctx, "md:feed:status", "feed_mode", "unified").Err(); err != nil {
		t.Fatal(err)
	}
	for i, code := range n14E0Codes(n14E0Universe) {
		rows := make([]any, n14E0Bars)
		for j := range rows {
			raw, _ := json.Marshal(n14E0Bar(i, j))
			rows[j] = raw
		}
		if err := rdb.RPush(ctx, "md:candle:"+code+":1m", rows...).Err(); err != nil {
			t.Fatal(err)
		}
	}
	policy := handlers.CandleBatchPolicy{Revision: "n14-e0-measure-v1", MaxCodes: 200,
		MaxBars: n14E0Bars, MaxBodyBytes: 64 * 1024, MaxResponseBytes: 64 * 1024 * 1024,
		TimeoutMillis: 5000, Concurrency: 2}
	for _, jobs := range []int{1, 2} {
		for _, batch := range []int{1, 25, 50, 100, 200} {
			chunks := make([][]string, 0, (n14E0Universe+batch-1)/batch)
			codes := n14E0Codes(n14E0Universe)
			for start := 0; start < len(codes); start += batch {
				end := min(start+batch, len(codes))
				chunks = append(chunks, codes[start:end])
			}
			for _, phase := range []string{"cold", "warm"} {
				newApp := func() (*fiber.App, *marketdata.Client, *n14E0CountingReader) {
					client, clientErr := marketdata.New(redisURL)
					if clientErr != nil {
						t.Fatal(clientErr)
					}
					reader := &n14E0CountingReader{inner: client}
					app := fiber.New()
					group := app.Group("/api/markets/realtime")
					handlers.RegisterMarketRedis(group, &handlers.Deps{MarketData: client, CandleBatchReader: reader, CandleBatchPolicy: &policy})
					return app, client, reader
				}
				var app *fiber.App
				var client *marketdata.Client
				var reader *n14E0CountingReader
				if phase == "warm" {
					app, client, reader = newApp()
				}
				runtime.GC()
				if phase == "warm" {
					for _, chunk := range chunks {
						body, _ := json.Marshal(map[string]any{"codes": chunk, "market_session": "regular", "venue": "unified", "trading_date": "2026-09-21", "as_of": "2026-09-21T02:00:00Z", "max_bars": n14E0Bars})
						req := httptest.NewRequest("POST", "/api/markets/realtime/candles/batch", bytes.NewReader(body))
						req.Header.Set("Content-Type", "application/json")
						response, primeErr := app.Test(req, 10_000)
						if primeErr != nil || response.StatusCode != 200 {
							status := 0
							if response != nil {
								status = response.StatusCode
							}
							t.Fatalf("warm prime failed status=%v err=%v", status, primeErr)
						}
						_ = response.Body.Close()
					}
					reader.hops.Store(0)
				}
				latencies := make([]time.Duration, 0, n14E0Iterations*jobs)
				var mu sync.Mutex
				var responseBytes int64
				missing := 0
				failures := map[string]int{}
				var measuredHops int64
				var httpAttempts atomic.Int64
				startUser, startSystem, _ := n14E0Usage()
				for iteration := 0; iteration < n14E0Iterations; iteration++ {
					if phase == "cold" {
						app, client, reader = newApp()
					}
					beforeHops := reader.hops.Load()
					var wg sync.WaitGroup
					for job := 0; job < jobs; job++ {
						wg.Add(1)
						go func() {
							defer wg.Done()
							started := time.Now()
							var size int64
							ok := true
							failure := ""
							for _, chunk := range chunks {
								httpAttempts.Add(1)
								body, _ := json.Marshal(map[string]any{"codes": chunk, "market_session": "regular",
									"venue": "unified", "trading_date": "2026-09-21", "as_of": "2026-09-21T02:00:00Z", "max_bars": n14E0Bars})
								req := httptest.NewRequest("POST", "/api/markets/realtime/candles/batch", bytes.NewReader(body))
								req.Header.Set("Content-Type", "application/json")
								resp, requestErr := app.Test(req, 10_000)
								if requestErr != nil {
									ok = false
									failure = n14E0FailureReason(0, requestErr, nil, nil)
									break
								}
								raw, readErr := io.ReadAll(resp.Body)
								_ = resp.Body.Close()
								if resp.StatusCode != 200 {
									ok = false
									failure = n14E0FailureReason(resp.StatusCode, nil, readErr, raw)
									break
								}
								size += int64(len(raw))
								var envelope struct {
									Results []struct {
										Code   string `json:"code"`
										Status string `json:"status"`
									} `json:"results"`
								}
								if readErr != nil || json.Unmarshal(raw, &envelope) != nil || len(envelope.Results) != len(chunk) {
									ok = false
									failure = "response_decode_or_count"
									break
								}
								for i, result := range envelope.Results {
									if result.Code != chunk[i] || result.Status != "ok" {
										ok = false
										failure = "result:" + result.Status
										break
									}
								}
								if !ok {
									break
								}
							}
							elapsed := time.Since(started)
							mu.Lock()
							latencies = append(latencies, elapsed)
							responseBytes += size
							if !ok {
								missing++
								failures[failure]++
							}
							mu.Unlock()
						}()
					}
					wg.Wait()
					measuredHops += reader.hops.Load() - beforeHops
					if phase == "cold" {
						_ = client.Close()
					}
				}
				if phase == "warm" {
					_ = client.Close()
				}
				endUser, endSystem, rss := n14E0Usage()
				point := n14E0Point{Batch: batch, Phase: phase, Jobs: jobs, Iterations: n14E0Iterations,
					P95Millis: n14E0Percentile(latencies, .95), P99Millis: n14E0Percentile(latencies, .99),
					CPUUserMs: endUser - startUser, CPUSystemMs: endSystem - startSystem, RSSBytes: rss,
					Bytes: responseBytes / int64(len(latencies)), HTTPAttempts: httpAttempts.Load(), Hops: measuredHops, Missing: missing, Failures: failures}
				raw, _ := json.Marshal(point)
				t.Logf("N14_E0_TRANSPORT %s", raw)
			}
		}
	}
}

func TestN14E0MaxCombinationMeasure(t *testing.T) {
	redisURL := n14E0IsolatedRedisURL(t)
	options, _ := redis.ParseURL(redisURL)
	rdb := redis.NewClient(options)
	t.Cleanup(func() { _ = rdb.Close() })
	ctx := context.Background()
	codes := n14E0Codes(n14E0Universe)
	fixtureKeys := []string{"md:feed:status"}
	for _, code := range codes {
		fixtureKeys = append(fixtureKeys, "md:candle:"+code+":1m")
	}
	if err := rdb.Del(ctx, fixtureKeys...).Err(); err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { _ = rdb.Del(context.Background(), fixtureKeys...).Err() })
	if err := rdb.HSet(ctx, "md:feed:status", "feed_mode", "unified").Err(); err != nil {
		t.Fatal(err)
	}
	// Capacity-only fixture: the 390 valid KST regular-session minute stamps
	// (09:00..15:29) are repeated four times. This is 1,560 response objects per
	// code, not a claim that one trading day has 1,560 unique minute bars.
	const baseKSTRegular = int64(1789948800) // 2026-09-21T09:00:00+09:00
	for i, code := range codes {
		rows := make([]any, 1560)
		for j := range rows {
			bar := n14E0Bar(i, j)
			bar.Ts = baseKSTRegular + int64(j%390)*60
			raw, marshalErr := json.Marshal(bar)
			if marshalErr != nil {
				t.Fatal(marshalErr)
			}
			rows[j] = raw
		}
		if err := rdb.RPush(ctx, "md:candle:"+code+":1m", rows...).Err(); err != nil {
			t.Fatal(err)
		}
	}
	policy := handlers.CandleBatchPolicy{Revision: "n14-e0-max-v1", MaxCodes: 200,
		MaxBars: 1560, MaxBodyBytes: 64 * 1024, MaxResponseBytes: 64 * 1024 * 1024,
		TimeoutMillis: 5000, Concurrency: 2}
	client, err := marketdata.New(redisURL)
	if err != nil {
		t.Fatal(err)
	}
	defer client.Close()
	reader := &n14E0CountingReader{inner: client}
	app := fiber.New()
	handlers.RegisterMarketRedis(app.Group("/api/markets/realtime"), &handlers.Deps{
		MarketData: client, CandleBatchReader: reader, CandleBatchPolicy: &policy,
	})
	body, err := json.Marshal(map[string]any{
		"codes": codes, "market_session": "regular", "venue": "unified",
		"trading_date": "2026-09-21", "as_of": "2026-09-21T07:00:00Z", "max_bars": 1560,
	})
	if err != nil {
		t.Fatal(err)
	}
	runtime.GC()
	debug.FreeOSMemory()
	_, _, baselineRSS := n14E0Usage()
	stopRSS := make(chan struct{})
	peakRSS := make(chan uint64, 1)
	go func() {
		peak := baselineRSS
		ticker := time.NewTicker(time.Millisecond)
		defer ticker.Stop()
		for {
			select {
			case <-ticker.C:
				_, _, current := n14E0Usage()
				if current > peak {
					peak = current
				}
			case <-stopRSS:
				_, _, current := n14E0Usage()
				if current > peak {
					peak = current
				}
				peakRSS <- peak
				return
			}
		}
	}()
	started := time.Now()
	req := httptest.NewRequest("POST", "/api/markets/realtime/candles/batch", bytes.NewReader(body))
	req.Header.Set("Content-Type", "application/json")
	response, requestErr := app.Test(req, 60_000)
	if requestErr != nil {
		close(stopRSS)
		<-peakRSS
		t.Fatal(requestErr)
	}
	raw, readErr := io.ReadAll(response.Body)
	_ = response.Body.Close()
	if readErr != nil {
		close(stopRSS)
		<-peakRSS
		t.Fatal(readErr)
	}
	var envelope struct {
		Results []struct {
			Code   string            `json:"code"`
			Status string            `json:"status"`
			Bars   []json.RawMessage `json:"bars"`
		} `json:"results"`
	}
	if err := json.Unmarshal(raw, &envelope); err != nil {
		close(stopRSS)
		<-peakRSS
		t.Fatal(err)
	}
	elapsed := time.Since(started)
	close(stopRSS)
	peak := <-peakRSS
	acceptedRows := 0
	okResults := 0
	limitExceeded := 0
	unexpectedResults := 0
	statusCounts := map[string]int{}
	for i, result := range envelope.Results {
		if i >= len(codes) || result.Code != codes[i] {
			t.Fatalf("result code/order mismatch at %d", i)
		}
		statusCounts[result.Status]++
		switch result.Status {
		case "ok":
			okResults++
			acceptedRows += len(result.Bars)
			if len(result.Bars) != 1560 {
				unexpectedResults++
			}
		case "limit_exceeded":
			limitExceeded++
		default:
			unexpectedResults++
		}
	}
	if response.StatusCode != 200 || len(envelope.Results) != len(codes) || reader.hops.Load() != 1 {
		t.Fatalf("status=%d results=%d hops=%d", response.StatusCode, len(envelope.Results), reader.hops.Load())
	}
	result := map[string]any{
		"codes": n14E0Universe, "bars_per_code": 1560, "unique_timestamp_slots": 390,
		"timestamp_repetitions": 4, "synthetic_capacity_only": true,
		"latency_ms": float64(elapsed.Microseconds()) / 1000, "baseline_rss_bytes": baselineRSS,
		"peak_rss_bytes": peak, "response_bytes": len(raw), "ok_results": okResults,
		"accepted_rows": acceptedRows, "limit_exceeded_results": limitExceeded,
		"unexpected_results": unexpectedResults, "status_counts": statusCounts,
	}
	encoded, _ := json.Marshal(result)
	t.Logf("N14_E0_MAX_COMBINATION %s", encoded)
	if limitExceeded == 0 && (acceptedRows != 312000 || okResults != 200 || unexpectedResults != 0) {
		t.Fatalf("uncapped response incomplete: ok=%d rows=%d unexpected=%d", okResults, acceptedRows, unexpectedResults)
	}
}
