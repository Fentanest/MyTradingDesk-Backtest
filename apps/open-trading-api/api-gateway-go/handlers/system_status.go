package handlers

// S1 system status is an operational read model, not another readiness gate.
// `/health/ready` remains untouched. This collector concurrently reads explicit
// service health/status APIs and the E6 materialized inventory, then stores a
// short sanitized cache. Legacy E6 still scans request coverage; the separate
// N7-§9-O summary does not. Docker socket discovery,
// internal URLs, raw response bodies, and raw upstream errors were rejected.
// N9-13 reuses the core readiness probe and this five-second cache for bounded
// cycle aggregates. A separate probe or per-job/symbol labels were rejected.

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
	"sort"
	"strings"
	"sync"
	"time"

	"github.com/gofiber/fiber/v2"
	"github.com/koreainvestment/open-trading-api/api-gateway-go/credentialstatus"
)

const (
	systemStatusCacheTTL   = 5 * time.Second
	systemProbeTimeout     = 1500 * time.Millisecond
	systemInventoryTimeout = 3 * time.Second
	systemMaxResponseBytes = 4 << 20
)

var dateOnlyPattern = regexp.MustCompile(`^\d{8}$`)

type systemProbeSpec struct {
	Name    string
	BaseURL string
	Path    string
	Timeout time.Duration
}

type sanitizedProbe struct {
	Name       string `json:"name"`
	Status     string `json:"status"`
	HTTPStatus int    `json:"http_status,omitempty"`
	CheckedAt  string `json:"checked_at"`
}

type probeResult struct {
	probe   sanitizedProbe
	payload map[string]any
}

type systemStatusCache struct {
	mu      sync.Mutex
	value   map[string]any
	expires time.Time
}

type gatewaySystemStatus struct {
	RetiredRoutes *RetiredRoutesStatus `json:"retired_routes,omitempty"`
}

func RegisterSystem(g fiber.Router, d *Deps, configLoaded bool) {
	cache := &systemStatusCache{}
	g.Get("/status", func(c *fiber.Ctx) error {
		return c.JSON(cache.get(d, configLoaded))
	})
}

func (s *systemStatusCache) get(d *Deps, configLoaded bool) map[string]any {
	now := time.Now().UTC()
	s.mu.Lock()
	if s.value != nil && s.expires.After(now) {
		value := cloneJSONMap(s.value)
		s.mu.Unlock()
		value["cache"] = map[string]any{"hit": true, "ttl_seconds": int(systemStatusCacheTTL.Seconds())}
		return value
	}
	s.mu.Unlock()

	value := collectSystemStatus(d, configLoaded, now)
	s.mu.Lock()
	s.value = cloneJSONMap(value)
	s.expires = now.Add(systemStatusCacheTTL)
	s.mu.Unlock()
	value["cache"] = map[string]any{"hit": false, "ttl_seconds": int(systemStatusCacheTTL.Seconds())}
	return value
}

func cloneJSONMap(value map[string]any) map[string]any {
	body, _ := json.Marshal(value)
	clone := map[string]any{}
	_ = json.Unmarshal(body, &clone)
	return clone
}

