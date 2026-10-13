package handlers

// The public calendar query is a fixed, read-only projection of the Rust
// canonical ledger. It cannot select an upstream path or trigger collection.

import (
	"encoding/json"
	"io"
	"net/http"
	"net/url"
	"strings"
	"time"

	"github.com/gofiber/fiber/v2"
)

const marketCalendarResponseCap = 1 << 20

func RegisterMarketCalendarQuery(g fiber.Router, d *Deps) {
	g.Get("/market-calendar", marketCalendarQuery(d))
}

func marketCalendarQuery(d *Deps) fiber.Handler {
	return func(c *fiber.Ctx) error {
		rawQuery := string(c.Request().URI().QueryString())
		values, err := url.ParseQuery(rawQuery)
		if err != nil || len(rawQuery) > 1024 || !validMarketCalendarQuery(values) {
			return c.Status(fiber.StatusBadRequest).JSON(fiber.Map{"error": fiber.Map{"code": "invalid_query"}})
		}
		if d == nil || strings.TrimSpace(d.RustEngine) == "" {
			return c.Status(fiber.StatusServiceUnavailable).JSON(fiber.Map{"error": fiber.Map{"code": "calendar_reader_unavailable"}})
		}
		values.Set("market", strings.ToLower(values.Get("market")))
		if values.Has("venue") {
			values.Set("venue", strings.ToLower(values.Get("venue")))
		}
		request, err := http.NewRequestWithContext(c.UserContext(), http.MethodGet,
			strings.TrimRight(d.RustEngine, "/")+"/api/market-calendar?"+values.Encode(), nil)
		if err != nil {
			return c.Status(fiber.StatusServiceUnavailable).JSON(fiber.Map{"error": fiber.Map{"code": "calendar_reader_unavailable"}})
		}
		response, err := httpClientFactory(5 * time.Second).Do(request)
		if err != nil {
			return c.Status(fiber.StatusServiceUnavailable).JSON(fiber.Map{"error": fiber.Map{"code": "calendar_reader_unavailable"}})
		}
		defer response.Body.Close()
		body, err := io.ReadAll(io.LimitReader(response.Body, marketCalendarResponseCap+1))
		if err != nil || len(body) > marketCalendarResponseCap || !json.Valid(body) {
			return c.Status(fiber.StatusServiceUnavailable).JSON(fiber.Map{"error": fiber.Map{"code": "invalid_calendar_projection"}})
		}
		c.Type("json")
		return c.Status(response.StatusCode).Send(body)
	}
}

func validMarketCalendarQuery(values url.Values) bool {
	if len(values) < 2 || len(values) > 4 {
		return false
	}
	for key, entries := range values {
		if (key != "market" && key != "venue" && key != "date" && key != "timeframe") || len(entries) != 1 || strings.TrimSpace(entries[0]) != entries[0] {
			return false
		}
	}
	market := strings.ToLower(values.Get("market"))
	venue := strings.ToLower(values.Get("venue"))
	if values.Has("timeframe") {
		timeframe := values.Get("timeframe")
		if market != "kr" || (timeframe != "W" && timeframe != "M" && timeframe != "Y") {
			return false
		}
	}
	if (market == "kr" && venue != "krx" && venue != "nxt") || (market == "us" && venue != "" && venue != "regular") {
		return false
	}
	if market != "kr" && market != "us" {
		return false
	}
	date := values.Get("date")
	format := "20060102"
	if len(date) == 10 {
		format = "2006-01-02"
	}
	_, err := time.Parse(format, date)
	return err == nil
}
