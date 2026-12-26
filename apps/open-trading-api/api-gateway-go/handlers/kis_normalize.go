package handlers

import (
	"github.com/fentanest/mytradingdesk/pkg/svckit/convutil"
	"github.com/gofiber/fiber/v2"
)

func successEnvelope(trID string, data any) fiber.Map {
	return fiber.Map{
		"status":   "success",
		"tr_id":    trID,
		"data":     data,
		"warnings": []string{},
	}
}

func describeKISError(err error, raw []byte) string {
	return convutil.DescribeKISError(err, raw, false)
}

func parseKISBody(raw []byte) (map[string]any, error) { return convutil.ParseKISBody(raw) }

func asMap(v any) map[string]any { return convutil.AsMap(v) }

func asArray(v any) []any { return convutil.AsArray(v) }

func asString(v any) string { return convutil.StringValue(v) }

func hasValue(v any) bool {
	return asString(v) != ""
}

func mapString(raw map[string]any, keys ...string) string {
	return convutil.MapString(raw, keys...)
}
