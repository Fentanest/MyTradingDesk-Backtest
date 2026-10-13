// U11 route/DTO/retained-response regressions. Every transport is loopback;
// the 3m archived responses prove the old defect, not new OHLCV correctness.
package handlers

import (
	"encoding/json"
	"fmt"
	"github.com/gofiber/fiber/v2"
	"io"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"reflect"
	"strings"
	"testing"
	"time"
)

func TestN15AdmissionTransportPageCapAndExpiry(t *testing.T) {
	var source map[string]any
	if err := json.Unmarshal(n13TodayFixture(t, "J"), &source); err != nil {
		t.Fatal(err)
	}
	source["provider_failure_reason"] = "page_cap"
	source["provider_retry_after"] = nil
	source["provider_prefix_retry_after"] = "2026-09-04T05:05:00+00:00"
	source["provider_missing_range"] = map[string]any{"start_ts": 1788470000, "end_ts_exclusive": 1788473600}
	wire, _ := json.Marshal(source)
	payload, dto, bars, err := decodeTodayCore(wire, "005930", "J")
	if err != nil {
		t.Fatal(err)
	}
	overlayToday(payload, dto, bars, nil, "")
	if payload["provider_prefix_retry_after"] != source["provider_prefix_retry_after"] || payload["provider_missing_range"].(map[string]any)["end_ts_exclusive"] != float64(1788473600) {
		t.Fatal("page-cap transport lost", payload)
	}
	delete(source, "provider_prefix_retry_after")
	delete(source, "provider_missing_range")
	wire, _ = json.Marshal(source)
	payload, _, _, err = decodeTodayCore(wire, "005930", "J")
	if err != nil || payload["provider_prefix_retry_after"] != nil || payload["provider_missing_range"] != nil {
		t.Fatal("expired cooldown retained", err, payload)
	}
}

func TestN15LegacyMinuteAdmissionFields(t *testing.T) {
	raw := []byte(`{"retry_at":"2026-09-04T05:00:05Z","provider_failure_reason":"timeout","provider_retry_after":"2026-09-04T05:00:05Z","provider_prefix_retry_after":"2026-09-04T05:05:00Z","provider_missing_range":{"start_ts":100,"end_ts_exclusive":200}}`)
	var facts engineSeriesFacts
	if err := json.Unmarshal(raw, &facts); err != nil {
		t.Fatal(err)
	}
	out := fiber.Map{}
	seriesFactsJSON(facts, out)
	if out["retry_at"] != facts.RetryAt || out["provider_failure_reason"] == nil || out["provider_missing_range"] == nil {
		t.Fatal("legacy transport lost", out)
	}
	if string(out["provider_missing_range"].(json.RawMessage)) != `{"start_ts":100,"end_ts_exclusive":200}` {
		t.Fatal(out)
	}
}

func n13TodayFixture(t *testing.T, session string) []byte {
	t.Helper()
	b, e := os.ReadFile(filepath.Join("testdata", "n13-u11-today-"+session+".json"))
	if e != nil {
		t.Fatal(e)
	}
	return b
}

