package handlers

import (
	"encoding/json"
	"github.com/gofiber/fiber/v2"
	"io"
	"net/http"
	"net/url"
	"strings"
	"time"
)

// N15 B1 passes one core authority without refreshing its clock or caching it.
// Reusing chart TTLs or asking a broker after calendar failure was rejected.

func RegisterSessionAuthority(r fiber.Router, deps *Deps) {
	registerSessionAuthority(r, deps.RustEngine, &http.Client{Timeout: 5 * time.Second, CheckRedirect: func(_ *http.Request, _ []*http.Request) error { return http.ErrUseLastResponse }}, time.Now)
}
func registerSessionAuthority(r fiber.Router, core string, client *http.Client, now func() time.Time) {
	r.Get("/session-authority", func(c *fiber.Ctx) error {
		c.Set("Cache-Control", "no-store")
		exchange := c.Query("exchange")
		if exchange != "NAS" && exchange != "NYS" && exchange != "AMS" {
			return c.Status(400).JSON(fiber.Map{"state": "unavailable", "reason": "unsupported_exchange"})
		}
		unavailable := func(reason string) error {
			return c.Status(503).JSON(fiber.Map{"state": "unavailable", "reason": reason})
		}
		req, err := http.NewRequestWithContext(c.UserContext(), http.MethodGet, strings.TrimRight(core, "/")+"/api/overseas/session-authority?exchange="+url.QueryEscape(exchange), nil)
		if err != nil {
			return unavailable("authority_request_failed")
		}
		start := now()
		resp, err := client.Do(req)
		if err != nil {
			return unavailable("authority_request_failed")
		}
		defer resp.Body.Close()
		if resp.StatusCode != 200 {
			return unavailable("authority_upstream_unavailable")
		}
		raw, err := io.ReadAll(io.LimitReader(resp.Body, 65537))
		if err != nil || len(raw) > 65536 {
			return unavailable("authority_response_invalid")
		}
		at, until, valid := validSessionAuthority(raw, exchange)
		if !valid {
			return unavailable("authority_response_invalid")
		}
		end := now()
		if end.Before(start) || at > end.Unix() || end.Unix() >= until || end.Sub(start) >= time.Duration(until-at)*time.Second {
			return unavailable("authority_expired_or_clock_anomaly")
		}
		c.Set("Content-Type", "application/json")
		return c.Send(raw)
	})
}
func validSessionAuthority(raw []byte, exchange string) (int64, int64, bool) {
	var v map[string]json.RawMessage
	if json.Unmarshal(raw, &v) != nil || v == nil {
		return 0, 0, false
	}
	text := func(k string) (string, bool) {
		var s string
		r, ok := v[k]
		if !ok || string(r) == "null" || json.Unmarshal(r, &s) != nil {
			return "", false
		}
		return s, true
	}
	null := func(k string) bool { r, ok := v[k]; return ok && string(r) == "null" }
	integer := func(k string) (int64, bool) {
		var n int64
		r, ok := v[k]
		if !ok || string(r) == "null" || json.Unmarshal(r, &n) != nil || n < 0 || n > 9007199254740991 {
			return 0, false
		}
		return n, true
	}
	hash := func(k string) bool {
		s, ok := text(k)
		return ok && len(s) == 64 && strings.Trim(s, "0123456789abcdef") == ""
	}
	version, ok := integer("schema_version")
	if !ok || version != 1 {
		return 0, 0, false
	}
	market, mok := text("market")
	ex, eok := text("exchange")
	reason, rok := text("reason")
	state, sok := text("state")
	at, aok := integer("as_of")
	until, uok := integer("valid_until")
	if !mok || market != "us" || !eok || ex != exchange || !rok || reason == "" || !sok || !aok || !uok || until <= at || until-at > 30 {
		return 0, 0, false
	}
	calendar, _ := text("calendar_state")
	basis, _ := text("basis")
	if state == "unknown" || state == "unavailable" {
		for _, k := range []string{"active_session", "trading_date", "session_start_ts", "calendar_generation", "authority_generation"} {
			if !null(k) {
				return 0, 0, false
			}
		}
		if !(null("calendar_state") && null("basis") || state == "unknown" && calendar == "unverified" && basis == "unverified") {
			return 0, 0, false
		}
		if !null("slot_generation") && (state != "unknown" || !hash("slot_generation")) {
			return 0, 0, false
		}
		return at, until, true
	}
	if state != "open" && state != "closed" {
		return 0, 0, false
	}
	if !(calendar == "confirmed_open" || calendar == "confirmed_closed" || calendar == "rule_projected_open" || calendar == "rule_projected_closed") {
		return 0, 0, false
	}
	expectedBasis := "confirmed"
	if strings.HasPrefix(calendar, "rule_projected_") {
		expectedBasis = "rule_projected"
	}
	if basis != expectedBasis {
		return 0, 0, false
	}
	day, dok := text("trading_date")
	parsed, err := time.Parse("2006-01-02", day)
	if !dok || err != nil || parsed.Format("2006-01-02") != day {
		return 0, 0, false
	}
	for _, k := range []string{"slot_generation", "calendar_generation", "authority_generation"} {
		if !hash(k) {
			return 0, 0, false
		}
	}
	if state == "closed" {
		return at, until, null("active_session") && null("session_start_ts")
	}
	active, ok := text("active_session")
	start, tok := integer("session_start_ts")
	return at, until, ok && (active == "daytime" || active == "premarket" || active == "regular" || active == "after") && tok && start <= at && strings.HasSuffix(calendar, "_open")
}

type orderVenueState = SessionVenueProjection
type OrderSessionProjection = MarketSessionProjection

type OrderAuthority struct {
	Calendar LiveCalendarReader
	Now      func() time.Time
}

func (a *OrderAuthority) now() time.Time {
	if a != nil && a.Now != nil {
		return a.Now().UTC()
	}
	return time.Now().UTC()
}
func (a *OrderAuthority) Session(market string, now time.Time) OrderSessionProjection {
	if a == nil {
		return ProjectMarketSession(nil, market, now)
	}
	return ProjectMarketSession(a.Calendar, market, now)
}
