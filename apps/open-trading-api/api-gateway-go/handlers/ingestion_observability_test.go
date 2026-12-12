package handlers

// N7S9 exercises the actual fixed public router and the independent system
// projection. An httptest transport supplies every byte; no broker is reachable.
import (
	"encoding/json"
	"io"
	"net/http"
	"net/http/httptest"
	"strings"
	"sync/atomic"
	"testing"
	"time"

	"github.com/gofiber/fiber/v2"
)

func TestN7S9FixedProxyPreservesCursorTypedErrorsAndBounds(t *testing.T) {
	var calls atomic.Int32
	upstream := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		calls.Add(1)
		if r.Method != "GET" {
			t.Errorf("unexpected mutation %s", r.Method)
		}
		if r.URL.Path == "/api/candles/ingestion/summary" {
			io.WriteString(w, strings.Repeat(" ", 256<<10)+"{}")
			return
		}
		if r.URL.Query().Get("cursor") == "expired" {
			w.WriteHeader(410)
			io.WriteString(w, `{"error":{"code":"snapshot_expired"}}`)
			return
		}
		if r.URL.RawQuery != "owner=us_incremental&limit=2&source=none&held=true&issue_kind=ls_missing_outblock" {
			t.Errorf("query was changed: %s", r.URL.RawQuery)
		}
		io.WriteString(w, `{"schema_version":1,"rows":[{"proof_ids":["one","two"],"tx_id":null}]}`)
	}))
	defer upstream.Close()
	app := fiber.New()
	RegisterCandleIngestionPublic(app.Group("/api/candles/ingestion"), &Deps{RustEngine: upstream.URL})
	for _, q := range []string{"limit=0", "limit=201", "limit=1&limit=2", "path=/tmp/private", "owner=unknown"} {
		response, err := app.Test(httptest.NewRequest("GET", "/api/candles/ingestion/coordinates?"+q, nil))
		if err != nil {
			t.Fatal(err)
		}
		response.Body.Close()
		if response.StatusCode != 400 {
			t.Fatalf("%s = %d", q, response.StatusCode)
		}
	}
	if calls.Load() != 0 {
		t.Fatal("invalid queries reached core")
	}
	response, err := app.Test(httptest.NewRequest("GET", "/api/candles/ingestion/coordinates?owner=us_incremental&limit=2&source=none&held=true&issue_kind=ls_missing_outblock", nil))
	if err != nil {
		t.Fatal(err)
	}
	body, _ := io.ReadAll(response.Body)
	response.Body.Close()
	if response.StatusCode != 200 || !strings.Contains(string(body), `["one","two"]`) {
		t.Fatalf("lost proof array: %s", body)
	}
	response, _ = app.Test(httptest.NewRequest("GET", "/api/candles/ingestion/requests?cursor=expired", nil))
	body, _ = io.ReadAll(response.Body)
	response.Body.Close()
	if response.StatusCode != 410 || !strings.Contains(string(body), "snapshot_expired") {
		t.Fatal("typed expiration lost")
	}
	response, _ = app.Test(httptest.NewRequest("GET", "/api/candles/ingestion/summary", nil))
	response.Body.Close()
	if response.StatusCode != 503 {
		t.Fatal("oversized summary accepted")
	}
}

func TestB33BS2DSecurityKeyQueryBounds(t *testing.T) {
	upstream := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		io.WriteString(w, `{"ok":true}`)
	}))
	defer upstream.Close()
	app := fiber.New()
	RegisterCandleIngestionPublic(app.Group("/api/candles/ingestion"), &Deps{RustEngine: upstream.URL})
	// 96B is the global `UsSecurityKey` cap; 129B must never reach the core.
	key96 := strings.Repeat("a", 96)
	key129 := strings.Repeat("a", 129)
	for _, route := range []string{"requests", "coordinates", "expected-coordinates"} {
		prefix := ""
		if route != "requests" {
			prefix = "owner=us_incremental&"
		}
		ok, err := app.Test(httptest.NewRequest("GET", "/api/candles/ingestion/"+route+"?"+prefix+"security_key="+key96, nil))
		if err != nil {
			t.Fatal(err)
		}
		ok.Body.Close()
		if ok.StatusCode != http.StatusOK {
			t.Fatalf("%s accepted 96B key with %d", route, ok.StatusCode)
		}
		bad, err := app.Test(httptest.NewRequest("GET", "/api/candles/ingestion/"+route+"?"+prefix+"security_key="+key129, nil))
		if err != nil {
			t.Fatal(err)
		}
		bad.Body.Close()
		if bad.StatusCode != http.StatusBadRequest {
			t.Fatalf("%s accepted 129B key with %d", route, bad.StatusCode)
		}
	}
}

