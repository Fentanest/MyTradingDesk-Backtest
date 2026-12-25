package lsproto

import "testing"

func TestSuccessResponseCode(t *testing.T) {
	for _, code := range []string{"00000", "00001", "00136", " 00000 "} {
		if !SuccessResponseCode(code) {
			t.Fatalf("SuccessResponseCode(%q) = false", code)
		}
	}
	for _, code := range []string{"", "00040", "00156", "IGW40011", "00002"} {
		if SuccessResponseCode(code) {
			t.Fatalf("SuccessResponseCode(%q) = true", code)
		}
	}
	if CodeOK != "00000" {
		t.Fatalf("CodeOK = %q", CodeOK)
	}
	if !ResponseCodeOK("00000") || ResponseCodeOK("IGW40011") {
		t.Fatal("ResponseCodeOK mismatch")
	}
	for _, code := range []string{"00040", "00156"} {
		if !ResponseCodeOK(code) {
			t.Fatalf("ResponseCodeOK(%q) = false", code)
		}
	}
}

func TestOrderCompletionCode(t *testing.T) {
	for _, code := range []string{"00040", "00156"} {
		if !OrderCompletionCode(code) {
			t.Fatalf("OrderCompletionCode(%q) = false", code)
		}
	}
	for _, code := range []string{"", "00000", "00001", "00136"} {
		if OrderCompletionCode(code) {
			t.Fatalf("OrderCompletionCode(%q) = true", code)
		}
	}
}
