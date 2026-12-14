package handlers

import "testing"

func TestFiveAxisSyntaxRoutesToRust(t *testing.T) {
	cases := map[string]string{
		"groups":   "{groups: [{indicator: rsi, operator: lt, value: 30}]}",
		"negate":   "{indicator: rsi, operator: lt, value: 30, negate: true}",
		"between":  "{indicator: rsi, operator: between, value: 30}",
		"rising":   "{indicator: rsi, operator: rising}",
		"falling":  "{indicator: rsi, operator: falling}",
		"low":      "{indicator: rsi, operator: gt, compare_low: 1}",
		"high":     "{indicator: rsi, operator: gt, compare_high: 1}",
		"lowout":   "{indicator: rsi, operator: gt, compare_low_output: x}",
		"highout":  "{indicator: rsi, operator: gt, compare_high_output: x}",
		"temporal": "{indicator: rsi, operator: gt, value: 1, temporal: within}",
		"lookback": "{indicator: rsi, operator: gt, value: 1, lookback_bars: 3}",
		"slope":    "{indicator: rsi, operator: gt, value: 1, slope_bars: 3}",
		"weekday":  "{indicator: weekday, operator: eq, value: 1}",
		"wdvalue":  "{indicator: close, operator: eq, value: weekday}",
		"casing":   "{indicator: rsi, operator: ' Between ', value: 30}",
		"wdcase":   "{indicator: ' WeekDay ', operator: eq, value: 1}",
	}
	for name, cond := range cases {
		for _, section := range []string{"entry", "exit"} {
			src := "strategy:\n  id: t\n  " + section + ":\n    conditions:\n      - " + cond + "\n"
			if !leanUnsupportedStrategy(backtestStrategy(src)) {
				t.Errorf("%s/%s not routed to Rust", name, section)
			}
		}
	}
	flat := "strategy:\n  id: t\n  entry:\n    conditions:\n      - {indicator: rsi, operator: lt, value: 30, groups: []}\n"
	if leanUnsupportedStrategy(backtestStrategy(flat)) {
		t.Error("flat strategy routed to Rust")
	}
	meta := "metadata:\n  name: 'negate between weekday groups'\n  note: weekday\nstrategy:\n  id: weekday\n  name: between\n  entry:\n    conditions:\n      - {indicator: rsi, operator: lt, value: 30}\n"
	if leanUnsupportedStrategy(backtestStrategy(meta)) {
		t.Error("non-execution text routed to Rust")
	}
}

func TestWeekdayBoundByParamRoutesToRust(t *testing.T) {
	src := "strategy:\n  id: t\n  params:\n    day: {type: string, default: weekday}\n  entry:\n    conditions:\n      - {indicator: $day, operator: eq, value: 1}\n"
	if !leanUnsupportedStrategy(backtestStrategy(src)) {
		t.Error("$param bound weekday not routed to Rust")
	}
	if leanUnsupportedStrategy(backtestStrategy(src), map[string]any{"day": "close"}) {
		t.Error("override away from weekday should not route to Rust")
	}
}

func TestS1RiskExtensionsRouteToRust(t *testing.T) {
	base := "strategy:\n  id: t\n  entry:\n    conditions:\n      - {indicator: rsi, operator: lt, value: 30}\nrisk:\n"
	for name, risk := range map[string]string{
		"atr_stop": "  stop_loss: {enabled: true, basis: atr, atr_period: 14, atr_multiplier: 2}\n",
		"r_target": "  take_profit: {enabled: true, basis: r_multiple, r_multiple: 2}\n",
		"max_bars": "  time_stop: {max_bars: 5}\n",
		"cooldown": "  reentry_cooldown: {enabled: true, bars: 3}\n",
		"scale_in": "  max_scale_in_count: 2\n",
	} {
		if !hasStageMarkers(base + risk) {
			t.Errorf("%s not routed to Rust", name)
		}
	}
	if hasStageMarkers(base + "  stop_loss: {enabled: true, percent: 3}\n  reentry_cooldown: {enabled: false}\n") {
		t.Error("plain percent risk must stay LEAN-capable")
	}
}

func TestR2PortfolioRiskRoutesToRust(t *testing.T) {
	base := "strategy:\n  id: t\n  entry:\n    conditions:\n      - {indicator: rsi, operator: lt, value: 30}\n"
	for name, src := range map[string]string{
		"max_open": base + "risk:\n  max_open_positions: 3\n",
		"daily":    base + "risk:\n  daily_loss_limit_pct: 2\n",
		"mdd":      base + "risk:\n  max_drawdown_limit_pct: 10\n",
		"reserve":  base + "risk:\n  min_cash_reserve_pct: 5\n",
		"vol":      base + "risk:\n  volatility_target: {enabled: true, target_annual_pct: 15, lookback_bars: 20, max_scale: 1}\n",
		"atr_risk": "strategy:\n  id: t\n  position_sizing: {basis: atr_risk, value: 1, atr_period: 14, atr_multiplier: 2}\n  entry:\n    conditions:\n      - {indicator: rsi, operator: lt, value: 30}\n",
	} {
		if !hasStageMarkers(src) {
			t.Errorf("%s not routed to Rust", name)
		}
	}
	off := base + "risk:\n  volatility_target: {enabled: false}\n"
	if hasStageMarkers(off) {
		t.Error("disabled volatility_target must stay LEAN-capable")
	}
}
