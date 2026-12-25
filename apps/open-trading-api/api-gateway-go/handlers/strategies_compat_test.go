package handlers

import (
	"bytes"
	"io"
	"log"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"strings"
	"testing"

	"github.com/gofiber/fiber/v2"
	"gopkg.in/yaml.v3"
)

const sampleStrategyYAML = `version: "1.0"
metadata:
  name: "테스트 전략"
  description: "테스트 설명"
  tags: [test, demo]
strategy:
  id: custom_mean_reversion
  category: custom
  params:
    period:
      default: 14
      min: 2
      max: 60
      step: 1
      type: int
      label: 기간
  entry:
    logic: AND
    conditions:
      - indicator: rsi(14)
        operator: less_than
        value: 30
  exit:
    logic: AND
    conditions:
      - indicator: rsi(14)
        operator: greater_than
        value: 70
`

func TestStrategyDefaultDirsStayInsideTrackDExactMounts(t *testing.T) {
	t.Parallel()

	deps := &Deps{}
	if got, want := strategiesDir(deps), "/app/data/shared/strategies"; got != want {
		t.Fatalf("strategiesDir()=%q want=%q", got, want)
	}
	dirs := strategyTemplatesDirs(deps)
	if len(dirs) == 0 || dirs[0] != "/app/data/backtester/templates" {
		t.Fatalf("strategyTemplatesDirs()=%q", dirs)
	}
}

func TestStrategyBuildHandlerSavesYamlAndNormalizesCustomID(t *testing.T) {
	t.Parallel()

	tmp := t.TempDir()
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		w.Header().Set("Content-Type", "application/json")
		if r.URL.Path == "/api/strategy/check" {
			_, _ = w.Write([]byte(`{"document":{"valid":true}}`))
			return
		}
		_, _ = w.Write([]byte(`{"status":"success","strategy_id":"custom_demo","strategy_name":"Demo","yaml":"metadata:\n  name: Demo\nstrategy:\n  id: custom_demo\n  category: custom\n  entry:\n    logic: AND\n    conditions: []\n","code":"class DemoStrategy:\n    pass\n"}`))
	}))
	defer server.Close()

	app := fiber.New()
	RegisterStrategies(app.Group("/api/strategies"), &Deps{
		RustEngine: server.URL,
		DataRoot:   tmp,
	})

	req := httptest.NewRequest(http.MethodPost, "/api/strategies/build", bytes.NewBufferString(`{"name":"Demo","buy_condition":"close > ma(20)"}`))
	req.Header.Set(fiber.HeaderContentType, fiber.MIMEApplicationJSON)
	resp, err := app.Test(req)
	if err != nil {
		t.Fatalf("app.Test returned error: %v", err)
	}
	defer resp.Body.Close()

	body := readBody(t, resp.Body)
	if !strings.Contains(body, `"strategy_id":"custom:demo"`) {
		t.Fatalf("unexpected response body: %s", body)
	}
	saved := filepath.Join(tmp, "shared", "strategies", "custom_demo.kis.yaml")
	if _, err := os.Stat(saved); err != nil {
		t.Fatalf("expected saved strategy file: %v", err)
	}
}

func TestStrategyExecuteIsNotRegisteredInCandleGateway(t *testing.T) {
	t.Parallel()

	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		t.Errorf("removed strategy execution reached upstream: %s", r.URL.Path)
		w.WriteHeader(http.StatusInternalServerError)
	}))
	defer server.Close()

	app := fiber.New()
	RegisterStrategies(app.Group("/api/strategies"), &Deps{RustEngine: server.URL})
	req := httptest.NewRequest(
		http.MethodPost,
		"/api/strategies/execute",
		bytes.NewBufferString(`{"strategy_id":"sma_crossover"}`),
	)
	req.Header.Set(fiber.HeaderContentType, fiber.MIMEApplicationJSON)
	resp, err := app.Test(req)
	if err != nil {
		t.Fatalf("strategy execute request failed: %v", err)
	}
	defer resp.Body.Close()
	if resp.StatusCode != http.StatusMethodNotAllowed {
		t.Fatalf("strategy execute status=%d body=%s", resp.StatusCode, readBody(t, resp.Body))
	}
}

