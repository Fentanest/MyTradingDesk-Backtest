package handlers

// OS-3 (onswitch-followups-plan v3): M12 — readAuctions must re-query the
// order-session authority once md:session's announced boundary has passed.
// Fixture: the md:session published before the boundary (Redis) disagrees
// with the authority after the boundary. The poll endpoint and the desk SSE
// initial / change / timer emissions all consume readAuctions.
//
// marketdata.Client is a concrete Redis client, so these tests need an
// isolated REDIS_TEST_URL (loopback, a DB without md:session). They write only
// md:session and the auction keys of code os3Code, and delete them after.
import (
	"bufio"
	"context"
	"encoding/json"
	"fmt"
	"io"
	"net"
	"net/http"
	"net/http/httptest"
	"os"
	"strings"
	"testing"
	"time"

	"github.com/gofiber/fiber/v2"
	"github.com/koreainvestment/open-trading-api/api-gateway-go/marketdata"
	"github.com/redis/go-redis/v9"
)

const os3Code = "999991"

type os3Calendar struct{ windows []boundaryWindow }

func (c os3Calendar) MarketLiveEntry(market, venue, date string) (marketCalendarLedgerEntry, error) {
	if venue != "krx" {
		return marketCalendarLedgerEntry{}, fmt.Errorf("calendar_unverified")
	}
	e := marketCalendarLedgerEntry{Market: market, Venue: venue, Date: date, State: calendarConfirmedOpen, Basis: "confirmed"}
	e.Proof.ProofID = "os3-proof"
	e.BoundaryOverrides = &boundaryOverrides{Windows: c.windows}
	return e, nil
}

type os3Scenario struct {
	session  map[string]any    // md:session published BEFORE the boundary
	calendar os3Calendar       // authority AFTER the boundary
	fields   map[string]string // feed hash for os3Code
}

func os3Midnight(t time.Time) time.Time {
	k := t.In(kstZone)
	return time.Date(k.Year(), k.Month(), k.Day(), 0, 0, 0, 0, kstZone)
}
func os3Clamp(t, day time.Time) time.Time {
	if t.Before(day) {
		return day
	}
	if end := day.Add(24 * time.Hour); t.After(end) {
		return end
	}
	return t
}
func os3Clock(t, day time.Time) string {
	s := int(t.Sub(day) / time.Second)
	return fmt.Sprintf("%02d:%02d:%02d", s/3600, s/60%60, s%60)
}
func os3Fields(phase string, start, end, source time.Time) map[string]string {
	k := func(t time.Time) string { return t.In(kstZone).Format(time.RFC3339) }
	return map[string]string{"schema_version": "1", "symbol": os3Code, "venue": "krx", "activation_id": "os3:A", "state": "available",
		"source_time": k(source), "recv_ts": fmt.Sprint(source.Add(500 * time.Millisecond).UnixMilli()), "phase": phase,
		"window_start": k(start), "window_end": k(end), "trading_date": source.In(kstZone).Format("20060102"),
		"expected_price": "71000", "expected_volume": "0", "expected_ask_qty": "0", "expected_bid_qty": "0", "lifecycle_revision": "2"}
}

// windowStart: a closing auction opens at boundary. Redis (published before)
// still says krx_phase=regular; the authority after the boundary says
// closing_auction. Correct: available. Without the re-query: session_unknown.
func os3WindowStart(boundary, published time.Time) os3Scenario {
	day := os3Midnight(boundary)
	end := os3Clamp(boundary.Add(10*time.Minute), day)
	windows := []AuctionWindow{{"closing_auction", boundary, end}}
	return os3Scenario{
		session: map[string]any{"calendar_state": "KnownOpen", "market_trading_date": day.Format("20060102"), "krx_phase": "regular",
			"ts_kst": published.In(kstZone).Format(time.RFC3339), "auction_windows": map[string][]AuctionWindow{"krx": windows},
			"next_boundary": map[string]time.Time{"krx": boundary}},
		calendar: os3Calendar{[]boundaryWindow{
			{WindowCode: "regular", Start: os3Clock(os3Clamp(boundary.Add(-time.Hour), day), day), End: os3Clock(boundary, day)},
			{WindowCode: "closing_auction", Start: os3Clock(boundary, day), End: os3Clock(end, day)},
		}},
		fields: os3Fields("closing_auction", boundary, end, boundary),
	}
}

