package handlers

import (
	"bytes"
	"io"
	"mime/multipart"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"strings"
	"testing"

	"github.com/gofiber/fiber/v2"
)

const sampleIntradayTemplateYAML = `version: "1.0"
metadata:
  name: "인트라데이 테스트 전략"
  description: "리스크/시간 메타 검증"
  tags: [intraday, test]
strategy:
  id: intraday_test_strategy
  category: custom
  indicators:
    - id: time_window_guard
      alias: session_gate
      params:
        allow_entry_after_hhmm: 910
        allow_entry_before_hhmm: 1445
        force_exit_at_hhmm: 1510
        allow_overnight: 0
    - id: adaptive_exit
      alias: adaptive_exit_1
      params:
        bull_floor: 55
        overheat_rsi: 78
        base_trail_pct: 2.0
        bull_trail_pct: 3.5
  entry:
    logic: AND
    conditions:
      - indicator: close
        operator: greater_than
        compare_to: open
  exit:
    logic: OR
    conditions:
      - indicator: close
        operator: less_than
        compare_to: open
risk:
  stop_loss:
    enabled: true
    percent: 2.5
  time_stop:
    enabled: true
    force_exit_at_hhmm: "15:10"
  entry_window:
    enabled: true
    allow_entry_after_hhmm: "09:10"
    allow_entry_before_hhmm: "14:45"
    allow_overnight: false
  trailing_stop:
    enabled: true
    percent: 3
    bull_percent: 6
    activation_profit_pct: 2
  profit_protect:
    enabled: true
    activation_profit_pct: 4.0
    protect_profit_pct: 1.5
  regime_guard:
    enabled: true
    bull_floor: 55
    regime_lookback: 10
    rsi_period: 14
    trend_period: 20
    bull_sell_fraction: 0.5
  max_daily_buys_per_symbol: 3
watch_bot:
  signal_timeframe: 15m
  time_window:
    allow_entry_after_hhmm: "09:10"
    allow_entry_before_hhmm: "14:45"
    force_exit_at_hhmm: "15:10"
    allow_overnight: false
  execution_costs:
    commission_rate_pct: 0.015
    tax_rate_pct: 0.2
    slippage_rate_pct: 0.1
  note: "장중 intraday 운용 기본값"
`

const sampleAlgorithmGraphTemplateYAML = `version: "1.0"
metadata:
  name: "알고리즘 그래프 전략"
  description: "graph metadata 노출 검증"
  tags: [graph, builder]
strategy:
  id: algorithm_graph_test
  category: custom
  version: 2
  builder_mode: algorithm_graph
  param_groups:
    trend_shared:
      title: "추세 공유"
  params:
    ema_period:
      type: number
      default: 20
      group: trend_shared
  state:
    variables:
      - id: highest_since_entry
        name: highest_since_entry
        value_type: number
        initial_value: null
        scope: per_symbol
  graph:
    entry_trigger: bar_close
    entrypoints:
      - id: trigger_bar_close
        trigger: bar_close
    nodes:
      - id: trigger_bar_close
        kind: trigger
      - id: indicator_trend
        kind: indicator
        data:
          indicator_id: ema
          param_group: trend_shared
      - id: expr_gate
        kind: condition
        data:
          mode: expression
      - id: write_state
        kind: state
        data:
          variable: highest_since_entry
          state_action: write
      - id: loop_monitor
        kind: flow
    edges:
      - id: edge_trigger_indicator
        source: trigger_bar_close
        target: indicator_trend
      - id: edge_loop
        source: loop_monitor
        target: trigger_bar_close
        branch: loop
  entry:
    logic: AND
    conditions:
      - indicator: close
        operator: greater_than
        compare_to: open
  exit:
    logic: OR
    conditions:
      - indicator: close
        operator: less_than
        compare_to: open
`

