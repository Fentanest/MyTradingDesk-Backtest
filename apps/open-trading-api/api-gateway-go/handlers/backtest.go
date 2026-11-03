package handlers

import (
	"context"
	"encoding/json"
	"io"
	"net/http"
	"os"
	"path/filepath"
	"strings"

	"github.com/gofiber/fiber/v2"
)

// RegisterBacktest wires /api/backtest/* across two engines:
//   - Stage-builder / 멀티시리즈 전략 (KOSPI 일봉 레짐 + 종목 15분 scale_in 류) →
//     Rust core-engine, which replays the runtime plan over the persistent candle
//     store (automatic preference; LEAN accepts the simple stage subset).
//   - US-market requests → Rust core-engine, which owns the ET session filter.
//   - Simple KR single-series strategies → the LEAN-backed backtester.
//
// Job IDs are self-identifying — Rust emits "bt-…", LEAN emits "lean-…" — so
// status/result/delete route by prefix with no rewriting, and /jobs merges both.
func RegisterBacktest(g fiber.Router, d *Deps) {
	g.Post("/run", func(c *fiber.Ctx) error {
		if backtestUsesStageRuntime(c.Body(), d) {
			return proxyToRust(c, d, fiber.MethodPost, "/api/backtest/run")
		}
		return proxyToLean(c, d, fiber.MethodPost, "/api/backtest/run")
	})
	g.Get("/confirmed-end-date", func(c *fiber.Ctx) error {
		return proxyToLean(c, d, fiber.MethodGet, "/api/backtest/confirmed-end-date")
	})
	g.Get("/jobs", func(c *fiber.Ctx) error {
		return mergeBacktestJobs(c, d)
	})
	g.Post("/compare", func(c *fiber.Ctx) error {
		return proxyToRust(c, d, fiber.MethodPost, "/api/backtest/compare")
	})
	g.Get("/:job/status", func(c *fiber.Ctx) error {
		return routeBacktestJob(c, d, fiber.MethodGet, c.Params("job"), "/status")
	})
	g.Get("/:job/result", func(c *fiber.Ctx) error {
		return routeBacktestJob(c, d, fiber.MethodGet, c.Params("job"), "/result")
	})
	g.Get("/:job/factsheet.pdf", func(c *fiber.Ctx) error {
		if !backtestJobIsRust(c.Params("job")) {
			return errJSON(c, fiber.StatusBadRequest, "이 실행 결과는 성과 보고서(PDF)를 지원하지 않습니다. 다른 실행 결과를 선택해 주세요.")
		}
		return routeBacktestJob(c, d, fiber.MethodGet, c.Params("job"), "/factsheet.pdf")
	})
	g.Delete("/:job", func(c *fiber.Ctx) error {
		return routeBacktestJob(c, d, fiber.MethodDelete, c.Params("job"), "")
	})
}

// routeBacktestJob forwards a per-job request to the engine that owns the job,
// distinguished by the job-id prefix ("bt-" = Rust, otherwise LEAN).
func routeBacktestJob(c *fiber.Ctx, d *Deps, method, job, suffix string) error {
	path := "/api/backtest/" + job + suffix
	if backtestJobIsRust(job) {
		return proxyToRust(c, d, method, path)
	}
	return proxyToLean(c, d, method, path)
}

// backtestJobIsRust reports whether a job id belongs to the Rust core-engine.
// Rust emits "bt-<nanos>"; LEAN emits "lean-<ts>-<hex>". Unknown ids default to
// LEAN for backward compatibility with pre-existing job history.
func backtestJobIsRust(job string) bool {
	return strings.HasPrefix(job, "bt-")
}

