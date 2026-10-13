package handlers

import (
	"bufio"
	"bytes"
	"context"
	"encoding/json"
	"github.com/gofiber/fiber/v2"
	"github.com/koreainvestment/open-trading-api/api-gateway-go/marketdata"
	"io"
	"net/http/httptest"
	"os"
	"path/filepath"
	"strings"
	"testing"
	"time"
)

func auctionTestTime(s string) time.Time {
	v, e := time.Parse(time.RFC3339, "2026-09-25T"+s+"+09:00")
	if e != nil {
		panic(e)
	}
	return v
}
func auctionGatewayFixture() (marketdata.AuctionSnapshot, map[string]any, time.Time) {
	now := auctionTestTime("08:50:00")
	session := map[string]any{"calendar_state": "KnownOpen", "market_trading_date": "20260925", "ts_kst": now.Format(time.RFC3339), "krx_phase": "opening_auction", "auction_windows": map[string][]AuctionWindow{"krx": {{"opening_auction", auctionTestTime("08:30:00"), auctionTestTime("09:00:00")}}, "unified": {{"opening_auction", auctionTestTime("08:30:00"), auctionTestTime("09:00:00")}}}}
	fields := map[string]string{"symbol": "005930", "venue": "krx", "activation_id": "boot:7:1:1", "state": "available", "source_time": now.Format(time.RFC3339), "recv_ts": "1790293800000", "expected_price": "72400", "expected_volume": "0", "expected_ask_qty": "0", "expected_bid_qty": "0", "phase": "opening_auction", "trading_date": "20260925", "window_start": auctionTestTime("08:30:00").Format(time.RFC3339), "window_end": auctionTestTime("09:00:00").Format(time.RFC3339)}
	fields["recv_ts"] = jsonNumber(now.UnixMilli())
	return marketdata.AuctionSnapshot{Active: fields["activation_id"], Fields: fields}, session, now
}
func jsonNumber(v int64) string { raw, _ := json.Marshal(v); return string(raw) }
func TestN13U10PublicDTOStatesClearAllValues(t *testing.T) {
	for _, tc := range []struct {
		name, state, reason string
		mutate              func(*marketdata.AuctionSnapshot, map[string]any)
	}{
		{"valid_zero", "available", "", func(*marketdata.AuctionSnapshot, map[string]any) {}},
		{"pending", "pending", "", func(s *marketdata.AuctionSnapshot, _ map[string]any) { s.Fields["state"] = "pending" }},
		{"no_frame", "unconfirmed", "no_frame", func(s *marketdata.AuctionSnapshot, _ map[string]any) {
			s.Fields["state"] = "unconfirmed"
			s.Fields["reason"] = "no_frame"
		}},
		{"invalidated", "invalidated", "no_activation", func(s *marketdata.AuctionSnapshot, _ map[string]any) { s.Active = "" }},
		{"new_owner", "invalidated", "activation_mismatch", func(s *marketdata.AuctionSnapshot, _ map[string]any) { s.Active = "B" }},
		{"expired", "stale", "expired", func(s *marketdata.AuctionSnapshot, _ map[string]any) { s.Fields = nil }},
		{"axis", "unavailable", "axis_mismatch", func(s *marketdata.AuctionSnapshot, _ map[string]any) { s.Fields["venue"] = "unified" }},
		{"unknown", "unavailable", "session_unknown", func(_ *marketdata.AuctionSnapshot, s map[string]any) { s["calendar_state"] = "Unknown" }},
		{"missing_authority", "unavailable", "session_unknown", func(_ *marketdata.AuctionSnapshot, s map[string]any) { delete(s, "auction_windows") }},
		{"sentinel", "unavailable", "sentinel", func(s *marketdata.AuctionSnapshot, _ map[string]any) { s.Fields["expected_price"] = "0" }},
		{"bad_quantity", "unavailable", "invalid_quantity", func(s *marketdata.AuctionSnapshot, _ map[string]any) { s.Fields["expected_volume"] = "NaN" }},
		{"negative_quantity", "unavailable", "invalid_quantity", func(s *marketdata.AuctionSnapshot, _ map[string]any) { s.Fields["expected_volume"] = "-1" }},
		{"missing_quantity", "unavailable", "invalid_quantity", func(s *marketdata.AuctionSnapshot, _ map[string]any) { delete(s.Fields, "expected_volume") }},
		{"old_date", "unavailable", "source_window_mismatch", func(s *marketdata.AuctionSnapshot, _ map[string]any) { s.Fields["trading_date"] = "20260924" }},
	} {
		t.Run(tc.name, func(t *testing.T) {
			snap, session, now := auctionGatewayFixture()
			tc.mutate(&snap, session)
			out := resolveAuction("005930", "krx", true, snap, session, now)
			if out.State != tc.state || (out.Reason != nil && *out.Reason != tc.reason) {
				t.Fatalf("%+v", out)
			}
			raw, _ := json.Marshal(out)
			var dto map[string]any
			_ = json.Unmarshal(raw, &dto)
			for _, key := range []string{"expected_price", "expected_volume", "change_sign", "change", "change_rate", "expected_ask", "expected_bid", "expected_ask_qty", "expected_bid_qty"} {
				if out.State != "available" && dto[key] != nil {
					t.Fatal("leaked value", key)
				}
			}
			if out.State == "available" && (out.ExpectedVolume == nil || *out.ExpectedVolume != "0") {
				t.Fatal("zero coerced to missing")
			}
			if snap.Active == "" && out.ActivationID != nil {
				t.Fatal("non-null inactive ID")
			}
		})
	}
}
func TestN13U10NoFrameEndUnknownAndOverride(t *testing.T) {
	snap, session, now := auctionGatewayFixture()
	end := auctionTestTime("09:00:00")
	session["next_boundary"] = map[string]time.Time{"krx": end}
	session["ts_kst"] = end.Add(-time.Second).Format(time.RFC3339)
	if got := auctionWakeDelay(session, "krx", end.Add(-100*time.Millisecond)); got != 100*time.Millisecond {
		t.Fatal(got)
	}
	if out := resolveAuction("005930", "krx", true, snap, session, end); out.State != "ended" || out.ExpectedPrice != nil {
		t.Fatal(out)
	}
	if out := resolveAuction("005930", "krx", true, snap, nil, now); out.State != "unavailable" {
		t.Fatal(out)
	}
	session["ts_kst"] = now.Format(time.RFC3339)
	session["auction_windows"] = map[string][]AuctionWindow{"krx": {{"opening_auction", auctionTestTime("09:30:00"), auctionTestTime("10:00:00")}}}
	if out := resolveAuction("005930", "krx", true, snap, session, now); out.State != "ended" {
		t.Fatal("fixed schedule fallback", out)
	}
}
func TestN13U10PollOffCapabilityAndNoDemand(t *testing.T) {
	t.Setenv("FEED_AUCTION_INDICATION", "")
	if auctionEnabled() || len(auctionCapabilities()) != 0 {
		t.Fatal("default must be off")
	}
	t.Setenv("FEED_AUCTION_INDICATION", "off")
	d := &Deps{DataRoot: t.TempDir()}
	app := fiber.New()
	app.Get("/auction", marketAuctionIndication(d))
	resp, err := app.Test(httptest.NewRequest("GET", "/auction?codes=005930,000660&market=J", nil))
	if err != nil {
		t.Fatal(err)
	}
	defer resp.Body.Close()
	raw, _ := io.ReadAll(resp.Body)
	var out struct {
		Version      int `json:"schema_version"`
		Capabilities []string
		Items        []AuctionDTO
	}
	if json.Unmarshal(raw, &out) != nil {
		t.Fatal(string(raw))
	}
	if resp.StatusCode != 200 || out.Version != 1 || len(out.Capabilities) != 0 || len(out.Items) != 2 || out.Items[0].Symbol != "005930" || out.Items[1].Symbol != "000660" {
		t.Fatal(string(raw))
	}
	for _, v := range out.Items {
		if v.State != "unavailable" || *v.Reason != "disabled" {
			t.Fatal(v)
		}
	}
	if _, err := os.Stat(filepath.Join(d.DataRoot, "shared")); !os.IsNotExist(err) {
		t.Fatal("off created demand")
	}
	t.Setenv("FEED_AUCTION_INDICATION", "on")
	if len(auctionCapabilities()) != 1 {
		t.Fatal("capability")
	}
	snap, session, now := auctionGatewayFixture()
	if out := resolveAuction("005930", "nxt", true, snap, session, now); *out.Reason != "unverified_key_format" {
		t.Fatal(out)
	}
}
func TestN13U10PollDemandRefreshAndSelectedAxis(t *testing.T) {
	t.Setenv("FEED_AUCTION_INDICATION", "on")
	root := t.TempDir()
	d := &Deps{DataRoot: root}
	now := auctionTestTime("08:50:00")
	noteDeskAuctionDemand(d, []string{"005930"}, "krx", now)
	noteDeskAuctionDemand(d, []string{"005930"}, "krx", now.Add(80*time.Second))
	raw, err := os.ReadFile(filepath.Join(root, "shared", "market-feed", "desk-auction-demand.json"))
	if err != nil {
		t.Fatal(err)
	}
	var file struct{ Entries map[string]time.Time }
	_ = json.Unmarshal(raw, &file)
	if len(file.Entries) != 1 || !file.Entries["kr:005930|krx"].After(now.Add(90*time.Second)) {
		t.Fatal(string(raw))
	}
	// New poll works without any stream. The bus default unified cannot override J.
	app := fiber.New()
	app.Get("/auction", marketAuctionIndication(d))
	resp, err := app.Test(httptest.NewRequest("GET", "/auction?codes=000660&market=J", nil))
	if err != nil {
		t.Fatal(err)
	}
	resp.Body.Close()
	raw, _ = os.ReadFile(filepath.Join(root, "shared", "market-feed", "desk-auction-demand.json"))
	if !strings.Contains(string(raw), "kr:000660|krx") {
		t.Fatal(string(raw))
	}
	items := readAuctions(context.Background(), d, []string{"005930", "000660"}, "krx", now)
	for _, v := range items {
		if v.State != "unavailable" || *v.Reason != "session_unknown" {
			t.Fatal(v)
		}
	}
}

