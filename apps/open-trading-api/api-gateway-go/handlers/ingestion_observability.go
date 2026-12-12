package handlers

// N7-§9-O preserves the core's typed errors and immutable cursors through three
// fixed GETs. Generic path proxying and silently truncating a proof array were
// rejected. System status projects each block independently and preserves the
// legacy E6 inventory; a bad campaign cannot erase another campaign's evidence.
import (
	"encoding/json"
	"io"
	"math"
	"net/http"
	"net/url"
	"strconv"
	"strings"
	"time"

	"github.com/gofiber/fiber/v2"
)

func ingestionObservationProxy(d *Deps, route string) fiber.Handler {
	return func(c *fiber.Ctx) error {
		if d == nil {
			return c.Status(fiber.StatusServiceUnavailable).JSON(fiber.Map{"error": fiber.Map{"code": "gateway_unavailable"}})
		}
		query := string(c.Request().URI().QueryString())
		values, err := url.ParseQuery(query)
		allowed := map[string]bool{}
		if route != "summary" && route != "timeframe-progress" {
			for _, key := range []string{"snapshot_id", "cursor", "limit"} {
				allowed[key] = true
			}
			fields := []string{"asset", "market", "symbol", "timeframe", "security_key", "request_source", "state"}
			if route == "coordinates" {
				fields = []string{"owner", "origin_campaign_id", "market", "venue", "symbol", "timeframe", "security_key", "execution_state", "coverage_state", "source", "error_class", "was_isolated", "issue_kind", "held"}
			} else if route == "expected-coordinates" {
				fields = []string{"owner", "origin_campaign_id", "market", "venue", "symbol", "timeframe", "security_key", "bucket_id", "execution_state", "coverage_state", "source", "error_class"}
			}
			for _, key := range fields {
				allowed[key] = true
			}
		}
		invalid := err != nil || len(query) > 16384
		for key, items := range values {
			cap := 128
			if key == "cursor" || key == "snapshot_id" {
				cap = 4096
			}
			if !allowed[key] || len(items) != 1 || len(items[0]) == 0 || len(items[0]) > cap {
				invalid = true
			}
		}
		if limit := values.Get("limit"); limit != "" {
			n, e := strconv.Atoi(limit)
			if e != nil || n < 1 || n > 200 {
				invalid = true
			}
		}
		if (route == "coordinates" || route == "expected-coordinates") && values.Get("owner") != "kr_incremental" && values.Get("owner") != "us_incremental" && values.Get("owner") != "us_period_incremental" {
			invalid = true
		}
		if invalid {
			return c.Status(400).JSON(fiber.Map{"error": fiber.Map{"code": "invalid_query"}})
		}
		endpoint := strings.TrimRight(d.RustEngine, "/") + "/api/candles/ingestion/" + route
		if query != "" {
			endpoint += "?" + query
		}
		request, err := http.NewRequestWithContext(c.UserContext(), http.MethodGet, endpoint, nil)
		if err != nil {
			return c.Status(503).JSON(fiber.Map{"error": fiber.Map{"code": "projection_unavailable"}})
		}
		// The core cold projection has a bounded 15s deadline. Leave transport
		// headroom so its typed timeout reaches the caller instead of a 3s cutoff.
		response, err := httpClientFactory(20 * time.Second).Do(request)
		if err != nil {
			return c.Status(503).JSON(fiber.Map{"error": fiber.Map{"code": "projection_unavailable"}})
		}
		defer response.Body.Close()
		cap := 1 << 20
		if route == "summary" {
			cap = 256 << 10
		}
		body, err := io.ReadAll(io.LimitReader(response.Body, int64(cap+1)))
		if err != nil || len(body) > cap || !json.Valid(body) {
			return c.Status(503).JSON(fiber.Map{"error": fiber.Map{"code": "invalid_projection"}})
		}
		c.Type("json")
		return c.Status(response.StatusCode).Send(body)
	}
}

