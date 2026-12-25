// Package convutil contains loose JSON/scalar conversion helpers shared by
// gateway clients and handlers. It is stdlib-only.
package convutil

import (
	"encoding/json"
	"fmt"
	"math"
	"strconv"
	"strings"
)

// LooseString converts a scalar to a trimmed string. Integral float64 values
// are rendered without a decimal point; fractional values keep their exact
// shortest representation.
func LooseString(value any) string {
	switch typed := value.(type) {
	case string:
		return strings.TrimSpace(typed)
	case fmt.Stringer:
		return strings.TrimSpace(typed.String())
	case float64:
		if math.Mod(typed, 1) == 0 {
			return strconv.FormatInt(int64(typed), 10)
		}
		return strconv.FormatFloat(typed, 'f', -1, 64)
	case int:
		return strconv.Itoa(typed)
	case int64:
		return strconv.FormatInt(typed, 10)
	default:
		return ""
	}
}

// FixedString is LooseString for LS fields whose float64 values are rounded to
// an integer decimal string.
func FixedString(value any) string {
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

// LooseInt64 converts numeric scalars and comma-formatted strings to int64.
func LooseInt64(value any) int64 {
	switch typed := value.(type) {
	case float64:
		return int64(typed)
	case int:
		return int64(typed)
	case int64:
		return typed
	case string:
		cleaned := strings.ReplaceAll(strings.TrimSpace(typed), ",", "")
		if cleaned == "" {
			return 0
		}
		parsed, _ := strconv.ParseInt(cleaned, 10, 64)
		return parsed
	default:
		return 0
	}
}

// LooseFloat64 converts numeric scalars and comma-formatted strings to float64.
func LooseFloat64(value any) float64 {
	switch typed := value.(type) {
	case float64:
		return typed
	case int:
		return float64(typed)
	case int64:
		return float64(typed)
	case string:
		cleaned := strings.ReplaceAll(strings.TrimSpace(typed), ",", "")
		parsed, _ := strconv.ParseFloat(cleaned, 64)
		return parsed
	default:
		return 0
	}
}

// LooseNumber converts any value via fmt %v, trimming and stripping commas.
// Missing/nil values become 0; parse failures become 0.
func LooseNumber(value any) float64 {
	raw := strings.ReplaceAll(strings.TrimSpace(fmt.Sprintf("%v", value)), ",", "")
	if raw == "" || raw == "<nil>" {
		return 0
	}
	parsed, _ := strconv.ParseFloat(raw, 64)
	return parsed
}

// StringValue mirrors the gateway handlers' asString scalar conversion.
func StringValue(value any) string {
	switch x := value.(type) {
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

// ParseInt64String parses an asString-style scalar as base-10 int64, returning
// 0 for blank or invalid values.
func ParseInt64String(value any) int64 {
	text := strings.TrimSpace(strings.ReplaceAll(StringValue(value), ",", ""))
	if text == "" {
		return 0
	}
	parsed, err := strconv.ParseInt(text, 10, 64)
	if err != nil {
		return 0
	}
	return parsed
}

// ParseFloat64Rounded parses an asString-style scalar as float64 rounded to two
// decimals, returning 0 for blank or invalid values.
func ParseFloat64Rounded(value any) float64 {
	text := strings.TrimSpace(strings.ReplaceAll(StringValue(value), ",", ""))
	if text == "" {
		return 0
	}
	parsed, err := strconv.ParseFloat(text, 64)
	if err != nil {
		return 0
	}
	return math.Round(parsed*100) / 100
}

// MapString returns the first non-empty string among keys in order, trimmed.
func MapString(raw map[string]any, keys ...string) string {
	if raw == nil {
		return ""
	}
	for _, key := range keys {
		if text := StringValue(raw[key]); text != "" {
			return strings.TrimSpace(text)
		}
	}
	return ""
}

// ParseOptionalInt mirrors the handlers' parseIntOptional conversion. It
// returns (0, false) for missing, blank, non-numeric, NaN, and Inf values.
func ParseOptionalInt(value any) (int, bool) {
	text := strings.TrimSpace(strings.ReplaceAll(StringValue(value), ",", ""))
	if text == "" {
		return 0, false
	}
	parsed, err := strconv.ParseFloat(text, 64)
	if err != nil || math.IsNaN(parsed) || math.IsInf(parsed, 0) {
		return 0, false
	}
	return int(parsed), true
}

// RequiredInt reads one required integer field. The error preserves the key.
func RequiredInt(row map[string]any, key string) (int, error) {
	parsed, ok := ParseOptionalInt(row[key])
	if !ok {
		return 0, fmt.Errorf("required number %s is missing or invalid", key)
	}
	return parsed, nil
}

// RequiredInts reads several required integer fields in order.
func RequiredInts(row map[string]any, keys ...string) ([]int, error) {
	out := make([]int, len(keys))
	for index, key := range keys {
		parsed, err := RequiredInt(row, key)
		if err != nil {
			return nil, err
		}
		out[index] = parsed
	}
	return out, nil
}

func mapFirstRequiredInt(raw map[string]any, keys ...string) (int, bool) {
	if raw == nil {
		return 0, false
	}
	for _, key := range keys {
		value, exists := raw[key]
		if !exists || LooseString(value) == "" {
			continue
		}
		return ParseOptionalInt(value)
	}
	return 0, false
}

// MapFirstRequiredInts reads several required alias groups in order. The first
// present non-empty value in each group must parse as an integer.
func MapFirstRequiredInts(raw map[string]any, groups ...[]string) ([]int, error) {
	out := make([]int, len(groups))
	for index, keys := range groups {
		parsed, ok := mapFirstRequiredInt(raw, keys...)
		if !ok {
			key := ""
			if len(keys) > 0 {
				key = keys[0]
			}
			return nil, fmt.Errorf("required number %s is missing or invalid", key)
		}
		out[index] = parsed
	}
	return out, nil
}

// AnyText mirrors the market-feed bus conversion to text.
func AnyText(value any) string {
	switch x := value.(type) {
	case string:
		return x
	case json.Number:
		return x.String()
	case float64:
		return strconv.FormatFloat(x, 'f', -1, 64)
	case bool:
		return strconv.FormatBool(x)
	case nil:
		return ""
	default:
		return fmt.Sprint(x)
	}
}

// ParseInt64Truncated parses AnyText output as int64, tolerating a trailing
// decimal fraction by truncating at the decimal point.
func ParseInt64Truncated(value any) int64 {
	s := AnyText(value)
	if s == "" {
		return 0
	}
	if i := strings.IndexByte(s, '.'); i >= 0 {
		s = s[:i]
	}
	n, _ := strconv.ParseInt(s, 10, 64)
	return n
}

// ParseFloat64Any parses trimmed AnyText output as float64.
func ParseFloat64Any(value any) float64 {
	s := strings.TrimSpace(AnyText(value))
	if s == "" {
		return 0
	}
	n, _ := strconv.ParseFloat(s, 64)
	return n
}

// AsInt mirrors the gateway handlers' loose integer conversion. Numeric
// scalars truncate toward zero; strings tolerate commas and a decimal
// fraction; anything else becomes 0.
func AsInt(v any) int {
	switch x := v.(type) {
	case int:
		return x
	case int64:
		return int(x)
	case float64:
		return int(x)
	case float32:
		return int(x)
	case json.Number:
		n, _ := x.Int64()
		return int(n)
	case string:
		s := strings.TrimSpace(strings.ReplaceAll(x, ",", ""))
		if s == "" {
			return 0
		}
		if strings.Contains(s, ".") {
			f, _ := strconv.ParseFloat(s, 64)
			return int(f)
		}
		n, _ := strconv.Atoi(s)
		return n
	default:
		return 0
	}
}