func collectSystemStatus(d *Deps, configLoaded bool, now time.Time) map[string]any {
	specs := []systemProbeSpec{
		{Name: "core-engine", BaseURL: d.RustEngine, Path: "/health/ready", Timeout: systemProbeTimeout},
		{Name: "lean-backtester", BaseURL: d.LeanBacktest, Path: "/health/ready", Timeout: systemProbeTimeout},
		{Name: "ls-coordinator", BaseURL: d.LSCoordinator, Path: "/health/ready", Timeout: systemProbeTimeout},
		{Name: "ls-market-feed", BaseURL: d.LSMarketFeed, Path: "/health/ready", Timeout: systemProbeTimeout},
		{Name: "candle-inventory", BaseURL: d.RustEngine, Path: "/api/candles/ingestion/status", Timeout: systemInventoryTimeout},
		{Name: "ingestion-observability", BaseURL: d.RustEngine, Path: "/api/candles/ingestion/summary", Timeout: systemInventoryTimeout},
		{Name: "ls-credentials", BaseURL: d.LSCoordinator, Path: "/diagnostics/credential-status", Timeout: systemProbeTimeout},
	}
	results := make(map[string]probeResult, len(specs))
	var resultMu sync.Mutex
	var wait sync.WaitGroup
	for _, spec := range specs {
		spec := spec
		wait.Add(1)
		go func() {
			defer wait.Done()
			result := fetchSystemProbe(spec, now)
			resultMu.Lock()
			results[spec.Name] = result
			resultMu.Unlock()
		}()
	}
	wait.Wait()

	hardNames := []string{"core-engine", "lean-backtester", "ls-coordinator"}
	readiness := "healthy"
	readinessDependencies := make([]sanitizedProbe, 0, len(hardNames))
	for _, name := range hardNames {
		probe := results[name].probe
		readinessDependencies = append(readinessDependencies, probe)
		if probe.Status != "healthy" {
			readiness = "degraded"
		}
	}
	serviceNames := []string{"core-engine", "lean-backtester", "ls-coordinator", "ls-market-feed"}
	services := make([]sanitizedProbe, 0, len(serviceNames))
	overall := readiness
	for _, name := range serviceNames {
		probe := results[name].probe
		services = append(services, probe)
		if probe.Status != "healthy" {
			overall = "degraded"
		}
	}

	credentials := gatewayCredentialStatus(d)
	credentials = append(credentials, credentialPayloadItems(results["ls-credentials"].payload)...)
	sort.Slice(credentials, func(i, j int) bool { return asString(credentials[i]["id"]) < asString(credentials[j]["id"]) })

	status := map[string]any{
		"schema_version": 1,
		"status":         overall,
		"checked_at":     now.Format(time.RFC3339Nano),
		"config_loaded":  configLoaded,
		"readiness": map[string]any{
			"status": readiness, "dependencies": readinessDependencies,
		},
		"services":                services,
		"market_feed":             marketFeedSystemStatus(d, now),
		"data_sources":            systemDataSourceCatalog(results["tradingagents-meta"]),
		"nxt_archiver":            readNXTStatus(d.DataRoot, now),
		"candle_store":            candleInventorySummary(results["candle-inventory"]),
		"ingestion_observability": ingestionObservationSummary(results["ingestion-observability"]),
		"api_usage":               apiUsageStatus(results["alpha-vantage-quota"]),
		"credentials":             credentials,
		"watch_bot_cycles":        watchBotCycleSummary(results["core-engine"].payload),
	}
	if d.RetiredRoutes != nil {
		retired := d.RetiredRoutes.Status()
		status["gateway"] = gatewaySystemStatus{RetiredRoutes: &retired}
	}
	return status
}

func watchBotCycleSummary(payload map[string]any) map[string]any {
	raw, _ := payload["watch_bot_cycles"].(map[string]any)
	out := map[string]any{"active_jobs": raw["active_jobs"]}
	for _, axis := range []string{"logical_cycle_total", "evaluation_attempt_total"} {
		value, _ := raw[axis].(map[string]any)
		row := map[string]any{}
		for _, key := range []string{"count", "total_us", "p50_us", "p95_us"} {
			// Only nonnegative numeric aggregates cross the public status boundary.
			if number, ok := value[key].(float64); ok && number >= 0 {
				row[key] = number
			} else {
				row[key] = nil
			}
		}
		out[axis] = row
	}
	if number, ok := raw["active_jobs"].(float64); ok && number >= 0 {
		out["active_jobs"] = number
	} else {
		out["active_jobs"] = nil
	}
	return out
}

func systemDataSourceCatalog(result probeResult) []map[string]string {
	raw, ok := result.payload["source_catalog"].([]any)
	if !ok {
		return []map[string]string{}
	}
	out := make([]map[string]string, 0, len(raw))
	for _, item := range raw {
		row, ok := item.(map[string]any)
		if !ok {
			continue
		}
		key := strings.TrimSpace(asString(row["key"]))
		label := strings.TrimSpace(asString(row["label"]))
		impact := strings.TrimSpace(asString(row["impact"]))
		if key == "" || label == "" {
			continue
		}
		out = append(out, map[string]string{"key": key, "label": label, "impact": impact})
	}
	return out
}

