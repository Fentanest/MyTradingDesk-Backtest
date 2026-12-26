// Package sanitize centralizes safe path-segment, error, result-class, and
// timestamp sanitization shared by the Go services.
package sanitize

import (
	"regexp"
	"strings"
	"time"
	"unicode"
)

var safePart = regexp.MustCompile(`^[A-Za-z0-9@._:-]+$`)

// TrendPathSegment converts value into one safe path segment. Empty, dot-only,
// and traversal segments never escape; control characters are removed.
func TrendPathSegment(value string) string {
	trimmed := strings.TrimSpace(value)
	if trimmed == "" || strings.Trim(trimmed, ".") == "" {
		return "default"
	}
	replacer := strings.NewReplacer("/", "_", "\\", "_", ":", "_", "..", "_")
	cleaned := strings.Map(func(r rune) rune {
		if unicode.IsControl(r) {
			return -1
		}
		return r
	}, replacer.Replace(trimmed))
	if cleaned == "" || strings.Trim(cleaned, ".") == "" {
		return "default"
	}
	return cleaned
}

// asciiLower converts ASCII uppercase bytes to lowercase without changing byte
// length, so indices found in the lowered string always map 1:1 to the input.
func asciiLower(s string) string {
	b := []byte(s)
	for i, c := range b {
		if c >= 'A' && c <= 'Z' {
			b[i] = c + ('a' - 'A')
		}
	}
	return string(b)
}

// CalendarError normalizes whitespace, cuts at the first sensitive marker, and
// bounds the message to 240 runes.
func CalendarError(err error) string {
	if err == nil {
		return ""
	}
	text := strings.Join(strings.Fields(err.Error()), " ")
	lower := asciiLower(text)
	cut := len(text)
	for _, needle := range []string{"authorization", "access" + "_token", "appsecret", "bearer ", "client_secret", "token="} {
		if index := strings.Index(lower, needle); index >= 0 && index < cut {
			cut = index
		}
	}
	safe := []rune(text[:cut])
	if len(safe) > 240 {
		safe = safe[:240]
	}
	return string(safe)
}

// ResultClass lowercases and validates an operator result class. Invalid values
// fall back to "validation_failure".
func ResultClass(value string) string {
	value = strings.ToLower(strings.TrimSpace(value))
	if value == "" || len(value) > 64 || !safePart.MatchString(value) {
		return "validation_failure"
	}
	return value
}

// SafeIdentifier trims value and returns it only when it is at most 128
// characters and matches the safe identifier pattern.
func SafeIdentifier(value string) string {
	text := strings.TrimSpace(value)
	if len(text) > 128 || !safePart.MatchString(text) {
		return ""
	}
	return text
}

// Timestamp parses an RFC3339Nano timestamp and returns its UTC normalized
// representation, or the empty string when invalid.
func Timestamp(value string) string {
	text := strings.TrimSpace(value)
	parsed, err := time.Parse(time.RFC3339Nano, text)
	if err != nil {
		return ""
	}
	return parsed.UTC().Format(time.RFC3339Nano)
}
