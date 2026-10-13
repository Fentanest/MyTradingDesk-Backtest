package handlers

// N16-C1 forwards bounded A0 facts only on explicit status opt-in. Redis
// liveness remains independent. A metadata failure cannot become complete
// capture or a global feed outage; redirects and unbounded responses are
// rejected, and batch provenance is preserved without merging generations.
import (
	"context"
	"encoding/json"
	"io"
	"net/http"
	"net/url"
	"strings"
	"time"

	"github.com/gofiber/fiber/v2"
)

var observationHTTP = &http.Client{
	Timeout: 2 * time.Second,
	CheckRedirect: func(*http.Request, []*http.Request) error {
		return http.ErrUseLastResponse
	},
}

func observationSelectors(raw string) (string, []string, bool) {
	query, err := url.ParseQuery(raw)
	if err != nil ||
		len(query) != 3 ||
		len(query["observations"]) != 1 || query.Get("observations") != "1" ||
		len(query["market"]) != 1 || len(query["codes"]) != 1 {
		return "", nil, false
	}
	market := strings.ToLower(strings.TrimSpace(query.Get("market")))
	switch market {
	case "kospi", "kosdaq", "us-nasdaq", "us-nyse", "us-amex", "index":
	default:
		return "", nil, false
	}
	if len(query.Get("codes")) > 4096 {
		return "", nil, false
	}
	seen := map[string]bool{}
	codes := make([]string, 0)
	for _, part := range strings.Split(query.Get("codes"), ",") {
		code := strings.ToUpper(strings.TrimSpace(part))
		if code == "" || seen[code] {
			continue
		}
		if len(code) > 64 {
			return "", nil, false
		}
		if market == "index" && code != "001" && code != "101" && code != "301" {
			return "", nil, false
		}
		seen[code] = true
		codes = append(codes, code)
	}
	return market, codes, len(codes) > 0
}

func statusWithObservations(c *fiber.Ctx, d *Deps, base fiber.Map) error {
	if !c.Context().QueryArgs().Has("observations") {
		return c.JSON(base)
	}
	c.Set("Cache-Control", "no-store")
	market, codes, valid := observationSelectors(string(c.Context().URI().QueryString()))
	if !valid {
		base["observation_status"] = "invalid_query"
		return c.JSON(base)
	}
	base["observation_status"] = "unavailable"
	upstream, err := url.Parse(strings.TrimRight(d.LSMarketFeed, "/") + "/health/live")
	if err != nil || upstream.Host == "" ||
		(upstream.Scheme != "http" && upstream.Scheme != "https") ||
		upstream.User != nil {
		return c.JSON(base)
	}
	ctx, cancel := context.WithTimeout(c.UserContext(), 2*time.Second)
	defer cancel()
	batches := make([]map[string]json.RawMessage, 0, (len(codes)+19)/20)
	overallStatus := "ok"
	for start := 0; start < len(codes); start += 20 {
		end := start + 20
		if end > len(codes) {
			end = len(codes)
		}
		query := url.Values{
			"observations": {"1"},
			"market":       {market},
			"codes":        {strings.Join(codes[start:end], ",")},
		}
		target := *upstream
		target.RawQuery = query.Encode()
		request, requestErr := http.NewRequestWithContext(ctx, http.MethodGet, target.String(), nil)
		if requestErr != nil {
			return c.JSON(base)
		}
		response, requestErr := observationHTTP.Do(request)
		if requestErr != nil {
			return c.JSON(base)
		}
		body, readErr := io.ReadAll(io.LimitReader(response.Body, 1024*1024+1))
		response.Body.Close()
		if readErr != nil || len(body) > 1024*1024 || response.StatusCode != http.StatusOK {
			return c.JSON(base)
		}
		wire := map[string]json.RawMessage{}
		if json.Unmarshal(body, &wire) != nil {
			return c.JSON(base)
		}
		var batchStatus string
		if json.Unmarshal(wire["observation_status"], &batchStatus) != nil || batchStatus == "" {
			base["observation_status"] = "incompatible_contract"
			return c.JSON(base)
		}
		if batchStatus != "ok" {
			overallStatus = batchStatus
		}
		if market == "index" {
			var schema int
			var classification string
			if json.Unmarshal(wire["observation_schema"], &schema) != nil || schema != 2 ||
				json.Unmarshal(wire["observation_classification"], &classification) != nil || classification != "index" {
				base["observation_status"] = "incompatible_contract"
				return c.JSON(base)
			}
		}
		projection := map[string]json.RawMessage{}
		for _, field := range []string{
			"observation_schema",
			"observation_classification",
			"observation_status",
			"observations",
			"observation_gaps",
			"observation_last_error_class",
			"observation_failures",
			"observation_dropped_records",
			"job_start_boundary",
			"job_started_at_ms",
			"supported_observation_windows",
			"unsupported_observation_policy",
			"measurement_disclaimer",
			"index_observation_targets",
			"matched",
			"returned",
			"truncated",
			"previous_process_records",
		} {
			if value, exists := wire[field]; exists {
				projection[field] = value
			}
		}
		batches = append(batches, projection)
	}
	base["observation_status"] = overallStatus
	base["observation_batches"] = batches
	return c.JSON(base)
}