func TestN15RowFreshnessSurvivesTodayOverlayAndLegacyDTO(t *testing.T) {
	var source map[string]any
	if err := json.Unmarshal(n13TodayFixture(t, "J"), &source); err != nil {
		t.Fatal(err)
	}
	rows := source["candles"].([]any)
	acquired := "2026-09-04T05:00:00+00:00"
	rows[0].(map[string]any)["stale"] = true
	rows[0].(map[string]any)["source_acquired_at"] = acquired
	rows[1].(map[string]any)["stale"] = false
	rows[1].(map[string]any)["source_acquired_at"] = "2026-09-04T05:00:40Z"
	wire, _ := json.Marshal(source)
	payload, dto, bars, err := decodeTodayCore(wire, "005930", "J")
	if err != nil {
		t.Fatal(err)
	}
	overlayToday(payload, dto, bars, nil, "")
	public, _ := json.Marshal(payload["candles"])
	var delivered []map[string]any
	if err := json.Unmarshal(public, &delivered); err != nil {
		t.Fatal(err)
	}
	if delivered[0]["stale"] != true || delivered[0]["source_acquired_at"] != acquired || delivered[1]["stale"] != false {
		t.Fatal("today row freshness lost", delivered[:2])
	}
	todayServer := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) { _, _ = w.Write(wire) }))
	defer todayServer.Close()
	app := fiber.New()
	RegisterMarketRedis(app.Group("/api/markets/realtime"), &Deps{RustEngine: todayServer.URL})
	response, err := app.Test(httptest.NewRequest("GET", "/api/markets/realtime/minute-candles/005930?market=J&period=3m&window=today", nil))
	if err != nil {
		t.Fatal(err)
	}
	defer response.Body.Close()
	var publicPayload map[string]any
	if err := json.NewDecoder(response.Body).Decode(&publicPayload); err != nil {
		t.Fatal(err)
	}
	publicRows, ok := publicPayload["candles"].([]any)
	if response.StatusCode != http.StatusOK || !ok || publicRows[0].(map[string]any)["stale"] != true || publicRows[0].(map[string]any)["source_acquired_at"] != acquired || publicRows[1].(map[string]any)["stale"] != false {
		t.Fatalf("today HTTP row freshness lost: %d %#v", response.StatusCode, publicPayload["candles"])
	}
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		_ = json.NewEncoder(w).Encode(map[string]any{"candles": []any{map[string]any{
			"ts": 1788498000, "open": 1, "high": 2, "low": 1, "close": 2, "volume": 3,
			"stale": true, "source_acquired_at": acquired,
		}}})
	}))
	defer server.Close()
	legacy, fetchErr, _ := fetchStoreMinuteCandles(&Deps{RustEngine: server.URL}, "005930", "krx", "1m", 10, "", "")
	if fetchErr != "" || len(legacy) != 1 || !legacy[0].Stale || legacy[0].SourceAcquiredAt == nil || *legacy[0].SourceAcquiredAt != acquired {
		t.Fatalf("legacy row freshness lost: %s %#v", fetchErr, legacy)
	}
}

