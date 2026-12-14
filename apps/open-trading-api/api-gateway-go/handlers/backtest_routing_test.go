package handlers

import (
	"encoding/json"
	"gopkg.in/yaml.v3"
	"os"
	"path/filepath"
	"testing"
)

// The previous string-marker cases still have consumers, but metadata/root keys
// are not execution fields. Use the same contract input as the Python entry gate.
func TestU3LeanAcceptanceAndRouting(t *testing.T) {
	root := "../../../../contracts/strategy/fixtures"
	data, err := os.ReadFile(filepath.Join(root, "U3-acceptance.json"))
	if err != nil {
		t.Fatal(err)
	}
	var spec struct {
		Cases []struct {
			ID       string         `json:"id"`
			File     string         `json:"file"`
			Strategy map[string]any `json:"strategy"`
			Codes    []string       `json:"lean_codes"`
			AutoRust bool           `json:"auto_rust"`
		} `json:"cases"`
	}
	if err := json.Unmarshal(data, &spec); err != nil {
		t.Fatal(err)
	}
	for _, c := range spec.Cases {
		t.Run(c.ID, func(t *testing.T) {
			file := c.File
			if file == "" {
				file = "F08-legacy-stage.kis.yaml"
			}
			source, err := os.ReadFile(filepath.Join(root, file))
			if err != nil {
				t.Fatal(err)
			}
			var doc map[string]any
			if err := yaml.Unmarshal(source, &doc); err != nil {
				t.Fatal(err)
			}
			s := doc["strategy"].(map[string]any)
			for k, v := range c.Strategy {
				s[k] = v
			}
			source, err = yaml.Marshal(doc)
			if err != nil {
				t.Fatal(err)
			}
			if got := leanUnsupportedStrategy(backtestStrategy(string(source))); got != (len(c.Codes) > 0) {
				t.Fatalf("LEAN rejection=%v, codes=%v", got, c.Codes)
			}
			for _, engine := range []string{"", "lean", "rust"} {
				body, _ := json.Marshal(map[string]any{"yaml_content": string(source), "engine": engine})
				want := c.AutoRust
				if engine != "" {
					want = engine == "rust"
				}
				if got := backtestUsesStageRuntime(body, nil); got != want {
					t.Fatalf("engine=%q Rust=%v want=%v", engine, got, want)
				}
			}
		})
	}
}

func TestU3StageWordsInCommentsAndNamesDoNotRoute(t *testing.T) {
	source := "# builder_mode: stage_builder\nmetadata:\n  name: 'stage series_target sizing_basis'\nstrategy:\n  id: comment_stage\n  entry:\n    conditions:\n      - indicator: close\n        operator: greater_than\n        value: 100\n"
	if hasStageMarkers(source) {
		t.Fatal("non-execution text routed to Rust")
	}
}

func TestU3StandaloneScopeAutomaticallyRoutesToRust(t *testing.T) {
	for _, field := range []string{
		"series_target: kospi",
		"series_timeframe: 1d",
		"candle_reference: last_closed",
		"candle_offset_bars: 1",
	} {
		t.Run(field, func(t *testing.T) {
			source := "strategy:\n  entry:\n    conditions:\n      - indicator: close\n        operator: greater_than\n        value: 100\n        " + field + "\n"
			body, err := json.Marshal(map[string]any{"yaml_content": source})
			if err != nil {
				t.Fatal(err)
			}
			if !backtestUsesStageRuntime(body, nil) {
				t.Fatal("standalone scope must automatically route to Rust")
			}
		})
	}
}

func TestBT108MinuteDivergenceAutomaticallyRoutesToRust(t *testing.T) {
	source := "strategy:\n  indicators:\n    - id: rsi_divergence\n      alias: div\n  entry:\n    conditions:\n      - indicator: div\n        operator: greater_than\n        value: 0\n"
	plain := "strategy:\n  indicators:\n    - id: rsi\n      alias: r\n  entry:\n    conditions:\n      - indicator: r\n        operator: greater_than\n        value: 30\n"
	graph := "strategy:\n  algorithm:\n    graph:\n      nodes:\n        - id: n1\n          kind: indicator\n          data:\n            indicator_id: macd_divergence\n            alias: d\n"
	// strategy.id / names that merely end in "_divergence" are not indicators
	named := "strategy:\n  id: ma_divergence\n  indicators:\n    - id: sma\n      alias: m\n  entry:\n    conditions:\n      - indicator: m\n        operator: greater_than\n        value: 1\n"
	for _, c := range []struct {
		source, interval, engine string
		want                     bool
	}{
		{named, "5m", "", false},
		{graph, "5m", "", true},
		{graph, "1d", "", false},
		{source, "5m", "", true},
		{source, "1m", "", true},
		{source, "1d", "", false},
		{source, "", "", false},
		{plain, "5m", "", false},
		{source, "5m", "lean", false}, // explicit engine choice always wins
		{source, "5m", "rust", true},
	} {
		body, _ := json.Marshal(map[string]any{"yaml_content": c.source, "interval": c.interval, "engine": c.engine})
		if got := backtestUsesStageRuntime(body, nil); got != c.want {
			t.Fatalf("interval=%q engine=%q Rust=%v want=%v", c.interval, c.engine, got, c.want)
		}
	}
}

