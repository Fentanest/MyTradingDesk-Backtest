package handlers

// include_stale=true is an explicit, exact-axis display contract. The legacy
// Redis response remains untouched when the option is absent or false.

import (
	"encoding/json"
	"os"
	"path/filepath"
	"strconv"
	"strings"
	"time"

	"github.com/gofiber/fiber/v2"
	"github.com/koreainvestment/open-trading-api/api-gateway-go/marketdata"
	"github.com/koreainvestment/open-trading-api/api-gateway-go/ussession"
)

type lastKnownPriceDTO struct {
	Kind        string   `json:"kind"`
	Market      string   `json:"market"`
	Symbol      string   `json:"symbol"`
	QuoteAxis   string   `json:"quote_axis"`
	Price       *float64 `json:"price"`
	Source      string   `json:"source"`
	PriceDate   string   `json:"price_date"`
	QuotedAt    *string  `json:"quoted_at"`
	ObservedAt  *string  `json:"observed_at"`
	StaleReason string   `json:"stale_reason"`
	DurableAt   *string  `json:"durable_at"`
}

func marketRedisLastKnownPrices(c *fiber.Ctx, d *Deps) error {
	c.Set(fiber.HeaderCacheControl, "no-store")
	codes := parseRealtimeCodes(c.Query("codes"))
	if len(codes) == 0 {
		return errJSON(c, fiber.StatusBadRequest, "codes query required")
	}
	market, axis, ok := lastKnownRequestAxis(c)
	if !ok {
		return errJSON(c, fiber.StatusBadRequest, "include_stale requires one explicit supported market axis")
	}
	quotes := map[string]marketdata.Quote{}
	if d != nil && d.MarketData != nil {
		if loaded, err := d.MarketData.BatchLast(c.Context(), codes); err == nil {
			quotes = loaded
		}
	}
	now := lastKnownNow(d)
	dailyCloseEligible, requireDate, policyKnown := lastKnownDailyClosePolicy(d, market, axis, now)
	if !policyKnown {
		dailyCloseEligible = false
	}
	out := make([]lastKnownPriceDTO, 0, len(codes))
	for _, code := range codes {
		live := quotes[code]
		var selected *lastKnownPriceDTO
		if dailyCloseEligible {
			if value, ok := lastKnownDailyCloseDTO(d, market, axis, code, requireDate, now); ok {
				selected = &value
			}
		}
		if live.Present && live.Price > 0 && lastKnownQuoteMatches(live, market, axis) {
			value := lastKnownLiveDTO(live, market, axis)
			if !live.FromTradingDay(now) {
				value.Kind = "snapshot"
				value.Source = "feed_snapshot"
				value.StaleReason = "trading_day_elapsed"
			}
			if selected == nil || lastKnownDTOAfter(value, *selected) {
				selected = &value
			}
		}
		readFailed := d == nil || d.LastKnownQuotes == nil
		if !readFailed {
			record, found, readErr := d.LastKnownQuotes.Read("equity", market, code, axis, "trade")
			readFailed = readErr != nil
			if found {
				durable, valid := lastKnownRecordDTO(record)
				if valid {
					if readErr != nil {
						durable.StaleReason = "last_known_reader_degraded"
					}
					if selected == nil || lastKnownDTOAfter(durable, *selected) {
						selected = &durable
					}
				}
			}
		}
		if selected == nil {
			reason := "last_known_absent"
			if readFailed {
				reason = "last_known_store_unavailable"
			}
			value := lastKnownUnavailableDTO(market, code, axis, reason)
			selected = &value
		}
		out = append(out, *selected)
	}
	return c.JSON(fiber.Map{"source": "ls-last-known", "market": market, "quote_axis": axis, "quotes": out})
}

func lastKnownNow(d *Deps) time.Time {
	if d != nil && d.OrderAuthority != nil {
		return d.OrderAuthority.now()
	}
	return time.Now().UTC()
}

type lastKnownDomesticSessionContract struct {
	Timezone    string         `json:"timezone"`
	Boundaries  map[string]int `json:"boundaries"`
	Projections struct {
		EvaluationSessions map[string]struct {
			OpenBoundary  string `json:"open_boundary"`
			CloseBoundary string `json:"close_boundary"`
		} `json:"evaluation_sessions"`
	} `json:"projections"`
}

