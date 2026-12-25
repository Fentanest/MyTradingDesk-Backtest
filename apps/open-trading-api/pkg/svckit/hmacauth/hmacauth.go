// Package hmacauth owns the shared HMAC-SHA256 secret-file loading, signing,
// and verification helper used by internal service boundaries.
package hmacauth

import (
	"bytes"
	"crypto/hmac"
	"crypto/sha256"
	"encoding/hex"
	"errors"
	"os"
	"strings"
)

// MinSecretLength is the minimum accepted secret length in bytes.
const MinSecretLength = 32

// LoadSecretFile reads path, trims surrounding whitespace, and enforces the
// minimum 32-byte secret length.
func LoadSecretFile(path string) ([]byte, error) {
	raw, err := os.ReadFile(path)
	if err != nil {
		return nil, err
	}
	secret := bytes.TrimSpace(raw)
	if len(secret) < MinSecretLength {
		return nil, errors.New("secret is shorter than 32 bytes")
	}
	return secret, nil
}

// ComputeMAC returns the raw HMAC-SHA256 digest of payload under secret.
func ComputeMAC(secret, payload []byte) []byte {
	mac := hmac.New(sha256.New, secret)
	_, _ = mac.Write(payload)
	return mac.Sum(nil)
}

// SignHex returns the lowercase hex HMAC-SHA256 digest of payload under secret.
func SignHex(secret, payload []byte) string {
	return hex.EncodeToString(ComputeMAC(secret, payload))
}

// VerifyHex checks a lowercase or uppercase hex HMAC-SHA256 signature in
// constant time. Surrounding whitespace is ignored.
func VerifyHex(secret, payload []byte, sigHex string) bool {
	provided, err := hex.DecodeString(strings.TrimSpace(sigHex))
	if err != nil {
		return false
	}
	return hmac.Equal(ComputeMAC(secret, payload), provided)
}