type auctionOverrideReader struct{}

func (auctionOverrideReader) MarketLiveEntry(market, venue, date string) (marketCalendarLedgerEntry, error) {
	e, _ := (n6Calendar{}).MarketLiveEntry(market, venue, date)
	if venue == "krx" {
		e.BoundaryOverrides = &boundaryOverrides{Windows: []boundaryWindow{{WindowCode: "opening_auction", Start: "09:30:00", End: "10:00:00"}, {WindowCode: "closing_auction", Start: "15:20:00", End: "15:30:00"}}}
	}
	return e, nil
}
func TestN13U10OrderSessionExtensionAndStableRevision(t *testing.T) {
	now := auctionTestTime("09:45:00")
	a := &OrderAuthority{Calendar: auctionOverrideReader{}, Now: func() time.Time { return now }}
	before := a.Session("kr", now)
	after := a.Session("kr", now.Add(time.Second))
	if before.Revision != after.Revision || before.Venues["krx"].Phase != "opening_auction" || before.AuctionWindows["krx"][0].Start.Format("15:04:05") != "09:30:00" || before.NextBoundary["krx"].Format("15:04:05") != "10:00:00" {
		t.Fatalf("%+v\n%+v", before, after)
	}
	raw, _ := json.Marshal(before)
	var old struct {
		Market            string
		MarketTradingDate string `json:"market_trading_date"`
		Venues            map[string]struct{ State, Phase string }
	}
	_ = json.Unmarshal(raw, &old)
	if old.Market != "kr" || old.MarketTradingDate != "20260925" || old.Venues["krx"].Phase != "opening_auction" {
		t.Fatal("old fields lost", string(raw))
	}
	unknown := ProjectMarketSession(nil, "kr", now)
	if len(unknown.AuctionWindows) != 0 {
		t.Fatal("guessed authority")
	}
}