// overrideLeak: Redis (published before) still carries an opening window to
// boundary+10m; the authority after the boundary (special-day override) ended
// it at boundary. Correct: ended, no value. Without the re-query the stale
// opening value is served as available.
func os3OverrideLeak(boundary, published time.Time) os3Scenario {
	day := os3Midnight(boundary)
	start := os3Clamp(boundary.Add(-10*time.Minute), day)
	staleEnd := os3Clamp(boundary.Add(10*time.Minute), day)
	return os3Scenario{
		session: map[string]any{"calendar_state": "KnownOpen", "market_trading_date": day.Format("20060102"), "krx_phase": "opening_auction",
			"ts_kst": published.In(kstZone).Format(time.RFC3339), "auction_windows": map[string][]AuctionWindow{"krx": {{"opening_auction", start, staleEnd}}},
			"next_boundary": map[string]time.Time{"krx": boundary}},
		calendar: os3Calendar{[]boundaryWindow{
			{WindowCode: "opening_auction", Start: os3Clock(start, day), End: os3Clock(boundary, day)},
			{WindowCode: "regular", Start: os3Clock(boundary, day), End: os3Clock(os3Clamp(boundary.Add(time.Hour), day), day)},
		}},
		fields: os3Fields("opening_auction", start, staleEnd, boundary.Add(-time.Second)),
	}
}

func os3Redis(t *testing.T) (*redis.Client, *marketdata.Client) {
	t.Helper()
	raw := os.Getenv("REDIS_TEST_URL")
	if raw == "" {
		t.Skip("REDIS_TEST_URL required: marketdata.Client reads md:session and auction keys from Redis")
	}
	opt, err := redis.ParseURL(raw)
	if err != nil {
		t.Fatal(err)
	}
	host, _, err := net.SplitHostPort(opt.Addr)
	if err != nil || (host != "localhost" && (net.ParseIP(host) == nil || !net.ParseIP(host).IsLoopback())) {
		t.Fatalf("OS-3 fixture requires a loopback test Redis: %q", opt.Addr)
	}
	ctx := context.Background()
	rdb := redis.NewClient(opt)
	if err := rdb.Ping(ctx).Err(); err != nil {
		t.Fatal(err)
	}
	if n, _ := rdb.Exists(ctx, "md:session").Result(); n != 0 {
		rdb.Close()
		t.Fatal("REDIS_TEST_URL DB already holds md:session; refusing a non-isolated DB")
	}
	bus, err := marketdata.New(raw)
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() {
		_ = rdb.Del(ctx, "md:session", "md:auction-indication:active:krx:"+os3Code, "md:auction-indication:krx:"+os3Code).Err()
		_ = bus.Close()
		_ = rdb.Close()
	})
	return rdb, bus
}
func os3Load(t *testing.T, rdb *redis.Client, sc os3Scenario) {
	t.Helper()
	ctx := context.Background()
	raw, _ := json.Marshal(sc.session)
	if err := rdb.Set(ctx, "md:session", raw, time.Minute).Err(); err != nil {
		t.Fatal(err)
	}
	if err := rdb.Set(ctx, "md:auction-indication:active:krx:"+os3Code, "os3:A", time.Minute).Err(); err != nil {
		t.Fatal(err)
	}
	if err := rdb.HSet(ctx, "md:auction-indication:krx:"+os3Code, sc.fields).Err(); err != nil {
		t.Fatal(err)
	}
}

// The wall-clock endpoints call time.Now(); keep the fixture day stable.
func os3WallNow(t *testing.T) time.Time {
	t.Helper()
	now := time.Now()
	if s := now.Sub(os3Midnight(now)); s < 2*time.Minute || s > 24*time.Hour-2*time.Minute {
		t.Skip("within 2 minutes of KST midnight: trading date would change mid-test")
	}
	return now
}
func os3Deps(t *testing.T, bus *marketdata.Client, sc os3Scenario) *Deps {
	return &Deps{DataRoot: t.TempDir(), MarketData: bus, OrderAuthority: &OrderAuthority{Calendar: sc.calendar}}
}
func os3Available(t *testing.T, where string, got AuctionDTO, price, phase string) {
	t.Helper()
	if got.State != "available" || got.ExpectedPrice == nil || *got.ExpectedPrice != price || got.Phase == nil || *got.Phase != phase {
		raw, _ := json.Marshal(got)
		t.Fatalf("%s: want available %s/%s from the post-boundary authority, got %s", where, phase, price, raw)
	}
}

