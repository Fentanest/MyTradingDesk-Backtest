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

func TestUncoverD3PreflightFailureKeepsCauseWithoutSubmitting(t *testing.T) {
	for _, kind := range []string{"configuration", "http", "response", "transport"} {
		t.Run(kind, func(t *testing.T) {
			server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
				if r.URL.Path != "/api/strategy/check" {
					t.Errorf("preflight submitted %s", r.URL.Path)
				}
				if kind == "http" {
					w.WriteHeader(503)
					return
				}
				w.Write([]byte(`{"unexpected":true}`))
			}))
			defer server.Close()
			endpoint := server.URL
			if kind == "configuration" {
				endpoint = ""
			}
			if kind == "transport" {
				server.Close()
			}
			d := &Deps{RustEngine: endpoint, LeanBacktest: endpoint, DataRoot: t.TempDir()}
			app := fiber.New()
			RegisterBacktest(app.Group("/api/backtest"), d)
			body := `{"yaml_content":"fixture","market":"kr","symbols":["005930"],"interval":"1d"}`
			req := httptest.NewRequest("POST", "/api/backtest/check", strings.NewReader(body))
			req.Header.Set("Content-Type", "application/json")
			res, err := app.Test(req)
			if err != nil {
				t.Fatal(err)
			}
			defer res.Body.Close()
			var result struct {
				Data strategyCheckResult `json:"data"`
			}
			if err := json.NewDecoder(res.Body).Decode(&result); err != nil {
				t.Fatal(err)
			}
			if res.StatusCode != 200 || result.Data.Execution == nil || result.Data.Execution.Status != "unavailable" || result.Data.Execution.FirstError == nil {
				t.Fatalf("lost preflight cause: %+v", result)
			}
			first := result.Data.Execution.FirstError
			if first.Code != "CHECK_UNAVAILABLE" || first.Message == "" || strings.Contains(first.Message, server.URL) {
				t.Fatalf("unsafe/missing cause: %+v", first)
			}
			if kind == "http" && !strings.Contains(first.Message, "503") {
				t.Fatal(first.Message)
			}
			if result.Data.ContextHash != strategySHA(body) || result.Data.SourceHash != strategySHA("fixture") {
				t.Fatal("preflight hash changed")
			}
		})
	}
}
