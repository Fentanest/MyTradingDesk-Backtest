package orderguard

// Classify the exact outgoing URL/TR/body, never the public route's name.
// Unknown mutation routes and ambiguous JSON fail before authentication.
import (
	"encoding/json"
	"net/url"
	"path"
	"strings"
)

type Classification struct {
	Market    Market
	Operation Operation
}

func CleanPath(raw string) bool {
	u, e := url.Parse(raw)
	return e == nil && u.Scheme == "" && u.Host == "" && u.RawQuery == "" && u.Fragment == "" && u.RawPath == "" && u.Path == raw && strings.HasPrefix(raw, "/") && !strings.ContainsAny(raw, "%\\") && path.Clean(raw) == raw
}
func Classify(provider, method, resource, tr string, body []byte) (Classification, error) {
	fail := func() (Classification, error) { return Classification{}, Invalid() }
	// This classifier owns mutation wires only. Read clients keep their own
	// registered read paths; treating arbitrary GET as authority was rejected.
	if method != "POST" || !CleanPath(resource) || StrictJSON(body) != nil {
		return fail()
	}
	var b map[string]json.RawMessage
	if json.Unmarshal(body, &b) != nil || b == nil {
		return fail()
	}
	c := Classification{Domestic, New}
	switch provider {
	case "ls":
		switch tr {
		case "CSPAT00601":
		case "CSPAT00701":
			c.Operation = Revise
		case "CSPAT00801":
			c.Operation = Cancel
		default:
			return fail()
		}
		if resource != "/stock/order" {
			return fail()
		}
		block, ok := b[tr+"InBlock1"]
		var fields map[string]json.RawMessage
		if !ok || len(b) != 1 || json.Unmarshal(block, &fields) != nil || fields == nil || !scalarFields(fields) {
			return fail()
		}
	case "kiwoom":
		if !scalarFields(b) {
			return fail()
		}
		if resource == "/api/us/ordr" {
			switch tr {
			case "ust20000", "ust20001":
				return Classification{Foreign, New}, nil
			case "ust20002":
				return Classification{Foreign, Revise}, nil
			case "ust20003":
				return Classification{Foreign, Cancel}, nil
			default:
				return fail()
			}
		}
		if resource != "/api/dostk/ordr" {
			return fail()
		}
		switch tr {
		case "kt10000", "kt10001":
		case "kt10002":
			c.Operation = Revise
		case "kt10003":
			c.Operation = Cancel
		default:
			return fail()
		}
	case "toss":
		if !scalarFields(b) {
			return fail()
		}
		c.Market = Unknown
		switch {
		case resource == "/api/v1/orders":
		case strings.HasPrefix(resource, "/api/v1/orders/"):
			parts := strings.Split(resource, "/")
			if len(parts) != 6 || parts[4] == "" {
				return fail()
			}
			switch parts[5] {
			case "modify":
				c.Operation = Revise
			case "cancel":
				c.Operation = Cancel
			default:
				return fail()
			}
		default:
			return fail()
		}
	case "kis":
		if !scalarFields(b) {
			return fail()
		}
		prefix := "/uapi/domestic-stock/v1/trading/"
		if !strings.HasPrefix(resource, prefix) {
			return fail()
		}
		match := func(allowed ...string) bool {
			for _, v := range allowed {
				if tr == v {
					return true
				}
			}
			return false
		}
		switch strings.TrimPrefix(resource, prefix) {
		case "order-cash":
			if !match("TTTC0802U", "TTTC0801U", "TTTC0012U", "TTTC0011U") {
				return fail()
			}
		case "order-credit":
			if !match("TTTC0052U", "TTTC0051U") {
				return fail()
			}
		case "order-rvsecncl":
			if !match("TTTC0013U", "TTTC0803U") {
				return fail()
			}
			var value string
			if json.Unmarshal(b["RVSE_CNCL_DVSN_CD"], &value) != nil {
				return fail()
			}
			switch value {
			case "01":
				c.Operation = Revise
			case "02":
				c.Operation = Cancel
			default:
				return fail()
			}
		case "order-resv":
			if !match("CTSC0008U") {
				return fail()
			}
			c.Operation = Reserve
		case "order-resv-rvsecncl":
			switch tr {
			case "CTSC0009U":
				c.Operation = Cancel
			case "CTSC0013U":
				c.Operation = Revise
			default:
				return fail()
			}
		default:
			return fail()
		}
	default:
		return fail()
	}
	return c, nil
}

// The documented mutation fields are scalar. Wrappers must be resolved once
// before this boundary, with collisions rejected; nested operation selectors
// are not an alternative authority to the final TR or top-level selector.
func scalarFields(fields map[string]json.RawMessage) bool {
	for _, raw := range fields {
		var value any
		if json.Unmarshal(raw, &value) != nil {
			return false
		}
		switch value.(type) {
		case map[string]any, []any:
			return false
		}
	}
	return true
}
