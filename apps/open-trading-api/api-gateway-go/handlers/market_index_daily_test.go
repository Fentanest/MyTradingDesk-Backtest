package handlers

import (
	"testing"
)

func TestLSUpcodeMappingMatchesOfficialT1511Specification(t *testing.T) {
	want := map[string]string{
		"0001": "001", // KIS 코스피 -> LS 코스피
		"1001": "301", // KIS 코스닥 -> LS 코스닥
		"2001": "101", // KIS 코스피200 -> LS 코스피200
	}
	for kisCode, lsCode := range want {
		if got := lsUpcodeForKISIndexCode(kisCode); got != lsCode {
			t.Fatalf("KIS %s mapped to LS %s, want %s", kisCode, got, lsCode)
		}
	}
}
