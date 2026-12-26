package convutil

import (
	"errors"
	"strings"
	"testing"
)

type testMap map[string]any

func TestAsMapHandlesPlainAndDefinedMaps(t *testing.T) {
	plain := map[string]any{"k": "v"}
	if got := AsMap(plain); got["k"] != "v" {
		t.Fatalf("plain map: got %#v", got)
	}

	custom := testMap{"symbol": "005930", "price": 70000}
	got := AsMap(custom)
	if got == nil || got["symbol"] != "005930" || got["price"] != 70000 {
		t.Fatalf("defined map testMap: got %#v", got)
	}

	var nilCustom testMap
	if AsMap(nilCustom) != nil {
		t.Fatalf("expected nil for nil testMap")
	}
	if AsMap("not-a-map") != nil || AsMap(nil) != nil {
		t.Fatalf("expected nil for non-map inputs")
	}
}

func TestAsArrayHandlesPlainAndDefinedMapSlices(t *testing.T) {
	if got := AsArray([]any{"a", 1}); len(got) != 2 || got[0] != "a" {
		t.Fatalf("[]any: got %#v", got)
	}
	if got := AsArray([]map[string]any{{"a": 1}}); len(got) != 1 || AsMap(got[0])["a"] != 1 {
		t.Fatalf("[]map[string]any: got %#v", got)
	}

	customSlice := []testMap{{"symbol": "AAPL"}, {"symbol": "MSFT"}}
	got := AsArray(customSlice)
	if len(got) != 2 || AsMap(got[0])["symbol"] != "AAPL" || AsMap(got[1])["symbol"] != "MSFT" {
		t.Fatalf("[]testMap: got %#v", got)
	}

	if AsArray([]int{1, 2}) != nil || AsArray(nil) != nil {
		t.Fatalf("expected nil for unsupported slices")
	}
}

func TestParseKISBody(t *testing.T) {
	doc, err := ParseKISBody([]byte(`{"rt_cd":"0","msg_cd":"MCA00000"}`))
	if err != nil || doc["rt_cd"] != "0" {
		t.Fatalf("ParseKISBody valid: doc=%#v err=%v", doc, err)
	}
	if _, err := ParseKISBody([]byte(`{invalid`)); err == nil {
		t.Fatalf("expected error on invalid JSON")
	}
}

func TestDescribeKISErrorPolicyBoundary(t *testing.T) {
	err := errors.New("kis status 500")
	raw := []byte(`{"rt_cd":"1","msg_cd":"EGW00201","msg1":"초당 거래건수를 초과하였습니다."}`)

	wtsMsg := DescribeKISError(err, raw, true)
	if !strings.Contains(wtsMsg, "초당 거래건수를 초과하였습니다.") ||
		!strings.Contains(wtsMsg, "HTTP 500") ||
		!strings.Contains(wtsMsg, "msg_cd=EGW00201") ||
		!strings.Contains(wtsMsg, "rt_cd=1") {
		t.Fatalf("unexpected WTS error description: %q", wtsMsg)
	}

	btMsg := DescribeKISError(err, raw, false)
	if strings.Contains(btMsg, "초당 거래건수를 초과하였습니다.") {
		t.Fatalf("BT error description leaked provider message: %q", btMsg)
	}
	if btMsg != "KIS request failed (HTTP 500, msg_cd=EGW00201, rt_cd=1)" {
		t.Fatalf("unexpected BT error description: %q", btMsg)
	}

	if got := DescribeKISError(errors.New("transport boom"), nil, false); got != "transport boom" {
		t.Fatalf("empty raw fallback: got %q", got)
	}
	if got := DescribeKISError(errors.New("transport boom"), []byte(`{"rt_cd":"1"}`), true); got != "transport boom" {
		t.Fatalf("no message fallback: got %q", got)
	}
}
