package handlers

import (
	"math"
	"strconv"
	"strings"
	"time"
)

func previousBusinessDateKST(now time.Time) time.Time {
	year, month, day := now.In(kstZone).Date()
	date := time.Date(year, month, day, 0, 0, 0, 0, kstZone)
	for {
		date = date.AddDate(0, 0, -1)
		if weekday := date.Weekday(); weekday != time.Saturday && weekday != time.Sunday {
			return date
		}
	}
}

func investorHistoryQueryDateKST(now time.Time) time.Time {
	current := now.In(kstZone)
	year, month, day := current.Date()
	today := time.Date(year, month, day, 0, 0, 0, 0, kstZone)

	switch current.Weekday() {
	case time.Saturday, time.Sunday:
		return previousBusinessDateKST(current)
	}

	if current.Hour() > 15 || (current.Hour() == 15 && current.Minute() >= 40) {
		return today
	}

	return previousBusinessDateKST(current)
}

// normalizeStockCode strips the domestic A prefix only when its suffix is numeric.
// Unconditional stripping was rejected because it corrupts US tickers such as AMZN.
func normalizeStockCode(code string) string {
	code = strings.ToUpper(strings.TrimSpace(code))
	if code == "" {
		return ""
	}
	allDigits := func(value string) bool {
		if value == "" {
			return false
		}
		for _, r := range value {
			if r < '0' || r > '9' {
				return false
			}
		}
		return true
	}
	if withoutPrefix := strings.TrimPrefix(code, "A"); allDigits(withoutPrefix) {
		code = withoutPrefix
	}
	if !allDigits(code) {
		return code
	}
	if len(code) < 6 {
		code = strings.Repeat("0", 6-len(code)) + code
	}
	if len(code) > 6 {
		return ""
	}
	return code
}

func firstNonEmpty(row map[string]any, keys ...string) string {
	for _, key := range keys {
		if value := asString(row[key]); value != "" {
			return value
		}
	}
	return ""
}

func parseMillionKRW(value any) int64 {
	return parseInt64Loose(value) * 1_000_000
}

func parseInt64Loose(value any) int64 {
	text := strings.TrimSpace(strings.ReplaceAll(asString(value), ",", ""))
	if text == "" {
		return 0
	}
	parsed, err := strconv.ParseInt(text, 10, 64)
	if err != nil {
		return 0
	}
	return parsed
}

func parseFloat64Loose(value any) float64 {
	text := strings.TrimSpace(strings.ReplaceAll(asString(value), ",", ""))
	if text == "" {
		return 0
	}
	parsed, err := strconv.ParseFloat(text, 64)
	if err != nil {
		return 0
	}
	return math.Round(parsed*100) / 100
}

func clampInt(value, minValue, maxValue int) int {
	if value < minValue {
		return minValue
	}
	if value > maxValue {
		return maxValue
	}
	return value
}
