// Package symnorm provides pure symbol and security-code validation and
// normalization shared by gateway and market-feed services. It is stdlib-only.
package symnorm

import (
	"regexp"
	"strings"
)

// ValidAlnumCode reports whether value is ASCII uppercase alphanumeric with a
// length between minLen and maxLen (inclusive).
func ValidAlnumCode(value string, minLen, maxLen int) bool {
	if len(value) < minLen || len(value) > maxLen {
		return false
	}
	for _, r := range value {
		if (r < 'A' || r > 'Z') && (r < '0' || r > '9') {
			return false
		}
	}
	return true
}

// ValidKRCode validates a six-character KRX short code.
func ValidKRCode(value string) bool { return ValidAlnumCode(value, 6, 6) }

// ValidELWSymbol validates a six-character KRX ELW short code.
func ValidELWSymbol(value string) bool { return ValidAlnumCode(value, 6, 6) }

// ValidBondSecuritySymbol validates a KRX bond security symbol (10..20 chars).
func ValidBondSecuritySymbol(value string) bool { return ValidAlnumCode(value, 10, 20) }

// ValidDomesticFOSymbol validates a domestic futures/options code (6..9 chars).
func ValidDomesticFOSymbol(value string) bool { return ValidAlnumCode(value, 6, 9) }

var (
	domesticShortCode    = regexp.MustCompile(`^[0-9][0-9A-Z]{5}$`)
	domesticETNOrderCode = regexp.MustCompile(`^[Qq][0-9]{6}$`)
)

// NormalizeStockCode strips the domestic A prefix only when its suffix is
// numeric and left-pads short numeric codes to six digits.
func NormalizeStockCode(code string) string {
	code = strings.ToUpper(strings.TrimSpace(code))
	if code == "" {
		return ""
	}
	allDigits := func(value string) bool {
		if value == "" {
			return false
		}
		for _, r := range value {
			if r < '0' || r > '9' {
				return false
			}
		}
		return true
	}
	if withoutPrefix := strings.TrimPrefix(code, "A"); allDigits(withoutPrefix) {
		code = withoutPrefix
	}
	if !allDigits(code) {
		return code
	}
	if len(code) < 6 {
		code = strings.Repeat("0", 6-len(code)) + code
	}
	if len(code) > 6 {
		return ""
	}
	return code
}

// NormalizeDomesticStockCode validates and normalizes a KR equity short code.
func NormalizeDomesticStockCode(code string) string {
	code = strings.TrimSpace(code)
	// Check ASCII before uppercasing so a Unicode letter cannot alias an ASCII code.
	for _, r := range code {
		if !(r >= '0' && r <= '9' || r >= 'A' && r <= 'Z' || r >= 'a' && r <= 'z') {
			return ""
		}
	}
	code = strings.ToUpper(code)
	if withoutPrefix, prefixed := strings.CutPrefix(code, "A"); prefixed && domesticShortCode.MatchString(withoutPrefix) {
		return withoutPrefix
	}
	code = NormalizeStockCode(code)
	if !domesticShortCode.MatchString(code) {
		return ""
	}
	return code
}

// NormalizeDomesticOrderCode accepts the documented Q-prefixed ETN order id.
func NormalizeDomesticOrderCode(code string) string {
	code = strings.TrimSpace(code)
	if domesticETNOrderCode.MatchString(code) {
		return strings.ToUpper(code)
	}
	return NormalizeDomesticStockCode(code)
}

// ValidDomesticOrderCode reports whether raw is a valid domestic order code for
// provider. Q-prefixed ETN codes are only accepted by kis and ls.
func ValidDomesticOrderCode(provider, raw string) bool {
	code := NormalizeDomesticOrderCode(raw)
	return code != "" && (code[0] != 'Q' || provider == "kis" || provider == "ls")
}

// NormalizeDomesticCode accepts the watchlist form "A005930" and the plain
// six-character code. Anything else is rejected rather than guessed.
func NormalizeDomesticCode(raw string) string {
	code := strings.ToUpper(strings.TrimSpace(raw))
	if len(code) == 7 && code[0] == 'A' {
		code = code[1:]
	}
	if len(code) != 6 || code[0] < '0' || code[0] > '9' {
		return ""
	}
	for _, r := range code {
		if (r < '0' || r > '9') && (r < 'A' || r > 'Z') {
			return ""
		}
	}
	return code
}

// ValidUSSymbol validates and normalizes a US ticker with the given maximum
// length. Allowed characters are A-Z, 0-9, '.', and '-'.
func ValidUSSymbol(raw string, maxLen int) string {
	s := strings.ToUpper(strings.TrimSpace(raw))
	if len(s) == 0 || len(s) > maxLen {
		return ""
	}
	for _, r := range s {
		if (r >= 'A' && r <= 'Z') || (r >= '0' && r <= '9') || r == '.' || r == '-' {
			continue
		}
		return ""
	}
	return s
}

// NormalizeUSSymbol normalizes a US ticker for minute/equity routes (max 12).
func NormalizeUSSymbol(raw string) string { return ValidUSSymbol(raw, 12) }

// NormalizeUSStopSymbol normalizes a US ticker for conditional-stop routes (max 16).
func NormalizeUSStopSymbol(raw string) string { return ValidUSSymbol(raw, 16) }
