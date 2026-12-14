package handlers

import (
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"net/http"
	"os"
	"path/filepath"
	"regexp"
	"strings"
	"sync"
	"time"

	"github.com/gofiber/fiber/v2"
)

// RegisterBacktest wires /api/backtest/* across two engines:
//   - Stage-builder / 멀티시리즈 전략 (KOSPI 일봉 레짐 + 종목 15분 scale_in 류) →
//     Rust core-engine, which replays the runtime plan over the persistent candle
//     store (automatic preference; LEAN accepts the simple stage subset).
//   - Requests outside LEAN's verified CSV execution capabilities → Rust.
//   - Simple strategies within those capabilities → the LEAN-backed backtester.
//
// Job IDs are self-identifying — Rust emits "bt-…", LEAN emits "lean-…" — so
// status/result/delete route by prefix with no rewriting, and /jobs merges both.
func RegisterBacktest(g fiber.Router, d *Deps) {
	g.Post("/check", backtestCheckHandler(d))
	g.Post("/run", func(c *fiber.Ctx) error {
		if message := backtestSearchRejection(c.Body()); message != "" {
			return errJSON(c, fiber.StatusBadRequest, message)
		}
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
		return proxyToRust(c, d, fiber.MethodGet, "/api/backtest/"+c.Params("job")+"/factsheet.pdf")
	})
	g.Post("/:job/cancel", func(c *fiber.Ctx) error {
		job := c.Params("job")
		if !backtestJobIDPattern.MatchString(job) {
			return errJSON(c, fiber.StatusBadRequest, "invalid backtest job id")
		}
		return routeBacktestJob(c, d, fiber.MethodPost, job, "/cancel")
	})
	g.Delete("/:job", func(c *fiber.Ctx) error {
		return routeBacktestJob(c, d, fiber.MethodDelete, c.Params("job"), "")
	})
}

// backtestJobIDPattern accepts only the ids the engines emit ("bt-<nanos>",
// "lean-<ts>-<hex>") so a cancel path can never carry separators or dot segments.
var backtestJobIDPattern = regexp.MustCompile(`^[A-Za-z0-9][A-Za-z0-9_-]{0,127}$`)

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
		Session        *string        `json:"session"`
		Venue          string         `json:"venue"`
		Interval       string         `json:"interval"`
		// LEAN has no shared-cash ledger (periodic rebalance or portfolio risk limits); the Rust engine owns this choice.
		PortfolioAllocation string `json:"portfolio_allocation"`
		// LEAN fills at candle close only; other fill models are Rust-only (BT #80 B1).
		FillModel string `json:"fill_model"`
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
	switch strings.TrimSpace(req.PortfolioAllocation) {
	case "equal_rebalance", "shared_cash":
		return true
	}
	if backtestDynamicUniverseRequested(body) {
		return true
	}
	if fm := strings.TrimSpace(req.FillModel); fm != "" && fm != "candle_close" {
		return true
	}
	// 설정값 탐색·워크포워드·목적함수는 Rust 엔진만 실행한다(LEAN 은 단일 실행).
	if search, _ := backtestSearchFields(body); search {
		return true
	}
	if !leanCSVCapability(req.Market, req.Session, req.Venue, req.Interval) {
		return true
	}
	if hasStageMarkers(req.YAMLContent, req.ParamOverrides) || hasMinuteDivergence(req.YAMLContent, req.Interval) {
		return true
	}
	if strings.TrimSpace(req.YAMLContent) == "" &&
		strings.TrimSpace(req.StrategyID) != "" &&
		d != nil && d.DataRoot != "" {
		if content, ok := readStrategyFile(d.DataRoot, req.StrategyID); ok {
			return hasStageMarkers(content, req.ParamOverrides) || hasMinuteDivergence(content, req.Interval)
		}
	}
	return false
}

// backtestObjectives 는 Rust 엔진의 optimization_objective 허용 값과 같아야 한다.
var backtestObjectives = map[string]bool{
	"sharpe": true, "sortino": true, "calmar": true, "total_return": true, "profit_factor": true,
}

// backtestSearchFields 는 요청이 설정값 탐색(parameter_grid)·워크포워드·목적함수를 쓰는지와,
// 목적함수 값이 알 수 없는 값인지 알려 준다.
func backtestSearchFields(body []byte) (requested bool, unknownObjective string) {
	var req struct {
		ParameterGrid         map[string]any  `json:"parameter_grid"`
		WalkForward           json.RawMessage `json:"walk_forward"`
		OptimizationObjective json.RawMessage `json:"optimization_objective"`
	}
	_ = json.Unmarshal(body, &req)
	walk := strings.TrimSpace(string(req.WalkForward))
	objective := strings.TrimSpace(string(req.OptimizationObjective))
	hasObjective := objective != "" && objective != "null"
	if hasObjective {
		var name string
		if json.Unmarshal(req.OptimizationObjective, &name) != nil || !backtestObjectives[strings.ToLower(strings.TrimSpace(name))] {
			unknownObjective = objective
		}
	}
	return len(req.ParameterGrid) > 0 || (walk != "" && walk != "null") || hasObjective, unknownObjective
}

// backtestDynamicUniverseRequested 는 요청이 동적 유니버스(BT #82-B)를 쓰는지 알려 준다.
// 주기 재스크리닝 원장은 Rust 엔진만 실행한다.
func backtestDynamicUniverseRequested(body []byte) bool {
	var req struct {
		DynamicUniverse json.RawMessage `json:"dynamic_universe"`
	}
	_ = json.Unmarshal(body, &req)
	raw := strings.TrimSpace(string(req.DynamicUniverse))
	return raw != "" && raw != "null"
}