// lastKnownDailyClosePolicy answers only from the shared session declarations
// and the N1 calendar projection. Unknown calendar state does not authorize a
// daily-close seed: the feed snapshot remains available without pretending the
// requested axis is closed. US daily close is deliberately limited to the
// regular axis; daytime/premarket/after cards must never inherit it.
func lastKnownDailyClosePolicy(d *Deps, market, axis string, now time.Time) (eligible bool, requireDate string, ok bool) {
	var reader LiveCalendarReader
	if d != nil && d.OrderAuthority != nil {
		reader = d.OrderAuthority.Calendar
	} else if d != nil && d.MarketCalendar != nil {
		reader = d.MarketCalendar
	}
	projection := ProjectMarketSession(reader, market, now)
	if projection.CalendarState == "Unknown" {
		return false, "", false
	}

	if market == "us" {
		if axis != string(ussession.Regular) {
			return false, "", true
		}
		state := ussession.At(now)
		if projection.CalendarState == "KnownClosed" {
			return true, "", true
		}
		if state.Open && state.Code == ussession.Regular {
			return false, "", true
		}
		if state.Code == ussession.After {
			return true, state.TradingDate, true
		}
		return true, "", true
	}

	if market != "kr" {
		return false, "", false
	}
	dateState := "Unknown"
	switch axis {
	case "krx", "nxt":
		dateState = projection.Venues[axis].State
	case "unified":
		krxState, nxtState := projection.Venues["krx"].State, projection.Venues["nxt"].State
		if krxState == "KnownOpen" || nxtState == "KnownOpen" {
			dateState = "KnownOpen"
		} else if krxState == "KnownClosed" && nxtState == "KnownClosed" {
			dateState = "KnownClosed"
		}
	}
	if dateState == "Unknown" {
		return false, "", false
	}
	if dateState == "KnownClosed" {
		return true, "", true
	}

	contract, err := loadSlotContract()
	if err != nil {
		return false, "", false
	}
	source := contract.Sources["kr"]
	raw, err := os.ReadFile(filepath.Join(slotContractDir(), source.File))
	if err != nil {
		return false, "", false
	}
	var declaration lastKnownDomesticSessionContract
	if json.Unmarshal(raw, &declaration) != nil || declaration.Timezone != "Asia/Seoul" {
		return false, "", false
	}
	key := map[string]string{"krx": "J", "nxt": "NX", "unified": "UN"}[axis]
	session, exists := declaration.Projections.EvaluationSessions[key]
	open, openOK := declaration.Boundaries[session.OpenBoundary]
	close, closeOK := declaration.Boundaries[session.CloseBoundary]
	if !exists || !openOK || !closeOK || open >= close {
		return false, "", false
	}
	local := now.In(kstZone)
	seconds := local.Hour()*3600 + local.Minute()*60 + local.Second()
	if open <= seconds && seconds < close {
		return false, "", true
	}
	if seconds >= close {
		return true, local.Format("2006-01-02"), true
	}
	return true, "", true
}

func lastKnownDailyCloseDTO(d *Deps, market, axis, code, requireDate string, now time.Time) (lastKnownPriceDTO, bool) {
	var date string
	var price float64
	if market == "kr" {
		marketToken := map[string]string{"krx": "J", "nxt": "NX", "unified": "UN"}[axis]
		rows := fetchDailyChartFromStore(d, code, marketToken, "D", "", "", 1)
		if len(rows) == 0 {
			return lastKnownPriceDTO{}, false
		}
		row := asMap(rows[0])
		date = formatLastKnownDate(asString(row["stck_bsop_date"]))
		price, _ = strconv.ParseFloat(strings.TrimSpace(asString(row["stck_clpr"])), 64)
	} else if market == "us" && axis == string(ussession.Regular) {
		response, failure := fetchOverseasChart(d, code, "", "D", "all", 0, 1, "", overseasChartRequestOptions{IncludeToday: "0"})
		if failure != "" || response == nil || len(response.Candles) == 0 {
			return lastKnownPriceDTO{}, false
		}
		bar := response.Candles[len(response.Candles)-1]
		date, price = formatLastKnownDate(bar.LocalDate), bar.Close
	} else {
		return lastKnownPriceDTO{}, false
	}
	if date == "" || price <= 0 || requireDate != "" && date != requireDate {
		return lastKnownPriceDTO{}, false
	}
	observed := now.UTC().Format(time.RFC3339Nano)
	return lastKnownPriceDTO{
		Kind: "snapshot", Market: market, Symbol: code, QuoteAxis: axis,
		Price: &price, Source: "daily_close", PriceDate: date, QuotedAt: nil,
		ObservedAt: &observed, StaleReason: "official_daily_close", DurableAt: nil,
	}, true
}

func lastKnownDTOAfter(candidate, current lastKnownPriceDTO) bool {
	if candidate.QuotedAt != nil && current.QuotedAt != nil {
		candidateTime, candidateErr := time.Parse(time.RFC3339Nano, *candidate.QuotedAt)
		currentTime, currentErr := time.Parse(time.RFC3339Nano, *current.QuotedAt)
		if candidateErr == nil && currentErr == nil {
			if candidateTime.Equal(currentTime) {
				return candidate.Kind == "live_tick"
			}
			return candidateTime.After(currentTime)
		}
	}
	if candidate.PriceDate != current.PriceDate {
		return candidate.PriceDate > current.PriceDate
	}
	if candidate.Source == "daily_close" || current.Source == "daily_close" {
		return candidate.Source == "daily_close" && current.Source != "daily_close"
	}
	if candidate.QuotedAt != nil && current.QuotedAt == nil {
		return true
	}
	if candidate.QuotedAt == nil && current.QuotedAt != nil {
		return false
	}
	return candidate.Kind == "live_tick" && current.Kind != "live_tick"
}

