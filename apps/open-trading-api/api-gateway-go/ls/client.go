package ls

import (
	"context"
	"encoding/json"
	"fmt"
	"net/http"
	"os"
	"path/filepath"
	"strings"
	"sync/atomic"
	"time"

	"github.com/fentanest/mytradingdesk/pkg/svckit/hmacauth"
	"github.com/fentanest/mytradingdesk/pkg/svckit/lsproto"
	"github.com/fentanest/mytradingdesk/pkg/svckit/netdial"
	"github.com/fentanest/mytradingdesk/pkg/svckit/retryutil"
	"github.com/koreainvestment/open-trading-api/api-gateway-go/config"
)

type Client struct {
	cfg               *config.Config
	coordinatorURL    string
	coordinatorHTTP   *http.Client
	coordinatorSecret []byte
	requestSequence   atomic.Uint64
}

// ResultIndeterminateError means the coordinator reported outcome_unknown for a
// request that crossed the HTTP send boundary. Callers must surface this state
// and must not turn it into an automatic retry. (P1: the gateway sends no LS
// order TRs; the order-only no-retry branches were removed.)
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
	secret, _ := hmacauth.LoadSecretFile(secretPath)
	return &Client{
		cfg:               cfg,
		coordinatorURL:    strings.TrimRight(strings.TrimSpace(os.Getenv("LS_COORDINATOR_URL")), "/"),
		coordinatorHTTP:   &http.Client{Timeout: 5 * time.Minute, Transport: netdial.IPv4Transport()},
		coordinatorSecret: secret,
	}
}

func normalizeProfile(profile string) string {
	if strings.EqualFold(strings.TrimSpace(profile), "prod") {
		return "prod"
	}
	return ""
}

// QueryAvailable checks the coordinator transport used for market-data reads.
// Order/account callers must keep using Available, including its account guard.
func (c *Client) QueryAvailable(profile string) bool {
	return c != nil && normalizeProfile(profile) == "prod" &&
		c.coordinatorURL != "" && len(c.coordinatorSecret) >= hmacauth.MinSecretLength && c.coordinatorHTTP != nil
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

func lsRetryDelay(attempt int) time.Duration {
	exponent := min(max(attempt-1, 0), 5)
	base := min(250*time.Millisecond*time.Duration(1<<exponent), 5*time.Second)
	jitterPercent := 90 + (attempt*17)%21
	return base * time.Duration(jitterPercent) / 100
}

func waitLSRetry(ctx context.Context, attempt int) error {
	return retryutil.SleepContext(ctx, lsRetryDelay(attempt))
}

// lsResponseCodeOK는 LS가 성공/조회완료로 쓰는 rsp_cd를 판별한다.
// P1: 주문 접수(00040)·취소 완료(00156) 코드는 주문 TR 제거와 함께 뺐다 —
// 조회 TR만 보내므로 그 코드가 오면 성공으로 보지 않는다.
func lsResponseCodeOK(code string) bool {
	return lsproto.SuccessResponseCode(code)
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