func marketFeedSystemStatus(d *Deps, checkedAt time.Time) map[string]any {
	result := map[string]any{
		"status": "unavailable", "checked_at": checkedAt.Format(time.RFC3339Nano),
		"sockets": []map[string]any{},
	}
	if d.MarketData == nil {
		result["status"] = "not_configured"
		return result
	}
	ctx, cancel := context.WithTimeout(context.Background(), systemProbeTimeout)
	defer cancel()
	status, err := d.MarketData.FeedStatus(ctx)
	if err != nil {
		result["status"] = "unreachable"
		return result
	}
	copyInt := func(target, source string) {
		value := strings.TrimSpace(status[source])
		if value == "" {
			return
		}
		var parsed int64
		if _, err := fmt.Sscan(value, &parsed); err == nil {
			result[target] = parsed
		}
	}
	copyInt("total_sockets", "shards")
	copyInt("connected_sockets", "connected_shards")
	copyInt("subscribed", "subscribed")
	copyInt("recent_errors", "recent_errors")
	result["feed_mode"] = status["feed_mode"]
	result["session"] = status["session"]
	result["status"] = "degraded"
	if realtimeFeedReachable(status) {
		result["status"] = "healthy"
	}
	var rawSockets []map[string]any
	if json.Unmarshal([]byte(status["sockets"]), &rawSockets) == nil {
		sockets := make([]map[string]any, 0, len(rawSockets))
		for _, raw := range rawSockets {
			socket := map[string]any{}
			for _, key := range []string{
				"id", "market", "status", "connected", "subscribed", "total",
				"last_tick_at", "last_tick_at_unix_ms", "reconnects", "publish_errors",
			} {
				if value, ok := raw[key]; ok {
					socket[key] = value
				}
			}
			sockets = append(sockets, socket)
		}
		result["sockets"] = sockets
	}
	return result
}

func fetchSystemProbe(spec systemProbeSpec, checkedAt time.Time) probeResult {
	probe := sanitizedProbe{Name: spec.Name, Status: "unavailable", CheckedAt: checkedAt.Format(time.RFC3339Nano)}
	if strings.TrimSpace(spec.BaseURL) == "" {
		probe.Status = "not_configured"
		return probeResult{probe: probe}
	}
	ctx, cancel := context.WithTimeout(context.Background(), spec.Timeout)
	defer cancel()
	request, err := http.NewRequestWithContext(ctx, http.MethodGet, strings.TrimRight(spec.BaseURL, "/")+spec.Path, nil)
	if err != nil {
		probe.Status = "invalid_configuration"
		return probeResult{probe: probe}
	}
	response, err := http.DefaultClient.Do(request)
	if err != nil {
		if errors.Is(ctx.Err(), context.DeadlineExceeded) {
			probe.Status = "timeout"
		} else {
			probe.Status = "unreachable"
		}
		return probeResult{probe: probe}
	}
	defer response.Body.Close()
	probe.HTTPStatus = response.StatusCode
	body, readErr := io.ReadAll(io.LimitReader(response.Body, systemMaxResponseBytes))
	if readErr != nil {
		probe.Status = "invalid_response"
		return probeResult{probe: probe}
	}
	payload := map[string]any{}
	if len(strings.TrimSpace(string(body))) > 0 && json.Unmarshal(body, &payload) != nil {
		probe.Status = "invalid_response"
		return probeResult{probe: probe}
	}
	probe.Status = normalizedHealthStatus(response.StatusCode, payload)
	return probeResult{probe: probe, payload: payload}
}

func normalizedHealthStatus(statusCode int, payload map[string]any) string {
	if statusCode < 200 || statusCode >= 300 {
		return "unhealthy"
	}
	value := strings.ToLower(strings.TrimSpace(asString(payload["status"])))
	switch value {
	case "", "ok", "ready", "healthy", "live":
		return "healthy"
	default:
		return value
	}
}

func readNXTStatus(dataRoot string, checkedAt time.Time) map[string]any {
	path := filepath.Join(defaultDataRootValue(dataRoot), "diagnostics", "nxt-archiver", "status.json")
	result := map[string]any{
		"status": "unavailable", "freshness": "unknown", "checked_at": checkedAt.Format(time.RFC3339Nano),
	}
	info, err := os.Lstat(path)
	if err != nil || info.Mode()&os.ModeSymlink != 0 || !info.Mode().IsRegular() || info.Size() > 64<<10 {
		return result
	}
	body, err := os.ReadFile(path)
	if err != nil {
		return result
	}
	payload := map[string]any{}
	if json.Unmarshal(body, &payload) != nil {
		result["status"] = "invalid_response"
		return result
	}
	status := strings.ToLower(strings.TrimSpace(asString(payload["status"])))
	if status == "" {
		status = "unknown"
	}
	result["status"] = status
	expected := strings.TrimSpace(asString(payload["expected_latest_trading_day"]))
	latest := strings.TrimSpace(asString(payload["latest_archived_trading_day"]))
	if dateOnlyPattern.MatchString(expected) {
		result["expected_latest_trading_day"] = expected
	}
	if dateOnlyPattern.MatchString(latest) {
		result["latest_archived_trading_day"] = latest
	}
	freshness := "unknown"
	if expected != "" && latest != "" {
		if latest >= expected {
			freshness = "fresh"
		} else {
			freshness = "stale"
		}
	}
	result["freshness"] = freshness
	for _, key := range []string{"updated_at", "last_success_at", "next_run_at"} {
		if value := sanitizedTimestamp(payload[key]); value != "" {
			result[key] = value
		}
	}
	if count, ok := asNonNegativeInt(payload["error_count"]); ok {
		result["error_count"] = count
	}
	return result
}

