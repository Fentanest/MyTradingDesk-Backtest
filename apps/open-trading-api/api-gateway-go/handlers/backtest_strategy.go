package handlers

import (
	"regexp"
	"strings"

	"gopkg.in/yaml.v3"
)

// Only execution objects are visited; metadata, names and comments cannot route a job.
func walkBacktestMappings(value any, visit func(map[string]any) bool) bool {
	switch v := value.(type) {
	case map[string]any:
		if visit(v) {
			return true
		}
		for _, child := range v {
			if walkBacktestMappings(child, visit) {
				return true
			}
		}
	case []any:
		for _, child := range v {
			if walkBacktestMappings(child, visit) {
				return true
			}
		}
	}
	return false
}

func backtestStrategy(source string) map[string]any {
	var doc struct {
		Strategy map[string]any `yaml:"strategy"`
	}
	if yaml.Unmarshal([]byte(source), &doc) != nil {
		return nil
	}
	return doc.Strategy
}

func onlyBacktestKeys(m map[string]any, keys ...string) bool {
	for key := range m {
		found := false
		for _, allowed := range keys {
			if key == allowed {
				found = true
				break
			}
		}
		if !found {
			return false
		}
	}
	return true
}

// Same narrow exception as lean_backend/strategy_support.py: one bar_close marker.
func leanStageMarker(s map[string]any) bool {
	g, ok := s["graph"].(map[string]any)
	if !ok || s["builder_mode"] != "stage_builder" || !onlyBacktestKeys(g, "entry_trigger", "entrypoints", "nodes", "edges") {
		return false
	}
	edges, e := g["edges"].([]any)
	points, p := g["entrypoints"].([]any)
	nodes, n := g["nodes"].([]any)
	if g["entry_trigger"] != "bar_close" || !e || len(edges) != 0 || !p || !n || len(points) != 1 || len(nodes) != 1 {
		return false
	}
	point, p := points[0].(map[string]any)
	node, n := nodes[0].(map[string]any)
	if !p || !n {
		return false
	}
	id, ok := point["id"].(string)
	data, d := node["data"].(map[string]any)
	return ok && len(strings.TrimSpace(id)) > 0 && onlyBacktestKeys(point, "id", "trigger") && point["trigger"] == "bar_close" &&
		node["id"] == id && node["kind"] == "trigger" && onlyBacktestKeys(node, "id", "kind", "title", "subtitle", "description", "position", "data") &&
		d && onlyBacktestKeys(data, "mode", "trigger") && (func() bool { mode, exists := data["mode"]; return !exists || mode == "trigger" })() && data["trigger"] == "bar_close"
}

// Five-axis condition syntax (nested groups, negate, between/rising/falling, temporal keys, weekday
// operands) is evaluated only by the Rust engine. Called on every mapping of an execution section.
func leanUnsupportedAxisSyntax(m map[string]any, bound func(any) any) bool {
	if groups, ok := m["groups"].([]any); ok && len(groups) > 0 {
		return true
	}
	if m["negate"] == true {
		return true
	}
	op, _ := bound(m["operator"]).(string)
	switch strings.ToLower(strings.TrimSpace(op)) {
	case "between", "rising", "falling":
		return true
	}
	for _, key := range []string{"compare_low", "compare_high", "compare_low_output", "compare_high_output", "temporal", "lookback_bars", "slope_bars"} {
		if _, exists := m[key]; exists {
			return true
		}
	}
	for _, key := range []string{"indicator", "compare_to", "value", "compare_low", "compare_high"} {
		if v, _ := bound(m[key]).(string); strings.ToLower(strings.TrimSpace(v)) == "weekday" {
			return true
		}
	}
	return false
}

// U3 capability boundary, kept in sync with Python by the shared acceptance fixture.
// Only historical operand/scope values need binding here; backend schema/type validation remains authoritative.
func leanUnsupportedStrategy(s map[string]any, overrides ...map[string]any) bool {
	// Match Python's effective params for the historical fields inspected below.
	bound := func(value any) any {
		ref, ok := value.(string)
		if !ok || !strings.HasPrefix(ref, "$") {
			return value
		}
		name := strings.TrimPrefix(strings.TrimPrefix(ref, "$"), "params.")
		if len(overrides) > 0 {
			if v, exists := overrides[0][name]; exists {
				return v
			}
		}
		params, _ := s["params"].(map[string]any)
		v, exists := params[name]
		if !exists {
			return value
		}
		if definition, ok := v.(map[string]any); ok {
			return definition["default"]
		}
		return v
	}
	if s["trading"] != nil || s["state"] != nil || s["builder_mode"] == "algorithm_graph" || (s["graph"] != nil && !leanStageMarker(s)) {
		return true
	}
	for _, section := range []string{"entry", "trading", "exit", "graph"} {
		if walkBacktestMappings(s[section], func(m map[string]any) bool {
			for _, key := range []string{"action", "sizing_basis", "sizing_value"} {
				if section != "graph" && m[key] != nil && m[key] != "" {
					return true
				}
			}
			if section != "graph" && leanUnsupportedAxisSyntax(m, bound) {
				return true
			}
			for _, key := range []string{"entry_trigger", "trigger", "indicator", "compare_to", "type"} {
				v, _ := bound(m[key]).(string)
				if (key == "trigger" || key == "entry_trigger") && (v == "quote_tick" || v == "order_fill" || v == "position_closed") ||
					key == "type" && v == "event" || (key == "indicator" || key == "compare_to") && strings.HasPrefix(v, "event.") {
					return true
				}
			}
			return false
		}) {
			return true
		}
	}
	return false
}

