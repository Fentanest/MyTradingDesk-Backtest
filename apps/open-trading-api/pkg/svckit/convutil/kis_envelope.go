package convutil

import (
	"encoding/json"
	"fmt"
	"reflect"
	"strings"
)

var mapStringAnyType = reflect.TypeOf((map[string]any)(nil))

// ParseKISBody unmarshals a KIS JSON response body into a map.
func ParseKISBody(raw []byte) (map[string]any, error) {
	var doc map[string]any
	if err := json.Unmarshal(raw, &doc); err != nil {
		return nil, err
	}
	return doc, nil
}

// AsMap coerces v to map[string]any, including defined map types whose
// underlying type is map[string]any (such as fiber.Map) via reflect fallback.
func AsMap(v any) map[string]any {
	if v == nil {
		return nil
	}
	if m, ok := v.(map[string]any); ok {
		return m
	}
	rv := reflect.ValueOf(v)
	if rv.Kind() != reflect.Map || rv.Type().Key().Kind() != reflect.String {
		return nil
	}
	if rv.IsNil() {
		return nil
	}
	if rv.Type().ConvertibleTo(mapStringAnyType) {
		return rv.Convert(mapStringAnyType).Interface().(map[string]any)
	}
	out := make(map[string]any, rv.Len())
	iter := rv.MapRange()
	for iter.Next() {
		out[iter.Key().String()] = iter.Value().Interface()
	}
	return out
}

// AsArray coerces v to []any, accepting []any, []map[string]any, and slices of
// defined string-keyed map types (such as []fiber.Map) via reflect fallback.
func AsArray(v any) []any {
	if v == nil {
		return nil
	}
	if arr, ok := v.([]any); ok {
		return arr
	}
	if arr, ok := v.([]map[string]any); ok {
		out := make([]any, 0, len(arr))
		for _, item := range arr {
			out = append(out, item)
		}
		return out
	}
	rv := reflect.ValueOf(v)
	if rv.Kind() == reflect.Slice && rv.Type().Elem().Kind() == reflect.Map && rv.Type().Elem().Key().Kind() == reflect.String {
		out := make([]any, 0, rv.Len())
		for i := 0; i < rv.Len(); i++ {
			out = append(out, rv.Index(i).Interface())
		}
		return out
	}
	return nil
}

// DescribeKISError formats a KIS failure using structured codes from raw.
// When includeProviderMessage is true, the upstream msg1/message text is
// included (desk UI); when false, free-form provider text is masked as
// "KIS request failed" while preserving msg_cd/rt_cd.
func DescribeKISError(err error, raw []byte, includeProviderMessage bool) string {
	base := ""
	if err != nil {
		base = strings.TrimSpace(err.Error())
	}
	if len(raw) == 0 {
		return base
	}

	doc, parseErr := ParseKISBody(raw)
	if parseErr != nil {
		return base
	}

	providerMsg := StringValue(doc["msg1"])
	if providerMsg == "" {
		providerMsg = StringValue(doc["message"])
	}
	if providerMsg == "" {
		return base
	}

	message := "KIS request failed"
	if includeProviderMessage {
		message = providerMsg
	}

	details := make([]string, 0, 3)
	if strings.HasPrefix(base, "kis status ") {
		details = append(details, "HTTP "+strings.TrimPrefix(base, "kis status "))
	} else if base != "" && !strings.EqualFold(base, message) {
		details = append(details, base)
	}

	if msgCode := StringValue(doc["msg_cd"]); msgCode != "" {
		details = append(details, "msg_cd="+msgCode)
	}
	if rtCode := StringValue(doc["rt_cd"]); rtCode != "" {
		details = append(details, "rt_cd="+rtCode)
	}

	if len(details) == 0 {
		return message
	}

	return fmt.Sprintf("%s (%s)", message, strings.Join(details, ", "))
}
