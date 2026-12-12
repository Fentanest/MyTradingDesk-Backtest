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
