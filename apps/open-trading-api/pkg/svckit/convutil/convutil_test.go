package convutil

import (
	"encoding/json"
	"math"
	"testing"
)

func TestLooseString(t *testing.T) {
	if got := LooseString("  abc "); got != "abc" {
		t.Fatalf("string: %q", got)
	}
	if got := LooseString(12.0); got != "12" {
		t.Fatalf("integral float: %q", got)
	}
	if got := LooseString(12.5); got != "12.5" {
		t.Fatalf("fractional float: %q", got)
	}
	if got := LooseString(int64(-7)); got != "-7" {
		t.Fatalf("int64: %q", got)
	}
	if got := LooseString(true); got != "" {
		t.Fatalf("unsupported: %q", got)
	}
	if got := FixedString(12.6); got != "13" {
		t.Fatalf("fixed float: %q", got)
	}
}

func TestLooseNumbers(t *testing.T) {
	if got := LooseInt64(" 1,234 "); got != 1234 {
		t.Fatalf("LooseInt64 string = %d", got)
	}
	if got := LooseInt64(12.9); got != 12 {
		t.Fatalf("LooseInt64 float = %d", got)
	}
	if got := LooseInt64("bad"); got != 0 {
		t.Fatalf("LooseInt64 bad = %d", got)
	}
	if got := LooseFloat64(" 1,234.5 "); got != 1234.5 {
		t.Fatalf("LooseFloat64 string = %v", got)
	}
	if got := LooseFloat64(3); got != 3 {
		t.Fatalf("LooseFloat64 int = %v", got)
	}
	if got := LooseNumber(" 1,234.5 "); got != 1234.5 {
		t.Fatalf("LooseNumber string = %v", got)
	}
	if got := LooseNumber(nil); got != 0 {
		t.Fatalf("LooseNumber nil = %v", got)
	}
}

func TestAsInt(t *testing.T) {
	for _, tc := range []struct {
		in   any
		want int
	}{
		{7, 7},
		{int64(-3), -3},
		{12.9, 12},
		{float32(4.2), 4},
		{json.Number("42"), 42},
		{" 1,234 ", 1234},
		{"12.9", 12},
		{"", 0},
		{"bad", 0},
		{nil, 0},
		{true, 0},
	} {
		if got := AsInt(tc.in); got != tc.want {
			t.Fatalf("AsInt(%#v) = %d, want %d", tc.in, got, tc.want)
		}
	}
}

func TestStringHelpers(t *testing.T) {
	if got := StringValue(json.Number("42")); got != "42" {
		t.Fatalf("StringValue json.Number = %q", got)
	}
	if got := StringValue(uint64(9)); got != "9" {
		t.Fatalf("StringValue uint64 = %q", got)
	}
	if got := ParseInt64String(" 1,200 "); got != 1200 {
		t.Fatalf("ParseInt64String = %d", got)
	}
	if got := ParseFloat64Rounded(" 1.236 "); math.Abs(got-1.24) > 1e-9 {
		t.Fatalf("ParseFloat64Rounded = %v", got)
	}
	if got := ParseInt64String("12.3"); got != 0 {
		t.Fatalf("ParseInt64String non-int = %d", got)
	}
}

func TestMapStringAndRequiredInts(t *testing.T) {
	row := map[string]any{"a": "", "b": "  hello ", "c": 5}
	if got := MapString(row, "a", "b", "c"); got != "hello" {
		t.Fatalf("MapString = %q", got)
	}
	if got := MapString(nil, "a"); got != "" {
		t.Fatalf("MapString nil = %q", got)
	}
	ints, err := MapFirstRequiredInts(row, []string{"c"}, []string{"missing", "c"})
	if err != nil || len(ints) != 2 || ints[0] != 5 || ints[1] != 5 {
		t.Fatalf("MapFirstRequiredInts = %v, %v", ints, err)
	}
	if _, err := MapFirstRequiredInts(row, []string{"missing"}); err == nil {
		t.Fatal("missing group must error")
	}
	if _, err := MapFirstRequiredInts(map[string]any{"x": "bad"}, []string{"x"}); err == nil {
		t.Fatal("invalid number must error")
	}
	req, err := RequiredInts(row, "c")
	if err != nil || len(req) != 1 || req[0] != 5 {
		t.Fatalf("RequiredInts = %v, %v", req, err)
	}
	if _, err := RequiredInt(row, "missing"); err == nil {
		t.Fatal("RequiredInt missing must error")
	}
}

func TestBusConversions(t *testing.T) {
	if got := ParseInt64Truncated(12.9); got != 12 {
		t.Fatalf("ParseInt64Truncated float = %d", got)
	}
	if got := ParseInt64Truncated("15.75"); got != 15 {
		t.Fatalf("ParseInt64Truncated string = %d", got)
	}
	if got := ParseFloat64Any(" 2.5 "); got != 2.5 {
		t.Fatalf("ParseFloat64Any = %v", got)
	}
	if got := ParseFloat64Any(nil); got != 0 {
		t.Fatalf("ParseFloat64Any nil = %v", got)
	}
}
