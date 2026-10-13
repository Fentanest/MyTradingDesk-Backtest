package handlers

import (
	"context"
	"encoding/json"
	"math/big"
	"os"
	"path/filepath"
	"strconv"
	"strings"
	"sync"
	"time"

	"github.com/gofiber/fiber/v2"
	"github.com/koreainvestment/open-trading-api/api-gateway-go/marketdata"
)

const auctionCapability = "auction_indication_v1"

func auctionEnabled() bool {
	return strings.EqualFold(strings.TrimSpace(os.Getenv("FEED_AUCTION_INDICATION")), "on")
}
func auctionCapabilities() []string {
	if auctionEnabled() {
		return []string{auctionCapability}
	}
	return []string{}
}

type AuctionDTO struct {
	SchemaVersion int     `json:"schema_version"`
	Symbol        string  `json:"symbol"`
	Venue         string  `json:"venue"`
	State         string  `json:"state"`
	Reason        *string `json:"reason"`
	Phase         *string `json:"phase"`
	// LS hotime has no trading date: the feed attaches the receive date in KST.
	SourceTime     *string `json:"source_time"`
	RecvTs         *int64  `json:"recv_ts"`
	ActivationID   *string `json:"activation_id"`
	ExpectedPrice  *string `json:"expected_price"`
	ExpectedVolume *string `json:"expected_volume"`
	ChangeSign     *string `json:"change_sign"`
	Change         *string `json:"change"`
	ChangeRate     *string `json:"change_rate"`
	ExpectedAsk    *string `json:"expected_ask"`
	ExpectedBid    *string `json:"expected_bid"`
	ExpectedAskQty *string `json:"expected_ask_qty"`
	ExpectedBidQty *string `json:"expected_bid_qty"`
}

