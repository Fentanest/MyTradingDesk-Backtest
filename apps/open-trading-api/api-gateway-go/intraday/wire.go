package intraday

// Raw tokens stay local to N16. No float is allowed to erase a noninteger
// before schema validation; unknown values remain in Result.WireJSON only.
import (
	"bytes"
	"encoding/json"
	"fmt"
	"strconv"
	"strings"
	"unicode/utf8"
)

func exactInteger(raw string) (float64, error) {
	negative := strings.HasPrefix(raw, "-")
	raw = strings.TrimPrefix(raw, "-")
	parts := strings.FieldsFunc(raw, func(r rune) bool { return r == 'e' || r == 'E' })
	if len(parts) == 0 || len(parts) > 2 {
		return 0, fmt.Errorf("integer token")
	}
	exponent := 0
	if len(parts) == 2 {
		exp := parts[1]
		minus := strings.HasPrefix(exp, "-")
		exp = strings.TrimLeft(exp, "+-")
		for _, c := range exp {
			if c < '0' || c > '9' {
				return 0, fmt.Errorf("exponent")
			}
			exponent = exponent*10 + int(c-'0')
			if exponent > 3000000 {
				exponent = 3000000
			}
		}
		if minus {
			exponent = -exponent
		}
	}
	coefficient := strings.Split(parts[0], ".")
	fraction := 0
	if len(coefficient) > 2 {
		return 0, fmt.Errorf("coefficient")
	}
	if len(coefficient) == 2 {
		fraction = len(coefficient[1])
	}
	digits := strings.TrimLeft(strings.Join(coefficient, ""), "0")
	if digits == "" {
		return 0, nil
	}
	for _, c := range digits {
		if c < '0' || c > '9' {
			return 0, fmt.Errorf("digit")
		}
	}
	shift := exponent - fraction
	if shift < 0 {
		cut := -shift
		if cut >= len(digits) || strings.Trim(digits[len(digits)-cut:], "0") != "" {
			return 0, fmt.Errorf("noninteger token")
		}
		digits = digits[:len(digits)-cut]
	} else {
		if len(digits)+shift > 16 {
			return 0, fmt.Errorf("unsafe integer")
		}
		digits += strings.Repeat("0", shift)
	}
	if len(digits) > 16 || len(digits) == 16 && digits > "9007199254740991" {
		return 0, fmt.Errorf("unsafe integer")
	}
	value, e := strconv.ParseInt(digits, 10, 64)
	if e != nil {
		return 0, e
	}
	if negative {
		value = -value
	}
	return float64(value), nil
}
func scalarJSON(raw []byte) bool {
	if !utf8.Valid(raw) || !json.Valid(raw) {
		return false
	}
	quoted := false
	depth := 0
	for i := 0; i < len(raw); i++ {
		b := raw[i]
		if !quoted {
			if b == '"' {
				quoted = true
			} else if b == '{' || b == '[' {
				depth++
				if depth > 128 {
					return false
				}
			} else if b == '}' || b == ']' {
				depth--
			}
			continue
		}
		if b == '"' {
			quoted = false
			continue
		}
		if b != '\\' {
			continue
		}
		i++
		if raw[i] != 'u' {
			continue
		}
		code, e := strconv.ParseUint(string(raw[i+1:i+5]), 16, 16)
		if e != nil {
			return false
		}
		i += 4
		if code >= 0xd800 && code <= 0xdbff {
			if i+6 >= len(raw) || raw[i+1] != '\\' || raw[i+2] != 'u' {
				return false
			}
			low, e := strconv.ParseUint(string(raw[i+3:i+7]), 16, 16)
			if e != nil || low < 0xdc00 || low > 0xdfff {
				return false
			}
			i += 6
		} else if code >= 0xdc00 && code <= 0xdfff {
			return false
		}
	}
	return true
}

type rawEntry struct {
	key   string
	value json.RawMessage
}

func rawEntries(raw []byte) ([]rawEntry, error) {
	d := json.NewDecoder(bytes.NewReader(raw))
	token, e := d.Token()
	if e != nil || token != json.Delim('{') {
		return nil, fmt.Errorf("object")
	}
	out := []rawEntry{}
	for d.More() {
		key, e := d.Token()
		if e != nil {
			return nil, e
		}
		var value json.RawMessage
		if e = d.Decode(&value); e != nil {
			return nil, e
		}
		out = append(out, rawEntry{key.(string), value})
	}
	_, e = d.Token()
	return out, e
}
func (c *Codec) project(raw []byte, shape Object) (any, error) {
	if ref := str(shape["$ref"]); ref != "" {
		parts := strings.Split(ref, "/")
		shape = obj(obj(c.schema["$defs"])[parts[len(parts)-1]])
	}
	if union := list(shape["anyOf"]); union != nil {
		for _, s := range union {
			if v, e := c.project(raw, obj(s)); e == nil {
				return v, nil
			}
		}
		return nil, fmt.Errorf("union type")
	}
	types := list(shape["type"])
	if types == nil {
		types = []any{shape["type"]}
	}
	raw = bytes.TrimSpace(raw)
	token := string(raw)
	if token == "null" {
		if has(types, "null") {
			return nil, nil
		}
		return nil, fmt.Errorf("null type")
	}
	switch raw[0] {
	case '{':
		if !has(types, "object") {
			return nil, fmt.Errorf("object type")
		}
		entries, e := rawEntries(raw)
		if e != nil {
			return nil, e
		}
		out := Object{}
		properties := obj(shape["properties"])
		for _, entry := range entries {
			if child, ok := properties[entry.key]; ok {
				if _, duplicate := out[entry.key]; duplicate {
					return nil, fmt.Errorf("duplicate semantic key")
				}
				value, e := c.project(entry.value, obj(child))
				if e != nil {
					return nil, e
				}
				out[entry.key] = value
			}
		}
		return out, nil
	case '[':
		if !has(types, "array") {
			return nil, fmt.Errorf("array type")
		}
		var input []json.RawMessage
		if e := json.Unmarshal(raw, &input); e != nil {
			return nil, e
		}
		out := make([]any, 0, len(input))
		for _, x := range input {
			v, e := c.project(x, obj(shape["items"]))
			if e != nil {
				return nil, e
			}
			out = append(out, v)
		}
		return out, nil
	case '"':
		if !has(types, "string") {
			return nil, fmt.Errorf("string type")
		}
		var value string
		e := json.Unmarshal(raw, &value)
		return value, e
	case 't', 'f':
		if !has(types, "boolean") {
			return nil, fmt.Errorf("bool type")
		}
		return token == "true", nil
	default:
		if !has(types, "integer") {
			return nil, fmt.Errorf("number type")
		}
		return exactInteger(token)
	}
}
func (c *Codec) wireProjection(raw []byte) (Object, error) {
	if !scalarJSON(raw) {
		return nil, fmt.Errorf("JSON syntax/Unicode/nesting")
	}
	entries, e := rawEntries(raw)
	if e != nil {
		return nil, e
	}
	versionSeen := false
	version := 0.
	for _, entry := range entries {
		if entry.key == "schema_version" {
			if versionSeen {
				return nil, fmt.Errorf("duplicate version")
			}
			versionSeen = true
			version, e = exactInteger(string(entry.value))
			if e != nil {
				return nil, e
			}
		}
	}
	if version > 1 {
		return Object{"schema_version": version}, nil
	}
	value, e := c.project(raw, c.schema)
	return obj(value), e
}