func TestStrategyCategoriesAndLegacyCustomLookup(t *testing.T) {
	t.Parallel()

	tmp := t.TempDir()
	strategiesDir := filepath.Join(tmp, "shared", "strategies")
	if err := os.MkdirAll(strategiesDir, 0o755); err != nil {
		t.Fatalf("mkdir strategies: %v", err)
	}
	if err := os.WriteFile(filepath.Join(strategiesDir, "custom_mean_reversion.kis.yaml"), []byte(sampleStrategyYAML), 0o644); err != nil {
		t.Fatalf("write strategy: %v", err)
	}

	app := fiber.New()
	RegisterStrategies(app.Group("/api/strategies"), &Deps{DataRoot: tmp})

	categoriesReq := httptest.NewRequest(http.MethodGet, "/api/strategies/categories", nil)
	categoriesResp, err := app.Test(categoriesReq)
	if err != nil {
		t.Fatalf("categories request failed: %v", err)
	}
	defer categoriesResp.Body.Close()
	body := readBody(t, categoriesResp.Body)
	if !strings.Contains(body, `"success":true`) || !strings.Contains(body, `"id":"custom"`) {
		t.Fatalf("unexpected categories body: %s", body)
	}

	strategyReq := httptest.NewRequest(http.MethodGet, "/api/strategies/custom:mean_reversion/yaml", nil)
	strategyResp, err := app.Test(strategyReq)
	if err != nil {
		t.Fatalf("yaml request failed: %v", err)
	}
	defer strategyResp.Body.Close()
	yamlBody := readBody(t, strategyResp.Body)
	if !strings.Contains(yamlBody, `"id":"custom:mean_reversion"`) {
		t.Fatalf("unexpected yaml body: %s", yamlBody)
	}
}

func readBody(t *testing.T, rc io.ReadCloser) string {
	t.Helper()
	body, err := io.ReadAll(rc)
	if err != nil {
		t.Fatalf("read body: %v", err)
	}
	return string(body)
}

func TestNormalizeStrategyRiskDefaultsExtractsExtendedMetadata(t *testing.T) {
	t.Parallel()

	defaults := normalizeStrategyRiskDefaults(map[string]any{
		"stop_loss": map[string]any{
			"enabled": true,
			"percent": 2.5,
		},
		"trailing_stop": map[string]any{
			"enabled":               true,
			"percent":               3.0,
			"bull_percent":          6.0,
			"activation_profit_pct": 2.0,
		},
		"profit_protect": map[string]any{
			"enabled":               true,
			"activation_profit_pct": 4.0,
			"protect_profit_pct":    1.5,
		},
		"regime_guard": map[string]any{
			"enabled":            true,
			"bull_floor":         55.0,
			"regime_lookback":    10,
			"rsi_period":         14,
			"trend_period":       20,
			"bull_sell_fraction": 0.5,
		},
		"max_daily_buys_per_symbol": 3,
		"entry_window": map[string]any{
			"enabled":                 true,
			"allow_entry_after_hhmm":  "09:10",
			"allow_entry_before_hhmm": "14:45",
			"allow_overnight":         false,
		},
		"time_stop": map[string]any{
			"enabled":            true,
			"force_exit_at_hhmm": "15:10",
		},
	})

	if defaults == nil {
		t.Fatal("expected risk defaults")
	}
	if defaults.StopLossPct == nil || *defaults.StopLossPct != 2.5 {
		t.Fatalf("unexpected stop loss pct: %#v", defaults.StopLossPct)
	}
	if defaults.TrailingStopPct == nil || *defaults.TrailingStopPct != 3.0 ||
		defaults.TrailingStopBullPct == nil || *defaults.TrailingStopBullPct != 6.0 ||
		defaults.TrailingStopActivationProfitPct == nil || *defaults.TrailingStopActivationProfitPct != 2.0 {
		t.Fatalf("unexpected trailing stop defaults: %#v", defaults)
	}
	if defaults.ProfitProtect == nil ||
		defaults.ProfitProtect.ActivationProfitPct == nil ||
		*defaults.ProfitProtect.ActivationProfitPct != 4.0 ||
		defaults.ProfitProtect.ProtectProfitPct == nil ||
		*defaults.ProfitProtect.ProtectProfitPct != 1.5 {
		t.Fatalf("unexpected profit protect defaults: %#v", defaults.ProfitProtect)
	}
	if defaults.RegimeGuard == nil ||
		defaults.RegimeGuard.BullFloor == nil || *defaults.RegimeGuard.BullFloor != 55.0 ||
		defaults.RegimeGuard.RegimeLookback == nil || *defaults.RegimeGuard.RegimeLookback != 10 ||
		defaults.RegimeGuard.RSIPeriod == nil || *defaults.RegimeGuard.RSIPeriod != 14 ||
		defaults.RegimeGuard.TrendPeriod == nil || *defaults.RegimeGuard.TrendPeriod != 20 ||
		defaults.RegimeGuard.BullSellFraction == nil || *defaults.RegimeGuard.BullSellFraction != 0.5 {
		t.Fatalf("unexpected regime guard defaults: %#v", defaults.RegimeGuard)
	}
	if defaults.MaxDailyBuysPerSymbol == nil || *defaults.MaxDailyBuysPerSymbol != 3 {
		t.Fatalf("unexpected max daily buys: %#v", defaults.MaxDailyBuysPerSymbol)
	}
	if defaults.EntryWindow == nil ||
		defaults.EntryWindow.AllowEntryAfterHHMM != "09:10" ||
		defaults.EntryWindow.AllowEntryBeforeHHMM != "14:45" ||
		defaults.EntryWindow.AllowOvernight == nil ||
		*defaults.EntryWindow.AllowOvernight {
		t.Fatalf("unexpected entry window defaults: %#v", defaults.EntryWindow)
	}
	if defaults.TimeStop == nil || defaults.TimeStop.ForceExitAtHHMM != "15:10" {
		t.Fatalf("unexpected time stop defaults: %#v", defaults.TimeStop)
	}
}