func TestN15SupplyUnavailableCoordinatePassesGateway(t *testing.T) {
	const upstreamPage = `{"schema_version":1,"population":"retained_coordinate_states","owner":"us_incremental","snapshot_id":"us-1","observed_at":"2026-09-04T00:00:00Z","total":1,"returned_count":1,"next_cursor":null,"rows":[{"coverage_state":"supply_unavailable","last_error_class":"supply_unavailable"}]}`
	upstream := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if r.URL.Query().Get("coverage_state") != "supply_unavailable" || r.URL.Query().Get("error_class") != "supply_unavailable" {
			t.Errorf("supply filters lost: %s", r.URL.RawQuery)
		}
		io.WriteString(w, upstreamPage)
	}))
	defer upstream.Close()
	app := fiber.New()
	RegisterCandleIngestionPublic(app.Group("/api/candles/ingestion"), &Deps{RustEngine: upstream.URL})
	response, err := app.Test(httptest.NewRequest("GET", "/api/candles/ingestion/coordinates?owner=us_incremental&coverage_state=supply_unavailable&error_class=supply_unavailable", nil))
	if err != nil {
		t.Fatal(err)
	}
	defer response.Body.Close()
	body, _ := io.ReadAll(response.Body)
	if response.StatusCode != http.StatusOK || string(body) != upstreamPage {
		t.Fatalf("coordinate changed: status=%d body=%s", response.StatusCode, body)
	}
}

func TestN7S9SystemSummaryKeepsOtherBlocksAndLegacyInventory(t *testing.T) {
	raw := `{"schema_version":3,"ingestion_observability":{"schema_version":1,"served_at":"2026-09-04T00:00:00Z","ectl":BLOCK,"kr_incremental":BLOCK,"us_incremental":{"coverage_complete":true}},"coverage":{"r1":{"rows":3,"target_satisfied":true}}}`
	block := `{"authority":"ectl_request_ledger","scope":"retained_request_history","unit":"request","snapshot_id":"ectl-1","observed_at":"2026-09-04T00:00:00Z","source_updated_at":null,"availability":"available","reason":"expected_bucket_evidence_not_projected","target":null,"coverage_state":"unavailable","coverage_complete":false,"reported_coverage_complete":null,"total":2,"processed_count":2,"processing_rate_percent":100,"coverage_rate_percent":null,"blocker_count":null,"projection_age_ms":0,"projection_stale":false,"target_freshness":"not_evaluated","evidence_level":"request_state_reported","current_store_verification":"not_performed","calendar_wait":{"krx":{"since_target_date":"2026-09-04","open_days":2}},"raw_response":"SECRET"}`
	var payload map[string]any
	if err := json.Unmarshal([]byte(strings.ReplaceAll(raw, "BLOCK", block)), &payload); err != nil {
		t.Fatal(err)
	}
	result := probeResult{probe: sanitizedProbe{Status: "healthy"}, payload: payload}
	summary := ingestionObservationSummary(result)
	if asMap(summary["ectl"])["coverage_complete"] != false || asMap(summary["us_incremental"])["status"] != "protocol_error" {
		t.Fatalf("wrong independent blocks: %#v", summary)
	}
	if asMap(asMap(asMap(summary["kr_incremental"])["calendar_wait"])["krx"])["open_days"] != float64(2) {
		t.Fatalf("calendar wait map lost: %#v", summary["kr_incremental"])
	}
	body, _ := json.Marshal(summary)
	if strings.Contains(string(body), "SECRET") {
		t.Fatal("raw extra field leaked")
	}
	old := candleInventorySummary(result)
	if old["target_complete_series"] != 1 {
		t.Fatal("E6 compatibility changed")
	}
	payload["schema_version"] = float64(4)
	if ingestionObservationSummary(result)["status"] != "unsupported_version" {
		t.Fatal("future schema guessed")
	}
}