// leanUnsupportedRisk detects the S1 risk extensions (ATR/R-multiple bases, time_stop max_bars/max_days,
// reentry_cooldown, max_scale_in_count) and the R2 portfolio risk fields (max_open_positions, daily/drawdown loss
// limits, min_cash_reserve_pct, enabled volatility_target, position_sizing basis atr_risk). Their execution is
// Rust-only, so routing must not pick LEAN.
func leanUnsupportedRisk(source string) bool {
	var doc struct {
		Risk     map[string]any `yaml:"risk"`
		Strategy map[string]any `yaml:"strategy"`
	}
	if yaml.Unmarshal([]byte(source), &doc) != nil {
		return false
	}
	if sizing, _ := doc.Strategy["position_sizing"].(map[string]any); sizing != nil {
		basis, _ := sizing["basis"].(string)
		if strings.ToLower(strings.TrimSpace(basis)) == "atr_risk" {
			return true
		}
	}
	if doc.Risk == nil {
		return false
	}
	asMap := func(v any) map[string]any {
		m, _ := v.(map[string]any)
		return m
	}
	for _, name := range []string{"stop_loss", "take_profit", "trailing_stop"} {
		block := asMap(doc.Risk[name])
		if enabled, _ := block["enabled"].(bool); enabled {
			basis, _ := block["basis"].(string)
			if b := strings.ToLower(strings.TrimSpace(basis)); b == "atr" || b == "r_multiple" {
				return true
			}
		}
	}
	timeStop := asMap(doc.Risk["time_stop"])
	if timeStop["max_bars"] != nil || timeStop["max_days"] != nil {
		return true
	}
	if enabled, _ := asMap(doc.Risk["reentry_cooldown"])["enabled"].(bool); enabled {
		return true
	}
	for _, key := range []string{"max_open_positions", "daily_loss_limit_pct", "max_drawdown_limit_pct", "min_cash_reserve_pct"} {
		if doc.Risk[key] != nil {
			return true
		}
	}
	if enabled, _ := asMap(doc.Risk["volatility_target"])["enabled"].(bool); enabled {
		return true
	}
	return doc.Risk["max_scale_in_count"] != nil
}

// strategyOrderNeedsRust is true for a limit/stop strategy.order (BT #80 O1). LEAN fills at the signal
// bar close only, so the order-type simulation is Rust-only; omitted or market keeps the existing routing.
func strategyOrderNeedsRust(s map[string]any) bool {
	order, _ := s["order"].(map[string]any)
	kind, _ := order["type"].(string)
	kind = strings.ToLower(strings.TrimSpace(kind))
	return kind != "" && kind != "market"
}

// Preserve automatic routing preferences separately from LEAN capability: stage
// and scoped strategies still prefer Rust, even when LEAN accepts them explicitly.
func hasStageMarkers(source string, overrides ...map[string]any) bool {
	s := backtestStrategy(source)
	if leanUnsupportedStrategy(s, overrides...) || s["builder_mode"] == "stage_builder" || leanUnsupportedRisk(source) || strategyOrderNeedsRust(s) {
		return true
	}
	for _, section := range []string{"entry", "trading", "exit", "graph"} {
		if walkBacktestMappings(s[section], func(m map[string]any) bool {
			for _, key := range []string{"series_target", "series_timeframe", "candle_reference", "candle_offset_bars", "sizing_basis", "sizing_value"} {
				if _, ok := m[key]; ok {
					return true
				}
			}
			return false
		}) {
			return true
		}
	}
	return false
}

var backtestMinuteInterval = regexp.MustCompile(`^[0-9]+[mh]$`)

// hasMinuteDivergence prefers the Rust engine for minute strategies that use a
// `*_divergence` indicator (BT #108). The minute definition re-seeds its
// oscillator from a fixed window at every bar. Measured: LEAN's Python costs about
// 80 us/bar per indicator (about 8 s for one year of KR 1m bars, about 20 s for US).
// Rust evaluates one cursor over only the bars the conditions read (release build,
// per-bar prefix replay of 7,800 1m bars: 0.18 s; the same replay re-seeding every
// prefix bar took 0.58 s for just 1,000 bars). This is only an automatic-routing
// preference: an explicit engine choice still reaches LEAN, which runs the same
// definition.
func hasMinuteDivergence(source, interval string) bool {
	if !backtestMinuteInterval.MatchString(strings.ToLower(strings.TrimSpace(interval))) {
		return false
	}
	s := backtestStrategy(source)
	isDivergence := func(value any) bool {
		id, _ := value.(string)
		return strings.HasSuffix(id, "_divergence")
	}
	// Only indicator declarations count: builder `indicators[].id` and graph nodes of
	// kind "indicator" (`data.indicator_id`). The strategy's own `id` or a name such
	// as the shipped `ma_divergence` template must not route a job.
	if walkBacktestMappings(s["indicators"], func(m map[string]any) bool { return isDivergence(m["id"]) }) {
		return true
	}
	return walkBacktestMappings(s, func(m map[string]any) bool {
		data, _ := m["data"].(map[string]any)
		return m["kind"] == "indicator" && data != nil && isDivergence(data["indicator_id"])
	})
}
