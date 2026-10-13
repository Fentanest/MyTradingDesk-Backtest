package handlers

import (
	"context"
	"encoding/json"
	"net"
	"net/http/httptest"
	"os"
	"strings"
	"testing"
	"time"

	"github.com/gofiber/fiber/v2"
	"github.com/koreainvestment/open-trading-api/api-gateway-go/marketdata"
)

type n14EBatchReader struct {
	calls int
	rows  []marketdata.CandleBatchReadResult
}

func TestWA1GatewayCoreHTTPRoundTripServer(t *testing.T) {
	addressFile, stopFile := os.Getenv("W_A1_GATEWAY_ADDRESS_FILE"), os.Getenv("W_A1_GATEWAY_STOP_FILE")
	if addressFile == "" || stopFile == "" {
		t.Skip("cross-process runner not requested")
	}
	observed1, observed2, observed3 := "2026-09-18T19:01:00Z", "2026-09-18T19:02:00Z", "2026-09-18T19:03:00Z"
	bars := []marketdata.MinuteBar{
		{Ts: 1789758000, Open: 1, High: 2, Low: 1, Cls: 2, Vol: 3, Session: "regular", Source: "ls_realtime_capture", CaptureCoverage: "complete", Finality: "final", ObservedAt: &observed1, OwnerID: "owner-old", FlushSeq: 16, Origin: "observed"},
		{Ts: 1789758060, Open: 2, High: 3, Low: 2, Cls: 3, Vol: 4, Session: "regular", Source: "ls_realtime_capture", CaptureCoverage: "complete", Finality: "final", ObservedAt: &observed2, OwnerID: "owner-new", FlushSeq: 17, Origin: "observed"},
		{Ts: 1789758120, Open: 3, High: 4, Low: 3, Cls: 4, Vol: 5, Session: "regular", Source: "ls_realtime_capture", CaptureCoverage: "complete", Finality: "forming", ObservedAt: &observed3},
	}
	if input := os.Getenv("N15_WRITER_BAR_FILE"); input != "" {
		raw, err := os.ReadFile(input)
		if err != nil {
			t.Fatal(err)
		}
		if err := json.Unmarshal(raw, &bars); err != nil {
			t.Fatal(err)
		}
	}
	reader := &n14EBatchReader{rows: []marketdata.CandleBatchReadResult{{Code: "AAPL", Status: marketdata.CandleBatchOK, Bars: bars}}}
	policy := n14EPolicy()
	app := fiber.New()
	app.Post("/api/markets/realtime/candles/batch", marketRedisCandleBatch(&Deps{CandleBatchReader: reader, CandleBatchPolicy: &policy}))
	listener, err := net.Listen("tcp", "127.0.0.1:0")
	if err != nil {
		t.Fatal(err)
	}
	defer listener.Close()
	go func() { _ = app.Listener(listener) }()
	if err := os.WriteFile(addressFile, []byte("http://"+listener.Addr().String()), 0o600); err != nil {
		t.Fatal(err)
	}
	deadline := time.Now().Add(60 * time.Second)
	for time.Now().Before(deadline) {
		if _, err := os.Stat(stopFile); err == nil {
			return
		}
		time.Sleep(25 * time.Millisecond)
	}
	t.Fatal("cross-process runner stop timeout")
}