func TestS2DSearchRequestsRouteToRustAndRefuseLean(t *testing.T) {
	routed := func(extra map[string]any) bool {
		payload := map[string]any{"symbols": []string{"005930"}, "market": "kr", "interval": "1d", "strategy_id": "x"}
		for k, v := range extra {
			payload[k] = v
		}
		body, _ := json.Marshal(payload)
		return backtestUsesStageRuntime(body, nil)
	}
	for name, extra := range map[string]map[string]any{
		"grid":      {"parameter_grid": map[string]any{"fast": []int{3, 5}}},
		"walk":      {"walk_forward": map[string]any{"mode": "rolling", "folds": 3}},
		"objective": {"optimization_objective": "sortino"},
	} {
		if !routed(extra) {
			t.Fatalf("%s must route to Rust automatically", name)
		}
		lean := map[string]any{"engine": "lean"}
		for k, v := range extra {
			lean[k] = v
		}
		body, _ := json.Marshal(lean)
		if backtestSearchRejection(body) == "" {
			t.Fatalf("%s with engine=lean must be refused", name)
		}
	}
	if routed(map[string]any{"parameter_grid": map[string]any{}, "optimization_objective": nil}) {
		t.Fatal("empty search fields must not force Rust")
	}
	for _, objective := range []string{"alpha", ""} {
		body, _ := json.Marshal(map[string]any{"optimization_objective": objective})
		if backtestSearchRejection(body) == "" {
			t.Fatalf("unknown objective %q must be refused with 400", objective)
		}
	}
	body, _ := json.Marshal(map[string]any{"optimization_objective": "calmar", "engine": "rust"})
	if backtestSearchRejection(body) != "" {
		t.Fatal("known objective with engine=rust must pass")
	}
}

// BT #82-B: a dynamic universe is Rust-only. Auto routing picks Rust, an explicit
// LEAN choice is refused with a 400 message, and null/absent does not force Rust.
func TestDynamicUniverseRoutesToRustAndRefusesLean(t *testing.T) {
	dyn := `"dynamic_universe":{"rebalance_schedule":"monthly","top_n":5,"market":"kr","rank_by":"adv"}`
	for _, body := range []string{
		`{"market":"kr","venue":"krx","session":"J",` + dyn + `}`,
		`{"market":"us","session":"regular","interval":"1d",` + dyn + `}`,
		`{"engine":"rust",` + dyn + `}`,
	} {
		if !backtestUsesStageRuntime([]byte(body), &Deps{}) {
			t.Fatalf("dynamic universe must route to Rust: %s", body)
		}
		if message := backtestSearchRejection([]byte(body)); message != "" {
			t.Fatalf("auto/rust dynamic universe must not be refused: %s", message)
		}
	}
	lean := `{"engine":"lean",` + dyn + `}`
	if backtestSearchRejection([]byte(lean)) == "" {
		t.Fatal("engine=lean with dynamic_universe must be refused with 400")
	}
	for _, body := range []string{`{"market":"kr","venue":"krx","session":"J","dynamic_universe":null}`, `{"market":"kr","venue":"krx","session":"J"}`} {
		if backtestUsesStageRuntime([]byte(body), &Deps{}) {
			t.Fatalf("absent/null dynamic_universe must not force Rust: %s", body)
		}
	}
	if backtestSearchRejection([]byte(`{"engine":"lean","dynamic_universe":null}`)) != "" {
		t.Fatal("null dynamic_universe with engine=lean must pass")
	}
}

