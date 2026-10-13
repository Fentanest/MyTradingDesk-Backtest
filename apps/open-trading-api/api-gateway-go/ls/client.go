package ls

import (
	"bytes"
	"context"
	"encoding/json"
	"fmt"
	"net/http"
	"os"
	"path/filepath"
	"strings"
	"sync/atomic"
	"time"

	"github.com/koreainvestment/open-trading-api/api-gateway-go/config"
)

type Client struct {
	cfg               *config.Config
	coordinatorURL    string
	coordinatorHTTP   *http.Client
	coordinatorSecret []byte
	requestSequence   atomic.Uint64
}

type NonSecretAccountIdentity struct {
	Present            bool   `json:"present"`
	Length             int    `json:"length"`
	Suffix4            string `json:"suffix4,omitempty"`
	RedactedCharacters int    `json:"redacted_characters"`
}

// AccountIdentity exposes only a suffix for scheduled credential-binding
// diagnostics. Short account identifiers are fully redacted rather than leaked.
func (c *Client) AccountIdentity(profile string) NonSecretAccountIdentity {
	identity := NonSecretAccountIdentity{}
	if c == nil || c.cfg == nil {
		return identity
	}
	account, _, err := c.cfg.LSAccountFor(profile)
	if err != nil {
		return identity
	}
	identity.Present = account != ""
	identity.Length = len(account)
	identity.RedactedCharacters = len(account)
	if len(account) > 4 {
		identity.Suffix4 = account[len(account)-4:]
		identity.RedactedCharacters -= 4
	}
	return identity
}

// ResultIndeterminateError means an order/amend/cancel request crossed the
// HTTP send boundary, but no authoritative broker result came back. Callers
// must surface this state and must not turn it into an automatic retry.
type ResultIndeterminateError struct {
	TR             string
	Result         string
	UpstreamStatus string
	Cause          error
}

func (e *ResultIndeterminateError) Error() string {
	return fmt.Sprintf("LS %s result is indeterminate after send (%s)", e.TR, e.Result)
}

func (e *ResultIndeterminateError) Unwrap() error { return e.Cause }

func NewClient(cfg *config.Config) *Client {
	secretPath := strings.TrimSpace(os.Getenv("LS_COORDINATOR_AUTH_SECRET_FILE"))
	if secretPath == "" {
		secretPath = filepath.Join("/run/secrets", "ls_coordinator_api_gateway")
	}
	secret, _ := os.ReadFile(secretPath)
	return &Client{
		cfg:               cfg,
		coordinatorURL:    strings.TrimRight(strings.TrimSpace(os.Getenv("LS_COORDINATOR_URL")), "/"),
		coordinatorHTTP:   &http.Client{Timeout: 5 * time.Minute},
		coordinatorSecret: bytes.TrimSpace(secret),
	}
}

func normalizeProfile(profile string) string {
	if strings.EqualFold(strings.TrimSpace(profile), "prod") {
		return "prod"
	}
	return ""
}

func (c *Client) Available(profile string) bool {
	if c == nil || c.cfg == nil {
		return false
	}
	if normalizeProfile(profile) != "prod" {
		return false
	}
	if c.coordinatorURL == "" || len(c.coordinatorSecret) < 32 {
		return false
	}
	_, _, err := c.cfg.LSAccountFor(profile)
	return err == nil
}

// QueryAvailable checks the coordinator transport used for market-data reads.
// Order/account callers must keep using Available, including its account guard.
func (c *Client) QueryAvailable(profile string) bool {
	return c != nil && normalizeProfile(profile) == "prod" &&
		c.coordinatorURL != "" && len(c.coordinatorSecret) >= 32 && c.coordinatorHTTP != nil
}

// Reconnect forces a brand-new OAuth token for the profile, discarding any cached
// one. Used by the daily pre-open broker reconnect.
func (c *Client) Reconnect(ctx context.Context, profile string) error {
	_ = ctx // OAuth lifetime is owned by the central egress, not this caller.
	if c == nil || c.cfg == nil {
		return fmt.Errorf("config not loaded")
	}
	if !c.Available(profile) {
		return fmt.Errorf("LS central egress is unavailable")
	}
	return nil
}

func (c *Client) Call(
	ctx context.Context,
	profile string,
	resourceURL string,
	trCD string,
	body map[string]any,
) ([]byte, map[string]any, error) {
	return c.call(ctx, profile, resourceURL, trCD, body, "")
}

func (c *Client) CallWithContinuation(
	ctx context.Context,
	profile string,
	resourceURL string,
	trCD string,
	body map[string]any,
	continuationKey string,
) ([]byte, map[string]any, error) {
	return c.call(ctx, profile, resourceURL, trCD, body, continuationKey)
}

