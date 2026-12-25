package hmacauth

import (
	"crypto/hmac"
	"crypto/sha256"
	"encoding/hex"
	"os"
	"path/filepath"
	"strings"
	"testing"
)

func TestComputeMACAndSignHex(t *testing.T) {
	secret := []byte(strings.Repeat("s", 32))
	payload := []byte(`{"hello":"world"}`)
	wantRaw := hmac.New(sha256.New, secret)
	_, _ = wantRaw.Write(payload)

	if got := ComputeMAC(secret, payload); !hmac.Equal(got, wantRaw.Sum(nil)) {
		t.Fatalf("ComputeMAC mismatch: %x", got)
	}
	wantHex := hex.EncodeToString(wantRaw.Sum(nil))
	if got := SignHex(secret, payload); got != wantHex {
		t.Fatalf("SignHex = %q, want %q", got, wantHex)
	}
	if !VerifyHex(secret, payload, wantHex) {
		t.Fatal("VerifyHex rejected a valid signature")
	}
	if !VerifyHex(secret, payload, "  "+strings.ToUpper(wantHex)+"  ") {
		t.Fatal("VerifyHex rejected whitespace/uppercase valid signature")
	}
	if VerifyHex(secret, []byte("other"), wantHex) {
		t.Fatal("VerifyHex accepted a signature for different payload")
	}
	if VerifyHex(secret, payload, "not-hex") || VerifyHex(secret, payload, "") {
		t.Fatal("VerifyHex accepted malformed signature")
	}
}

func TestLoadSecretFile(t *testing.T) {
	dir := t.TempDir()
	good := filepath.Join(dir, "good")
	if err := os.WriteFile(good, []byte("  "+strings.Repeat("a", 32)+"\n"), 0o600); err != nil {
		t.Fatal(err)
	}
	secret, err := LoadSecretFile(good)
	if err != nil {
		t.Fatalf("LoadSecretFile(good) = %v", err)
	}
	if string(secret) != strings.Repeat("a", 32) {
		t.Fatalf("secret = %q", secret)
	}

	short := filepath.Join(dir, "short")
	if err := os.WriteFile(short, []byte(strings.Repeat("a", 31)), 0o600); err != nil {
		t.Fatal(err)
	}
	if _, err := LoadSecretFile(short); err == nil {
		t.Fatal("LoadSecretFile accepted 31-byte secret")
	}
	if _, err := LoadSecretFile(filepath.Join(dir, "missing")); err == nil {
		t.Fatal("LoadSecretFile accepted missing file")
	}
}