// backtestUsesStageRuntime detects whether a /run request targets a stage-builder /
// 멀티시리즈 strategy that must be backtested by the Rust graph runtime. It inspects
// the inline yaml_content first, then (for strategy_id-only requests) the on-disk
// strategy file under the shared/backtester exact mounts below DataRoot.
func backtestUsesStageRuntime(body []byte, d *Deps) bool {
	var req struct {
		ParamOverrides map[string]any `json:"param_overrides"`
		Engine         string         `json:"engine"`
		YAMLContent    string         `json:"yaml_content"`
		StrategyID     string         `json:"strategy_id"`
		Market         string         `json:"market"`
		Session        string         `json:"session"`
		Venue          string         `json:"venue"`
	}
	_ = json.Unmarshal(body, &req)
	// Explicit engine choice wins. LEAN owns pre-job capability rejection and
	// returns its canonical reason; never silently fall back to Rust.
	switch strings.ToLower(strings.TrimSpace(req.Engine)) {
	case "lean":
		return false
	case "rust":
		return true
	}
	if strings.EqualFold(strings.TrimSpace(req.Market), "us") {
		return true
	}
	// LEAN's domestic loader is KRX-only. NXT/통합 requests must use the Rust
	// venue-qualified candle store or the response would merely relabel KRX bars.
	if strings.EqualFold(strings.TrimSpace(req.Venue), "nxt") ||
		strings.EqualFold(strings.TrimSpace(req.Venue), "unified") ||
		strings.EqualFold(strings.TrimSpace(req.Session), "NX") ||
		strings.EqualFold(strings.TrimSpace(req.Session), "UN") {
		return true
	}
	if hasStageMarkers(req.YAMLContent, req.ParamOverrides) {
		return true
	}
	if strings.TrimSpace(req.YAMLContent) == "" &&
		strings.TrimSpace(req.StrategyID) != "" &&
		d != nil && d.DataRoot != "" {
		if content, ok := readStrategyFile(d.DataRoot, req.StrategyID); ok {
			return hasStageMarkers(content, req.ParamOverrides)
		}
	}
	return false
}

// readStrategyFile best-effort reads a saved strategy's YAML from DataRoot. The id is
// base-name sanitized to prevent path traversal.
func readStrategyFile(dataRoot, id string) (string, bool) {
	id = filepath.Base(strings.TrimSpace(id))
	if id == "" || id == "." || id == ".." {
		return "", false
	}
	for _, sub := range []string{"backtester/templates", "shared/strategies"} {
		path := filepath.Join(dataRoot, sub, id+".kis.yaml")
		if content, err := os.ReadFile(path); err == nil {
			return string(content), true
		}
	}
	return "", false
}

// mergeBacktestJobs concatenates the job lists from both engines so the UI history
// shows Rust and LEAN runs together. Each engine returns {success, data:[…]}; a
// failed/absent engine is skipped rather than failing the whole listing.
func mergeBacktestJobs(c *fiber.Ctx, d *Deps) error {
	query := string(c.Request().URI().QueryString())
	merged := make([]json.RawMessage, 0)
	for _, base := range []string{d.RustEngine, d.LeanBacktest} {
		if strings.TrimSpace(base) == "" {
			continue
		}
		raw, err := fetchUpstreamJSON(c.Context(), base, "/api/backtest/jobs", query)
		if err != nil {
			continue
		}
		var parsed struct {
			Data []json.RawMessage `json:"data"`
		}
		if json.Unmarshal(raw, &parsed) == nil {
			merged = append(merged, parsed.Data...)
		}
	}
	return c.JSON(fiber.Map{"success": true, "data": merged})
}

func fetchUpstreamJSON(ctx context.Context, base, path, query string) ([]byte, error) {
	url := strings.TrimRight(base, "/") + path
	if query != "" {
		url += "?" + query
	}
	req, err := http.NewRequestWithContext(ctx, http.MethodGet, url, nil)
	if err != nil {
		return nil, err
	}
	resp, err := http.DefaultClient.Do(req)
	if err != nil {
		return nil, err
	}
	defer resp.Body.Close()
	return io.ReadAll(resp.Body)
}