func TestIngestionObservabilitySupersession(t *testing.T) {
	block := map[string]any{
		"authority": "us_update_checkpoint", "scope": "frozen_run_with_retained_isolation", "unit": "planned_leg", "availability": "available", "coverage_state": "reported_incomplete", "target_freshness": "not_evaluated", "evidence_level": "checkpoint_reported", "current_store_verification": "not_performed",
		"snapshot_id": nil, "observed_at": nil, "source_updated_at": nil, "reason": nil, "target": nil, "coverage_complete": false, "projection_stale": false, "reported_coverage_complete": false,
		"total": float64(4), "processed_count": float64(2), "processing_rate_percent": float64(50), "coverage_rate_percent": float64(50), "blocker_count": float64(0), "projection_age_ms": float64(0),
	}
	raw := map[string]any{"schema_version": float64(1), "us_incremental": block}
	result := probeResult{probe: sanitizedProbe{Status: "healthy"}, payload: map[string]any{"schema_version": float64(3), "ingestion_observability": raw}}
	block["superseded_count"] = float64(2)
	block["last_superseded"] = map[string]any{"campaign_id": "old", "next_leg": float64(2)}
	got := asMap(ingestionObservationSummary(result)["us_incremental"])
	if got["superseded_count"] != float64(2) || asMap(got["last_superseded"])["next_leg"] != float64(2) {
		t.Fatalf("supersession evidence lost: %#v", got)
	}
	block["isolated_truncated"] = true
	block["isolated_total_count"] = float64(128001)
	got = asMap(ingestionObservationSummary(result)["us_incremental"])
	if got["isolated_truncated"] != true || got["isolated_total_count"] != float64(128001) {
		t.Fatalf("isolated truncation evidence lost: %#v", got)
	}
	backlog := map[string]any{
		"effective_rate_calls_per_sec": nil, "effective_rate_status": "예상 불가",
		"overhead_factor": 1.15, "eviction_risk_threshold_ratio": 0.75, "max_lag_hours": 48.0,
		"queued_backlog_count": 2.0, "window_completed_count": 1.0, "rolling_window_eviction_risk_count": 0.0,
		"last_error": "private",
	}
	block["minute_backlog"] = backlog
	got = asMap(ingestionObservationSummary(result)["us_incremental"])
	if projected := asMap(got["minute_backlog"]); len(projected) != 8 || projected["effective_rate_calls_per_sec"] != nil || projected["effective_rate_status"] != "예상 불가" || projected["queued_backlog_count"] != 2.0 {
		t.Fatalf("minute backlog projection lost data or leaked private fields: %#v", got)
	}
	backlog["effective_rate_calls_per_sec"] = 2.0
	backlog["effective_rate_status"] = "추정"
	got = asMap(ingestionObservationSummary(result)["us_incremental"])
	if asMap(got["minute_backlog"])["effective_rate_calls_per_sec"] != 2.0 {
		t.Fatalf("minute key recovery missing: %#v", got)
	}
	block["last_superseded"] = nil
	got = asMap(ingestionObservationSummary(result)["us_incremental"])
	if value, exists := got["last_superseded"]; !exists || value != nil {
		t.Fatalf("null supersession summary lost: %#v", got)
	}
	for _, invalid := range []struct {
		field string
		value any
	}{
		{"superseded_count", float64(-1)},
		{"superseded_count", float64(1.5)},
		{"superseded_count", nil},
		{"last_superseded", []any{}},
		{"last_superseded", map[string]any{"last_error": "private"}},
	} {
		previous := block[invalid.field]
		block[invalid.field] = invalid.value
		got = asMap(ingestionObservationSummary(result)["us_incremental"])
		if got["status"] != "protocol_error" {
			t.Errorf("invalid %s accepted: %#v", invalid.field, got)
		}
		block[invalid.field] = previous
	}
}