func TestImportStrategyReturnsStructuredMetadata(t *testing.T) {
	t.Parallel()

	tmp := t.TempDir()
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if r.URL.Path != "/api/strategy/validate" {
			t.Fatalf("unexpected rust path: %s", r.URL.Path)
		}
		w.Header().Set("Content-Type", "application/json")
		_, _ = w.Write([]byte(`{"status":"success","report":{"valid":true,"errors":[],"warnings":[],"summary":{"name":"테스트 전략"}}}`))
	}))
	defer server.Close()

	app := fiber.New()
	RegisterFiles(app.Group("/api/files"), &Deps{RustEngine: server.URL, DataRoot: tmp})

	body := &bytes.Buffer{}
	writer := multipart.NewWriter(body)
	part, err := writer.CreateFormFile("file", "imported.yaml")
	if err != nil {
		t.Fatalf("CreateFormFile: %v", err)
	}
	if _, err := io.Copy(part, strings.NewReader(sampleStrategyYAML)); err != nil {
		t.Fatalf("copy yaml: %v", err)
	}
	if err := writer.Close(); err != nil {
		t.Fatalf("writer.Close: %v", err)
	}

	req := httptest.NewRequest(http.MethodPost, "/api/files/import", body)
	req.Header.Set(fiber.HeaderContentType, writer.FormDataContentType())
	resp, err := app.Test(req)
	if err != nil {
		t.Fatalf("app.Test returned error: %v", err)
	}
	defer resp.Body.Close()

	respBody := readBody(t, resp.Body)
	if !strings.Contains(respBody, `"success":true`) || !strings.Contains(respBody, `"id":"custom:mean_reversion"`) {
		t.Fatalf("unexpected import response: %s", respBody)
	}
	if _, err := os.Stat(filepath.Join(tmp, "shared", "strategies", "custom_mean_reversion.kis.yaml")); err != nil {
		t.Fatalf("expected imported strategy file: %v", err)
	}
}

func TestTemplatesEndpointsReturnMetadataAndHidePythonStubRoute(t *testing.T) {
	t.Parallel()

	tmp := t.TempDir()
	templatesDir := filepath.Join(tmp, "backtester", "templates")
	if err := os.MkdirAll(templatesDir, 0o755); err != nil {
		t.Fatalf("mkdir templates: %v", err)
	}
	if err := os.WriteFile(filepath.Join(templatesDir, "golden_cross.kis.yaml"), []byte(sampleStrategyYAML), 0o644); err != nil {
		t.Fatalf("write template: %v", err)
	}

	app := fiber.New()
	RegisterFiles(app.Group("/api/files"), &Deps{DataRoot: tmp})

	listReq := httptest.NewRequest(http.MethodGet, "/api/files/templates", nil)
	listResp, err := app.Test(listReq)
	if err != nil {
		t.Fatalf("list templates: %v", err)
	}
	defer listResp.Body.Close()
	listBody := readBody(t, listResp.Body)
	if !strings.Contains(listBody, `"success":true`) || !strings.Contains(listBody, `"name":"테스트 전략"`) {
		t.Fatalf("unexpected templates body: %s", listBody)
	}

	pythonReq := httptest.NewRequest(http.MethodGet, "/api/files/templates/golden_cross/python", nil)
	pythonResp, err := app.Test(pythonReq)
	if err != nil {
		t.Fatalf("template python: %v", err)
	}
	defer pythonResp.Body.Close()
	if pythonResp.StatusCode != http.StatusNotFound {
		pythonBody := readBody(t, pythonResp.Body)
		t.Fatalf("expected python route removal, got %d body=%s", pythonResp.StatusCode, pythonBody)
	}
}

