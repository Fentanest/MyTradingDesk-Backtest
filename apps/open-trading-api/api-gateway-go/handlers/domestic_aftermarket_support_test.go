package handlers

import (
	"encoding/json"
	"os"
	"path/filepath"
	"testing"

	"github.com/gofiber/fiber/v2"
	"github.com/koreainvestment/open-trading-api/api-gateway-go/intraday"
)

func TestN18A1FAftermarketSupportMatchesFixtureRevision(t *testing.T) {
	var fixture struct {
		FactRevision string `json:"fact_revision"`
	}
	raw, err := os.ReadFile(filepath.Join("..", "..", "tests", "fixtures", "n18-broker-facts-20260919.json"))
	if err != nil {
		t.Fatal(err)
	}
	if err := json.Unmarshal(raw, &fixture); err != nil {
		t.Fatal(err)
	}
	if fixture.FactRevision != domesticAftermarketFactRevision {
		t.Fatalf("fact revision=%q", fixture.FactRevision)
	}
}

func TestN18A1FAftermarketSupportDateStatesAreStrictAndTimezoneIndependent(t *testing.T) {
	for _, timezone := range []string{"UTC", "Asia/Seoul", "America/New_York", "Pacific/Kiritimati"} {
		t.Run(timezone, func(t *testing.T) {
			t.Setenv("TZ", timezone)
			before := domesticAftermarketSupport("2026-09-13", true)
			if before.TradingDate == nil || *before.TradingDate != "20260913" || before.State != "not_effective" || before.Reason != "before_effective_date" {
				t.Fatalf("before=%+v", before)
			}
			effective := domesticAftermarketSupport("20260914", true)
			if effective.TradingDate == nil || *effective.TradingDate != "20260914" || effective.State != "unavailable" || effective.Reason != "contracts_pending" {
				t.Fatalf("effective=%+v", effective)
			}
			for _, raw := range []string{"", "2026-9-14", "20260230", "202609140"} {
				invalid := domesticAftermarketSupport(raw, true)
				if invalid.TradingDate != nil || invalid.State != "unavailable" || invalid.Reason != "calendar_unverified" {
					t.Fatalf("raw=%q support=%+v", raw, invalid)
				}
			}
			unverified := domesticAftermarketSupport("20260914", false)
			if unverified.TradingDate == nil || unverified.Reason != "calendar_unverified" {
				t.Fatalf("unverified=%+v", unverified)
			}
		})
	}
}

func TestN18A1FSeriesFactsAddsSiblingWithoutChangingCoreFacts(t *testing.T) {
	facts := engineSeriesFacts{
		TradingDate:     "20260914",
		EmptyReason:     "fixture empty reason",
		EmptyKind:       "axis_empty",
		LatestBarDate:   "20260911",
		CurrentBarState: "missing_final",
	}
	out := fiber.Map{"candles": []any{map[string]any{"c": 70000}}}
	seriesFactsJSON(facts, out)
	if out["empty_reason"] != facts.EmptyReason || out["empty_kind"] != facts.EmptyKind || out["latest_bar_date"] != facts.LatestBarDate || out["current_bar_state"] != facts.CurrentBarState {
		t.Fatalf("core facts changed: %#v", out)
	}
	if len(out["candles"].([]any)) != 1 {
		t.Fatalf("candles changed: %#v", out["candles"])
	}
	support, ok := out["aftermarket_support"].(*DomesticAftermarketSupport)
	if !ok || support.Reason != "contracts_pending" {
		t.Fatalf("support=%#v", out["aftermarket_support"])
	}

	expired := fiber.Map{}
	facts.Intraday = intraday.Unavailable("cache_authority_expired")
	seriesFactsJSON(facts, expired)
	support, ok = expired["aftermarket_support"].(*DomesticAftermarketSupport)
	if !ok || support.Reason != "calendar_unverified" {
		t.Fatalf("expired support=%#v", expired["aftermarket_support"])
	}
}
