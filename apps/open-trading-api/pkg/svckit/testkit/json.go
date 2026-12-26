package testkit

import (
	"encoding/json"
	"io"
	"os"
	"testing"
	"time"
)

// MustJSON marshals value to JSON or fails the test.
func MustJSON(t testing.TB, value any) []byte {
	t.Helper()
	raw, err := json.Marshal(value)
	if err != nil {
		t.Fatal(err)
	}
	return raw
}

// MustJSONString is MustJSON as a string.
func MustJSONString(t testing.TB, value any) string {
	t.Helper()
	return string(MustJSON(t, value))
}

// DecodeJSON decodes a JSON object into map[string]any or fails the test.
func DecodeJSON(t testing.TB, raw []byte) map[string]any {
	t.Helper()
	var payload map[string]any
	if err := json.Unmarshal(raw, &payload); err != nil {
		t.Fatalf("decode json %q: %v", raw, err)
	}
	return payload
}

// ReadBody reads body completely or fails the test.
func ReadBody(t testing.TB, body io.Reader) string {
	t.Helper()
	raw, err := io.ReadAll(body)
	if err != nil {
		t.Fatalf("read body failed: %v", err)
	}
	return string(raw)
}

// ReplaceFileContent swaps path with raw bytes, stamping the replacement file's
// mtime before the rename so same-size replacements preserve mtime deliberately
// and inode identity invalidates warm caches. Writes stay under the fixture path.
func ReplaceFileContent(t testing.TB, path string, raw []byte, stamp time.Time) {
	t.Helper()
	next := path + ".next"
	if err := os.WriteFile(next, raw, 0600); err != nil {
		t.Fatal(err)
	}
	if err := os.Chtimes(next, stamp, stamp); err != nil {
		t.Fatal(err)
	}
	if err := os.Rename(next, path); err != nil {
		t.Fatal(err)
	}
}
