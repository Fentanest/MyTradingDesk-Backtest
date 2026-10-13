package handlers

import (
	"fmt"
	"regexp"
	"strings"

	"github.com/gofiber/fiber/v2"
)

var authUpstreamStatusPattern = regexp.MustCompile(`status=(\d{3})`)

func authErrJSON(c *fiber.Ctx, status int, err error) error {
	message := ""
	if err != nil {
		message = err.Error()
	}
	traceID := ensureMutationTraceID(c)
	payload := fiber.Map{
		"status":   "error",
		"message":  message,
		"trace_id": traceID,
	}

	lower := strings.ToLower(message)
	switch {
	case strings.Contains(lower, "config not loaded"):
		payload["error_code"] = "config_missing"
		payload["retryable"] = false
		payload["hint"] = "api-gateway KIS 설정과 .env 로딩 상태를 확인해 주세요."
	case strings.Contains(lower, "appkey/appsecret missing"):
		payload["error_code"] = "missing_credentials"
		payload["retryable"] = false
		// 모의를 쓰지 않으므로 안내할 자격증명은 실전 하나뿐이다.
		payload["hint"] = "KIS_PROD_APP, KIS_PROD_SEC 환경변수를 확인해 주세요."
	case strings.Contains(lower, "token request failed: status="):
		payload["error_code"] = "upstream_rejected"
		payload["retryable"] = false
		if match := authUpstreamStatusPattern.FindStringSubmatch(message); len(match) == 2 {
			payload["upstream_status"] = match[1]
			switch match[1] {
			case "429":
				payload["retryable"] = true
				payload["hint"] = "KIS 토큰 발급 한도 또는 일시적인 제한일 수 있습니다. 잠시 후 다시 시도해 주세요."
			case "401", "403":
				payload["hint"] = "실전/모의 앱키, 시크릿, 권한 상태를 확인해 주세요."
			default:
				payload["hint"] = fmt.Sprintf("KIS upstream token endpoint returned HTTP %s", match[1])
			}
		}
	case strings.Contains(lower, "token request:"):
		payload["error_code"] = "upstream_unreachable"
		payload["retryable"] = true
		payload["hint"] = "KIS 토큰 발급 endpoint 연결 상태를 확인해 주세요."
	default:
		payload["error_code"] = "auth_failed"
		payload["retryable"] = false
	}

	return c.Status(status).JSON(payload)
}
