package handlers

import "testing"

// The kospi_daily_breakout_15m_scale_in template exposes selectable MA params
// (period = numeric, type = select sma/ema). This guards the gateway param
// schema: a string `default` (e.g. "sma") must NOT break YAML parsing / drop the
// strategy from /api/strategies, and `options` must survive to the response.
func TestKospiTemplateExposesSelectableMaParams(t *testing.T) {
	const path = "../../backtester/templates/kospi_daily_breakout_15m_scale_in.kis.yaml"
	meta, ok := readStrategyMeta(path)
	if !ok {
		t.Fatalf("readStrategyMeta failed for %s (string-default param likely broke parsing)", path)
	}

	byName := make(map[string]strategyParam, len(meta.Params))
	for _, p := range meta.Params {
		byName[p.Name] = p
	}

	// MA type param: select with sma/ema options and a string default.
	maType, ok := byName["kospi_ma_type"]
	if !ok {
		t.Fatalf("kospi_ma_type param missing; got %d params: %+v", len(meta.Params), byName)
	}
	if maType.Type != "select" {
		t.Errorf("kospi_ma_type.Type = %q, want %q", maType.Type, "select")
	}
	if len(maType.Options) != 2 {
		t.Fatalf("kospi_ma_type.Options = %d, want 2 (sma/ema)", len(maType.Options))
	}
	if s, _ := maType.Default.(string); s != "sma" {
		t.Errorf("kospi_ma_type.Default = %v (%T), want string \"sma\"", maType.Default, maType.Default)
	}

	// MA period param: numeric default still deserializes as a number.
	maPeriod, ok := byName["kospi_ma_period"]
	if !ok {
		t.Fatal("kospi_ma_period param missing")
	}
	switch maPeriod.Default.(type) {
	case int, int64, uint64, float64:
	default:
		t.Errorf("kospi_ma_period.Default type = %T, want numeric", maPeriod.Default)
	}
}