// TestN15CGatewayActualRedisServer is the reader/gateway leg of the W-N15-c
// round trip.  Unlike the older helper above it uses the production bounded
// Redis reader, so the writer's stored row must survive both real seams before
// the Rust consumer can classify it.
func TestN15CGatewayActualRedisServer(t *testing.T) {
	addressFile := os.Getenv("W_N15_C_GATEWAY_ADDRESS_FILE")
	stopFile := os.Getenv("W_N15_C_GATEWAY_STOP_FILE")
	redisURL := os.Getenv("W_N15_C_REDIS_URL")
	if addressFile == "" || stopFile == "" || redisURL == "" {
		t.Skip("W-N15-c cross-process runner not requested")
	}
	client, err := marketdata.New(redisURL)
	if err != nil {
		t.Fatal(err)
	}
	defer client.Close()
	if err := client.Ping(context.Background()); err != nil {
		t.Fatal(err)
	}
	policy := n14EPolicy()
	app := fiber.New()
	app.Post("/api/markets/realtime/candles/batch", marketRedisCandleBatch(&Deps{
		CandleBatchReader: client,
		CandleBatchPolicy: &policy,
	}))
	listener, err := net.Listen("tcp", "127.0.0.1:0")
	if err != nil {
		t.Fatal(err)
	}
	defer listener.Close()
	go func() { _ = app.Listener(listener) }()
	if err := os.WriteFile(addressFile, []byte("http://"+listener.Addr().String()), 0o600); err != nil {
		t.Fatal(err)
	}
	deadline := time.Now().Add(60 * time.Second)
	for time.Now().Before(deadline) {
		if _, err := os.Stat(stopFile); err == nil {
			return
		}
		time.Sleep(25 * time.Millisecond)
	}
	t.Fatal("W-N15-c gateway stop timeout")
}

func (r *n14EBatchReader) BatchCandlesBounded(_ context.Context, _ []string, _ int) []marketdata.CandleBatchReadResult {
	r.calls++
	return r.rows
}

func n14EPolicy() CandleBatchPolicy {
	return CandleBatchPolicy{Revision: "fixture-e0", MaxCodes: 200, MaxBars: 10,
		MaxBodyBytes: 8192, MaxResponseBytes: 8192, TimeoutMillis: 500, Concurrency: 1}
}

func TestN14R13CandidatePolicyIsInactiveArtifact(t *testing.T) {
	raw, err := os.ReadFile("../../contracts/candle-batch-policy-candidate-n14-e0.json")
	if err != nil {
		t.Fatal(err)
	}
	var policy CandleBatchPolicy
	if err := json.Unmarshal(raw, &policy); err != nil || !policy.valid() {
		t.Fatalf("candidate parse=%v valid=%v", err, policy.valid())
	}
	if policy.Revision != "n14-e0-w-e-b1" || policy.MaxCodes != 200 || policy.MaxBars != 1560 ||
		policy.MaxBodyBytes != 65536 || policy.MaxResponseBytes != 67108864 ||
		policy.TimeoutMillis != 5000 || policy.Concurrency != 2 {
		t.Fatalf("candidate fields=%+v", policy)
	}
	t.Setenv(candleBatchPolicyEnv, "")
	if CandleBatchPolicyFromEnv() != nil {
		t.Fatal("artifact must not activate an unset runtime policy")
	}
}

func TestN14EUnavailablePolicyNeverReadsOrFallsBack(t *testing.T) {
	reader := &n14EBatchReader{}
	app := fiber.New()
	getCalls := 0
	app.Get("/candles/:code", func(c *fiber.Ctx) error {
		getCalls++
		return c.SendStatus(200)
	})
	app.Post("/batch", marketRedisCandleBatch(&Deps{CandleBatchReader: reader}))
	req := httptest.NewRequest("POST", "/batch", strings.NewReader(`{"codes":["AAPL"]}`))
	req.Header.Set("Content-Type", "application/json")
	resp, err := app.Test(req)
	if err != nil || resp.StatusCode != 503 || reader.calls != 0 || getCalls != 0 {
		t.Fatalf("status=%v batchReads=%d legacyGets=%d err=%v", resp.StatusCode, reader.calls, getCalls, err)
	}
}

