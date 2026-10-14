package handlers

// N1 domestic-index freshness authority. Product reads consume only the durable
// KIS CTCA0903R opnd_yn evidence collected by MarketCalendarService. Calling Toss
// from a read path, weekday arithmetic, and candle bucket labels were rejected:
// none is the canonical KRX proof and a read must never trigger provider I/O. If
// the cache is absent or malformed, callers fail closed instead of presenting an
// old store row as live. `display to` remains the UI range ceiling.

import (
	"context"
	"fmt"
	"sort"
	"strings"
	"time"

	"github.com/gofiber/fiber/v2"
)

const indexCalendarFinalityWait = 10 * time.Minute

type indexCalendarBoundary struct {
	Date      string
	CloseAt   time.Time
	Source    string
	CheckedAt time.Time
}

func latestConfirmedKRXTradingDay(ctx context.Context, d *Deps, now time.Time) (indexCalendarBoundary, error) {
	_ = ctx
	if d == nil || d.MarketCalendar == nil {
		return indexCalendarBoundary{}, fmt.Errorf("KIS KR market calendar ledger is unavailable")
	}
	days, err := d.MarketCalendar.krDays()
	if err != nil {
		return indexCalendarBoundary{}, fmt.Errorf("KIS KR market calendar ledger: %w", err)
	}
	candidates := make([]indexCalendarBoundary, 0, len(days))
	for _, day := range days {
		if day.OpenYN != "Y" || len(day.Date) != 8 {
			continue
		}
		date, err := time.ParseInLocation("20060102", day.Date, kstZone)
		if err != nil {
			continue
		}
		closeAt := date.Add(15*time.Hour + 30*time.Minute)
		if day.Date >= now.In(kstZone).Format("20060102") {
			if day.Date > now.In(kstZone).Format("20060102") {
				continue
			}
			entry, err := d.MarketCalendar.MarketDateEntry("kr", "krx", day.Date)
			if err != nil {
				return indexCalendarBoundary{}, err
			}
			if officialTagged(entry) {
				end := ""
				for _, w := range oa(entry.Proof.Official.Entry["windows"]) {
					if oo(w)["window_code"] == "regular" {
						end = osText(oo(w)["end"])
					}
				}
				closeAt, err = time.ParseInLocation("20060102 15:04:05", day.Date+" "+end, kstZone)
				if err != nil {
					return indexCalendarBoundary{}, fmt.Errorf("KRX regular schedule unavailable for %s", day.Date)
				}
			}
		}
		if now.Before(closeAt.Add(indexCalendarFinalityWait)) {
			continue
		}
		candidates = append(candidates, indexCalendarBoundary{
			Date: day.Date, CloseAt: closeAt, Source: day.Source, CheckedAt: now,
		})
	}
	if len(candidates) == 0 {
		return indexCalendarBoundary{}, fmt.Errorf("KIS KR market calendar ledger has no finalized open day")
	}
	sort.Slice(candidates, func(left, right int) bool { return candidates[left].Date < candidates[right].Date })
	return candidates[len(candidates)-1], nil
}

func completionDate(displayTo string, boundary indexCalendarBoundary) string {
	to := strings.TrimSpace(displayTo)
	if len(to) == 8 && to < boundary.Date {
		return to
	}
	return boundary.Date
}

func addIndexFreshness(payload fiber.Map, rows []any, boundary indexCalendarBoundary) fiber.Map {
	dataAsOf := ""
	for _, item := range rows {
		date := mapString(asMap(item), "stck_bsop_date")
		if len(date) == 8 && date > dataAsOf {
			dataAsOf = date
		}
	}
	payload["calendar_source"] = boundary.Source
	payload["expected_data_as_of"] = boundary.Date
	payload["data_as_of"] = dataAsOf
	if dataAsOf >= boundary.Date {
		payload["freshness"] = "fresh"
		delete(payload, "stale_reason")
		return payload
	}
	payload["freshness"] = "stale"
	payload["stale"] = true
	payload["stale_reason"] = fmt.Sprintf("candle-store data_as_of=%s is behind confirmed KRX trading day %s", dataAsOf, boundary.Date)
	return payload
}

func indexUnavailable(c *fiber.Ctx, outputKey, reason string, boundary *indexCalendarBoundary) error {
	payload := fiber.Map{
		"rt_cd": "1", "msg_cd": "STORE_UNAVAILABLE", "msg1": reason,
		"source": "candle-store", outputKey: []any{}, "unavailable": true,
		"unavailable_reason": reason, "data_as_of": "", "freshness": "unavailable",
		"stale_reason": reason,
	}
	if boundary != nil {
		payload["calendar_source"] = boundary.Source
		payload["expected_data_as_of"] = boundary.Date
	}
	return c.Status(fiber.StatusServiceUnavailable).JSON(payload)
}
