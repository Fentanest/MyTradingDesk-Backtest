// Package symnorm holds gateway-specific exchange mappings. Pure symbol
// validation and normalization lives in pkg/svckit/symnorm.
package symnorm

import "strings"

// NormalizeExchange maps a listing market/exchange alias to its lowercase id.
func NormalizeExchange(market string) string {
	switch strings.ToLower(strings.TrimSpace(market)) {
	case "nas", "nasd", "nasdaq":
		return "nasdaq"
	case "nys", "nyse":
		return "nyse"
	case "ams", "amex":
		return "amex"
	case "kosdaq":
		return "kosdaq"
	case "kospi":
		return "kospi"
	default:
		return ""
	}
}

// ExchangeName returns the uppercase display name for an exchange id.
func ExchangeName(exchange string) string { return strings.ToUpper(exchange) }

// ParseOverseasNatcode normalizes the natcode query. LS g3190 is US-only today;
// empty defaults to US.
func ParseOverseasNatcode(raw string) (string, bool) {
	natcode := strings.ToUpper(strings.TrimSpace(raw))
	if natcode == "" {
		natcode = "US"
	}
	return natcode, IsValidOverseasNatcode(natcode)
}

// IsValidOverseasNatcode reports whether natcode is the supported US code.
func IsValidOverseasNatcode(natcode string) bool { return natcode == "US" }