// QA-B-FIX-A: the public proxy must let the core own its bounded cold deadline.
func TestObservationColdDeadlineAndUnavailable(t *testing.T) {
	old := httpClientFactory
	defer func() { httpClientFactory = old }()
	var timeout time.Duration
	httpClientFactory = func(value time.Duration) *http.Client { timeout = value; return &http.Client{Timeout: value} }
	upstream := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		w.WriteHeader(503)
		io.WriteString(w, `{"error":{"code":"projection_timeout","availability":"unavailable"}}`)
	}))
	defer upstream.Close()
	app := fiber.New()
	RegisterCandleIngestionPublic(app.Group("/api/candles/ingestion"), &Deps{RustEngine: upstream.URL})
	response, err := app.Test(httptest.NewRequest("GET", "/api/candles/ingestion/summary", nil))
	if err != nil {
		t.Fatal(err)
	}
	defer response.Body.Close()
	body, _ := io.ReadAll(response.Body)
	if timeout <= 15*time.Second || timeout > 20*time.Second || response.StatusCode != 503 || !strings.Contains(string(body), "projection_timeout") {
		t.Fatalf("cold deadline/typed failure lost: %v %s", timeout, body)
	}
	block := map[string]any{
		"authority": "us_update_checkpoint", "scope": "frozen_run_with_retained_isolation", "unit": "planned_leg", "availability": "unavailable", "coverage_state": "unavailable", "target_freshness": "not_evaluated", "evidence_level": "checkpoint_reported", "current_store_verification": "not_performed",
		"snapshot_id": nil, "observed_at": nil, "source_updated_at": nil, "reason": "projection_unavailable", "target": nil, "market_timezone": "America/New_York", "coverage_complete": false, "projection_stale": true, "reported_coverage_complete": nil,
		"total": nil, "processed_count": nil, "processing_rate_percent": nil, "coverage_rate_percent": nil, "blocker_count": nil, "projection_age_ms": nil,
	}
	raw := map[string]any{"schema_version": float64(1), "us_period_incremental": block}
	result := probeResult{probe: sanitizedProbe{Status: "healthy"}, payload: map[string]any{"schema_version": float64(3), "ingestion_observability": raw}}
	got := asMap(ingestionObservationSummary(result)["us_period_incremental"])
	if got["availability"] != "unavailable" || got["coverage_complete"] != false {
		t.Fatalf("valid unavailable rejected: %#v", got)
	}
	block["availability"] = "invented"
	if asMap(ingestionObservationSummary(result)["us_period_incremental"])["status"] != "protocol_error" {
		t.Fatal("unknown availability accepted")
	}
}

func TestBT70B3TimeframeProgressProxyRejectsQuery(t *testing.T) {
	var calls atomic.Int32
	upstream := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		calls.Add(1)
		if r.URL.Path != "/api/candles/ingestion/timeframe-progress" || r.URL.RawQuery != "" {
			t.Errorf("unexpected upstream %s?%s", r.URL.Path, r.URL.RawQuery)
		}
		io.WriteString(w, `{"schema_version":1,"markets":[]}`)
	}))
	defer upstream.Close()
	app := fiber.New()
	RegisterCandleIngestionPublic(app.Group("/api/candles/ingestion"), &Deps{RustEngine: upstream.URL})
	response, err := app.Test(httptest.NewRequest("GET", "/api/candles/ingestion/timeframe-progress?limit=1", nil))
	if err != nil {
		t.Fatal(err)
	}
	response.Body.Close()
	if response.StatusCode != 400 || calls.Load() != 0 {
		t.Fatalf("query accepted: %d calls=%d", response.StatusCode, calls.Load())
	}
	response, err = app.Test(httptest.NewRequest("GET", "/api/candles/ingestion/timeframe-progress", nil))
	if err != nil {
		t.Fatal(err)
	}
	body, _ := io.ReadAll(response.Body)
	response.Body.Close()
	if response.StatusCode != 200 || !strings.Contains(string(body), `"schema_version":1`) {
		t.Fatalf("proxy failed: %d %s", response.StatusCode, body)
	}
}