func TestN14ETypedExactCodeBatchAndMetadata(t *testing.T) {
	observed := "2026-09-18T19:01:00Z"
	reader := &n14EBatchReader{rows: []marketdata.CandleBatchReadResult{
		{Code: "AAPL", Status: marketdata.CandleBatchOK, Bars: []marketdata.MinuteBar{{Ts: 1789758000, Open: 1, High: 2, Low: 1, Cls: 2, Vol: 3, Session: "regular", Source: "ls", CaptureCoverage: "complete", Finality: "final", ObservedAt: &observed, OwnerID: "owner-a", FlushSeq: 17, Origin: "observed"}}},
		{Code: "MSFT", Status: marketdata.CandleBatchDecodeError},
	}}
	policy := n14EPolicy()
	app := fiber.New()
	app.Post("/batch", marketRedisCandleBatch(&Deps{CandleBatchReader: reader, CandleBatchPolicy: &policy}))
	body := `{"codes":["AAPL","MSFT"],"market_session":"regular","venue":"us","trading_date":"2026-09-18","as_of":"2026-09-18T20:00:00Z","max_bars":10}`
	req := httptest.NewRequest("POST", "/batch", strings.NewReader(body))
	req.Header.Set("Content-Type", "application/json")
	resp, err := app.Test(req)
	if err != nil || resp.StatusCode != 200 || reader.calls != 1 {
		t.Fatalf("status=%v calls=%d err=%v", resp.StatusCode, reader.calls, err)
	}
	var payload struct {
		Results []candleBatchResultDTO `json:"results"`
	}
	if err := json.NewDecoder(resp.Body).Decode(&payload); err != nil {
		t.Fatal(err)
	}
	if len(payload.Results) != 2 || payload.Results[0].Code != "AAPL" || payload.Results[0].Status != marketdata.CandleBatchOK || payload.Results[0].ObservedAt == nil || payload.Results[1].Code != "MSFT" || payload.Results[1].Status != marketdata.CandleBatchDecodeError {
		t.Fatalf("results=%#v", payload.Results)
	}
	bar := payload.Results[0].Bars[0]
	if bar.OwnerID != "owner-a" || bar.FlushSeq != 17 || bar.Origin != "observed" {
		t.Fatalf("writer receipt identity was not preserved: %#v", bar)
	}
}

func TestN14ERejectsDuplicateKeysAndN14FKeepsCurrentHardCap(t *testing.T) {
	if err := validateJSONShape([]byte(`{"codes":[],"codes":[]}`), candleBatchMaxDepth); err == nil {
		t.Fatal("duplicate key accepted")
	}
	policy := n14EPolicy()
	policy.MaxCodes = maxUniverseMemberCap + 1
	if policy.valid() {
		t.Fatal("unmeasured cap expansion accepted")
	}
}

func TestN14EDomesticAxisAliasesPreserveSelectedSessionAndVenue(t *testing.T) {
	for _, tc := range []struct {
		session, venue string
		accepted       []string
	}{
		{"j", "krx", []string{"regular"}},
		{"nx", "nxt", []string{"nxt_pre", "regular", "nxt_after"}},
		{"un", "unified", []string{"nxt_pre", "regular", "nxt_after", "krx_post_offhours"}},
	} {
		for _, observed := range tc.accepted {
			if !candleBatchSessionMatches(tc.session, observed) {
				t.Fatalf("%s must include %s", tc.session, observed)
			}
		}
		request := candleBatchRequest{Codes: []string{"005930"}, MarketSession: tc.session, Venue: tc.venue, TradingDate: "2026-09-21", AsOf: "2026-09-21T02:00:00Z", MaxBars: 1}
		if _, _, err := validateCandleBatchRequest(request, CandleBatchPolicy{MaxCodes: 200, MaxBars: 1560}); err != nil {
			t.Fatalf("%s/%s: %v", tc.session, tc.venue, err)
		}
		request.Venue = "us"
		if _, _, err := validateCandleBatchRequest(request, CandleBatchPolicy{MaxCodes: 200, MaxBars: 1560}); err == nil {
			t.Fatalf("%s accepted incompatible venue", tc.session)
		}
	}
}