func TestNormalizeStrategyRiskDefaultsIgnoresDisabledExtendedBlocks(t *testing.T) {
	t.Parallel()

	defaults := normalizeStrategyRiskDefaults(map[string]any{
		"profit_protect": map[string]any{
			"enabled":               false,
			"activation_profit_pct": 4.0,
		},
		"regime_guard": map[string]any{
			"enabled":    false,
			"bull_floor": 40.0,
		},
		"entry_window": map[string]any{
			"enabled":                 false,
			"allow_entry_after_hhmm":  "09:10",
			"allow_entry_before_hhmm": "14:45",
		},
		"time_stop": map[string]any{
			"enabled":            false,
			"force_exit_at_hhmm": "15:10",
		},
	})

	if defaults != nil {
		t.Fatalf("expected disabled-only extended defaults to be ignored, got %#v", defaults)
	}
}

// Contract 1.2 legacy_risk_key_rejection: removed keys are reported with their
// path (enabled value irrelevant) and never converted into 1.2 defaults.
func TestNormalizeStrategyRiskDefaultsReportsRemovedLegacyKeys(t *testing.T) {
	t.Parallel()

	for _, tc := range []struct {
		risk map[string]any
		want string
	}{
		{map[string]any{
			"stop_loss":     map[string]any{"enabled": true, "percent": 2.5},
			"adaptive_exit": map[string]any{"enabled": false, "activation_profit_pct": 3.0},
		}, "RISK_LEGACY_KEY_REMOVED: risk.adaptive_exit"},
		{map[string]any{
			"regime_guard": map[string]any{"enabled": true, "inhibit_exit_when_bull": true, "bull_floor": 40.0, "overheat_rsi": 72.0},
		}, "RISK_LEGACY_KEY_REMOVED: risk.regime_guard.inhibit_exit_when_bull"},
	} {
		defaults := normalizeStrategyRiskDefaults(tc.risk)
		if defaults == nil || defaults.LegacyKeyRemoved != tc.want ||
			defaults.StopLossPct != nil || defaults.RegimeGuard != nil {
			t.Fatalf("want only %q, got %#v", tc.want, defaults)
		}
	}
}

func TestNormalizeStrategyExecutionCostDefaultsExtractsMetadata(t *testing.T) {
	t.Parallel()

	commission := 0.015
	tax := 0.2
	slippage := 0.1
	defaults := normalizeStrategyExecutionCostDefaults(strategyFileWatchBot{
		ExecutionCosts: strategyFileExecutionCosts{
			CommissionRatePct: &commission,
			TaxRatePct:        &tax,
			SlippageRatePct:   &slippage,
		},
	})

	if defaults == nil {
		t.Fatal("expected execution cost defaults")
	}
	if defaults.CommissionRatePct == nil || *defaults.CommissionRatePct != commission {
		t.Fatalf("unexpected commission default: %#v", defaults.CommissionRatePct)
	}
	if defaults.TaxRatePct == nil || *defaults.TaxRatePct != tax {
		t.Fatalf("unexpected tax default: %#v", defaults.TaxRatePct)
	}
	if defaults.SlippageRatePct == nil || *defaults.SlippageRatePct != slippage {
		t.Fatalf("unexpected slippage default: %#v", defaults.SlippageRatePct)
	}
}

func TestNormalizeStrategyGraphSummaryPreservesAllEntrypointTriggers(t *testing.T) {
	t.Parallel()

	summary := normalizeStrategyGraphSummary(strategyFileGraph{
		EntryTrigger: "bar_close",
		EntryPoints: []strategyFileGraphEntrypoint{
			{ID: "bar", Trigger: "bar_close"},
			{ID: "fill", Trigger: "order_fill"},
			{ID: "flat", Trigger: "position_closed"},
			{ID: "fill-copy", Trigger: "order_fill"},
		},
	})
	if summary == nil {
		t.Fatal("expected graph summary")
	}
	want := []string{"bar_close", "order_fill", "position_closed"}
	if len(summary.EntryTriggers) != len(want) {
		t.Fatalf("entry triggers = %#v, want %#v", summary.EntryTriggers, want)
	}
	for index := range want {
		if summary.EntryTriggers[index] != want[index] {
			t.Fatalf("entry triggers = %#v, want %#v", summary.EntryTriggers, want)
		}
	}
}