func ingestionObservationSummary(result probeResult) map[string]any {
	failure := func(reason string) map[string]any { return map[string]any{"status": reason} }
	if result.probe.Status != "healthy" {
		return failure("unavailable")
	}
	if result.payload["schema_version"] != float64(3) {
		return failure("unsupported_version")
	}
	raw := asMap(result.payload["ingestion_observability"])
	if raw["schema_version"] != float64(1) {
		return failure("protocol_error")
	}
	out := map[string]any{"schema_version": 1, "served_at": sanitizedTimestamp(raw["served_at"])}
	for _, owner := range []string{"ectl", "kr_incremental", "us_incremental", "us_period_incremental"} {
		block := asMap(raw[owner])
		invalid := len(block) == 0
		copied := map[string]any{}
		for _, field := range []string{"authority", "scope", "unit", "availability", "coverage_state", "target_freshness", "evidence_level", "current_store_verification"} {
			s, ok := block[field].(string)
			if !ok || len(s) > 128 || safeIdentifier(s) != s {
				invalid = true
			}
			copied[field] = s
		}
		for _, field := range []string{"snapshot_id", "observed_at", "source_updated_at", "reason", "target"} {
			if _, ok := block[field]; !ok {
				invalid = true
			}
		}
		for _, field := range []string{"coverage_complete", "projection_stale"} {
			v, ok := block[field].(bool)
			if !ok {
				invalid = true
			}
			copied[field] = v
		}
		for _, field := range []string{"total", "processed_count", "processing_rate_percent", "coverage_rate_percent", "blocker_count", "projection_age_ms"} {
			value, exists := block[field]
			if !exists {
				invalid = true
			}
			if value != nil {
				if _, ok := asNonNegativeInt(value); !ok {
					if n, ok := value.(float64); !ok || n < 0 {
						invalid = true
					}
				}
			}
			copied[field] = value
		}
		for _, field := range []string{"total", "processed_count", "blocker_count", "projection_age_ms"} {
			if value := block[field]; value != nil {
				n, ok := value.(float64)
				if !ok || math.IsNaN(n) || math.IsInf(n, 0) || n < 0 || n > 1<<53 || math.Trunc(n) != n {
					invalid = true
				}
			}
		}
		for _, field := range []string{"processing_rate_percent", "coverage_rate_percent"} {
			if value := block[field]; value != nil {
				n, ok := value.(float64)
				if !ok || math.IsNaN(n) || math.IsInf(n, 0) || n < 0 || n > 100 {
					invalid = true
				}
			}
		}
		if !containsObservationEnum(block["availability"], "available", "absent", "invalid", "io_error", "legacy", "too_large", "unavailable") || !containsObservationEnum(block["coverage_state"], "reported_complete", "reported_incomplete", "blocked", "empty", "unavailable") || block["target_freshness"] != "not_evaluated" || block["current_store_verification"] != "not_performed" {
			invalid = true
		}
		if v, ok := block["reported_coverage_complete"]; !ok {
			invalid = true
		} else if v != nil {
			if _, ok := v.(bool); !ok {
				invalid = true
			}
		}
		if block["coverage_complete"] == true && (block["coverage_state"] != "reported_complete" || block["reported_coverage_complete"] != true || block["blocker_count"] != float64(0) || safeNonNegativeInt(block["total"]) == 0) {
			invalid = true
		}
		for _, field := range []string{"observed_at", "source_updated_at"} {
			if block[field] != nil && sanitizedTimestamp(block[field]) == "" {
				invalid = true
			}
		}
		if value, exists := block["superseded_count"]; exists {
			n, ok := value.(float64)
			if !ok || math.IsNaN(n) || math.IsInf(n, 0) || n < 0 || n > 1<<53 || math.Trunc(n) != n {
				invalid = true
			} else {
				copied["superseded_count"] = n
			}
		}
		if value, exists := block["last_superseded"]; exists {
			_, object := value.(map[string]any)
			if value != nil && (!object || !safeObservationValue(value, 0)) {
				invalid = true
			} else {
				copied["last_superseded"] = value
			}
		}
		// These fields originate in the core's bounded, sanitized producer.
		// No raw last_error or arbitrary top-level extra key is forwarded.
		for _, field := range []string{"snapshot_id", "observed_at", "source_updated_at", "reason", "target", "market_timezone", "reported_coverage_complete", "execution_settled", "campaign_id", "done", "terminal", "terminal_complete", "unresolved_count", "retained_unresolved_count", "retained_coordinate_count", "isolated_total_count", "isolated_truncated", "denominator", "frozen_work_ref", "degraded_reason", "cohorts", "calendar_wait"} {
			if value, ok := block[field]; ok {
				if !safeObservationValue(value, 0) {
					invalid = true
					continue
				}
				copied[field] = value
			}
		}
		if owner == "us_incremental" && block["minute_backlog"] != nil {
			backlog := asMap(block["minute_backlog"])
			projected := map[string]any{}
			for _, field := range []string{"effective_rate_calls_per_sec", "effective_rate_status", "overhead_factor", "eviction_risk_threshold_ratio", "max_lag_hours", "queued_backlog_count", "window_completed_count", "rolling_window_eviction_risk_count"} {
				value, ok := backlog[field]
				switch value.(type) {
				case float64:
					ok = ok && field != "effective_rate_status"
				case nil:
					ok = ok && field == "effective_rate_calls_per_sec"
				case string:
					ok = ok && field == "effective_rate_status" && (value == "추정" || value == "예상 불가")
				default:
					ok = false
				}
				if !ok {
					invalid = true
				}
				projected[field] = value
			}
			copied["minute_backlog"] = projected
		}
		if invalid {
			out[owner] = failure("protocol_error")
		} else {
			out[owner] = copied
		}
	}
	return out
}

func containsObservationEnum(value any, allowed ...string) bool {
	s, ok := value.(string)
	if !ok {
		return false
	}
	for _, v := range allowed {
		if s == v {
			return true
		}
	}
	return false
}
func safeObservationValue(value any, depth int) bool {
	if depth > 16 {
		return false
	}
	switch v := value.(type) {
	case nil, bool, float64:
		return true
	case string:
		lower := strings.ToLower(v)
		return len(v) <= 4096 && !strings.Contains(lower, "://") && !strings.Contains(lower, "bearer ") && !strings.Contains(lower, "appsecret") && !strings.Contains(lower, "authorization=") && !strings.HasPrefix(v, "/")
	case []any:
		for _, item := range v {
			if !safeObservationValue(item, depth+1) {
				return false
			}
		}
		return true
	case map[string]any:
		for key, item := range v {
			if key == "last_error" || key == "raw_response" || key == "access_token" || !safeObservationValue(item, depth+1) {
				return false
			}
		}
		return true
	default:
		return false
	}
}
