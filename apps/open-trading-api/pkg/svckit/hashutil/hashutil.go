// Package hashutil provides shared SHA-256 hex helpers.
package hashutil

import (
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
)

// SHA256Hex returns the lowercase hex SHA-256 digest of data.
func SHA256Hex(data []byte) string {
	sum := sha256.Sum256(data)
	return hex.EncodeToString(sum[:])
}

// SHA256String returns the lowercase hex SHA-256 digest of s.
func SHA256String(s string) string { return SHA256Hex([]byte(s)) }

// SHA256JSON marshals v as JSON and returns its lowercase hex SHA-256 digest.
func SHA256JSON(v any) (string, error) {
	raw, err := json.Marshal(v)
	if err != nil {
		return "", err
	}
	return SHA256Hex(raw), nil
}

// IsValidSHA256Hex reports whether s is exactly 64 lowercase hexadecimal
// characters.
func IsValidSHA256Hex(s string) bool {
	if len(s) != 64 {
		return false
	}
	for _, b := range []byte(s) {
		if !(b >= '0' && b <= '9' || b >= 'a' && b <= 'f') {
			return false
		}
	}
	return true
}
