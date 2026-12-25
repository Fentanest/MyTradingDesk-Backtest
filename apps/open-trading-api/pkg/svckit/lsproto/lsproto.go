// Package lsproto holds LS protocol response-code predicates shared by the Go
// services.
package lsproto

import "strings"

// CodeOK is the canonical read-success response code.
const CodeOK = "00000"

// SuccessResponseCode reports whether code is an LS query completion success
// code. The order acceptance/cancellation codes are intentionally excluded.
func SuccessResponseCode(code string) bool {
	switch strings.TrimSpace(code) {
	case "00000", "00001", "00136":
		return true
	default:
		return false
	}
}

// ResponseCodeOK reports whether code is any accepted LS completion code,
// including the domestic order acceptance/cancellation codes.
func ResponseCodeOK(code string) bool {
	switch strings.TrimSpace(code) {
	case "00000", "00001", "00040", "00136", "00156":
		return true
	default:
		return false
	}
}

// OrderCompletionCode reports whether code is an LS domestic order acceptance
// or cancellation completion code.
func OrderCompletionCode(code string) bool {
	switch strings.TrimSpace(code) {
	case "00040", "00156":
		return true
	default:
		return false
	}
}
