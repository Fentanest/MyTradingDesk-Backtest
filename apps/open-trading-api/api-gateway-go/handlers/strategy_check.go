package handlers

import (
	"bytes"
	"context"
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"fmt"
	"io"
	"net/http"
	"strings"
	"time"

	"github.com/gofiber/fiber/v2"
)

type strategyCheckError struct {
	Code    string `json:"code"`
	Path    string `json:"path"`
	Message string `json:"message"`
}
type strategyDocumentCheck struct {
	Valid      bool                `json:"valid"`
	FirstError *strategyCheckError `json:"first_error,omitempty"`
}
type strategyExecutionCheck struct {
	Target     string              `json:"target"`
	Status     string              `json:"status"`
	FirstError *strategyCheckError `json:"first_error,omitempty"`
}
type strategyCheckResult struct {
	Document    *strategyDocumentCheck  `json:"document,omitempty"`
	Execution   *strategyExecutionCheck `json:"execution,omitempty"`
	SourceHash  string                  `json:"source_hash"`
	ContextHash string                  `json:"context_hash"`
}

func strategySHA(content string) string {
	sum := sha256.Sum256([]byte(content))
	return hex.EncodeToString(sum[:])
}

// Only execution services own document/support rules. This RPC never submits a job.
func checkStrategy(d *Deps, source, mode, target string, input map[string]any) (strategyCheckResult, error) {
	upstream := d.RustEngine
	if target == "lean" {
		upstream = d.LeanBacktest
	}
	if upstream == "" {
		return strategyCheckResult{}, fmt.Errorf("checker not configured")
	}
	payload, err := json.Marshal(fiber.Map{"yaml": source, "validation_mode": mode, "context": input})
	if err != nil {
		return strategyCheckResult{}, err
	}
	ctx, cancel := context.WithTimeout(context.Background(), 10*time.Second)
	defer cancel()
	req, err := http.NewRequestWithContext(ctx, http.MethodPost, strings.TrimRight(upstream, "/")+"/api/strategy/check", bytes.NewReader(payload))
	if err != nil {
		return strategyCheckResult{}, err
	}
	req.Header.Set("Content-Type", "application/json")
	resp, err := http.DefaultClient.Do(req)
	if err != nil {
		return strategyCheckResult{}, err
	}
	defer resp.Body.Close()
	if resp.StatusCode != http.StatusOK {
		return strategyCheckResult{}, fmt.Errorf("checker HTTP %d", resp.StatusCode)
	}
	var result strategyCheckResult
	if err := json.NewDecoder(io.LimitReader(resp.Body, 1<<20)).Decode(&result); err != nil {
		return result, err
	}
	if result.Document == nil || (!result.Document.Valid && result.Document.FirstError == nil) {
		return result, fmt.Errorf("incomplete document check")
	}
	if mode == "execution" && result.Document.Valid {
		if result.Execution == nil {
			return result, fmt.Errorf("missing support check")
		}
		switch result.Execution.Status {
		case "supported", "unsupported", "needs_context":
		default:
			return result, fmt.Errorf("invalid support status")
		}
	}
	return result, nil
}

func explicitStrategyCheck(c *fiber.Ctx, d *Deps, source, mode string) error {
	target := c.FormValue("target", "rust")
	if (mode != "document" && mode != "execution") || (target != "rust" && target != "lean") {
		return errJSON(c, 400, "검사 대상을 다시 선택해 주세요.")
	}
	rawContext := c.FormValue("context", "{}")
	var input map[string]any
	if err := json.Unmarshal([]byte(rawContext), &input); err != nil || input == nil {
		return errJSON(c, 400, "실행 조건을 확인해 주세요.")
	}
	// All saved documents use the Rust strict document boundary; target-specific
	// checks run only after it accepts these exact bytes.
	result, err := checkStrategy(d, source, "document", "rust", input)
	document := result.Document
	if err == nil && result.Document.Valid && mode == "execution" {
		result, err = checkStrategy(d, source, mode, target, input)
	}
	if err != nil {
		result = strategyCheckResult{Document: document, Execution: &strategyExecutionCheck{Target: target, Status: "unavailable", FirstError: &strategyCheckError{Code: "CHECK_UNAVAILABLE", Path: "", Message: "검사에 연결하지 못했습니다. 잠시 후 다시 시도해 주세요."}}}
	}
	result.SourceHash = strategySHA(source)
	result.ContextHash = strategySHA(rawContext)
	errors := []string{}
	if result.Document != nil && result.Document.FirstError != nil {
		errors = append(errors, result.Document.FirstError.Message)
	}
	valid := result.Document != nil && result.Document.Valid
	return c.JSON(fiber.Map{"success": err == nil && valid, "data": fiber.Map{"valid": valid, "errors": errors, "warnings": []string{}, "document": result.Document, "execution": result.Execution, "source_hash": result.SourceHash, "context_hash": result.ContextHash}})
}