func TestN13U10SSESnapshotAndNoFrameTransitionsMatchPoll(t *testing.T) {
	snap, session, now := auctionGatewayFixture()
	var wire bytes.Buffer
	stream := &sseStream{w: bufio.NewWriter(&wire)}
	emitter := auctionEmitter{}
	poll := resolveAuction("005930", "krx", true, snap, session, now)
	if !emitter.emit(stream, []AuctionDTO{poll}) {
		t.Fatal("snapshot")
	}
	raw, _ := json.Marshal(poll)
	if wire.String() != "event: auction\ndata: "+string(raw)+"\n\n" {
		t.Fatal(wire.String())
	}
	if !emitter.emit(stream, []AuctionDTO{poll}) || strings.Count(wire.String(), "event: auction") != 1 {
		t.Fatal("duplicate snapshot")
	}
	for _, kind := range []string{"invalidated", "expired", "unknown", "ended"} {
		snap, session, now = auctionGatewayFixture()
		switch kind {
		case "invalidated":
			snap.Active = ""
		case "expired":
			snap.Fields = nil
		case "unknown":
			session = nil
		case "ended":
			now = auctionTestTime("09:00:00")
			session["ts_kst"] = now.Format(time.RFC3339)
		}
		item := resolveAuction("005930", "krx", true, snap, session, now)
		if !emitter.emit(stream, []AuctionDTO{item}) {
			t.Fatal(kind)
		}
		if item.ExpectedPrice != nil {
			t.Fatal("old value", kind)
		}
	}
	if strings.Count(wire.String(), "event: auction") != 5 {
		t.Fatal(wire.String())
	}
}
