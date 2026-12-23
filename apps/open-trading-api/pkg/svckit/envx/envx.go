// Package envx centralizes the environment parsing contracts used by the Go
// services while preserving each service's historical trimming and fail-closed
// behavior.
package envx

import (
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