func (c *Client) call(
	ctx context.Context,
	profile string,
	resourceURL string,
	trCD string,
	body map[string]any,
	continuationKey string,
) ([]byte, map[string]any, error) {
	_ = resourceURL // The coordinator's TR allowlist owns the broker path.
	result, err := c.executeV2(ctx, profile, trCD, laneForTR(trCD), continuationKey, continuationKey, body)
	if err != nil {
		return nil, nil, err
	}
	payload := []byte(result.Payload)
	if result.Status < 200 || result.Status >= 300 {
		return payload, nil, fmt.Errorf("ls request failed: status=%d result=%s", result.Status, result.Result)
	}
	var parsed map[string]any
	if err := json.Unmarshal(payload, &parsed); err != nil || parsed == nil {
		if err == nil {
			err = fmt.Errorf("top-level JSON value is not an object")
		}
		return payload, nil, fmt.Errorf("ls response decode failed: %w", err)
	}
	// Keep the broker payload intact while exposing coordinator latency separately.
	// UI/API consumers can therefore distinguish queue pressure from LS response time.
	parsed["_ls_transport"] = map[string]any{
		"http_status":    result.Status,
		"queue_wait_ms":  result.QueueWaitMS,
		"broker_wait_ms": result.BrokerWaitMS,
		"attempts":       result.Attempts,
		"result":         result.Result,
		"tr_cont":        result.Headers["tr_cont"],
		"tr_cont_key":    result.Headers["tr_cont_key"],
	}
	// LS는 조회 성공을 "00000" 외에 "00136"(조회가 완료되었습니다)으로도 응답한다.
	if err := validateLSBusinessResponse(parsed, trCD); err != nil {
		return payload, parsed, err
	}
	return payload, parsed, nil
}

func validateLSBusinessResponse(parsed map[string]any, trCD string) error {
	code := strings.TrimSpace(looseString(parsed["rsp_cd"]))
	if code == "" {
		return fmt.Errorf("ls response schema: rsp_cd is missing")
	}
	if code == "IGW40011" {
		return nil
	}
	if !lsResponseCodeOK(code) {
		msg := looseString(parsed["rsp_msg"])
		if msg == "" {
			msg = looseString(parsed["message"])
		}
		return fmt.Errorf("ls api error: %s %s", code, msg)
	}
	if !hasLSOutBlock(parsed, trCD) {
		return fmt.Errorf("ls response schema: expected %s OutBlock is missing", trCD)
	}
	return nil
}

func hasLSOutBlock(parsed map[string]any, tr string) bool {
	prefix := strings.ToLower(strings.TrimSpace(tr)) + "outblock"
	for key := range parsed {
		if strings.HasPrefix(strings.ToLower(strings.TrimSpace(key)), prefix) {
			return true
		}
	}
	return false
}

func isLSOrderTR(tr string) bool {
	switch strings.ToUpper(strings.TrimSpace(tr)) {
	case "CSPAT00601", "CSPAT00701", "CSPAT00801", "COSAT00301", "COSAT00311":
		return true
	default:
		return false
	}
}

func lsRetryDelay(attempt int) time.Duration {
	exponent := min(max(attempt-1, 0), 5)
	base := min(250*time.Millisecond*time.Duration(1<<exponent), 5*time.Second)
	jitterPercent := 90 + (attempt*17)%21
	return base * time.Duration(jitterPercent) / 100
}

func waitLSRetry(ctx context.Context, attempt int) error {
	timer := time.NewTimer(lsRetryDelay(attempt))
	defer timer.Stop()
	select {
	case <-timer.C:
		return nil
	case <-ctx.Done():
		return ctx.Err()
	}
}

// lsResponseCodeOK는 LS가 성공/조회완료로 쓰는 rsp_cd를 판별한다.
// 주문 원문 명세의 국내 접수 완료(00040)와 취소 완료(00156)를 조회 완료
// 코드와 분리하지 않으면 브로커가 접수한 주문을 실패로 오인하게 된다.
func lsResponseCodeOK(code string) bool {
	switch code {
	case "00000", "00001", "00040", "00136", "00156":
		return true
	}
	return false
}

func looseString(value any) string {
	switch typed := value.(type) {
	case string:
		return strings.TrimSpace(typed)
	case fmt.Stringer:
		return strings.TrimSpace(typed.String())
	case float64:
		return fmt.Sprintf("%.0f", typed)
	case int:
		return fmt.Sprintf("%d", typed)
	case int64:
		return fmt.Sprintf("%d", typed)
	default:
		return ""
	}
}
