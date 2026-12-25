// Package envx centralizes the environment parsing contracts used by the Go
// services while preserving each service's historical trimming and fail-closed
// behavior.
package envx

import (
	"fmt"
	"math"
	"os"
	"strconv"
	"strings"
	"time"
)

// Default returns os.Getenv(key) unchanged unless it is empty, in which case
// fallback is returned. The value is not trimmed.
func Default(key, fallback string) string {
	if value := os.Getenv(key); value != "" {
		return value
	}
	return fallback
}

// TrimmedDefault returns strings.TrimSpace(os.Getenv(key)) unless it is empty,
// in which case fallback is returned.
func TrimmedDefault(key, fallback string) string {
	if value := strings.TrimSpace(os.Getenv(key)); value != "" {
		return value
	}
	return fallback
}

// Trimmed returns strings.TrimSpace(os.Getenv(key)).
func Trimmed(key string) string {
	return strings.TrimSpace(os.Getenv(key))
}

// TrimmedLower returns strings.ToLower(strings.TrimSpace(os.Getenv(key))).
func TrimmedLower(key string) string {
	return strings.ToLower(strings.TrimSpace(os.Getenv(key)))
}

// Int parses a trimmed base-10 integer from the environment, returning fallback
// when the variable is empty or not a valid integer.
func Int(key string, fallback int) int {
	if value := os.Getenv(key); value != "" {
		if parsed, err := strconv.Atoi(strings.TrimSpace(value)); err == nil {
			return parsed
		}
	}
	return fallback
}

// IntPositive parses a trimmed positive base-10 integer from the environment,
// returning fallback when the variable is empty, invalid, or <= 0.
func IntPositive(key string, fallback int) int {
	if value := os.Getenv(key); value != "" {
		if parsed, err := strconv.Atoi(strings.TrimSpace(value)); err == nil && parsed > 0 {
			return parsed
		}
	}
	return fallback
}

// IntBounded parses a trimmed base-10 integer from the environment. Empty
// returns fallback with ok=true. Invalid or out-of-range values return (0,
// false).
func IntBounded(key string, fallback, minValue, maxValue int) (int, bool) {
	raw := strings.TrimSpace(os.Getenv(key))
	if raw == "" {
		return fallback, true
	}
	parsed, err := strconv.Atoi(raw)
	if err != nil || parsed < minValue || parsed > maxValue {
		return 0, false
	}
	return parsed, true
}

// Bool parses a boolean from the environment. Empty selects fallback, the
// truthy set ("1", "true", "yes", "on", case-insensitive) selects true, and
// every other non-empty value fails closed to false.
func Bool(key string, fallback bool) bool {
	switch strings.ToLower(strings.TrimSpace(os.Getenv(key))) {
	case "":
		return fallback
	case "1", "true", "yes", "on":
		return true
	default:
		return false
	}
}

// BoolTrueOnly returns true only when the trimmed, case-insensitive value is
// "true". Every other value, including empty, is false.
func BoolTrueOnly(key string) bool {
	return strings.EqualFold(strings.TrimSpace(os.Getenv(key)), "true")
}

// BoolStrictTrue returns true only when the raw, untrimmed value is exactly
// "true".
func BoolStrictTrue(key string) bool {
	return os.Getenv(key) == "true"
}

// BoolOnDefaultTrue returns true when the trimmed value is empty or equals
// "on" case-insensitively; every other value is false.
func BoolOnDefaultTrue(key string) bool {
	raw := strings.TrimSpace(os.Getenv(key))
	return raw == "" || strings.EqualFold(raw, "on")
}

// BoolDefaultTrue returns true unless the trimmed, case-insensitive value is
// one of "0", "false", "no", or "off".
func BoolDefaultTrue(key string) bool {
	switch strings.ToLower(strings.TrimSpace(os.Getenv(key))) {
	case "0", "false", "no", "off":
		return false
	default:
		return true
	}
}

// BoolNotFalse returns false only when the trimmed, case-insensitive value is
// "false"; every other value, including empty, is true.
func BoolNotFalse(key string) bool {
	return !strings.EqualFold(strings.TrimSpace(os.Getenv(key)), "false")
}

// FloatBounded parses a positive finite float from the environment, requiring
// value <= upper and rejecting empty, invalid, non-positive, NaN, and Inf
// values. An empty variable returns fallback with nil error. Parsing preserves
// the historical no-trimming contract.
func FloatBounded(key string, fallback, upper float64) (float64, error) {
	raw := os.Getenv(key)
	if raw == "" {
		return fallback, nil
	}
	value, err := strconv.ParseFloat(raw, 64)
	if err != nil || math.IsNaN(value) || math.IsInf(value, 0) || value <= 0 || value > upper {
		return 0, fmt.Errorf("invalid %s", key)
	}
	return value, nil
}

// ParseDurationMS parses a positive integer millisecond value. Empty, invalid,
// zero, and negative values return (0, false).
func ParseDurationMS(raw string) (time.Duration, bool) {
	trimmed := strings.TrimSpace(raw)
	if trimmed == "" {
		return 0, false
	}
	ms, err := strconv.Atoi(trimmed)
	if err != nil || ms <= 0 {
		return 0, false
	}
	return time.Duration(ms) * time.Millisecond, true
}

// DurationMS reads a millisecond duration from the environment, returning
// fallback when the variable is empty or invalid.
func DurationMS(key string, fallback time.Duration) time.Duration {
	if parsed, ok := ParseDurationMS(os.Getenv(key)); ok {
		return parsed
	}
	return fallback
}
