package jsonx

import (
	"errors"
	"testing"
)

func TestDecodeStrict(t *testing.T) {
	type payload struct {
		A int `json:"a"`
	}
	var out payload
	if err := DecodeStrict([]byte(`{"a":1}`), &out); err != nil || out.A != 1 {
		t.Fatalf("DecodeStrict valid = %+v, %v", out, err)
	}
	if err := DecodeStrict([]byte(`{"a":1} {"a":2}`), &out); !errors.Is(err, ErrTrailingData) || err.Error() != "multiple JSON values" {
		t.Fatalf("trailing valid = %v", err)
	}
	if err := DecodeStrict([]byte(`{"a":1} junk`), &out); !errors.Is(err, ErrTrailingData) {
		t.Fatalf("trailing malformed = %v", err)
	}
	if err := DecodeStrict([]byte(`{"a":1,"b":2}`), &out); err == nil {
		t.Fatal("unknown field accepted")
	}
	if err := DecodeStrict([]byte(`{`), &out); err == nil {
		t.Fatal("malformed JSON accepted")
	}
	if err := DecodeStrict([]byte(`{"a":1}   `), &out); err != nil {
		t.Fatalf("trailing whitespace rejected: %v", err)
	}
}
