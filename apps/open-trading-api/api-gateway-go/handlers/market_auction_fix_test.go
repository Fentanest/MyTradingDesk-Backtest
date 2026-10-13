package handlers

import (
	"testing"
	"time"
)

func TestN13R6FixIlliquidIndicationSurvivesNoFrames(t *testing.T) {
	snap, session, now := auctionGatewayFixture()
	later := now.Add(9 * time.Minute)
	session["ts_kst"] = later.Format(time.RFC3339) // authority is live, symbol is quiet
	if got := resolveAuction("005930", "krx", true, snap, session, later); got.State != "available" || got.ExpectedPrice == nil || *got.ExpectedPrice != "72400" {
		t.Fatalf("quiet symbol lost value: %+v", got)
	}
	snap.Fields["recv_ts"] = jsonNumber(now.Add(11 * time.Second).UnixMilli())
	if got := resolveAuction("005930", "krx", true, snap, session, later); got.State != "stale" || *got.Reason != "delayed" {
		t.Fatal("receive-time delay guard lost", got)
	}
}

func TestN13R6FixGatewayRefreshesAtAuthorityBoundary(t *testing.T) {
	for _, tc := range []struct {
		venue, phase string
		edge         time.Time
	}{
		{"krx", "opening_auction", auctionTestTime("09:30:00")},
		{"unified", "closing_auction", auctionTestTime("15:20:00")},
	} {
		t.Run(tc.venue+tc.phase, func(t *testing.T) {
			authority := &OrderAuthority{Calendar: auctionOverrideReader{}}
			old := map[string]any{"krx_phase": "regular", "next_boundary": map[string]time.Time{tc.venue: tc.edge}}
			if got := refreshAuctionAuthority(authority, old, tc.venue, tc.edge.Add(-time.Millisecond)); got["krx_phase"] != "regular" {
				t.Fatal("refreshed early")
			}
			fresh := refreshAuctionAuthority(authority, old, tc.venue, tc.edge)
			if fresh["krx_phase"] != tc.phase {
				t.Fatal(fresh)
			}
			if got := refreshAuctionAuthority(nil, old, tc.venue, tc.edge); got != nil {
				t.Fatal("missing authority promoted stale phase")
			}
			unknown := refreshAuctionAuthority(&OrderAuthority{}, old, tc.venue, tc.edge)
			snap, _, _ := auctionGatewayFixture()
			if got := resolveAuction("005930", tc.venue, true, snap, unknown, tc.edge); got.State != "unavailable" || *got.Reason != "session_unknown" {
				t.Fatal(got)
			}
		})
	}
}
