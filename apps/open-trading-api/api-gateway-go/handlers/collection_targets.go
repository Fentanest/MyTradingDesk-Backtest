package handlers

// 수집 대상(국장·미장) 중계 — PLAN-v0.3 §3.1(C1). 저장소의 유일한 기록자는
// core-engine 이고, 이 파일은 조회 중계와 변경의 운영자 인증·챌린지·원장만 맡는다.
// 새 운영자 작업 등급과 라우트를 이 파일에 모아 공유 파일(operator_security.go·
// main.go) 변경을 한 줄씩으로 줄인다.
//
// - GET    /api/collection-targets/{kr|us}                 조회(인증 없음, 읽기 전용)
// - GET    /api/collection-targets/{kr|us}/progress        종목별 진행(C2, 인증 없음)
// - PUT    /api/collection-targets/{kr|us}/mode            {mode:"all"|"list"}
// - POST   /api/collection-targets/{kr|us}/symbols         {codes:[...]}
// - DELETE /api/collection-targets/{kr|us}/symbols/{code}  빼기
//
// 변경 본문은 운영자 공통 형식(scope·idempotency_key·challenge_id)에 위 값을 더한다.
// 범위는 값까지 묶는다(C2 — 같은 챌린지로 다른 값을 보낼 수 없게):
//   - mode = {request_id:"targets1:" + sha256hex("collection_targets_mode|<market>|<mode>")}
//   - 추가 = {request_id:"targets1:" + sha256hex("collection_targets_add|<market>|<CODE1>,<CODE2>,...")}
//     (각 코드는 앞뒤 공백 제거·대문자, 보낸 순서 그대로; 코드에는 쉼표가 올 수 없다)
//   - 빼기 = {symbol:"<MARKET>:<CODE>"}

import (
	"bytes"
	"context"
	"encoding/json"
	"io"
	"net/http"
	"net/url"
	"strings"
	"time"

	"github.com/gofiber/fiber/v2"
)

const (
	candleTrashDeleteClass       = "candle_trash_delete"
	candleTrashRestoreClass      = "candle_trash_restore"
	collectionTargetsModeClass   = "collection_targets_mode"
	collectionTargetsAddClass    = "collection_targets_add"
	collectionTargetsRemoveClass = "collection_targets_remove"
)

// collectionTargetOperationClass is consulted by validOperatorOperationClass.
func collectionTargetOperationClass(value string) bool {
	return oneOf(value, collectionTargetsModeClass, collectionTargetsAddClass, collectionTargetsRemoveClass, candleTrashDeleteClass, candleTrashRestoreClass)
}

type collectionTargetsBody struct {
	Scope          OperatorScope `json:"scope"`
	IdempotencyKey string        `json:"idempotency_key"`
	ChallengeID    string        `json:"challenge_id"`
	Mode           string        `json:"mode,omitempty"`
	Codes          []string      `json:"codes,omitempty"`
}

func RegisterCollectionTargets(g fiber.Router, d *Deps) {
	var control *OperatorControl
	if d != nil {
		control = d.Operator
	}
	g.Get("/:market", func(c *fiber.Ctx) error {
		market, ok := collectionTargetsMarket(c)
		if !ok {
			return nil
		}
		return proxyToRust(c, d, fiber.MethodGet, "/api/collection-targets/"+market)
	})
	g.Get("/:market/progress", func(c *fiber.Ctx) error {
		market, ok := collectionTargetsMarket(c)
		if !ok {
			return nil
		}
		return proxyToRust(c, d, fiber.MethodGet, "/api/collection-targets/"+market+"/progress")
	})
	g.Get("/:market/data", func(c *fiber.Ctx) error {
		market, ok := collectionTargetsMarket(c)
		if !ok {
			return nil
		}
		return proxyToRust(c, d, fiber.MethodGet, "/api/candle-data/"+market)
	})
	g.Get("/:market/trash", func(c *fiber.Ctx) error {
		market, ok := collectionTargetsMarket(c)
		if !ok {
			return nil
		}
		return proxyToRust(c, d, fiber.MethodGet, "/api/candle-trash/"+market)
	})
	g.Post("/:market/trash", control.RequireOperator, mutateCollectionTargets(d, candleTrashDeleteClass))
	g.Post("/:market/trash/restore", control.RequireOperator, mutateCollectionTargets(d, candleTrashRestoreClass))
	g.Put("/:market/mode", control.RequireOperator, mutateCollectionTargets(d, collectionTargetsModeClass))
	g.Post("/:market/symbols", control.RequireOperator, mutateCollectionTargets(d, collectionTargetsAddClass))
	g.Delete("/:market/symbols/:code", control.RequireOperator, mutateCollectionTargets(d, collectionTargetsRemoveClass))
}

func collectionTargetsMarket(c *fiber.Ctx) (string, bool) {
	market := strings.ToLower(strings.TrimSpace(c.Params("market")))
	if market != "kr" && market != "us" {
		_ = operatorError(c, fiber.StatusNotFound, "unknown_market", "validation", "market must be kr or us", false)
		return "", false
	}
	return market, true
}

// collectionTargetsValueScope binds a mode/add challenge to the exact values.
func collectionTargetsValueScope(operationClass, market, value string) OperatorScope {
	return OperatorScope{RequestID: "targets1:" + digestString(operationClass+"|"+market+"|"+value)}
}

