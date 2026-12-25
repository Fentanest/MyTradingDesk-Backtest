package httperr

import "testing"

func TestUpstreamStatusError(t *testing.T) {
	err := &UpstreamStatusError{StatusCode: 503, Body: "secret body", Op: "LS coordinator v2 rejected"}
	if err.StatusCode != 503 || err.Body != "secret body" || err.Op == "" {
		t.Fatalf("fields not preserved: %#v", err)
	}
	const want = "LS coordinator v2 rejected: status=503"
	if got := err.Error(); got != want {
		t.Fatalf("Error() = %q, want %q", got, want)
	}
	if got := (&UpstreamStatusError{StatusCode: 429}).Error(); got != "upstream status=429" {
		t.Fatalf("empty Op formatting = %q", got)
	}
	var nilErr *UpstreamStatusError
	if nilErr.Error() == "" {
		t.Fatal("nil receiver must not panic or return empty")
	}
}