func TestTemplatesEndpointsExposeIntradayRiskAndWatchBotMetadata(t *testing.T) {
	t.Parallel()

	tmp := t.TempDir()
	templatesDir := filepath.Join(tmp, "backtester", "templates")
	if err := os.MkdirAll(templatesDir, 0o755); err != nil {
		t.Fatalf("mkdir templates: %v", err)
	}
	if err := os.WriteFile(filepath.Join(templatesDir, "intraday_test_strategy.kis.yaml"), []byte(sampleIntradayTemplateYAML), 0o644); err != nil {
		t.Fatalf("write template: %v", err)
	}

	app := fiber.New()
	RegisterFiles(app.Group("/api/files"), &Deps{DataRoot: tmp})

	listReq := httptest.NewRequest(http.MethodGet, "/api/files/templates", nil)
	listResp, err := app.Test(listReq)
	if err != nil {
		t.Fatalf("list templates: %v", err)
	}
	defer listResp.Body.Close()
	listBody := readBody(t, listResp.Body)
	for _, expected := range []string{
		`"id":"intraday_test_strategy"`,
		`"recommended_timeframe":"15m"`,
		`"allow_entry_after_hhmm":"09:10"`,
		`"force_exit_at_hhmm":"15:10"`,
		`"stop_loss_pct":2.5`,
		`"trailing_stop_bull_pct":6`,
		`"activation_profit_pct":4`,
		`"bull_floor":55`,
		`"max_daily_buys_per_symbol":3`,
		`"execution_cost_defaults":{"commission_rate_pct":0.015,"tax_rate_pct":0.2,"slippage_rate_pct":0.1}`,
	} {
		if !strings.Contains(listBody, expected) {
			t.Fatalf("templates list missing %s in body: %s", expected, listBody)
		}
	}

	detailReq := httptest.NewRequest(http.MethodGet, "/api/files/templates/intraday_test_strategy", nil)
	detailResp, err := app.Test(detailReq)
	if err != nil {
		t.Fatalf("template detail: %v", err)
	}
	defer detailResp.Body.Close()
	detailBody := readBody(t, detailResp.Body)
	for _, expected := range []string{
		`"recommended_timeframe":"15m"`,
		`"allow_entry_before_hhmm":"14:45"`,
		`"allow_overnight":false`,
		`"note":"장중 intraday 운용 기본값"`,
		`"time_stop":{"force_exit_at_hhmm":"15:10"}`,
		`"entry_window":{"allow_entry_after_hhmm":"09:10","allow_entry_before_hhmm":"14:45","allow_overnight":false}`,
		`"trailing_stop_pct":3,"trailing_stop_bull_pct":6,"trailing_stop_activation_profit_pct":2`,
		`"profit_protect":{"activation_profit_pct":4,"protect_profit_pct":1.5}`,
		`"regime_guard":{"bull_floor":55,"regime_lookback":10,"rsi_period":14,"trend_period":20,"bull_sell_fraction":0.5}`,
		`"max_daily_buys_per_symbol":3`,
		`"execution_cost_defaults":{"commission_rate_pct":0.015,"tax_rate_pct":0.2,"slippage_rate_pct":0.1}`,
	} {
		if !strings.Contains(detailBody, expected) {
			t.Fatalf("template detail missing %s in body: %s", expected, detailBody)
		}
	}
}

func TestTemplatesEndpointsExposeAlgorithmGraphMetadata(t *testing.T) {
	t.Parallel()

	tmp := t.TempDir()
	templatesDir := filepath.Join(tmp, "backtester", "templates")
	if err := os.MkdirAll(templatesDir, 0o755); err != nil {
		t.Fatalf("mkdir templates: %v", err)
	}
	if err := os.WriteFile(filepath.Join(templatesDir, "algorithm_graph_test.kis.yaml"), []byte(sampleAlgorithmGraphTemplateYAML), 0o644); err != nil {
		t.Fatalf("write template: %v", err)
	}

	app := fiber.New()
	RegisterFiles(app.Group("/api/files"), &Deps{DataRoot: tmp})

	listReq := httptest.NewRequest(http.MethodGet, "/api/files/templates", nil)
	listResp, err := app.Test(listReq)
	if err != nil {
		t.Fatalf("list templates: %v", err)
	}
	defer listResp.Body.Close()
	listBody := readBody(t, listResp.Body)
	for _, expected := range []string{
		`"id":"algorithm_graph_test"`,
		`"strategy_version":2`,
		`"builder_mode":"algorithm_graph"`,
		`"param_group_count":1`,
		`"state_variable_count":1`,
		`"graph_summary":{"entry_trigger":"bar_close","entrypoint_count":1,"node_count":5,"edge_count":2`,
		`"expression_condition_count":1`,
		`"state_write_count":1`,
		`"loop_edge_count":1`,
	} {
		if !strings.Contains(listBody, expected) {
			t.Fatalf("templates list missing %s in body: %s", expected, listBody)
		}
	}

	detailReq := httptest.NewRequest(http.MethodGet, "/api/files/templates/algorithm_graph_test", nil)
	detailResp, err := app.Test(detailReq)
	if err != nil {
		t.Fatalf("template detail: %v", err)
	}
	defer detailResp.Body.Close()
	detailBody := readBody(t, detailResp.Body)
	for _, expected := range []string{
		`"builder_mode":"algorithm_graph"`,
		`"state_variable_count":1`,
		`"graph_summary":{"entry_trigger":"bar_close","entrypoint_count":1,"node_count":5,"edge_count":2`,
	} {
		if !strings.Contains(detailBody, expected) {
			t.Fatalf("template detail missing %s in body: %s", expected, detailBody)
		}
	}
}