func mutateCollectionTargets(d *Deps, operationClass string) fiber.Handler {
	return func(c *fiber.Ctx) error {
		market, ok := collectionTargetsMarket(c)
		if !ok {
			return nil
		}
		var body collectionTargetsBody
		if err := c.BodyParser(&body); err != nil {
			return operatorError(c, fiber.StatusBadRequest, "invalid_targets_request", "validation", "collection targets request is invalid", false)
		}
		var expected OperatorScope
		path := "/api/collection-targets/" + market
		var upstream any
		switch operationClass {
		case collectionTargetsModeClass:
			mode := strings.ToLower(strings.TrimSpace(body.Mode))
			if mode != "all" && mode != "list" {
				return operatorError(c, fiber.StatusBadRequest, "invalid_targets_mode", "validation", "mode must be all or list", false)
			}
			expected = collectionTargetsValueScope(operationClass, market, mode)
			path += "/mode"
			upstream = fiber.Map{"mode": mode}
		case collectionTargetsAddClass, candleTrashDeleteClass, candleTrashRestoreClass:
			if len(body.Codes) == 0 {
				return operatorError(c, fiber.StatusBadRequest, "invalid_targets_codes", "validation", "codes must not be empty", false)
			}
			codes := make([]string, 0, len(body.Codes))
			for _, raw := range body.Codes {
				code := strings.ToUpper(strings.TrimSpace(raw))
				if code == "" || len(code) > 16 || !operatorSafePart.MatchString(code) {
					return operatorError(c, fiber.StatusBadRequest, "invalid_targets_codes", "validation", "symbol code is invalid", false)
				}
				codes = append(codes, code)
			}
			expected = collectionTargetsValueScope(operationClass, market, strings.Join(codes, ","))
			path += "/symbols"
			if operationClass == candleTrashDeleteClass || operationClass == candleTrashRestoreClass {
				path = "/api/candle-trash/" + market
				if operationClass == candleTrashRestoreClass {
					path += "/restore"
				}
			}
			upstream = fiber.Map{"codes": codes}
		default:
			code := strings.ToUpper(strings.TrimSpace(c.Params("code")))
			if code == "" || len(code) > 16 || !operatorSafePart.MatchString(code) {
				return operatorError(c, fiber.StatusBadRequest, "invalid_targets_code", "validation", "symbol code is invalid", false)
			}
			expected = OperatorScope{Symbol: strings.ToUpper(market) + ":" + code}
			path += "/symbols/" + url.PathEscape(code)
		}
		scope, err := body.Scope.normalized()
		if err != nil || scope != expected {
			return operatorError(c, fiber.StatusBadRequest, "invalid_targets_scope", "validation", "collection targets scope does not match the request", false)
		}
		binding := OperatorBinding{OperationClass: operationClass, Scope: scope, IdempotencyKey: body.IdempotencyKey}
		requestID, replay, ok := authorizeOperatorOperation(c, d, binding, body.ChallengeID)
		if !ok {
			return nil
		}
		if replay != nil {
			return writeOperatorReplay(c, replay)
		}
		status, result := forwardCollectionTargets(c.Context(), d.RustEngine, collectionTargetsMethod(operationClass), path, upstream)
		resultClass := "upstream_failure"
		if status >= 200 && status < 300 {
			resultClass = "success"
		} else if status >= 400 && status < 500 {
			resultClass = "rejected"
		}
		if err := d.Operator.RecordLedgerResult(operatorPrincipalFrom(c), binding, body.ChallengeID, requestID, resultClass); err != nil {
			return operatorErrorWithRequest(c, fiber.StatusServiceUnavailable, "ledger_result_failed", "storage", "collection targets result could not be durably recorded", true, requestID)
		}
		result["request_id"] = requestID
		return c.Status(status).JSON(result)
	}
}

func collectionTargetsMethod(operationClass string) string {
	switch operationClass {
	case collectionTargetsModeClass:
		return http.MethodPut
	case collectionTargetsAddClass, candleTrashDeleteClass, candleTrashRestoreClass:
		return http.MethodPost
	default:
		return http.MethodDelete
	}
}

// forwardCollectionTargets keeps core's status and JSON body (core stays the
// sole writer and the source of rejection reasons).
func forwardCollectionTargets(ctx context.Context, base, method, path string, payload any) (int, map[string]any) {
	failure := func(message string) (int, map[string]any) {
		return fiber.StatusBadGateway, map[string]any{"status": "error", "message": message}
	}
	if base == "" {
		return failure("upstream not configured")
	}
	var reader io.Reader
	if payload != nil {
		raw, err := json.Marshal(payload)
		if err != nil {
			return failure(err.Error())
		}
		reader = bytes.NewReader(raw)
	}
	ctx, cancel := context.WithTimeout(ctx, 30*time.Second)
	defer cancel()
	req, err := http.NewRequestWithContext(ctx, method, strings.TrimRight(base, "/")+path, reader)
	if err != nil {
		return failure(err.Error())
	}
	if payload != nil {
		req.Header.Set(fiber.HeaderContentType, fiber.MIMEApplicationJSON)
	}
	resp, err := http.DefaultClient.Do(req)
	if err != nil {
		return failure(err.Error())
	}
	defer resp.Body.Close()
	var doc map[string]any
	if err := json.NewDecoder(resp.Body).Decode(&doc); err != nil || doc == nil {
		return failure("invalid collection targets response")
	}
	return resp.StatusCode, doc
}