func auctionString(s string) *string {
	if s == "" {
		return nil
	}
	return &s
}
func auctionDecimal(s string, nonnegative bool) *string {
	if s == "" {
		return nil
	}
	for i, c := range s {
		if c == '.' || (i == 0 && (c == '-' || c == '+')) {
			continue
		}
		if c < '0' || c > '9' {
			return nil
		}
	}
	n, ok := new(big.Rat).SetString(s)
	if !ok || (nonnegative && n.Sign() < 0) {
		return nil
	}
	return &s
}
func resolveAuction(code, venue string, enabled bool, snap marketdata.AuctionSnapshot, session map[string]any, now time.Time) AuctionDTO {
	out := AuctionDTO{SchemaVersion: 1, Symbol: code, Venue: venue, State: "unavailable"}
	fail := func(state, reason string) AuctionDTO {
		out.State = state
		out.Reason = auctionString(reason)
		return out
	}
	if !enabled {
		return fail("unavailable", "disabled")
	}
	if venue == "nxt" {
		return fail("unavailable", "unverified_key_format")
	}
	if venue != "krx" && venue != "unified" {
		return fail("unavailable", "unsupported_venue")
	}
	var authority struct {
		Phase   string                     `json:"krx_phase"`
		Date    string                     `json:"market_trading_date"`
		State   string                     `json:"calendar_state"`
		Ts      time.Time                  `json:"ts_kst"`
		Windows map[string][]AuctionWindow `json:"auction_windows"`
	}
	raw, _ := json.Marshal(session)
	_ = json.Unmarshal(raw, &authority)
	windows, known := authority.Windows[venue]
	if !known || (authority.State != "KnownOpen" && authority.State != "KnownClosed") || authority.Date != now.In(kstZone).Format("20060102") || authority.Ts.IsZero() || now.Sub(authority.Ts) > 15*time.Second || authority.Ts.After(now.Add(2*time.Second)) {
		return fail("unavailable", "session_unknown")
	}
	var current *AuctionWindow
	for _, w := range windows {
		if !now.Before(w.Start) && now.Before(w.End) {
			copy := w
			current = &copy
			break
		}
	}
	if current == nil {
		return fail("ended", "outside_auction")
	}
	if authority.State != "KnownOpen" || authority.Phase != current.Phase {
		return fail("unavailable", "session_unknown")
	}
	out.Phase = auctionString(current.Phase)
	if snap.Active == "" {
		return fail("invalidated", "no_activation")
	}
	out.ActivationID = auctionString(snap.Active)
	f := snap.Fields
	if len(f) == 0 {
		return fail("stale", "expired")
	}
	if f["activation_id"] != snap.Active {
		return fail("invalidated", "activation_mismatch")
	}
	if f["symbol"] != code || f["venue"] != venue {
		return fail("unavailable", "axis_mismatch")
	}
	if f["state"] != "available" {
		switch f["state"] {
		case "pending", "unconfirmed", "unavailable", "stale", "ended", "invalidated":
			return fail(f["state"], f["reason"])
		default:
			return fail("unavailable", "invalid_state")
		}
	}
	source, err := time.Parse(time.RFC3339, f["source_time"])
	recv, recvErr := strconv.ParseInt(f["recv_ts"], 10, 64)
	if err != nil || recvErr != nil || source.After(time.UnixMilli(recv).Add(2*time.Second)) || source.Before(current.Start) || !source.Before(current.End) || f["phase"] != current.Phase || f["window_start"] != current.Start.Format(time.RFC3339) || f["window_end"] != current.End.Format(time.RFC3339) || f["trading_date"] != authority.Date {
		return fail("unavailable", "source_window_mismatch")
	}
	if time.UnixMilli(recv).Sub(source) > 10*time.Second {
		return fail("stale", "delayed")
	}
	price := auctionDecimal(f["expected_price"], true)
	if price == nil {
		return fail("unavailable", "sentinel")
	}
	n, _ := new(big.Rat).SetString(*price)
	if n.Sign() == 0 {
		return fail("unavailable", "sentinel")
	}
	volume := auctionDecimal(f["expected_volume"], true)
	if volume == nil || auctionDecimal(f["expected_ask_qty"], true) == nil || auctionDecimal(f["expected_bid_qty"], true) == nil {
		return fail("unavailable", "invalid_quantity")
	}
	out.State = "available"
	out.SourceTime = auctionString(f["source_time"])
	out.RecvTs = &recv
	out.ExpectedPrice = price
	out.ExpectedVolume = volume
	out.ChangeSign = auctionDecimal(f["change_sign"], true)
	out.Change = auctionDecimal(f["change"], false)
	out.ChangeRate = auctionDecimal(f["change_rate"], false)
	out.ExpectedAsk = auctionDecimal(f["expected_ask"], true)
	out.ExpectedBid = auctionDecimal(f["expected_bid"], true)
	out.ExpectedAskQty = auctionDecimal(f["expected_ask_qty"], true)
	out.ExpectedBidQty = auctionDecimal(f["expected_bid_qty"], true)
	return out
}
func readAuctions(ctx context.Context, d *Deps, codes []string, venue string, now time.Time) []AuctionDTO {
	enabled := auctionEnabled()
	var session map[string]any
	if enabled && d.MarketData != nil {
		session, _ = d.MarketData.Session(ctx)
		session = refreshAuctionAuthority(d.OrderAuthority, session, venue, now)
	}
	out := make([]AuctionDTO, 0, len(codes))
	for _, code := range codes {
		var snap marketdata.AuctionSnapshot
		if enabled && d.MarketData != nil {
			snap, _ = d.MarketData.AuctionSnapshot(ctx, venue, code)
		}
		out = append(out, resolveAuction(code, venue, enabled, snap, session, now))
	}
	return out
}

