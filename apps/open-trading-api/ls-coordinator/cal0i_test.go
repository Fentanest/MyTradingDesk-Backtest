package main

import "testing"

func TestCAL0iOnlyExactUSEquityPeriodsLeaveWeekendAdmission(t *testing.T) {
	for _, period := range []string{"3", "4", "5"} {
		for _, venue := range []string{"81", "82", "91", "", "BAD"} {
			req := executeFixture("g3204", "background", map[string]any{"g3204InBlock": map[string]any{"gubun": period, "exchcd": venue, "symbol": "AAPL", "keysymbol": venue + "AAPL"}})
			if !requiresWeekendWindow(req, LaneBackground) {
				t.Fatal("unmarked g3204 caller was exempted")
			}
			req.ConfirmedUSEquityPeriod = true
			req.Caller = "core-engine"
			required := requiresWeekendWindow(req, LaneBackground)
			if required != (venue != "81" && venue != "82") {
				t.Fatalf("%s/%s required=%t", venue, period, required)
			}
			if requiresWeekendWindow(req, LaneInteractive) {
				t.Fatal("live leg changed")
			}
		}
	}
	// 2026-10-22: US index (t3518) weeks are collected on weekdays like equities.
	for _, jgbn := range []string{"0", "1", "2"} {
		req := executeFixture("t3518", "background", map[string]any{"t3518InBlock": map[string]any{"jgbn": jgbn}})
		if requiresWeekendWindow(req, LaneBackground) {
			t.Fatalf("t3518 jgbn=%s still requires the weekend window", jgbn)
		}
	}
}
