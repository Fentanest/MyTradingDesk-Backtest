package intraday

// Typed N16 descriptors use a versioned, length-prefixed content binding.
// General arrays retain order/duplicates; only source-member arrays are sorted.
// Global counters, wall clocks alone and wire reserialization are not identity.
import (
	"bytes"
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"fmt"
	"math"
	"reflect"
	"sort"
	"unicode/utf8"
)

func EncodeBinding(v any, b *bytes.Buffer) error {
	switch x := v.(type) {
	case nil:
		b.WriteString("N;")
	case bool:
		if x {
			b.WriteString("B1;")
		} else {
			b.WriteString("B0;")
		}
	case string:
		if !utf8.ValidString(x) {
			return fmt.Errorf("invalid_binding_string")
		}
		fmt.Fprintf(b, "S%d:%s;", len(x), x)
	case float64:
		if math.IsNaN(x) || math.IsInf(x, 0) {
			return fmt.Errorf("invalid_binding_number")
		}
		if x == 0 {
			x = 0
		}
		fmt.Fprintf(b, "D%016x;", math.Float64bits(x))
	case int:
		return EncodeBinding(int64(x), b)
	case int64:
		if x > 9007199254740991 || x < -9007199254740991 {
			return fmt.Errorf("invalid_binding_number")
		}
		return EncodeBinding(float64(x), b)
	case []any:
		fmt.Fprintf(b, "A%d:", len(x))
		for _, v := range x {
			if e := EncodeBinding(v, b); e != nil {
				return e
			}
		}
		b.WriteByte(';')
	case map[string]any:
		fmt.Fprintf(b, "O%d:", len(x))
		keys := make([]string, 0, len(x))
		for k := range x {
			keys = append(keys, k)
		}
		sort.Strings(keys)
		for _, k := range keys {
			if e := EncodeBinding(k, b); e != nil {
				return e
			}
			if e := EncodeBinding(x[k], b); e != nil {
				return e
			}
		}
		b.WriteByte(';')
	default:
		return fmt.Errorf("invalid_binding_type")
	}
	return nil
}
func BindingHash(v any) (string, error) {
	var b bytes.Buffer
	if e := EncodeBinding(v, &b); e != nil {
		return "", e
	}
	sum := sha256.Sum256(b.Bytes())
	return hex.EncodeToString(sum[:]), nil
}
func SourceBinding(g Object) *string {
	groups := []any{}
	total := 0
	for _, class := range []string{"store", "provider", "feed"} {
		a, ok := g[class].([]any)
		if !ok {
			return nil
		}
		entries := []any{}
		for _, item := range a {
			e, ok := item.(map[string]any)
			if !ok {
				return nil
			}
			v, vok := e["venue"].(string)
			id, iok := e["generation_id"].(string)
			if !vok || !iok || v == "" || id == "" {
				return nil
			}
			entries = append(entries, []any{v, id})
		}
		sort.SliceStable(entries, func(i, j int) bool {
			a, b := entries[i].([]any), entries[j].([]any)
			if a[0] == b[0] {
				return a[1].(string) < b[1].(string)
			}
			return a[0].(string) < b[0].(string)
		})
		total += len(entries)
		groups = append(groups, []any{class, entries})
	}
	if total == 0 {
		return nil
	}
	s, e := BindingHash([]any{"intraday-source.v1", groups})
	if e != nil {
		return nil
	}
	return &s
}

// Hash one row descriptor at a time. The public chart may contain a long
// history; allocating a second full candle tree just for evidence is rejected.
func RowsBinding(rows []any) (string, error) { return RowsBindingNative(rows) }
func RowsBindingNative(rows any) (string, error) {
	v := reflect.ValueOf(rows)
	if !v.IsValid() || v.Kind() != reflect.Slice {
		return "", fmt.Errorf("invalid_binding_rows")
	}
	h := sha256.New()
	var b bytes.Buffer
	b.WriteString("A2:")
	EncodeBinding("intraday-rows.v1", &b)
	fmt.Fprintf(&b, "A%d:", v.Len())
	h.Write(b.Bytes())
	for i := 0; i < v.Len(); i++ {
		var r map[string]any
		if direct, ok := v.Index(i).Interface().(map[string]any); ok {
			r = direct
		} else {
			raw, e := json.Marshal(v.Index(i).Interface())
			if e != nil || json.Unmarshal(raw, &r) != nil {
				return "", fmt.Errorf("invalid_binding_row")
			}
		}
		tuple := []any{}
		for _, pair := range [][2]string{{"ts", "ts"}, {"o", "open"}, {"h", "high"}, {"l", "low"}, {"c", "close"}, {"v", "volume"}} {
			n, ok := r[pair[0]]
			if !ok {
				n = r[pair[1]]
			}
			value, ok := n.(float64)
			if !ok || math.IsNaN(value) || math.IsInf(value, 0) || pair[0] == "ts" && (value <= 0 || math.Trunc(value) != value || value > 9007199254740991) {
				return "", fmt.Errorf("invalid_binding_row")
			}
			tuple = append(tuple, value)
		}
		meta := Object{}
		for _, k := range []string{"ts_end", "date", "local_date", "local_time", "session", "source", "finality", "capture_coverage", "unsettled"} {
			if value, ok := r[k]; ok {
				meta[k] = value
			}
		}
		tuple = append(tuple, meta)
		b.Reset()
		if e := EncodeBinding(tuple, &b); e != nil {
			return "", e
		}
		h.Write(b.Bytes())
	}
	h.Write([]byte(";;"))
	return hex.EncodeToString(h.Sum(nil)), nil
}
func ResponseBinding(kind string, e Object, rowsHash string) (string, error) {
	g := obj(e["generation"])
	return BindingHash([]any{"intraday-response.v1", kind, e["identity"], []any{g["calendar"], g["slot_contract"], g["source"], g["evidence"], g["policy"]}, rowsHash, e["fetch"], []any{e["as_of_ts"], e["data_as_of_ts"], e["fetched_at_ts"], e["fresh_until_ts"], e["retry_after_ts"]}, e["observation"], []any{e["status"], e["reason"], e["slots"], e["proofs"], e["coverage"], e["truncated"], e["next_from_ts"]}})
}
