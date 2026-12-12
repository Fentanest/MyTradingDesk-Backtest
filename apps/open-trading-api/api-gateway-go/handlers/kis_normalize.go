package handlers

import (
	"encoding/json"
	"fmt"
	"strconv"
	"strings"

	"github.com/gofiber/fiber/v2"
)

func successEnvelope(trID string, data any) fiber.Map {
	return fiber.Map{
		"status":   "success",
		"tr_id":    trID,
		"data":     data,
		"warnings": []string{},
	}
}

func describeKISError(err error, raw []byte) string {
	base := strings.TrimSpace(err.Error())
	if len(raw) == 0 {
		return base
	}

	doc, parseErr := parseKISBody(raw)
	if parseErr != nil {
		return base
	}

	// 자유 형식 msg1/message는 응답에 싣지 않는다. 정형 코드(msg_cd/rt_cd)만 남긴다.
	if asString(doc["msg1"]) == "" && asString(doc["message"]) == "" {
		return base
	}
	message := "KIS request failed"

	details := make([]string, 0, 3)
	if strings.HasPrefix(base, "kis status ") {
		details = append(details, "HTTP "+strings.TrimPrefix(base, "kis status "))
	} else if base != "" && !strings.EqualFold(base, message) {
		details = append(details, base)
	}

	if msgCode := asString(doc["msg_cd"]); msgCode != "" {
		details = append(details, "msg_cd="+msgCode)
	}
	if rtCode := asString(doc["rt_cd"]); rtCode != "" {
		details = append(details, "rt_cd="+rtCode)
	}

	if len(details) == 0 {
		return message
	}

	return fmt.Sprintf("%s (%s)", message, strings.Join(details, ", "))
}

func parseKISBody(raw []byte) (map[string]any, error) {
	var doc map[string]any
	if err := json.Unmarshal(raw, &doc); err != nil {
		return nil, err
	}
	return doc, nil
}

func asMap(v any) map[string]any {
	if m, ok := v.(map[string]any); ok {
		return m
	}
	if m, ok := v.(fiber.Map); ok {
		return map[string]any(m)
	}
	return nil
}

func asArray(v any) []any {
	if arr, ok := v.([]any); ok {
		return arr
	}
	if arr, ok := v.([]fiber.Map); ok {
		out := make([]any, 0, len(arr))
		for _, item := range arr {
			out = append(out, item)
		}
		return out
	}
	if arr, ok := v.([]map[string]any); ok {
		out := make([]any, 0, len(arr))
		for _, item := range arr {
			out = append(out, item)
		}
		return out
	}
	return nil
}

func asString(v any) string {
	switch x := v.(type) {
	case string:
		return strings.TrimSpace(x)
	case json.Number:
		return x.String()
	case float64:
		return strconv.FormatFloat(x, 'f', -1, 64)
	case float32:
		return strconv.FormatFloat(float64(x), 'f', -1, 64)
	case int:
		return strconv.Itoa(x)
	case int64:
		return strconv.FormatInt(x, 10)
	case uint64:
		return strconv.FormatUint(x, 10)
	default:
		return ""
	}
}

func hasValue(v any) bool {
	return asString(v) != ""
}

func mapString(raw map[string]any, keys ...string) string {
	for _, key := range keys {
		if raw != nil && hasValue(raw[key]) {
			return strings.TrimSpace(asString(raw[key]))
		}
	}
	return ""
}
