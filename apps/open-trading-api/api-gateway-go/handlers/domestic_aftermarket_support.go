package handlers

// N18-A1/F exposes only whether the additional KRX aftermarket data contract is
// known. It is read-only metadata and never grants session or order authority.

import (
	"strings"
	"time"
)

const (
	domesticAftermarketFactRevision = "n18-broker-facts-20260919"
	domesticAftermarketEffective    = "20260914"
)

type DomesticAftermarketSupport struct {
	SchemaVersion int     `json:"schema_version"`
	Scope         string  `json:"scope"`
	FactRevision  string  `json:"fact_revision"`
	EffectiveFrom string  `json:"effective_from"`
	TradingDate   *string `json:"trading_date"`
	State         string  `json:"state"`
	Reason        string  `json:"reason"`
}

func domesticAftermarketSupport(rawDate string, calendarVerified bool) *DomesticAftermarketSupport {
	date, valid := normalizeAuthoritativeTradingDate(rawDate)
	out := &DomesticAftermarketSupport{
		SchemaVersion: 1,
		Scope:         "krx_aftermarket_extension",
		FactRevision:  domesticAftermarketFactRevision,
		EffectiveFrom: domesticAftermarketEffective,
		State:         "unavailable",
		Reason:        "calendar_unverified",
	}
	if valid {
		out.TradingDate = &date
	}
	if !valid || !calendarVerified {
		return out
	}
	if date < domesticAftermarketEffective {
		out.State = "not_effective"
		out.Reason = "before_effective_date"
		return out
	}
	out.Reason = "contracts_pending"
	return out
}

func normalizeAuthoritativeTradingDate(raw string) (string, bool) {
	raw = strings.TrimSpace(raw)
	format := "20060102"
	if len(raw) == 10 {
		format = "2006-01-02"
	}
	parsed, err := time.Parse(format, raw)
	if err != nil || parsed.Format(format) != raw {
		return "", false
	}
	return parsed.Format("20060102"), true
}