func candleInventorySummary(result probeResult) map[string]any {
	summary := map[string]any{
		"status": result.probe.Status,
		"source": "e6_materialized_inventory",
		"definitions": map[string]any{
			"registered_symbols":     "E-CTL에 등록된 중복 제거 종목 수",
			"series_with_rows":       "E6 coverage에서 1행 이상 확인된 요청 시계열 수",
			"target_complete_series": "E6 목표 범위가 충족된 요청 시계열 수",
		},
	}
	if result.probe.Status != "healthy" || result.payload == nil {
		return summary
	}
	queue := asMap(result.payload["queue"])
	states := asMap(queue["states"])
	sanitizedStates := map[string]any{}
	for _, state := range []string{"new", "queued", "running", "pausing", "paused", "completed", "failed"} {
		if count, ok := asNonNegativeInt(states[state]); ok {
			sanitizedStates[state] = count
		} else {
			sanitizedStates[state] = 0
		}
	}
	summary["queue"] = map[string]any{
		"total": safeNonNegativeInt(queue["total"]), "terminal": safeNonNegativeInt(queue["terminal"]),
		"processing_rate_percent": safeNonNegativeInt(queue["processing_rate_percent"]), "states": sanitizedStates,
	}
	assetClasses := map[string]any{}
	for asset, raw := range asMap(result.payload["asset_classes"]) {
		item := asMap(raw)
		listing := asMap(item["listing_coverage"])
		assetClasses[asset] = map[string]any{
			"registered_series":  safeNonNegativeInt(listing["registered_series"]),
			"registered_symbols": safeNonNegativeInt(listing["registered_symbols"]),
			"universe_symbols":   safeNonNegativeInt(listing["universe_symbols"]),
			"listing_percent":    listing["percent"],
			"rows_written":       safeNonNegativeInt(item["rows_written"]),
			"terminal":           safeNonNegativeInt(item["terminal"]),
			"registrations":      safeNonNegativeInt(item["registrations"]),
		}
	}
	summary["asset_classes"] = assetClasses
	seriesWithRows := 0
	targetComplete := 0
	for _, raw := range asMap(result.payload["coverage"]) {
		coverage := asMap(raw)
		if safeNonNegativeInt(coverage["rows"]) > 0 {
			seriesWithRows++
		}
		if value, ok := coverage["target_satisfied"].(bool); ok && value {
			targetComplete++
		}
	}
	summary["series_with_rows"] = seriesWithRows
	summary["target_complete_series"] = targetComplete
	failures := make([]map[string]any, 0)
	for _, raw := range asArray(result.payload["requests"]) {
		request := asMap(raw)
		errorDTO := asMap(request["error"])
		if len(errorDTO) == 0 {
			continue
		}
		key := asMap(request["key"])
		failures = append(failures, map[string]any{
			"request_id": safeIdentifier(request["request_id"]), "asset": safeIdentifier(key["asset"]),
			"symbol": safeIdentifier(key["symbol"]), "timeframe": safeIdentifier(key["timeframe"]),
			"stage": safeIdentifier(errorDTO["stage"]), "error_class": safeIdentifier(errorDTO["error_class"]),
			"stopped_at": sanitizedTimestamp(errorDTO["stopped_at"]), "resumable": errorDTO["resumable"] == true,
		})
		if len(failures) >= 100 {
			break
		}
	}
	summary["failures"] = failures
	return summary
}

func alphaVantageUsage(result probeResult) map[string]any {
	usage := map[string]any{
		"id": "alpha-vantage", "status": result.probe.Status, "classification": "estimated",
		"description":  "본 앱 관측 기반 보수적 추정이며 공급자 권위 quota가 아님",
		"et_day_calls": 0, "rolling_24h_calls": 0, "rate_limit_detected_at": nil,
		"estimated_remaining": 0, "authoritative": false,
	}
	if result.probe.Status != "healthy" {
		return usage
	}
	for _, key := range []string{"et_day_calls", "rolling_24h_calls", "estimated_remaining"} {
		usage[key] = safeNonNegativeInt(result.payload[key])
	}
	if value := sanitizedTimestamp(result.payload["rate_limit_detected_at"]); value != "" {
		usage["rate_limit_detected_at"] = value
	}
	usage["authoritative"] = false
	return usage
}

