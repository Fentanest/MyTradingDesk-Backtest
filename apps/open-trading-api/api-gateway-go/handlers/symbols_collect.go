package handlers

// U29: route ownership stays here, including bearer and scope-bound challenge.
// KIS public master downloads need no broker key; only the core writes catalogs.
import (
	"bytes"
	"context"
	"encoding/json"
	"net/http"
	"strings"
	"time"

	"github.com/gofiber/fiber/v2"
)

func RegisterSymbolMasterCollections(api fiber.Router, d *Deps) {
	var control *OperatorControl
	if d != nil {
		control = d.Operator
	}
	api.Post("/symbols/collect", control.RequireOperator, collectSymbolMaster(d, "kr", "/api/symbols/collect"))
	api.Post("/us-symbols/collect", control.RequireOperator, collectSymbolMaster(d, "us", "/api/us-symbols/collect"))
}

func collectSymbolMaster(d *Deps, market, path string) fiber.Handler {
	return func(c *fiber.Ctx) error {
		var body operatorActionBody
		if err := c.BodyParser(&body); err != nil || body.Scope != (OperatorScope{Asset: "equity_" + market}) {
			return operatorError(c, fiber.StatusBadRequest, "invalid_master_request", "validation", "master collection requires its equity asset scope", false)
		}
		binding := OperatorBinding{OperationClass: "symbols_collect_" + market, Scope: body.Scope, IdempotencyKey: body.IdempotencyKey}
		requestID, replay, ok := authorizeOperatorOperation(c, d, binding, body.ChallengeID)
		if !ok {
			return nil
		}
		if replay != nil {
			return writeOperatorReplay(c, replay)
		}
		status, result := forwardSymbolMaster(c.Context(), d.RustEngine, path, market)
		resultClass := "upstream_failure"
		if result["success"] == true {
			resultClass = "success"
		}
		if err := d.Operator.RecordLedgerResult(operatorPrincipalFrom(c), binding, body.ChallengeID, requestID, resultClass); err != nil {
			return operatorErrorWithRequest(c, fiber.StatusServiceUnavailable, "ledger_result_failed", "storage", "master result could not be durably recorded", true, requestID)
		}
		result["request_id"] = requestID
		return c.Status(status).JSON(result)
	}
}

// Preserve symbols.go's success/counts/errors envelope for both master actions.
func forwardSymbolMaster(ctx context.Context, base, path, market string) (int, fiber.Map) {
	failure := func(status int, message string) (int, fiber.Map) {
		return status, fiber.Map{"success": false, "total_count": 0, "errors": []string{message}, "message": message, "checked_at": time.Now().UTC().Format(time.RFC3339)}
	}
	if base == "" {
		return failure(fiber.StatusBadGateway, "upstream not configured")
	}
	ctx, cancel := context.WithTimeout(ctx, 90*time.Second)
	defer cancel()
	req, err := http.NewRequestWithContext(ctx, fiber.MethodPost, strings.TrimRight(base, "/")+path, bytes.NewReader([]byte("{}")))
	if err != nil {
		return failure(fiber.StatusBadGateway, err.Error())
	}
	req.Header.Set(fiber.HeaderContentType, fiber.MIMEApplicationJSON)
	resp, err := http.DefaultClient.Do(req)
	if err != nil {
		return failure(fiber.StatusBadGateway, err.Error())
	}
	defer resp.Body.Close()
	var doc map[string]any
	if err := json.NewDecoder(resp.Body).Decode(&doc); err != nil {
		return failure(fiber.StatusBadGateway, "invalid master collection response")
	}
	if resp.StatusCode >= fiber.StatusBadRequest || (doc["status"] != "success" && doc["status"] != "not_modified") {
		message := asString(doc["message"])
		if message == "" {
			message = "master collection failed"
		}
		return failure(fiber.StatusBadGateway, message)
	}
	result := fiber.Map{"success": true, "updated_at": doc["synced_at"], "errors": []string{}}
	if market == "kr" {
		result["total_count"] = doc["count"]
		result["kospi_count"] = doc["kospi_count"]
		result["kosdaq_count"] = doc["kosdaq_count"]
	} else if counts, ok := doc["counts"].(map[string]any); ok {
		result["total_count"] = counts["total"]
	}
	return fiber.StatusOK, result
}
