package handlers

import (
	"encoding/json"
	"github.com/gofiber/fiber/v2"
)

// Uses the exact run router and strict checker, without a job or candle fetch.
func backtestCheckHandler(d *Deps) fiber.Handler {
	return func(c *fiber.Ctx) error {
		var input map[string]any
		if json.Unmarshal(c.Body(), &input) != nil || input == nil {
			return errJSON(c, 400, "실행 조건을 확인해 주세요.")
		}
		target := "lean"
		if backtestUsesStageRuntime(c.Body(), d) {
			target = "rust"
		}
		source, _ := input["yaml_content"].(string)
		if source == "" {
			id, _ := input["strategy_id"].(string)
			source, _ = readStrategyFile(d.DataRoot, id)
		}
		if source == "" {
			return errJSON(c, 400, "전략 내용을 불러오지 못했습니다.")
		}
		context := make(map[string]any, len(input)+1)
		for key, value := range input {
			context[key] = value
		}
		context["params"] = map[string]any{}
		if params, ok := input["param_overrides"].(map[string]any); ok {
			context["params"] = params
		}
		result, err := checkStrategy(d, source, "document", "rust", context)
		document := result.Document
		if err == nil && document.Valid {
			result, err = checkStrategy(d, source, "execution", target, context)
		}
		if err != nil {
			result = strategyCheckResult{Document: document, Execution: &strategyExecutionCheck{Target: target, Status: "unavailable", FirstError: unavailableStrategyCheck(err)}}
		}
		result.SourceHash = strategySHA(source)
		result.ContextHash = strategySHA(string(c.Body()))
		return c.JSON(fiber.Map{"data": result})
	}
}