func TestN13U11TodayRejectsEpochAndCoverageMismatchAtPublicRoute(t *testing.T) {
	for _, kind := range []string{"previous_day", "missing_observed", "required_count", "missing_candle", "control"} {
		t.Run(kind, func(t *testing.T) {
			var p map[string]any
			if err := json.Unmarshal(n13TodayFixture(t, "J"), &p); err != nil {
				t.Fatal(err)
			}
			switch kind {
			case "previous_day":
				for _, field := range []string{"expected_slots", "source_slots"} {
					for _, raw := range p[field].([]any) {
						s := raw.(map[string]any)
						for _, k := range []string{"ts", "ts_end", "settled_at"} {
							s[k] = s[k].(float64) - 86400
						}
					}
				}
				for _, raw := range p["execution_windows"].([]any) {
					w := raw.(map[string]any)
					w["start_ts"] = w["start_ts"].(float64) - 86400
					w["end_ts"] = w["end_ts"].(float64) - 86400
				}
				w := p["window"].(map[string]any)
				w["start_ts"] = w["start_ts"].(float64) - 86400
				w["end_ts"] = w["end_ts"].(float64) - 86400
				for _, raw := range p["candles"].([]any) {
					c := raw.(map[string]any)
					c["ts"] = c["ts"].(float64) - 86400
				}
			case "missing_observed":
				c := p["coverage"].(map[string]any)
				c["observed_count"] = 0
				c["missing_slots"] = []any{map[string]any{"ts": p["expected_slots"].([]any)[0].(map[string]any)["ts"], "reason": "missing_required_source_slot"}}
			case "required_count":
				p["coverage"].(map[string]any)["required_count"] = 129
			case "missing_candle":
				p["candles"] = p["candles"].([]any)[1:]
			}
			raw, _ := json.Marshal(p)
			calls := 0
			server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) { calls++; w.Write(raw) }))
			defer server.Close()
			app := fiber.New()
			RegisterMarketRedis(app.Group("/api/markets/realtime"), &Deps{RustEngine: server.URL})
			response, err := app.Test(httptest.NewRequest("GET", "/api/markets/realtime/minute-candles/005930?market=J&period=3m&window=today", nil))
			if err != nil {
				t.Fatal(err)
			}
			defer response.Body.Close()
			want := 502
			if kind == "control" {
				want = 200
			}
			if response.StatusCode != want || calls != 1 {
				t.Fatalf("status=%d want=%d calls=%d", response.StatusCode, want, calls)
			}
		})
	}
}
func TestN13U11TodayQueryContract(t *testing.T) {
	for _, session := range []string{"J", "NX", "UN"} {
		t.Run(session, func(t *testing.T) {
			calls := 0
			server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
				calls++
				if r.Method != "GET" || r.URL.Path != "/api/candles/005930" || r.URL.RawQuery != "venue="+venueForMarket(session)+"&period=3m&window=today" {
					t.Errorf("unexpected request %s", r.URL)
					w.WriteHeader(500)
					return
				}
				w.Write(n13TodayFixture(t, session))
			}))
			defer server.Close()
			app := fiber.New()
			app.Get("/minute/:code", marketMinuteCandles(&Deps{RustEngine: server.URL}))
			response, e := app.Test(httptest.NewRequest("GET", "/minute/005930?market="+session+"&period=3m&window=today", nil))
			if e != nil {
				t.Fatal(e)
			}
			defer response.Body.Close()
			if response.StatusCode != 200 || calls != 1 {
				b, _ := io.ReadAll(response.Body)
				t.Fatalf("status=%d calls=%d %s", response.StatusCode, calls, b)
			}
		})
	}
	for _, q := range []string{"market=J&period=3m&window=", "market=US&period=3m&window=today", "market=J&period=1m&window=today", "market=J&period=3m&window=today&limit=", "market=J&period=3m&window=today&days=1", "market=J&period=3m&window=today&as_of=x", "market=J&period=3m&window=today&market=NX", "market=&period=3m&window=today", "period=3m&window=today", "market=J&period=3m&window=today&from="} {
		app := fiber.New()
		app.Get("/minute/:code", marketMinuteCandles(&Deps{}))
		r, e := app.Test(httptest.NewRequest("GET", "/minute/005930?"+q, nil))
		if e != nil {
			t.Fatal(e)
		}
		r.Body.Close()
		if r.StatusCode != 400 {
			t.Fatalf("%s -> %d", q, r.StatusCode)
		}
	}
	if _, today, e := todayQuery("market=J&period=3m&days=1&from=20260901"); e != nil || today {
		t.Fatal("legacy query changed")
	}
}
func TestN13U11Retained3mResponsesShowDateAndLimitDefect(t *testing.T) {
	root := filepath.Join("..", "..", "..", "..", "docs", "jobs", "archive", "n13-rebuttal-20260907", "u11-raw")
	for _, session := range []string{"J", "NX", "UN"} {
		pair := map[int][]minuteOutCandle{}
		todayCount := map[int]int{}
		for _, limit := range []int{130, 1000} {
			b, e := os.ReadFile(filepath.Join(root, fmt.Sprintf("000660-%s-3m-%d.json", session, limit)))
			if e != nil {
				t.Fatal(e)
			}
			var p struct {
				Period  string            `json:"period"`
				Candles []minuteOutCandle `json:"candles"`
			}
			if json.Unmarshal(b, &p) != nil || p.Period != "3m" || len(p.Candles) != limit {
				t.Fatal("retained fixture shape")
			}
			pair[limit] = p.Candles
			for i, c := range p.Candles {
				if i > 0 && p.Candles[i-1].Ts >= c.Ts {
					t.Fatal("unsorted")
				}
				if time.Unix(c.Ts, 0).In(kstZone).Format("2006-01-02") == "2026-09-07" {
					todayCount[limit]++
				}
			}
		}
		if !reflect.DeepEqual(pair[130], pair[1000][870:]) {
			t.Fatal("130 suffix drift")
		}
		if session == "J" {
			if todayCount[130] != 128 || todayCount[1000] != 128 {
				t.Fatal(todayCount)
			}
		} else if todayCount[130] != 130 || todayCount[1000] != 172 {
			t.Fatal(todayCount)
		}
	}
}
func TestN13U11OverlayUsesAuthoritativeSlotsAndFacts(t *testing.T) {
	for _, session := range []string{"J", "NX", "UN"} {
		p, d, b, e := decodeTodayCore(n13TodayFixture(t, session), "005930", session)
		if e != nil {
			t.Fatal(e)
		}
		previousCount := len(b)
		overlayToday(p, d, b, nil, "")
		if len(p["candles"].([]minuteOutCandle)) != previousCount {
			t.Fatal("unknown optional feed erased base")
		}
		candidate := todayFeedCandidate{Bar: minuteOutCandle{Ts: d.SourceSlots[0].Ts, O: 100, H: 103, L: 99, C: 102, V: 10, Source: "feed", CaptureCoverage: "complete", Finality: "final"}, Venue: d.Venue, Generation: "owner-generation", ObservedUntil: d.SourceSlots[0].End}
		before := candidate
		before.Bar.Ts -= 86400
		future := candidate
		future.ObservedUntil = time.Date(2027, 1, 1, 0, 0, 0, 0, time.UTC).Unix()
		other := candidate
		other.Venue = "other"
		unknown := candidate
		unknown.Generation = ""
		overlayToday(p, d, b, []todayFeedCandidate{before, future, other, unknown}, d.Venue)
		coverage := p["coverage"].(todayCoverage)
		if len(coverage.Rejected) != 4 || len(p["candles"].([]minuteOutCandle)) != previousCount {
			t.Fatalf("candidate isolation %s %#v", session, coverage)
		}
		if session == "J" && p["expected_bucket"] != nil {
			t.Fatal("J after close requested 16:57")
		}
		ts := time.Date(2026, 9, 4, 15, 30, 0, 0, kstZone).Unix()
		_, found := todayFindSlot(d.Slots, ts)
		if found != (session != "NX") {
			t.Fatal("SinglePrint axis")
		}
	}
}
func TestN13U11TodaySchemaAndOldCoreFailure(t *testing.T) {
	original := n13TodayFixture(t, "J")
	p, d, b, e := decodeTodayCore(original, "005930", "J")
	if e != nil {
		t.Fatal(e)
	}
	if len(b) != 128 || b[126].V != 91144 || d.Coverage.Observed != 128 {
		t.Fatal("actual producer OHLCV/coverage mismatch")
	}
	wire, e := json.Marshal(p)
	if e != nil {
		t.Fatal(e)
	}
	if out := os.Getenv("N13_U11_GO_FIXTURE_OUT"); out != "" {
		if e = os.WriteFile(out, wire, 0600); e != nil {
			t.Fatal(e)
		}
	}
	var fields map[string]json.RawMessage
	json.Unmarshal(original, &fields)
	for _, key := range []string{"schema_version", "mode", "symbol", "market_session", "venue", "period", "trading_date", "timezone", "as_of", "data_as_of", "window", "calendar_state", "calendar_basis", "calendar_proof", "calendar_axes", "candle_slot_contract_sha256", "source_generation", "expected_slots", "source_slots", "execution_windows", "candles", "coverage_status", "day_final", "coverage", "window_status", "empty_kind", "empty_reason", "error", "current_bar_state", "current_bar_ts", "expected_bucket"} {
		copy := map[string]json.RawMessage{}
		for k, v := range fields {
			copy[k] = v
		}
		delete(copy, key)
		body, _ := json.Marshal(copy)
		if _, _, _, err := decodeTodayCore(body, "005930", "J"); err == nil {
			t.Fatalf("accepted absent %s", key)
		}
	}
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) { io.WriteString(w, `{"candles":[],"period":"3m"}`) }))
	defer server.Close()
	app := fiber.New()
	app.Get("/minute/:code", marketMinuteCandles(&Deps{RustEngine: server.URL}))
	response, e := app.Test(httptest.NewRequest("GET", "/minute/005930?market=J&period=3m&window=today", nil))
	if e != nil {
		t.Fatal(e)
	}
	defer response.Body.Close()
	if response.StatusCode != 502 {
		t.Fatal("old core accepted")
	}
	for _, replacement := range []string{`"yesterday"`, `null`} {
		copy := strings.Replace(string(original), `"mode": "today"`, `"mode": `+replacement, 1)
		if _, _, _, e := decodeTodayCore([]byte(copy), "005930", "J"); e == nil {
			t.Fatal("malformed accepted")
		}
	}
}

