// Package profile normalizes broker execution profile and trade-mode values
// shared by the gateway services. Only the production profile is accepted on
// live execution paths; paper/vps inputs are never promoted to production.
package profile

import "strings"

// Normalize returns "prod" for the production profile (case-insensitive,
// trimmed) and "" for anything else.
func Normalize(value string) string {
	if strings.EqualFold(strings.TrimSpace(value), "prod") {
		return "prod"
	}
	return ""
}

// NormalizeMode is Normalize with an explicit ok flag.
func NormalizeMode(value string) (string, bool) {
	normalized := Normalize(value)
	return normalized, normalized != ""
}

// ExecutionProfile keeps the desk trade-mode boundary: paper/vps requests map
// to "paper"; every other value defaults to "prod".
func ExecutionProfile(value string) string {
	trimmed := strings.TrimSpace(value)
	if strings.EqualFold(trimmed, "paper") || strings.EqualFold(trimmed, "vps") {
		return "paper"
	}
	return "prod"
}

// HasLegacyTradeMode reports whether any non-empty candidate asks for a
// retired trade mode other than "prod".
func HasLegacyTradeMode(candidates ...string) bool {
	for _, candidate := range candidates {
		trimmed := strings.TrimSpace(candidate)
		if trimmed != "" && !strings.EqualFold(trimmed, "prod") {
			return true
		}
	}
	return false
}
