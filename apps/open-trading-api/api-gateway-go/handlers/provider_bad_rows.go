package handlers

// BADROW U1: core is the only metadata writer. No provider credentials/fetches.
import (
	"bytes"
	"context"
	"encoding/json"
	"io"
	"net/http"
	"net/url"
	"sort"
	"strconv"
	"strings"
	"time"
	"unicode/utf8"

	"github.com/gofiber/fiber/v2"
)

// Cold first summary after a core restart can parse the whole canonical store;
// reads get a longer budget, writes keep the short one.
var (
	badRowGetTimeout   = 30 * time.Second
	badRowWriteTimeout = 10 * time.Second
)

const badRowPrefix = "/internal/candles/provider-bad-rows"

func badRowOperationClass(v string) bool {
	return oneOf(v, "provider_bad_row_approve", "provider_bad_row_revoke", "provider_bad_row_refetch")
}

type badRowSelection struct {
	ID           string `json:"id"`
	Revision     uint64 `json:"revision"`
	RawRowSHA256 string `json:"raw_row_sha256"`
}
type badRowBody struct {
	Scope          OperatorScope     `json:"scope"`
	IdempotencyKey string            `json:"idempotency_key"`
	ChallengeID    string            `json:"challenge_id"`
	Items          []badRowSelection `json:"items"`
	Reason         string            `json:"reason"`
}
type badRowValues struct {
	Action string            `json:"action"`
	Items  []badRowSelection `json:"items"`
	Reason string            `json:"reason"`
}

func badRowDigest(s string) bool {
	if len(s) != 64 {
		return false
	}
	for _, c := range s {
		if !(c >= '0' && c <= '9' || c >= 'a' && c <= 'f') {
			return false
		}
	}
	return true
}
func normalizeBadRows(action string, b *badRowBody) (OperatorScope, bool) {
	if !oneOf(action, "approve", "revoke", "refetch") || len(b.Items) == 0 || len(b.Items) > 20 {
		return OperatorScope{}, false
	}
	b.Reason = strings.TrimSpace(b.Reason)
	if b.Reason == "" || utf8.RuneCountInString(b.Reason) > 1000 {
		return OperatorScope{}, false
	}
	sort.Slice(b.Items, func(i, j int) bool { return b.Items[i].ID < b.Items[j].ID })
	items := make([]badRowSelection, 0, len(b.Items))
	for _, v := range b.Items {
		if !badRowDigest(v.ID) || !badRowDigest(v.RawRowSHA256) || v.Revision == 0 {
			return OperatorScope{}, false
		}
		if len(items) > 0 && items[len(items)-1].ID == v.ID {
			if items[len(items)-1] != v {
				return OperatorScope{}, false
			}
			continue
		}
		items = append(items, v)
	}
	b.Items = items
	canonical, _ := json.Marshal(badRowValues{action, items, b.Reason})
	return OperatorScope{RequestID: "badrow1:" + digestString(string(canonical))}, true
}

// Public list/summary contain no raw bodies, paths or approval principals.
// Full row/decision/history require the existing operator bearer.
func RegisterProviderBadRows(api fiber.Router, d *Deps) {
	var op *OperatorControl
	if d != nil {
		op = d.Operator
	}
	public := api.Group("/candles/provider-bad-rows")
	public.Get("", badRowRead(d, ""))
	public.Get("/summary", badRowRead(d, "summary"))
	public.Get("/:id", op.RequireOperator, badRowRead(d, "detail"))
	public.Get("/:id/history", op.RequireOperator, badRowRead(d, "history"))
	public.Get("/:id/neighbors", badRowRead(d, "neighbors"))
	ops := api.Group("/system/ops/provider-bad-rows", op.RequireOperator)
	for _, action := range []string{"approve", "revoke", "refetch"} {
		ops.Post("/"+action, mutateBadRows(d, action))
	}
	ops.Get("/refetch/:request_id", func(c *fiber.Ctx) error {
		if d == nil {
			return c.Status(fiber.StatusServiceUnavailable).JSON(fiber.Map{"error": fiber.Map{"code": "gateway_unavailable"}})
		}
		id := c.Params("request_id")
		if len(id) > 128 || !operatorSafePart.MatchString(id) {
			return c.SendStatus(fiber.StatusBadRequest)
		}
		status, doc := forwardBadRows(c.Context(), d.RustEngine, http.MethodGet, badRowPrefix+"/refetch/"+url.PathEscape(id), nil)
		return c.Status(status).JSON(doc)
	})
}
func badRowRead(d *Deps, kind string) fiber.Handler {
	return func(c *fiber.Ctx) error {
		if d == nil {
			return c.Status(fiber.StatusServiceUnavailable).JSON(fiber.Map{"error": fiber.Map{"code": "gateway_unavailable"}})
		}
		path := badRowPrefix
		switch kind {
		case "summary":
			path += "/summary"
		case "detail", "history", "neighbors":
			if !badRowDigest(c.Params("id")) {
				return c.SendStatus(fiber.StatusBadRequest)
			}
			path += "/" + c.Params("id")
			if kind != "detail" {
				path += "/" + kind
			}
		}
		allowed := map[string]bool{"market": true, "venue": true, "session": true, "symbol": true, "security_key": true, "period": true, "status": true, "violation_kind": true, "date_from": true, "date_to": true, "page": true, "page_size": true}
		values := url.Values{}
		valid := true
		c.Context().QueryArgs().VisitAll(func(k, v []byte) {
			key := string(k)
			if !allowed[key] || len(v) > 128 || values.Has(key) || !validBadRowFilter(key, string(v)) {
				valid = false
			}
			values.Add(key, string(v))
		})
		if !valid || (values.Get("market") == "kr" && values.Has("period") &&
			!oneOf(values.Get("period"), "D", "W", "M", "Y", "1m")) {
			return c.SendStatus(fiber.StatusBadRequest)
		}
		if q := values.Encode(); q != "" {
			path += "?" + q
		}
		status, doc := forwardBadRows(c.Context(), d.RustEngine, http.MethodGet, path, nil)
		return c.Status(status).JSON(doc)
	}
}