func TestN13U11TodayNestedFieldsAndTypedEmpty(t *testing.T) {
	original := n13TodayFixture(t, "J")
	var root map[string]any
	if err := json.Unmarshal(original, &root); err != nil {
		t.Fatal(err)
	}
	for _, path := range [][]string{
		{"window", "start_ts"}, {"coverage", "observed_count"},
		{"source_generation", "feed"}, {"calendar_proof", "proof_id"},
	} {
		var p map[string]any
		json.Unmarshal(original, &p)
		delete(p[path[0]].(map[string]any), path[1])
		b, _ := json.Marshal(p)
		if _, _, _, e := decodeTodayCore(b, "005930", "J"); e == nil {
			t.Fatalf("accepted missing %v", path)
		}
	}
	for _, array := range []string{"expected_slots", "source_slots"} {
		for _, key := range []string{"ts", "ts_end", "settled_at", "kind", "provenance", "provider_partial_policies"} {
			for _, null := range []bool{false, true} {
				var p map[string]any
				json.Unmarshal(original, &p)
				row := p[array].([]any)[0].(map[string]any)
				if null {
					row[key] = nil
				} else {
					delete(row, key)
				}
				b, _ := json.Marshal(p)
				if _, _, _, e := decodeTodayCore(b, "005930", "J"); e == nil {
					t.Fatalf("accepted %s.%s null=%t", array, key, null)
				}
			}
		}
	}
	for _, invalid := range []string{"future-enum", ""} {
		var p map[string]any
		json.Unmarshal(original, &p)
		p["expected_slots"].([]any)[0].(map[string]any)["kind"] = invalid
		b, _ := json.Marshal(p)
		if _, _, _, e := decodeTodayCore(b, "005930", "J"); e == nil {
			t.Fatal("accepted slot enum")
		}
	}
	// Optional legacy facts may be null on a valid typed empty response.
	root["candles"] = []any{}
	root["data_as_of"] = nil
	root["latest_bar_date"] = nil
	root["day_final"] = false
	root["coverage_status"] = "unavailable"
	root["coverage"].(map[string]any)["observed_count"] = 0
	// A reached empty day still reports every settled required slot as missing.
	// Omitting these facts was itself the malformed coverage admitted by R2.
	missing := []any{}
	for _, raw := range root["expected_slots"].([]any) {
		missing = append(missing, map[string]any{"ts": raw.(map[string]any)["ts"], "reason": "missing_required_source_slot"})
	}
	root["coverage"].(map[string]any)["missing_slots"] = missing
	for _, status := range []string{"no_data", "fetch_failed"} {
		root["window_status"] = status
		root["empty_reason"] = status
		body, _ := json.Marshal(root)
		p, d, b, e := decodeTodayCore(body, "005930", "J")
		if e != nil {
			t.Fatalf("typed %s: %v", status, e)
		}
		overlayToday(p, d, b, nil, "")
		if p["window_status"] != status || p["day_final"] != false || len(p["candles"].([]minuteOutCandle)) != 0 {
			t.Fatalf("empty facts %s", status)
		}
	}
}