// Contract 1.2: 2.0 / 5.0 are integers; yaml.v3 decodes them as float64.
func TestNormalizeStrategyRiskDefaultsKeepsIntegralFloats(t *testing.T) {
	t.Parallel()

	var doc map[string]any
	if err := yaml.Unmarshal([]byte("risk:\n  max_daily_buys_per_symbol: 2.0\n  regime_guard: {enabled: true, bull_floor: 42, regime_lookback: 5.0, rsi_period: 14.0, trend_period: 20.0}\n"), &doc); err != nil {
		t.Fatalf("yaml: %v", err)
	}
	got := normalizeStrategyRiskDefaults(doc["risk"])
	if got == nil || got.MaxDailyBuysPerSymbol == nil || *got.MaxDailyBuysPerSymbol != 2 || got.RegimeGuard == nil ||
		got.RegimeGuard.RegimeLookback == nil || *got.RegimeGuard.RegimeLookback != 5 ||
		got.RegimeGuard.RSIPeriod == nil || *got.RegimeGuard.RSIPeriod != 14 ||
		got.RegimeGuard.TrendPeriod == nil || *got.RegimeGuard.TrendPeriod != 20 {
		t.Fatalf("integral floats dropped: %#v", got)
	}
}

func TestStrategyErrorsKeepStatusAndLogDiagnostics(t *testing.T) {
	root := t.TempDir()
	dir := filepath.Join(root, "shared", "strategies")
	if err := os.MkdirAll(dir, 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(dir, "broken.kis.yaml"), []byte("version: [골든크로스"), 0o644); err != nil {
		t.Fatal(err)
	}
	var logs bytes.Buffer
	previous := log.Writer()
	log.SetOutput(&logs)
	defer log.SetOutput(previous)
	app := fiber.New()
	RegisterStrategies(app.Group("/api/strategies"), &Deps{DataRoot: root})
	for _, tc := range []struct {
		method, path, message string
		status                int
	}{
		{http.MethodGet, "/api/strategies/없는전략", "전략 파일을 찾을 수 없습니다.", 404},
		{http.MethodGet, "/api/strategies/broken", "전략 파일을 읽을 수 없습니다.", 500},
		{http.MethodPost, "/api/strategies/build", "전략 생성 서비스에 연결할 수 없습니다.", 502},
	} {
		resp, err := app.Test(httptest.NewRequest(tc.method, tc.path, nil))
		if err != nil {
			t.Fatal(err)
		}
		body := readBody(t, resp.Body)
		resp.Body.Close()
		if resp.StatusCode != tc.status || !strings.Contains(body, tc.message) {
			t.Fatalf("status=%d body=%s", resp.StatusCode, body)
		}
		if strings.Contains(body, root) || strings.Contains(body, "strategy not found") || strings.Contains(body, "yaml:") || strings.Contains(body, "upstream not configured") {
			t.Fatalf("diagnostic leaked: %s", body)
		}
	}
	if !strings.Contains(logs.String(), "strategy not found: 없는전략") || !strings.Contains(logs.String(), "yaml:") {
		t.Fatalf("missing original diagnostics: %s", logs.String())
	}
}

func TestNormalizeStrategyRiskDefaultsStopLossBasis(t *testing.T) {
	defaults := normalizeStrategyRiskDefaults(map[string]any{
		"stop_loss": map[string]any{"enabled": true, "percent": 2.0, "basis": " equity_pct "},
	})
	if defaults == nil || defaults.StopLossBasis != "equity_pct" {
		t.Fatalf("expected equity_pct basis, got %#v", defaults)
	}
	plain := normalizeStrategyRiskDefaults(map[string]any{
		"stop_loss": map[string]any{"enabled": true, "percent": 2.0},
	})
	if plain == nil || plain.StopLossBasis != "" {
		t.Fatalf("basis must stay empty when unset, got %#v", plain)
	}
	entry := normalizeStrategyRiskDefaults(map[string]any{
		"stop_loss": map[string]any{"enabled": true, "percent": 2.0, "basis": "entry_pct"},
	})
	if entry == nil || entry.StopLossBasis != "entry_pct" {
		t.Fatalf("expected entry_pct basis, got %#v", entry)
	}
}