func TestOS3M12ReadAuctionsRequeriesAuthorityAfterBoundary(t *testing.T) {
	rdb, bus := os3Redis(t)
	t.Setenv("FEED_AUCTION_INDICATION", "on")
	boundary := auctionTestTime("15:20:00")
	now := boundary.Add(500 * time.Millisecond)
	t.Run("window_start", func(t *testing.T) {
		sc := os3WindowStart(boundary, boundary.Add(-time.Second))
		os3Load(t, rdb, sc)
		got := readAuctions(context.Background(), os3Deps(t, bus, sc), []string{os3Code}, "krx", now)
		os3Available(t, "readAuctions", got[0], "71000", "closing_auction")
	})
	t.Run("override_leak", func(t *testing.T) {
		sc := os3OverrideLeak(boundary, boundary.Add(-time.Second))
		os3Load(t, rdb, sc)
		got := readAuctions(context.Background(), os3Deps(t, bus, sc), []string{os3Code}, "krx", now)[0]
		if got.State != "ended" || got.Reason == nil || *got.Reason != "outside_auction" || got.ExpectedPrice != nil {
			raw, _ := json.Marshal(got)
			t.Fatalf("stale pre-boundary window served after the authority ended it: %s", raw)
		}
	})
}

// poll: market_auction.go marketAuctionIndication -> readAuctions.
func TestOS3M12PollConsumesBoundaryRequery(t *testing.T) {
	rdb, bus := os3Redis(t)
	t.Setenv("FEED_AUCTION_INDICATION", "on")
	now := os3WallNow(t)
	boundary := now.Truncate(time.Second).Add(-2 * time.Second)
	sc := os3WindowStart(boundary, boundary.Add(-time.Second))
	os3Load(t, rdb, sc)
	app := fiber.New()
	app.Get("/auction", marketAuctionIndication(os3Deps(t, bus, sc)))
	resp, err := app.Test(httptest.NewRequest("GET", "/auction?codes="+os3Code+"&market=J", nil), 5000)
	if err != nil {
		t.Fatal(err)
	}
	defer resp.Body.Close()
	raw, _ := io.ReadAll(resp.Body)
	var out struct{ Items []AuctionDTO }
	if resp.StatusCode != 200 || json.Unmarshal(raw, &out) != nil || len(out.Items) != 1 {
		t.Fatalf("%d %s", resp.StatusCode, raw)
	}
	os3Available(t, "poll", out.Items[0], "71000", "closing_auction")
}

type os3Event struct {
	at   time.Time
	name string
	dto  AuctionDTO
}

// os3Stream serves the real desk orderbook-stream handler on a loopback
// listener and returns its auction events.
func os3Stream(t *testing.T, d *Deps) <-chan os3Event {
	t.Helper()
	app := fiber.New()
	app.Get("/orderbook-stream", marketRedisOrderbookStream(d))
	listener, err := net.Listen("tcp", "127.0.0.1:0")
	if err != nil {
		t.Fatal(err)
	}
	go func() { _ = app.Listener(listener) }()
	ctx, cancel := context.WithCancel(context.Background())
	req, _ := http.NewRequestWithContext(ctx, "GET", "http://"+listener.Addr().String()+"/orderbook-stream?codes="+os3Code+"&market=J", nil)
	resp, err := http.DefaultClient.Do(req)
	if err != nil {
		cancel()
		t.Fatal(err)
	}
	if resp.StatusCode != 200 {
		cancel()
		t.Fatalf("SSE status %d", resp.StatusCode)
	}
	events := make(chan os3Event, 16)
	go func() {
		defer close(events)
		reader := bufio.NewReader(resp.Body)
		var name, data string
		for {
			line, err := reader.ReadString('\n')
			if err != nil {
				return
			}
			line = strings.TrimRight(line, "\r\n")
			switch {
			case strings.HasPrefix(line, "event: "):
				name = strings.TrimPrefix(line, "event: ")
			case strings.HasPrefix(line, "data: "):
				data = strings.TrimPrefix(line, "data: ")
			case line == "" && name == "auction":
				var dto AuctionDTO
				_ = json.Unmarshal([]byte(data), &dto)
				events <- os3Event{time.Now(), name, dto}
				name, data = "", ""
			case line == "":
				name, data = "", ""
			}
		}
	}()
	t.Cleanup(func() {
		cancel()
		resp.Body.Close()
		_ = app.ShutdownWithTimeout(time.Second)
	})
	return events
}
func os3Next(t *testing.T, events <-chan os3Event, within time.Duration, what string) os3Event {
	t.Helper()
	select {
	case e, ok := <-events:
		if !ok {
			t.Fatalf("%s: stream closed", what)
		}
		return e
	case <-time.After(within):
		t.Fatalf("%s: no auction event within %v", what, within)
	}
	return os3Event{}
}