func apiUsageStatus(alpha probeResult) []map[string]any {
	items := []map[string]any{alphaVantageUsage(alpha)}
	for _, id := range []string{"kis", "kiwoom", "ls", "toss", "finnhub", "opendart", "sec"} {
		items = append(items, map[string]any{
			"id": id, "status": "unsupported", "classification": "unsupported",
			"description":   "공급자 권위 잔여량 API가 없어 임의 추정하지 않음",
			"authoritative": false,
		})
	}
	return items
}

func gatewayCredentialStatus(d *Deps) []map[string]any {
	latest := map[string]credentialstatus.Status{}
	if d.CredentialRecorder != nil {
		for _, status := range d.CredentialRecorder.Snapshot() {
			latest[status.LogicalCredential] = status
		}
	}
	configured := map[string]bool{
		"kis:prod":    d.Auth != nil && d.Auth.Config() != nil,
		"kiwoom:prod": d.Kiwoom != nil && d.Kiwoom.Available("prod"),
		"toss:prod":   d.Toss != nil && d.Toss.Available("prod"),
	}
	ids := []string{"kis:prod", "kiwoom:prod", "toss:prod"}
	if d.Auth != nil && d.Auth.Config() != nil {
		cfg := d.Auth.Config()
		if cfg.KISApp2 != "" && cfg.KISSec2 != "" && cfg.KISApp2 != cfg.MyApp {
			ids = append(ids, "kis:collection:2")
			configured["kis:collection:2"] = true
		}
	}
	items := make([]map[string]any, 0, len(configured))
	for _, id := range ids {
		status := latest[id]
		items = append(items, sanitizedCredentialItem(map[string]any{
			"id": id, "owner": "api-gateway", "credential_kind": "api_key", "configured": configured[id],
			"last_operation_class": status.LastOperationClass, "last_result_class": status.LastResultClass,
			"last_observed_at": status.LastObservedAt, "last_success_at": status.LastSuccessAt, "last_failure_at": status.LastFailureAt,
		}))
	}
	return items
}

func credentialPayloadItems(payload map[string]any) []map[string]any {
	items := make([]map[string]any, 0)
	for _, raw := range asArray(payload["credentials"]) {
		item := sanitizedCredentialItem(asMap(raw))
		if item["id"] != "" && item["owner"] != "" {
			items = append(items, item)
		}
	}
	return items
}

func sanitizedCredentialItem(raw map[string]any) map[string]any {
	configured, _ := raw["configured"].(bool)
	item := map[string]any{
		"id": safeIdentifier(raw["id"]), "owner": safeIdentifier(raw["owner"]),
		"credential_kind": safeIdentifier(raw["credential_kind"]), "configured": configured,
		"masked_value": "", "last_operation_class": safeIdentifier(raw["last_operation_class"]),
		"last_result_class": safeIdentifier(raw["last_result_class"]),
	}
	if configured {
		item["masked_value"] = "••••"
	}
	for _, key := range []string{"last_observed_at", "last_success_at", "last_failure_at"} {
		item[key] = sanitizedTimestamp(raw[key])
	}
	return item
}

func safeIdentifier(value any) string {
	text := strings.TrimSpace(asString(value))
	if len(text) > 128 || !operatorSafePart.MatchString(text) {
		return ""
	}
	return text
}

func sanitizedTimestamp(value any) string {
	text := strings.TrimSpace(asString(value))
	parsed, err := time.Parse(time.RFC3339Nano, text)
	if err != nil {
		return ""
	}
	return parsed.UTC().Format(time.RFC3339Nano)
}

func asNonNegativeInt(value any) (int, bool) {
	switch typed := value.(type) {
	case float64:
		if typed >= 0 && typed <= 1<<53 {
			return int(typed), true
		}
	case int:
		if typed >= 0 {
			return typed, true
		}
	case json.Number:
		if parsed, err := typed.Int64(); err == nil && parsed >= 0 {
			return int(parsed), true
		}
	}
	return 0, false
}

func safeNonNegativeInt(value any) int {
	parsed, _ := asNonNegativeInt(value)
	return parsed
}