// BT #80 B1: the matrix is shared with backtester/tests/test_b1_lean_routing.py so the
// gateway and LEAN cannot drift apart on fill_model handling.
func TestB1FillModelRoutingMatrix(t *testing.T) {
	raw, err := os.ReadFile("../../backtester/tests/fixtures/b1_fill_model_routing_matrix.json")
	if err != nil {
		t.Fatal(err)
	}
	var matrix struct {
		Cases []struct {
			FillModel *string        `json:"fill_model"`
			Engine    string         `json:"engine"`
			GoRust    bool           `json:"go_rust"`
			Risk      map[string]any `json:"risk"`
			Order     map[string]any `json:"order"`
		} `json:"cases"`
	}
	if err := json.Unmarshal(raw, &matrix); err != nil || len(matrix.Cases) == 0 {
		t.Fatalf("matrix unreadable: %v", err)
	}
	for _, c := range matrix.Cases {
		payload := map[string]any{"symbols": []string{"005930"}, "market": "kr", "interval": "1d", "strategy_id": "x", "engine": c.Engine}
		if c.FillModel != nil {
			payload["fill_model"] = *c.FillModel
		}
		if c.Risk != nil {
			risk, _ := json.Marshal(c.Risk) // JSON is valid YAML
			payload["yaml_content"] = "version: '1.2'\nmetadata: {name: t}\nstrategy: {id: t, entry: {logic: AND, conditions: [{indicator: close, operator: greater_than, value: 1}]}}\nrisk: " + string(risk) + "\n"
			delete(payload, "strategy_id")
		}
		if c.Order != nil {
			order, _ := json.Marshal(c.Order)
			payload["yaml_content"] = "version: '1.2'\nmetadata: {name: t}\nstrategy: {id: t, order: " + string(order) + ", entry: {logic: AND, conditions: [{indicator: close, operator: greater_than, value: 1}]}}\n"
			delete(payload, "strategy_id")
		}
		body, _ := json.Marshal(payload)
		if got := backtestUsesStageRuntime(body, nil); got != c.GoRust {
			t.Fatalf("fill_model=%v engine=%q risk=%v order=%v Rust=%v want=%v", c.FillModel, c.Engine, c.Risk, c.Order, got, c.GoRust)
		}
	}
}

// BT #81 R3: 공유 현금 배분·포트폴리오 위험 한도·ATR 사이징은 자동 라우팅에서 Rust 로 가고, 명시 engine=lean 은
// LEAN 으로 보내 LEAN 이 LEAN_PORTFOLIO_RISK_UNSUPPORTED 로 거절한다. 같은 고정자료를
// backtester/tests/test_r3_portfolio_risk_lean_boundary.py 가 읽어 두 경계가 어긋나지 않게 한다.
func TestPortfolioRiskRoutingMatrix(t *testing.T) {
	raw, err := os.ReadFile("../../backtester/tests/fixtures/portfolio_risk_routing_matrix.json")
	if err != nil {
		t.Fatal(err)
	}
	var matrix struct {
		Cases []struct {
			Name                string         `json:"name"`
			PortfolioAllocation *string        `json:"portfolio_allocation"`
			Engine              string         `json:"engine"`
			GoRust              bool           `json:"go_rust"`
			Risk                map[string]any `json:"risk"`
			PositionSizing      map[string]any `json:"position_sizing"`
		} `json:"cases"`
	}
	if err := json.Unmarshal(raw, &matrix); err != nil || len(matrix.Cases) == 0 {
		t.Fatalf("matrix unreadable: %v", err)
	}
	for _, c := range matrix.Cases {
		strategy := map[string]any{
			"id":    "t",
			"entry": map[string]any{"logic": "AND", "conditions": []any{map[string]any{"indicator": "close", "operator": "greater_than", "value": 1}}},
		}
		if c.PositionSizing != nil {
			strategy["position_sizing"] = c.PositionSizing
		}
		document := map[string]any{"version": "1.2", "metadata": map[string]any{"name": "t"}, "strategy": strategy}
		if c.Risk != nil {
			document["risk"] = c.Risk
		}
		yamlContent, _ := json.Marshal(document) // JSON is valid YAML
		payload := map[string]any{"symbols": []string{"005930"}, "market": "kr", "interval": "1d", "engine": c.Engine, "yaml_content": string(yamlContent)}
		if c.PortfolioAllocation != nil {
			payload["portfolio_allocation"] = *c.PortfolioAllocation
		}
		body, _ := json.Marshal(payload)
		if got := backtestUsesStageRuntime(body, nil); got != c.GoRust {
			t.Fatalf("%s: Rust=%v want=%v", c.Name, got, c.GoRust)
		}
	}
}