// SSE initial snapshot (market_redis.go emitAuctions at subscribe).
func TestOS3M12SSEInitialConsumesBoundaryRequery(t *testing.T) {
	rdb, bus := os3Redis(t)
	t.Setenv("FEED_AUCTION_INDICATION", "on")
	now := os3WallNow(t)
	boundary := now.Truncate(time.Second).Add(-2 * time.Second)
	sc := os3WindowStart(boundary, boundary.Add(-time.Second))
	os3Load(t, rdb, sc)
	events := os3Stream(t, os3Deps(t, bus, sc))
	os3Available(t, "SSE initial", os3Next(t, events, 3*time.Second, "initial").dto, "71000", "closing_auction")
}

// SSE boundary timer: connected before the boundary, the timer armed from
// md:session wakes at the edge and must re-query the authority.
func TestOS3M12SSEBoundaryTimerConsumesRequery(t *testing.T) {
	rdb, bus := os3Redis(t)
	t.Setenv("FEED_AUCTION_INDICATION", "on")
	now := os3WallNow(t)
	boundary := now.Truncate(time.Second).Add(2 * time.Second)
	sc := os3WindowStart(boundary, now)
	os3Load(t, rdb, sc)
	events := os3Stream(t, os3Deps(t, bus, sc))
	first := os3Next(t, events, 3*time.Second, "initial")
	if !first.at.Before(boundary) || first.dto.State != "ended" || first.dto.Reason == nil || *first.dto.Reason != "outside_auction" {
		t.Skipf("initial snapshot not observed before the boundary (slow start): %+v", first)
	}
	e := os3Next(t, events, 4*time.Second, "boundary timer")
	if e.at.Before(boundary) {
		t.Fatalf("event before the boundary: %+v", e)
	}
	os3Available(t, "SSE boundary timer", e.dto, "71000", "closing_auction")
}

// SSE change (pubsub wake) after the boundary, then a quiet hash change that
// only the steady timer can observe; both must use the re-queried authority.
func TestOS3M12SSEChangeAndTimerConsumeRequery(t *testing.T) {
	rdb, bus := os3Redis(t)
	t.Setenv("FEED_AUCTION_INDICATION", "on")
	now := os3WallNow(t)
	boundary := now.Truncate(time.Second).Add(-2 * time.Second)
	sc := os3WindowStart(boundary, boundary.Add(-time.Second))
	os3Load(t, rdb, sc)
	events := os3Stream(t, os3Deps(t, bus, sc))
	os3Next(t, events, 3*time.Second, "initial") // asserted by the initial test
	ctx := context.Background()
	hash := "md:auction-indication:krx:" + os3Code
	// The steady timer was just re-armed for ~1s; a sub-600ms event is the pubsub path.
	if err := rdb.HSet(ctx, hash, "expected_price", "71100").Err(); err != nil {
		t.Fatal(err)
	}
	published := time.Now()
	if err := rdb.Publish(ctx, "md:auctiontick:krx:"+os3Code, "{}").Err(); err != nil {
		t.Fatal(err)
	}
	e := os3Next(t, events, 600*time.Millisecond, "pubsub change")
	os3Available(t, "SSE change", e.dto, "71100", "closing_auction")
	if lag := e.at.Sub(published); lag >= 600*time.Millisecond {
		t.Fatalf("change arrived via timer, not pubsub: %v", lag)
	}
	if err := rdb.HSet(ctx, hash, "expected_price", "71200").Err(); err != nil { // no publish
		t.Fatal(err)
	}
	os3Available(t, "SSE steady timer", os3Next(t, events, 3*time.Second, "steady timer").dto, "71200", "closing_auction")
}
