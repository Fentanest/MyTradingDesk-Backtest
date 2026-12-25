package hashutil

import (
	"strings"
	"testing"
)

func TestSHA256Helpers(t *testing.T) {
	const emptyHex = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
	if got := SHA256Hex(nil); got != emptyHex {
		t.Fatalf("SHA256Hex(nil) = %q", got)
	}
	if got := SHA256String(""); got != emptyHex {
		t.Fatalf("SHA256String(empty) = %q", got)
	}
	if got := SHA256String("abc"); got != "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad" {
		t.Fatalf("SHA256String(abc) = %q", got)
	}
	got, err := SHA256JSON(map[string]int{"a": 1})
	if err != nil {
		t.Fatal(err)
	}
	if got != SHA256String(`{"a":1}`) {
		t.Fatalf("SHA256JSON = %q", got)
	}
	if _, err := SHA256JSON(make(chan int)); err == nil {
		t.Fatal("SHA256JSON accepted unmarshalable value")
	}
}

func TestIsValidSHA256Hex(t *testing.T) {
	if !IsValidSHA256Hex(strings.Repeat("0", 64)) || !IsValidSHA256Hex(strings.Repeat("abcdef", 10)+"0123") {
		t.Fatal("valid lowercase hex rejected")
	}
	for _, bad := range []string{"", strings.Repeat("0", 63), strings.Repeat("0", 65), strings.Repeat("A", 64), strings.Repeat("g", 64)} {
		if IsValidSHA256Hex(bad) {
			t.Fatalf("IsValidSHA256Hex(%q) = true", bad)
		}
	}
}
