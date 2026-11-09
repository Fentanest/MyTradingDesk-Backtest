package handlers

import (
	"encoding/json"
	"github.com/gofiber/fiber/v2"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"reflect"
	"strings"
	"testing"
)

func TestBacktestCheckUsesRunRoutingAndTypedParams(t *testing.T) {
	runs := []string{}
	params := map[string]any{"period": float64(20), "enabled": true, "source": "close"}
	makeEngine := func(target string) *httptest.Server {
		return httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
			if r.URL.Path == "/api/backtest/run" {
				runs = append(runs, target)
				w.Header().Set("Content-Type", "application/json")
				w.Write([]byte(`{"success":true}`))
				return
			}
			if r.URL.Path != "/api/strategy/check" {
				t.Errorf("unexpected API %s", r.URL.Path)
			}
			var body map[string]any
			json.NewDecoder(r.Body).Decode(&body)
			if !reflect.DeepEqual(body["context"].(map[string]any)["params"], params) {
				t.Errorf("typed params %+v", body)
			}
			result := strategyCheckResult{Document: &strategyDocumentCheck{Valid: true}}
			if body["validation_mode"] == "execution" {
				result.Execution = &strategyExecutionCheck{Target: target, Status: "supported"}
			}
			json.NewEncoder(w).Encode(result)
		}))
	}
	rust, lean := makeEngine("rust"), makeEngine("lean")
	defer rust.Close()
	defer lean.Close()
	d := &Deps{RustEngine: rust.URL, LeanBacktest: lean.URL, DataRoot: t.TempDir()}
	dir := filepath.Join(d.DataRoot, "shared", "strategies")
	os.MkdirAll(dir, 0755)
	source := "version: '1.2'\nmetadata: {name: example}\nstrategy: {id: example, entry: {logic: AND, conditions: []}}\n"
	os.WriteFile(filepath.Join(dir, "example.kis.yaml"), []byte(source), 0644)
	app := fiber.New()
	RegisterBacktest(app.Group("/api/backtest"), d)
	for _, market := range []string{"kr", "us"} {
		for _, saved := range []bool{false, true} {
			session, venue := "J", "krx"
			if market == "us" {
				session, venue = "regular", "us"
			}
			body := map[string]any{"market": market, "session": session, "venue": venue, "interval": "1d", "symbols": []string{"EXAMPLE"}, "param_overrides": params}
			if saved {
				body["strategy_id"] = "example"
			} else {
				body["yaml_content"] = source
			}
			raw, _ := json.Marshal(body)
			target := "lean"
			if backtestUsesStageRuntime(raw, d) {
				target = "rust"
			}
			before := len(runs)
			req := httptest.NewRequest("POST", "/api/backtest/check", strings.NewReader(string(raw)))
			req.Header.Set("Content-Type", "application/json")
			res, err := app.Test(req)
			if err != nil {
				t.Fatal(err)
			}
			var result struct {
				Data strategyCheckResult `json:"data"`
			}
			json.NewDecoder(res.Body).Decode(&result)
			res.Body.Close()
			if res.StatusCode != 200 || result.Data.Execution == nil || result.Data.Execution.Target != target || result.Data.Execution.Status != "supported" || result.Data.SourceHash != strategySHA(source) || result.Data.ContextHash != strategySHA(string(raw)) || len(runs) != before {
				t.Fatalf("check %s saved=%t: %+v runs=%v", market, saved, result, runs)
			}
			req = httptest.NewRequest("POST", "/api/backtest/run", strings.NewReader(string(raw)))
			req.Header.Set("Content-Type", "application/json")
			res, err = app.Test(req)
			if err != nil {
				t.Fatal(err)
			}
			res.Body.Close()
			if len(runs) != before+1 || runs[before] != target {
				t.Fatalf("run routing %+v target %s", runs, target)
			}
		}
	}
}