func TestN13U11OverlayFormingConflictAndGeneration(t *testing.T) {
	original := n13TodayFixture(t, "J")
	p, d, b, e := decodeTodayCore(original, "005930", "J")
	if e != nil {
		t.Fatal(e)
	}
	slot := d.SourceSlots[0]
	candidate := todayFeedCandidate{Bar: minuteOutCandle{Ts: slot.Ts, O: 100, H: 103, L: 99, C: 102, V: 10, Source: "feed", CaptureCoverage: "partial", Finality: "forming"}, Venue: "krx", Generation: "actual-generation", ObservedUntil: slot.End}
	overlayToday(p, d, b, []todayFeedCandidate{candidate}, "krx")
	if !reflect.DeepEqual(p["candles"], b) {
		t.Fatal("partial feed replaced complete provider")
	}
	p, d, _, _ = decodeTodayCore(original, "005930", "J")
	d.AsOf = time.Unix(slot.End+30, 0).UTC().Format(time.RFC3339)
	d.DataAsOf = nil
	p["candles"] = []minuteOutCandle{}
	p["data_as_of"] = nil
	p["day_final"] = false
	overlayToday(p, d, nil, []todayFeedCandidate{candidate}, "krx")
	out := p["candles"].([]minuteOutCandle)
	if len(out) != 1 || out[0].Finality != "forming" || out[0].CaptureCoverage != "partial" || p["coverage_status"] != "partial" {
		t.Fatalf("forming %+v", out)
	}
	generation := p["source_generation"].(map[string]any)["feed"].([]map[string]any)
	if len(generation) != 1 || generation[0]["generation_id"] != "actual-generation" || p["data_as_of"] != time.Unix(slot.End, 0).UTC().Format(time.RFC3339) {
		t.Fatal("adopted provenance lost")
	}
	p, d, _, _ = decodeTodayCore(original, "005930", "J")
	d.AsOf = time.Unix(slot.End+30, 0).UTC().Format(time.RFC3339)
	conflict := candidate
	conflict.Bar.C = 101
	overlayToday(p, d, nil, []todayFeedCandidate{candidate, conflict, candidate}, "krx")
	if len(p["candles"].([]minuteOutCandle)) != 0 || len(p["coverage"].(todayCoverage).Rejected) != 1 {
		t.Fatal("conflict resurrected")
	}
}