func lastKnownRequestAxis(c *fiber.Ctx) (string, string, bool) {
	market := strings.ToLower(strings.TrimSpace(c.Query("market")))
	venue := strings.ToLower(strings.TrimSpace(c.Query("venue")))
	session := strings.ToLower(strings.TrimSpace(c.Query("session")))
	switch market {
	case "j", "krx":
		return "kr", "krx", venue == "" && session == ""
	case "nx", "nxt":
		return "kr", "nxt", venue == "" && session == ""
	case "un", "unified":
		return "kr", "unified", venue == "" && session == ""
	case "kr":
		if session != "" {
			return "", "", false
		}
		if venue == "krx" || venue == "nxt" || venue == "unified" {
			return "kr", venue, true
		}
	case "us":
		if venue != "" {
			return "", "", false
		}
		if session == "daytime" || session == "premarket" || session == "regular" || session == "after" {
			return "us", session, true
		}
	}
	return "", "", false
}

func lastKnownQuoteMatches(q marketdata.Quote, market, axis string) bool {
	actualMarket := "kr"
	if strings.HasPrefix(strings.ToLower(strings.TrimSpace(q.Market)), "us") {
		actualMarket = "us"
	}
	actualAxis := strings.ToLower(strings.TrimSpace(q.FeedMode))
	if actualMarket == "us" {
		actualAxis = strings.ToLower(strings.TrimSpace(q.SessionCode))
	}
	return actualMarket == market && actualAxis == axis
}

func lastKnownLiveDTO(q marketdata.Quote, market, axis string) lastKnownPriceDTO {
	price := q.Price
	var observed *string
	if q.RecvTs > 0 {
		value := time.UnixMilli(q.RecvTs).UTC().Format(time.RFC3339Nano)
		observed = &value
	}
	date := formatLastKnownDate(q.Date)
	quoted := quoteTimestamp(q.Date, q.TradeTime, q.TZ, q.KorDate, q.KorTime)
	return lastKnownPriceDTO{Kind: "live_tick", Market: market, Symbol: q.Code, QuoteAxis: axis, Price: &price, Source: "ls-redis", PriceDate: date, QuotedAt: quoted, ObservedAt: observed, StaleReason: "", DurableAt: nil}
}

func lastKnownRecordDTO(record marketdata.LastKnownRecord) (lastKnownPriceDTO, bool) {
	price, err := strconv.ParseFloat(strings.TrimSpace(record.Payload["price"]), 64)
	if err != nil || price <= 0 {
		return lastKnownPriceDTO{}, false
	}
	observed := record.ObservedAt
	durable := record.DurableAt
	return lastKnownPriceDTO{Kind: "snapshot", Market: record.Market, Symbol: record.Symbol, QuoteAxis: record.QuoteAxis, Price: &price, Source: "feed_snapshot", PriceDate: record.PriceDate, QuotedAt: record.QuotedAt, ObservedAt: &observed, StaleReason: "last_known_snapshot", DurableAt: &durable}, true
}

func lastKnownUnavailableDTO(market, symbol, axis, reason string) lastKnownPriceDTO {
	return lastKnownPriceDTO{Kind: "snapshot", Market: market, Symbol: symbol, QuoteAxis: axis, Price: nil, Source: "unavailable", QuotedAt: nil, ObservedAt: nil, StaleReason: reason, DurableAt: nil}
}

func formatLastKnownDate(value string) string {
	value = strings.ReplaceAll(strings.TrimSpace(value), "-", "")
	if len(value) == 8 {
		return value[:4] + "-" + value[4:6] + "-" + value[6:]
	}
	return ""
}

func quoteTimestamp(date, clock, zone, korDate, korTime string) *string {
	if korDate != "" && korTime != "" {
		date, clock, zone = korDate, korTime, "Asia/Seoul"
	}
	date = strings.ReplaceAll(strings.TrimSpace(date), "-", "")
	clock = strings.ReplaceAll(strings.TrimSpace(clock), ":", "")
	if len(clock) > 6 {
		clock = clock[:6]
	}
	if len(date) != 8 || len(clock) != 6 {
		return nil
	}
	location, err := time.LoadLocation(strings.TrimSpace(zone))
	if err != nil {
		return nil
	}
	parsed, err := time.ParseInLocation("20060102150405", date+clock, location)
	if err != nil {
		return nil
	}
	value := parsed.UTC().Format(time.RFC3339Nano)
	return &value
}