func validBadRowFilter(key, value string) bool {
	switch key {
	case "market":
		return oneOf(value, "kr", "us")
	case "status":
		return oneOf(value, "detected_unhandled", "approved_excluded", "resolved_by_provider")
	case "period":
		return oneOf(value, "D", "W", "M", "Y", "1m", "3m", "5m", "10m", "15m", "30m", "60m", "120m", "240m")
	case "security_key":
		// Core matches this against the stored `UsSecurityKey`; the key grammar
		// keeps its lower-case segments, so it is not uppercased.
		return usSecurityKeyPrefix.MatchString(value) && usSecurityKeyPattern.MatchString(value)
	case "date_from", "date_to":
		_, err := time.Parse("2006-01-02", value)
		return err == nil
	case "page", "page_size":
		n, err := strconv.Atoi(value)
		return err == nil && n > 0 && ((key == "page" && n <= 1000000) || (key == "page_size" && n <= 50))
	default:
		return value != "" && operatorSafePart.MatchString(value)
	}
}
func mutateBadRows(d *Deps, action string) fiber.Handler {
	return func(c *fiber.Ctx) error {
		if d == nil {
			return c.Status(fiber.StatusServiceUnavailable).JSON(fiber.Map{"error": fiber.Map{"code": "gateway_unavailable"}})
		}
		var body badRowBody
		dec := json.NewDecoder(bytes.NewReader(c.Body()))
		dec.DisallowUnknownFields()
		if err := dec.Decode(&body); err != nil {
			return operatorError(c, 400, "invalid_badrow_request", "validation", "invalid bad-row operation", false)
		}
		if err := dec.Decode(new(any)); err != io.EOF {
			return operatorError(c, 400, "invalid_badrow_request", "validation", "invalid bad-row operation", false)
		}
		expected, ok := normalizeBadRows(action, &body)
		scope, err := body.Scope.normalized()
		if !ok || err != nil || scope != expected {
			return operatorError(c, 400, "invalid_badrow_scope", "validation", "operation does not match confirmed rows", false)
		}
		binding := OperatorBinding{OperationClass: "provider_bad_row_" + action, Scope: scope, IdempotencyKey: body.IdempotencyKey}
		requestID, replay, ok := authorizeOperatorOperation(c, d, binding, body.ChallengeID)
		if !ok {
			return nil
		}
		if replay != nil {
			return writeOperatorReplay(c, replay)
		}
		payload := struct {
			Items           []badRowSelection `json:"items"`
			Reason          string            `json:"reason"`
			LedgerRequestID string            `json:"ledger_request_id"`
		}{body.Items, body.Reason, requestID}
		status, result := forwardBadRows(c.Context(), d.RustEngine, http.MethodPost, badRowPrefix+"/"+action, payload)
		resultClass := "upstream_failure"
		if status >= 200 && status < 300 {
			resultClass = "success"
		} else if status >= 400 && status < 500 {
			resultClass = "rejected"
		}
		if err := d.Operator.RecordLedgerResult(operatorPrincipalFrom(c), binding, body.ChallengeID, requestID, resultClass); err != nil {
			return operatorErrorWithRequest(c, 503, "ledger_result_failed", "storage", "operation result could not be durably recorded", true, requestID)
		}
		result["request_id"] = requestID
		return c.Status(status).JSON(result)
	}
}

func forwardBadRows(ctx context.Context, base, method, path string, payload any) (int, map[string]any) {
	failure := func() (int, map[string]any) {
		return http.StatusBadGateway, map[string]any{"error": map[string]any{"code": "badrow_upstream_unavailable", "resumable": true}}
	}
	if base == "" {
		return failure()
	}
	var body io.Reader
	if payload != nil {
		raw, err := json.Marshal(payload)
		if err != nil {
			return failure()
		}
		body = bytes.NewReader(raw)
	}
	timeout := badRowWriteTimeout
	if method == http.MethodGet {
		timeout = badRowGetTimeout
	}
	ctx, cancel := context.WithTimeout(ctx, timeout)
	defer cancel()
	req, err := http.NewRequestWithContext(ctx, method, strings.TrimRight(base, "/")+path, body)
	if err != nil {
		return failure()
	}
	if payload != nil {
		req.Header.Set("Content-Type", "application/json")
	}
	resp, err := http.DefaultClient.Do(req)
	if err != nil {
		return failure()
	}
	defer resp.Body.Close()
	const capBytes = 1 << 20
	raw, err := io.ReadAll(io.LimitReader(resp.Body, capBytes+1))
	if err != nil || len(raw) > capBytes {
		return failure()
	}
	var doc map[string]any
	if json.Unmarshal(raw, &doc) != nil || doc == nil {
		return failure()
	}
	return resp.StatusCode, doc
}