// backtestSearchRejection 은 게이트웨이에서 바로 400 으로 돌려보낼 탐색 요청 오류를 만든다.
func backtestSearchRejection(body []byte) string {
	var req struct {
		Engine string `json:"engine"`
	}
	_ = json.Unmarshal(body, &req)
	requested, unknown := backtestSearchFields(body)
	if backtestDynamicUniverseRequested(body) && strings.EqualFold(strings.TrimSpace(req.Engine), "lean") {
		return "동적 유니버스(주기 재스크리닝)는 LEAN 에서 지원하지 않습니다. 실행 방식에서 캔들 재생을 선택해 주세요."
	}
	if unknown != "" {
		return "최적화 목적함수는 sharpe, sortino, calmar, total_return, profit_factor 중에서 선택해 주세요."
	}
	if requested && strings.EqualFold(strings.TrimSpace(req.Engine), "lean") {
		return "설정값 탐색, 워크포워드, 최적화 목적함수는 LEAN 에서 지원하지 않습니다. 실행 방식에서 캔들 재생을 선택해 주세요."
	}
	return ""
}

var (
	leanCapabilityOnce sync.Once
	leanCapabilityRaw  []byte
)

// Read the same input table as the LEAN pre-job guard. An unreadable table keeps
// automatic routing on Rust; explicit engine choice still reaches its own guard.
func leanCSVCapability(market string, session *string, venue, interval string) bool {
	type profile struct {
		Sessions, Venues, Intervals []string
		MinuteOrderWindows          []*string `json:"minute_order_windows"`
	}
	var table struct {
		SchemaVersion int                `json:"schema_version"`
		Lean          map[string]profile `json:"lean"`
	}
	leanCapabilityOnce.Do(func() {
		var raw []byte
		for _, path := range []string{
			"/app/contracts/backtest_engine_capabilities.json",
			"../backtester/lean_backend/backtest_engine_capabilities.json",
			"../../backtester/lean_backend/backtest_engine_capabilities.json",
			"apps/open-trading-api/backtester/lean_backend/backtest_engine_capabilities.json",
		} {
			if data, err := os.ReadFile(path); err == nil {
				raw = data
				break
			}
		}
		leanCapabilityRaw = raw
	})
	if json.Unmarshal(leanCapabilityRaw, &table) != nil || table.SchemaVersion != 1 {
		return false
	}
	market = strings.ToLower(strings.TrimSpace(market))
	if market == "" {
		market = "kr"
	}
	if venue == "" {
		venue = "krx"
	}
	if interval == "" {
		interval = "1d"
	}
	venue = strings.ToLower(strings.TrimSpace(venue))
	interval = strings.ToLower(strings.TrimSpace(interval))
	p := table.Lean[market]
	contains := func(values []string, value string) bool {
		for _, item := range values {
			if item == value {
				return true
			}
		}
		return false
	}
	if !contains(p.Venues, venue) || !contains(p.Intervals, interval) {
		return false
	}
	if market == "us" && (strings.HasSuffix(interval, "m") || interval == "minute" || interval == "min" || interval == "intraday") {
		for _, window := range p.MinuteOrderWindows {
			if (session == nil && window == nil) || (session != nil && window != nil && *session == *window) {
				return true
			}
		}
		return false
	}
	if session == nil {
		return market == "kr" && contains(p.Sessions, "J")
	}
	return contains(p.Sessions, *session)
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
	configured := 0
	var failures []string
	for _, up := range []struct{ name, base string }{{"rust", d.RustEngine}, {"lean", d.LeanBacktest}} {
		if strings.TrimSpace(up.base) == "" {
			continue
		}
		configured++
		raw, err := fetchUpstreamJSON(c.Context(), up.base, "/api/backtest/jobs", query)
		if err != nil {
			failures = append(failures, up.name+": "+err.Error())
			continue
		}
		var parsed struct {
			Data []json.RawMessage `json:"data"`
		}
		if err := json.Unmarshal(raw, &parsed); err != nil {
			failures = append(failures, up.name+": invalid JSON: "+err.Error())
			continue
		}
		merged = append(merged, parsed.Data...)
	}
	if configured == 0 {
		return errJSON(c, fiber.StatusServiceUnavailable, "백테스트 엔진이 설정되어 있지 않습니다.")
	}
	if len(failures) == configured {
		return errJSON(c, fiber.StatusBadGateway, "백테스트 작업 목록을 가져오지 못했습니다: "+strings.Join(failures, "; "))
	}
	out := fiber.Map{"success": true, "data": merged}
	if len(failures) > 0 {
		out["warnings"] = failures
	}
	return c.JSON(out)
}

var upstreamJSONClient = &http.Client{Timeout: 10 * time.Second}

const upstreamJSONMaxBytes = 16 << 20

func fetchUpstreamJSON(ctx context.Context, base, path, query string) ([]byte, error) {
	url := strings.TrimRight(base, "/") + path
	if query != "" {
		url += "?" + query
	}
	req, err := http.NewRequestWithContext(ctx, http.MethodGet, url, nil)
	if err != nil {
		return nil, err
	}
	resp, err := upstreamJSONClient.Do(req)
	if err != nil {
		return nil, err
	}
	defer resp.Body.Close()
	if resp.StatusCode < 200 || resp.StatusCode >= 300 {
		return nil, fmt.Errorf("upstream status %d", resp.StatusCode)
	}
	raw, err := io.ReadAll(io.LimitReader(resp.Body, upstreamJSONMaxBytes+1))
	if err != nil {
		return nil, err
	}
	if len(raw) > upstreamJSONMaxBytes {
		return nil, errors.New("upstream response too large")
	}
	return raw, nil
}
