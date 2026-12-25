package randid

import (
	"bytes"
	"strings"
	"testing"
)

func TestHexAndPrefixed(t *testing.T) {
	if _, err := Hex(0); err == nil {
		t.Fatal("Hex(0) succeeded")
	}
	for _, n := range []int{1, 8, 16, 32} {
		value, err := Hex(n)
		if err != nil {
			t.Fatal(err)
		}
		if len(value) != n*2 {
			t.Fatalf("Hex(%d) len = %d", n, len(value))
		}
		if strings.Trim(value, "0123456789abcdef") != "" {
			t.Fatalf("Hex(%d) not lower hex: %q", n, value)
		}
		other, err := Hex(n)
		if err != nil {
			t.Fatal(err)
		}
		if value == other {
			t.Fatalf("Hex(%d) returned duplicate random values", n)
		}
	}
	prefixed, err := Prefixed("op-", 4)
	if err != nil || !strings.HasPrefix(prefixed, "op-") || len(prefixed) != 11 {
		t.Fatalf("Prefixed = %q, %v", prefixed, err)
	}
	from, err := HexFrom(bytes.NewReader([]byte{0, 1, 2, 3}), 4)
	if err != nil || from != "00010203" {
		t.Fatalf("HexFrom = %q, %v", from, err)
	}
	if _, err := HexFrom(bytes.NewReader([]byte{0, 1}), 4); err == nil {
		t.Fatal("HexFrom accepted short reader")
	}
}

func TestUUIDv4(t *testing.T) {
	uuid, err := UUIDv4()
	if err != nil {
		t.Fatal(err)
	}
	if len(uuid) != 36 || uuid[8] != '-' || uuid[13] != '-' || uuid[18] != '-' || uuid[23] != '-' {
		t.Fatalf("UUIDv4 shape = %q", uuid)
	}
	compact := strings.ReplaceAll(uuid, "-", "")
	if strings.Trim(compact, "0123456789abcdef") != "" {
		t.Fatalf("UUIDv4 not hex: %q", uuid)
	}
	if compact[12] != '4' || !strings.ContainsRune("89ab", rune(compact[16])) {
		t.Fatalf("UUIDv4 version/variant = %q", uuid)
	}
	from, err := UUIDv4FromReader(bytes.NewReader(make([]byte, 16)))
	if err != nil || from != "00000000-0000-4000-8000-000000000000" {
		t.Fatalf("UUIDv4FromReader = %q, %v", from, err)
	}
	var raw [16]byte
	raw[0] = 0xff
	if got := FormatUUIDv4(raw); got != "ff000000-0000-4000-8000-000000000000" {
		t.Fatalf("FormatUUIDv4 = %q", got)
	}
	if _, err := UUIDv4FromReader(bytes.NewReader(make([]byte, 15))); err == nil {
		t.Fatal("UUIDv4FromReader accepted short input")
	}
}