// At an announced edge, ask the same authority used by order-session directly.
// Do not infer the new phase from local hours or stale Redis phase data.
func refreshAuctionAuthority(authority *OrderAuthority, session map[string]any, venue string, now time.Time) map[string]any {
	var timing struct {
		Next map[string]time.Time `json:"next_boundary"`
	}
	raw, _ := json.Marshal(session)
	_ = json.Unmarshal(raw, &timing)
	edge := timing.Next[venue]
	if edge.IsZero() || now.Before(edge) {
		return session
	}
	if authority == nil {
		return nil
	}
	p := authority.Session("kr", now)
	return map[string]any{
		"calendar_state": p.CalendarState, "market_trading_date": p.MarketTradingDate,
		"krx_phase": p.Venues["krx"].Phase, "ts_kst": now.In(kstZone).Format(time.RFC3339),
		"auction_windows": p.AuctionWindows, "next_boundary": p.NextBoundary,
	}
}

func marketAuctionIndication(d *Deps) fiber.Handler {
	return func(c *fiber.Ctx) error {
		codes := parseRealtimeCodes(c.Query("codes"))
		if len(codes) == 0 {
			return errJSON(c, 400, "codes query required")
		}
		venue := lsBusVenue(c.Context(), d)
		if requested := strings.TrimSpace(c.Query("market")); requested != "" {
			venue = venueForMarket(requested)
		}
		if auctionEnabled() {
			noteDeskAuctionDemand(d, codes, venue, time.Now())
		}
		return c.JSON(fiber.Map{"schema_version": 1, "capabilities": auctionCapabilities(), "items": readAuctions(c.Context(), d, codes, venue, time.Now())})
	}
}

var deskAuctionDemandMu sync.Mutex

func noteDeskAuctionDemand(d *Deps, codes []string, venue string, now time.Time) {
	if d == nil || (venue != "krx" && venue != "nxt" && venue != "unified") {
		return
	}
	path := filepath.Join(defaultDataRootValue(d.DataRoot), "shared", "market-feed", "desk-auction-demand.json")
	deskAuctionDemandMu.Lock()
	defer deskAuctionDemandMu.Unlock()
	file := struct {
		SchemaVersion int                  `json:"schema_version"`
		Entries       map[string]time.Time `json:"entries"`
	}{1, map[string]time.Time{}}
	if raw, err := os.ReadFile(path); err == nil {
		if json.Unmarshal(raw, &file) != nil || file.SchemaVersion != 1 {
			file.SchemaVersion = 1
			file.Entries = map[string]time.Time{}
		}
	}
	if file.Entries == nil {
		file.Entries = map[string]time.Time{}
	}
	for key, until := range file.Entries {
		if !until.After(now) {
			delete(file.Entries, key)
		}
	}
	for _, code := range codes {
		if realtimeSymbolIDPattern.MatchString("kr:" + code) {
			file.Entries["kr:"+code+"|"+venue] = now.Add(deskOrderbookDemandTTL)
		}
	}
	if os.MkdirAll(filepath.Dir(path), 0755) == nil {
		_ = writeJSONAtomically(path, file)
	}
}

// Snapshot immediately, then reevaluate on pubsub and independently of frames.
// A boundary timer reads the SAME authority windows as the snapshot predicate.
func auctionWakeDelay(session map[string]any, venue string, now time.Time) time.Duration {
	delay := time.Second
	var v struct {
		Next    map[string]time.Time       `json:"next_boundary"`
		Windows map[string][]AuctionWindow `json:"auction_windows"`
	}
	raw, _ := json.Marshal(session)
	_ = json.Unmarshal(raw, &v)
	edges := []time.Time{v.Next[venue]}
	for _, w := range v.Windows[venue] {
		edges = append(edges, w.Start, w.End)
	}
	for _, edge := range edges {
		if d := edge.Sub(now); d > 0 && d < delay {
			delay = d
		}
	}
	return delay
}

// Emits the shared poll predicate's DTOs, including no-frame state transitions.
type auctionEmitter struct{ last map[string]string }

func (e *auctionEmitter) emit(s *sseStream, items []AuctionDTO) bool {
	if e.last == nil {
		e.last = map[string]string{}
	}
	for _, item := range items {
		raw, _ := json.Marshal(item)
		key := string(raw)
		if e.last[item.Symbol] != key {
			if !s.Emit("auction", item) {
				return false
			}
			e.last[item.Symbol] = key
		}
	}
	return true
}
