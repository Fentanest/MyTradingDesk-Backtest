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
