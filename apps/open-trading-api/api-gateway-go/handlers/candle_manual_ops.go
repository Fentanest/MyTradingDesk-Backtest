package handlers

// BT #70 B2: operator proxy for manual backfill / incremental update / US 1m
// deepening. Every mutation goes through authorizeOperatorOperation (one-shot
// challenge, rate limit, durable intent ledger, idempotency replay) before the
// bounded Rust call. Upstream error bodies are never relayed.

import (
	"context"
	"encoding/json"
	"net/http"
	"net/url"
	"regexp"
	"strconv"
	"strings"
	"time"

	"github.com/gofiber/fiber/v2"
)

var manualPeriodRe = regexp.MustCompile(`^(D|W|M|Y|1m|3m|5m|10m|15m|30m|60m|120m|240m)$`)

var manualKRPeriods = map[string]bool{"D": true, "W": true, "M": true, "Y": true, "1m": true}

type manualRunBody struct {
	Scope          OperatorScope `json:"scope"`
	ChallengeID    string        `json:"challenge_id"`
	IdempotencyKey string        `json:"idempotency_key"`
	Periods        []string      `json:"periods,omitempty"`
	Venue          string        `json:"venue,omitempty"`
	Force          bool          `json:"force,omitempty"`
	ThrottleMS     int           `json:"throttle_ms,omitempty"`
	MaxCalls       int           `json:"max_calls,omitempty"`
}

type manualDeepenBody struct {
	Scope          OperatorScope `json:"scope"`
	ChallengeID    string        `json:"challenge_id"`
	IdempotencyKey string        `json:"idempotency_key"`
	MaxCalls       int           `json:"max_calls,omitempty"`
	ResetProbe     bool          `json:"reset_probe,omitempty"`
	ProbeSymbols   int           `json:"probe_symbols,omitempty"`
}

func registerCandleManualOpsRoutes(g fiber.Router, d *Deps) {
	g.Get("/candle-ingestion/markets/:market/runs/status", getManualRunsStatus(d))
	g.Post("/candle-ingestion/markets/us/deepen", postManualDeepen(d))
	g.Post("/candle-ingestion/markets/:market/backfill/start", postManualRun(d, "backfill"))
	g.Post("/candle-ingestion/markets/:market/update", postManualRun(d, "update"))
}

func manualMarket(c *fiber.Ctx) (string, bool) {
	market := strings.TrimSpace(c.Params("market"))
	if market != "kr" && market != "us" {
		_ = operatorError(c, fiber.StatusBadRequest, "invalid_market", "validation", "market must be kr or us", false)
		return "", false
	}
	return market, true
}

func manualInvalid(c *fiber.Ctx) error {
	return operatorError(c, fiber.StatusBadRequest, "invalid_manual_request", "validation", "manual ingestion request is invalid", false)
}

func manualRunQuery(market, action string, body manualRunBody) (url.Values, bool) {
	q := url.Values{}
	if len(body.Periods) > 0 {
		for _, p := range body.Periods {
			if !manualPeriodRe.MatchString(p) || (market == "kr" && !manualKRPeriods[p]) {
				return nil, false
			}
		}
		q.Set("periods", strings.Join(body.Periods, ","))
	}
	if body.Venue != "" {
		if market != "kr" || !oneOf(body.Venue, "krx", "nxt", "krx,nxt") {
			return nil, false
		}
		q.Set("venue", body.Venue)
	}
	if body.ThrottleMS != 0 {
		if market != "kr" || body.ThrottleMS < 50 || body.ThrottleMS > 5000 {
			return nil, false
		}
		q.Set("throttle_ms", strconv.Itoa(body.ThrottleMS))
	}
	if body.MaxCalls != 0 {
		if market != "us" || body.MaxCalls < 1 || body.MaxCalls > 20000 {
			return nil, false
		}
		q.Set("max_calls", strconv.Itoa(body.MaxCalls))
	}
	if body.Force {
		if action != "backfill" {
			return nil, false
		}
		q.Set("force", "true")
	}
	return q, true
}

