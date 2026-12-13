package handlers

import (
	"bytes"
	"context"
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"errors"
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
	Warnings   []string            `json:"warnings,omitempty"`
}
type strategyWtsIssue struct {
	Code    string `json:"code"`
	Path    string `json:"path"`
	Message string `json:"message"`
}

// Pre-check of what the WTS watch bot would refuse; computed by the Rust document check.
type strategyWtsCompatibility struct {
	Status          string             `json:"status"`
	SignalTimeframe string             `json:"signal_timeframe"`
	Blockers        []strategyWtsIssue `json:"blockers"`
	Warnings        []strategyWtsIssue `json:"warnings"`
}
type strategyCheckResult struct {
	Document         *strategyDocumentCheck    `json:"document,omitempty"`
	Execution        *strategyExecutionCheck   `json:"execution,omitempty"`
	WtsCompatibility *strategyWtsCompatibility `json:"wts_compatibility,omitempty"`
	SourceHash       string                    `json:"source_hash"`
	ContextHash      string                    `json:"context_hash"`
}

type strategyCheckFailure struct {
	kind   string
	status int
	cause  error
}

func (e *strategyCheckFailure) Error() string {
	return fmt.Sprintf("strategy checker %s (HTTP %d): %v", e.kind, e.status, e.cause)
}
func (e *strategyCheckFailure) Unwrap() error { return e.cause }
func unavailableStrategyCheck(err error) *strategyCheckError {
	message := "검사에 연결하지 못했습니다. 잠시 후 다시 시도해 주세요."
	var failure *strategyCheckFailure
	if errors.As(err, &failure) {
		switch failure.kind {
		case "configuration":
			message = "실행 조건 검사 서비스 주소가 올바르게 설정되지 않았습니다. 운영 설정을 확인해 주세요."
		case "transport":
			message = "실행 조건 검사 서버에 연결하지 못했습니다. 잠시 후 다시 시도해 주세요."
		case "http":
			message = fmt.Sprintf("실행 조건 검사 서버가 HTTP %d를 반환했습니다. 서버 상태를 확인해 주세요.", failure.status)
		case "response":
			message = "실행 조건 검사 응답 형식을 확인하지 못했습니다. 서버 상태를 확인해 주세요."
		}
	}
	return &strategyCheckError{Code: "CHECK_UNAVAILABLE", Path: "", Message: message}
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
		return strategyCheckResult{}, &strategyCheckFailure{kind: "configuration"}
	}
	payload, err := json.Marshal(fiber.Map{"yaml": source, "validation_mode": mode, "context": input})
	if err != nil {
		return strategyCheckResult{}, &strategyCheckFailure{kind: "configuration", cause: err}
	}
	ctx, cancel := context.WithTimeout(context.Background(), 10*time.Second)
	defer cancel()
	req, err := http.NewRequestWithContext(ctx, http.MethodPost, strings.TrimRight(upstream, "/")+"/api/strategy/check", bytes.NewReader(payload))
	if err != nil {
		return strategyCheckResult{}, &strategyCheckFailure{kind: "configuration", cause: err}
	}
	req.Header.Set("Content-Type", "application/json")
	resp, err := http.DefaultClient.Do(req)
	if err != nil {
		return strategyCheckResult{}, &strategyCheckFailure{kind: "transport", cause: err}
	}
	defer resp.Body.Close()
	if resp.StatusCode != http.StatusOK {
		return strategyCheckResult{}, &strategyCheckFailure{kind: "http", status: resp.StatusCode}
	}
	var result strategyCheckResult
	if err := json.NewDecoder(io.LimitReader(resp.Body, 1<<20)).Decode(&result); err != nil {
		return result, &strategyCheckFailure{kind: "response", cause: err}
	}
	if result.Document == nil || (!result.Document.Valid && result.Document.FirstError == nil) {
		return result, &strategyCheckFailure{kind: "response", cause: fmt.Errorf("incomplete document check")}
	}
	if mode == "execution" && result.Document.Valid {
		if result.Execution == nil {
			return result, &strategyCheckFailure{kind: "response", cause: fmt.Errorf("missing support check")}
		}
		switch result.Execution.Status {
		case "supported", "unsupported", "needs_context":
		default:
			return result, &strategyCheckFailure{kind: "response", cause: fmt.Errorf("invalid support status")}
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
	wts := result.WtsCompatibility
	if err == nil && result.Document.Valid && mode == "execution" {
		result, err = checkStrategy(d, source, mode, target, input)
	}
	if err != nil {
		result = strategyCheckResult{Document: document, Execution: &strategyExecutionCheck{Target: target, Status: "unavailable", FirstError: unavailableStrategyCheck(err)}}
	}
	// The execution call may be served by LEAN, which has no WTS rules: keep the Rust document call's verdict.
	if wts != nil {
		result.WtsCompatibility = wts
	}
	result.SourceHash = strategySHA(source)
	result.ContextHash = strategySHA(rawContext)
	errors := []string{}
	if result.Document != nil && result.Document.FirstError != nil {
		errors = append(errors, result.Document.FirstError.Message)
	}
	valid := result.Document != nil && result.Document.Valid
	return c.JSON(fiber.Map{"success": err == nil && valid, "data": fiber.Map{"valid": valid, "errors": errors, "warnings": []string{}, "document": result.Document, "execution": result.Execution, "wts_compatibility": result.WtsCompatibility, "source_hash": result.SourceHash, "context_hash": result.ContextHash}})
}
