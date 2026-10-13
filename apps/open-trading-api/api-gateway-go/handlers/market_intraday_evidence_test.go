package handlers

// Actual registered public routes, synthetic core HTTP and fixture-only roots.
// Unknown metadata is not complete capture, even with a valid content binding.
import (
	"bytes"
	"encoding/json"
	"github.com/gofiber/fiber/v2"
	"github.com/koreainvestment/open-trading-api/api-gateway-go/intraday"
	"io"
	"net/http"
	"net/http/httptest"
	"os"
	"strconv"
	"strings"
	"sync/atomic"
	"testing"
	"time"
)

func n160aRequest(t *testing.T, app *fiber.App, target string) []byte {
	t.Helper()
	r, e := app.Test(httptest.NewRequest("GET", target, nil), -1)
	if e != nil {
		t.Fatal(e)
	}
	defer r.Body.Close()
	b, e := io.ReadAll(r.Body)
	if e != nil || r.StatusCode != 200 {
		t.Fatalf("HTTP %d %s %v", r.StatusCode, b, e)
	}
	return b
}
func n160aBound(t *testing.T, base []byte, kind, market, symbol, venue string) ([]byte, []byte) {
	t.Helper()
	var p, evidence intraday.Object
	json.Unmarshal(base, &p)
	raw, e := os.ReadFile("../../contracts/fixtures/intraday-evidence-v1/unknown-valid.json")
	if e != nil {
		t.Fatal(e)
	}
	json.Unmarshal(raw, &evidence)
	id := evidence["identity"].(map[string]any)
	id["symbol"] = symbol
	id["market"] = market
	id["venue"] = venue
	g := evidence["generation"].(map[string]any)
	g["policy"] = intraday.PolicyGeneration
	if p["mode"] == "today" {
		id["trading_date"] = p["trading_date"]
		w := p["window"].(map[string]any)
		id["from_ts"] = w["start_ts"]
		id["to_ts"] = w["end_ts"]
		g["calendar"] = p["calendar_proof"].(map[string]any)["proof_id"]
		g["slot_contract"] = p["candle_slot_contract_sha256"]
		if source := intraday.SourceBinding(p["source_generation"].(map[string]any)); source != nil {
			g["source"] = *source
		} else {
			g["source"] = nil
		}
	}

	r, e := intraday.RowsBinding(p["candles"].([]any))
	if e != nil {
		t.Fatal(e)
	}
	g["response"], e = intraday.ResponseBinding(kind, evidence, r)
	if e != nil {
		t.Fatal(e)
	}
	raw, _ = json.Marshal(evidence)
	raw = append(append(raw[:len(raw)-1], []byte(`, "opaque":1e400, "opaque":1e-400`)...), '}')
	codec, err := intraday.RuntimeCodec()
	if err != "" {
		t.Fatal(err)
	}
	tr := intraday.Transport{Wire: raw, Verdict: codec.Decode(raw, nil)}
	intraday.Attach(p, tr)
	b, e := intraday.MarshalPayload(p)
	if e != nil {
		t.Fatal(e)
	}
	return b, raw
}
func TestN160aProductionPublicKRRoutes(t *testing.T) {
	for _, mode := range []string{"R03", "R04", "R01"} {
		t.Run(mode, func(t *testing.T) {
			body := []byte(`{"candles":[{"ts":1788480000,"date":"20260904","open":100,"high":101,"low":99,"close":100,"volume":10}],"intraday_evidence_result":{"error":"range_not_supported","evidence":null}}`)
			path := "/api/markets/realtime/minute-candles/005930?market=J&period=1m"
			var raw []byte
			if mode == "R04" {
				path = "/api/markets/realtime/daily-candles/005930?market=J&period=D"
			}
			if mode == "R01" {
				body, raw = n160aBound(t, n13TodayFixture(t, "J"), "kr_today", "KR", "005930", "krx")
				path = "/api/markets/realtime/minute-candles/005930?market=J&period=3m&window=today"
			}
			var calls atomic.Int32
			server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) { calls.Add(1); w.Write(body) }))
			defer server.Close()
			app := fiber.New()
			RegisterMarketRedis(app.Group("/api/markets/realtime"), &Deps{RustEngine: server.URL})
			got := n160aRequest(t, app, path)
			var p map[string]any
			json.Unmarshal(got, &p)
			if len(p["candles"].([]any)) == 0 {
				t.Fatal("valid base lost")
			}
			if raw != nil {
				if !bytes.Contains(got, raw) {
					t.Fatalf("raw missing: %s", got[len(got)-500:])
				}
			} else if p["intraday_evidence_result"].(map[string]any)["error"] != "range_not_supported" {
				t.Fatal("companion lost")
			}
			if calls.Load() != 1 {
				t.Fatal("extra core call")
			}
		})
	}
}
func TestN160aProductionR05USColdWarmStale(t *testing.T) {
	base := etTime(t, "2026-08-04", 10, 0)
	pinOverseasChartClock(t, base)
	body, raw := n160aBound(t, []byte(overseasChartOKBody), "us_chart", "US", "AAPL", "us")
	var calls atomic.Int32
	var failed atomic.Bool
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		calls.Add(1)
		if failed.Load() {
			w.WriteHeader(503)
			return
		}
		w.Write(body)
	}))
	defer server.Close()
	app := fiber.New()
	RegisterOverseasChart(app.Group("/api/markets/overseas"), &Deps{RustEngine: server.URL})
	limit := 19421
	target := "/api/markets/overseas/candles/AAPL?period=1m&days=1&limit=" + strconv.Itoa(limit)
	first := n160aRequest(t, app, target)
	second := n160aRequest(t, app, target)
	if calls.Load() != 1 {
		t.Fatal("warm refetched")
	}
	if !bytes.Contains(first, raw) || !bytes.Contains(second, raw) {
		t.Fatalf("raw missing first=%s second=%s", first, second)
	}
	// Expire exactly this test entry, leaving stale retention valid. No sleeps.
	key := marketCacheKey("ls-overseas-chart", overseasChartPayloadVersion, "auto", "AAPL", "1m", "all", "1", strconv.Itoa(limit), "", "", "true")
	marketDataCache.mu.Lock()
	entry, ok := marketDataCache.items[key]
	if !ok {
		marketDataCache.mu.Unlock()
		t.Fatalf("exact cache key absent %s", key)
	}
	entry.expiresAt = base.Add(20 * time.Second)
	marketDataCache.items[key] = entry
	marketDataCache.mu.Unlock()
	failed.Store(true)
	overseasChartNow = func() time.Time { return base.Add(20 * time.Second) }
	third := n160aRequest(t, app, target)
	if calls.Load() != 2 || bytes.Contains(third, raw) || !bytes.Contains(third, []byte(`"error":"cache_authority_expired"`)) {
		t.Fatalf("N17 expired response did not withdraw raw authority: %s", third)
	}
	marketDataCache.mu.RLock()
	stored := marketDataCache.items[key]
	marketDataCache.mu.RUnlock()
	if !bytes.Equal(intraday.FromPayload(stored.payload).Wire, raw) {
		t.Fatal("N17 mutated stored raw")
	}
	var p map[string]any
	json.Unmarshal(third, &p)
	if p["stale"] != true {
		t.Fatal("stale status lost")
	}
}
func TestN160aProductionR06USLegacy(t *testing.T) {
	app := fiber.New()
	RegisterMarketRedis(app.Group("/api/markets/realtime"), &Deps{DataRoot: t.TempDir()})
	b := n160aRequest(t, app, "/api/markets/realtime/minute-candles/TEST?market=US&period=1m&session=regular")
	if !strings.Contains(string(b), `"intraday_evidence_result":{"error":"generation_unavailable:source","evidence":null}`) {
		t.Fatalf("legacy source invented %s", b)
	}
}
