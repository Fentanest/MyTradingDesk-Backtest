package handlers

// N16 adapters preserve base route/cache behavior and inject the original raw
// evidence bytes only at final serialization. Mapping rows can invalidate a
// binding; a failed optional contract never removes otherwise valid candles.
import (
	"github.com/gofiber/fiber/v2"
	"github.com/koreainvestment/open-trading-api/api-gateway-go/intraday"
)

func intradayJSON(c *fiber.Ctx, payload fiber.Map) error {
	t := intraday.FromPayload(payload)
	if t.Wire != nil {
		kind := "us_chart"
		if payload["mode"] == "today" {
			kind = "kr_today"
		}
		t = t.CheckBase(payload).CheckRows(kind, payload["candles"])
		// Cache entries are immutable. Replacing metadata on a shallow response copy
		// must not rewrite the stored raw evidence or its original acquisition time.
		copy := make(fiber.Map, len(payload))
		for k, v := range payload {
			copy[k] = v
		}
		payload = copy
		intraday.Attach(payload, t)
	}
	b, err := intraday.MarshalPayload(payload)
	if err != nil {
		return err
	}
	c.Type("json")
	return c.Send(b)
}
func intradayUnavailableJSON(c *fiber.Ctx, payload fiber.Map) error {
	intraday.Attach(payload, intraday.Unavailable("generation_unavailable:source"))
	return intradayJSON(c, payload)
}