func postManualRun(d *Deps, action string) fiber.Handler {
	return func(c *fiber.Ctx) error {
		market, ok := manualMarket(c)
		if !ok {
			return nil
		}
		var body manualRunBody
		if strictJSON(c.Body(), &body) != nil {
			return manualInvalid(c)
		}
		scope, err := body.Scope.normalized()
		if err != nil || scope.Asset != "equity_"+market {
			return manualInvalid(c)
		}
		query, valid := manualRunQuery(market, action, body)
		if !valid {
			return manualInvalid(c)
		}
		binding := OperatorBinding{OperationClass: "ingestion_manual_" + action, Scope: body.Scope, IdempotencyKey: body.IdempotencyKey}
		if _, err := binding.normalized(); err != nil {
			return manualInvalid(c)
		}
		path := "/api/candles/markets/" + market + "/" + action
		if action == "backfill" {
			path += "/start"
		}
		return manualProxy(c, d, binding, body.ChallengeID, market, action, path, query)
	}
}

func postManualDeepen(d *Deps) fiber.Handler {
	return func(c *fiber.Ctx) error {
		var body manualDeepenBody
		if strictJSON(c.Body(), &body) != nil {
			return manualInvalid(c)
		}
		scope, err := body.Scope.normalized()
		if err != nil || scope.Asset != "equity_us" ||
			(body.MaxCalls != 0 && (body.MaxCalls < 1 || body.MaxCalls > 20000)) ||
			(body.ProbeSymbols != 0 && (body.ProbeSymbols < 1 || body.ProbeSymbols > 25)) {
			return manualInvalid(c)
		}
		query := url.Values{}
		if body.MaxCalls != 0 {
			query.Set("max_calls", strconv.Itoa(body.MaxCalls))
		}
		if body.ResetProbe {
			query.Set("reset_probe", "true")
		}
		if body.ProbeSymbols != 0 {
			query.Set("probe_symbols", strconv.Itoa(body.ProbeSymbols))
		}
		binding := OperatorBinding{OperationClass: "ingestion_manual_deepen", Scope: body.Scope, IdempotencyKey: body.IdempotencyKey}
		if _, err := binding.normalized(); err != nil {
			return manualInvalid(c)
		}
		return manualProxy(c, d, binding, body.ChallengeID, "us", "deepen", "/api/us-candles/deepen", query)
	}
}

func manualProxy(c *fiber.Ctx, d *Deps, binding OperatorBinding, challengeID, market, action, path string, query url.Values) error {
	requestID, replay, ok := authorizeOperatorOperation(c, d, binding, challengeID)
	if !ok {
		return nil
	}
	if replay != nil {
		return writeOperatorReplay(c, replay)
	}
	target := strings.TrimRight(d.RustEngine, "/") + path
	if encoded := query.Encode(); encoded != "" {
		target += "?" + encoded
	}
	status, payload, err := callCoordinateRetryRust(c.Context(), http.MethodPost, target, nil)
	resultClass := "success"
	if err != nil || status < 200 || status >= 300 {
		resultClass = "upstream_failure"
	}
	if lerr := d.Operator.RecordLedgerResult(operatorPrincipalFrom(c), binding, challengeID, requestID, resultClass); lerr != nil {
		return operatorErrorWithRequest(c, fiber.StatusServiceUnavailable, "ledger_result_failed", "storage", "operation result could not be durably recorded", true, requestID)
	}
	if resultClass != "success" {
		return operatorErrorWithRequest(c, fiber.StatusBadGateway, "manual_upstream_failed", "upstream", "manual ingestion request was not accepted", true, requestID)
	}
	var upstream any
	_ = json.Unmarshal(payload, &upstream)
	return c.Status(fiber.StatusOK).JSON(fiber.Map{
		"status": "success", "market": market, "action": action,
		"request_id": requestID, "deduplicated": false, "upstream": upstream,
	})
}

func getManualRunsStatus(d *Deps) fiber.Handler {
	return func(c *fiber.Ctx) error {
		market, ok := manualMarket(c)
		if !ok {
			return nil
		}
		unavailable := func() error {
			return operatorError(c, fiber.StatusServiceUnavailable, "manual_runs_status_unavailable", "availability", "manual run status is unavailable", true)
		}
		base := strings.TrimRight(d.RustEngine, "/") + "/api/candles/markets/" + market
		ctx, cancel := context.WithTimeout(c.Context(), 15*time.Second)
		defer cancel()
		out := map[string]json.RawMessage{}
		for _, name := range []string{"backfill", "update"} {
			status, payload, err := callCoordinateRetryRust(ctx, http.MethodGet, base+"/"+name+"/status", nil)
			if err != nil || status < 200 || status >= 300 || !json.Valid(payload) {
				return unavailable()
			}
			out[name] = payload
		}
		return c.JSON(fiber.Map{"market": market, "backfill": out["backfill"], "update": out["update"], "observed_at": time.Now().UTC().Format(time.RFC3339Nano)})
	}
}
