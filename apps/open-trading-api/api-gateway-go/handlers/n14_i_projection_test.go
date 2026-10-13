package handlers

import (
	"bytes"
	"context"
	"encoding/json"
	"fmt"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"testing"
	"time"

	"github.com/gofiber/fiber/v2"
	"github.com/koreainvestment/open-trading-api/api-gateway-go/marketdata"
	portfoliomodel "github.com/koreainvestment/open-trading-api/api-gateway-go/portfolio"
	pricingmodel "github.com/koreainvestment/open-trading-api/api-gateway-go/pricing"
	"github.com/koreainvestment/open-trading-api/api-gateway-go/ussession"
)

func n14IProjectionAt(t *testing.T, deps *Deps, request projectionRequest, at time.Time) (projectionResponse, int) {
	t.Helper()
	app := fiber.New()
	app.Post("/projection", func(c *fiber.Ctx) error { return projectPortfolioCostsAt(c, deps, at) })
	raw, err := json.Marshal(request)
	if err != nil {
		t.Fatal(err)
	}
	response, err := app.Test(httptest.NewRequest(http.MethodPost, "/projection", bytes.NewReader(raw)))
	if err != nil {
		t.Fatal(err)
	}
	defer response.Body.Close()
	var envelope struct {
		Data projectionResponse `json:"data"`
	}
	_ = json.NewDecoder(response.Body).Decode(&envelope)
	return envelope.Data, response.StatusCode
}

func n14IEnableFixturePricing(t *testing.T, deps *Deps, accountRef string) {
	t.Helper()
	deps.PricingSettings.SetKnownAccounts(map[string]string{accountRef: "kiwoom"})
	for _, rowID := range []string{"kiwoom.kr.stock.krx", "kiwoom.kr.stock.nxt"} {
		if _, err := deps.PricingSettings.SavePatch(accountRef, "kiwoom", rowID, map[string]string{"/notional_rate": "0.0002"}); err != nil {
			t.Fatal(err)
		}
	}
}

type n14ICalendar map[string]marketCalendarLedgerEntry

func (calendar n14ICalendar) MarketLiveEntry(market, venue, date string) (marketCalendarLedgerEntry, error) {
	entry, ok := calendar[market+":"+venue+":"+date]
	if !ok {
		return marketCalendarLedgerEntry{}, fmt.Errorf("calendar_unverified")
	}
	return entry, nil
}

func n14ICalendarEntry(market, venue, date, state string) marketCalendarLedgerEntry {
	return marketCalendarLedgerEntry{
		Market: market, Venue: venue, Date: date, State: state, Basis: "confirmed",
		Proof: marketCalendarProof{ProofID: market + "-" + venue + "-" + date},
	}
}

func n14IAddCalendarDays(calendar n14ICalendar, market, venue string, states map[string]string) {
	for date, state := range states {
		calendar[market+":"+venue+":"+date] = n14ICalendarEntry(market, venue, date, state)
	}
}

func n14IProjectionRequest(accountRef, venue, market, axis, state string) projectionRequest {
	return projectionRequest{
		AccountRef: accountRef, VenueAxis: venue, ValuationBasis: "display",
		AxisStates: []projectionAxisStateRequest{{Market: market, Axis: axis, State: state}},
	}
}

func n14ICandleServer(t *testing.T, candles []storeCandleRow) *httptest.Server {
	t.Helper()
	return httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, _ *http.Request) {
		w.Header().Set("Content-Type", "application/json")
		_ = json.NewEncoder(w).Encode(storeCandleResponse{Candles: candles})
	}))
}

func n14IWriteLastKnown(t *testing.T, root, price, priceDate, quotedAt string) *marketdata.LastKnownReader {
	t.Helper()
	if err := os.MkdirAll(root, 0o750); err != nil {
		t.Fatal(err)
	}
	record := marketdata.LastKnownRecord{
		SchemaVersion: marketdata.LastKnownSchema, AssetKind: "equity", Market: "kr", Symbol: "005930",
		QuoteAxis: "krx", RecordKind: "trade", OriginalMarket: "kospi", PriceDate: priceDate,
		QuotedAt: &quotedAt, ObservedAt: quotedAt, DurableAt: quotedAt,
		Payload: map[string]string{"shcode": "005930", "kind": "trade", "price": price},
	}
	raw, err := json.Marshal(record)
	if err != nil {
		t.Fatal(err)
	}
	if err = os.WriteFile(filepath.Join(root, "journal.jsonl"), append(raw, '\n'), 0o640); err != nil {
		t.Fatal(err)
	}
	return marketdata.NewLastKnownReader(root)
}

func TestN14IDisplayServerReselectsClosedDailyCloseAndDerivesDirection(t *testing.T) {
	deps, _, accountRef := pricingFixtureDeps(t)
	n14IEnableFixturePricing(t, deps, accountRef)
	calendar := n14ICalendar{}
	for _, venue := range []string{"krx", "nxt"} {
		for date, state := range map[string]string{
			"20260918": calendarRuleOpen,
			"20260919": calendarRuleClosed,
			"20260920": calendarRuleClosed,
			"20260921": calendarRuleOpen,
		} {
			entry := n14ICalendarEntry("kr", venue, date, state)
			entry.Basis = "rule_projected"
			calendar["kr:"+venue+":"+date] = entry
		}
	}
	deps.OrderAuthority = &OrderAuthority{Calendar: calendar}
	server := n14ICandleServer(t, []storeCandleRow{
		{Date: "2026-09-17", Open: 110000, High: 110000, Low: 110000, Close: 110000, Volume: 1},
		{Date: "2026-09-18", Open: 90000, High: 90000, Low: 90000, Close: 90000, Volume: 1},
	})
	defer server.Close()
	deps.RustEngine = server.URL
	quotedAt := "2026-09-18T04:59:00Z"
	deps.LastKnownQuotes = n14IWriteLastKnown(t, t.TempDir(), "100000", "2026-09-18", quotedAt)

	openAt := time.Date(2026, 9, 18, 5, 0, 0, 0, time.UTC)
	openResult, status := n14IProjectionAt(t, deps, n14IProjectionRequest(accountRef, "J", "kr", "J", "closed"), openAt)
	if status != http.StatusOK || len(openResult.Projections) != 2 {
		t.Fatal(status, openResult)
	}
	openRow := openResult.Projections[0]
	if openRow.Source != "feed_snapshot" || openRow.AxisState != "open" || openRow.ProjectionPrice == nil || *openRow.ProjectionPrice != "100000" {
		t.Fatalf("open source=%+v", openRow)
	}

	closedAt := time.Date(2026, 9, 18, 7, 0, 0, 0, time.UTC)
	closedResult, status := n14IProjectionAt(t, deps, n14IProjectionRequest(accountRef, "J", "kr", "J", "open"), closedAt)
	if status != http.StatusOK || closedResult.NextRevaluationState != "scheduled" || closedResult.NextRevaluationAt == nil {
		t.Fatal(status, closedResult)
	}
	row := closedResult.Projections[0]
	if row.Source != "daily_close" || row.AxisState != "closed" || row.PriceDate != "2026-09-18" || row.PrevClose == nil || *row.PrevClose != "110000" || row.DayChangeDirection != "down" {
		t.Fatalf("closed source/direction=%+v", row)
	}
	want := time.Date(2026, 9, 21, 0, 0, 0, 0, time.UTC).Format(time.RFC3339Nano)
	if *closedResult.NextRevaluationAt != want {
		t.Fatalf("next=%s want=%s", *closedResult.NextRevaluationAt, want)
	}
}

func TestN14IClosedProjectionRequiresCurrentTradingDateDailyClose(t *testing.T) {
	for _, tc := range []struct {
		name       string
		storeDate  string
		wantSource string
		wantPrice  string
	}{
		{name: "stale daily close falls back to feed", storeDate: "2026-09-17", wantSource: "feed_snapshot", wantPrice: "70900"},
		{name: "current daily close wins", storeDate: "2026-09-18", wantSource: "daily_close", wantPrice: "70500"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			deps, _, accountRef := pricingFixtureDeps(t)
			n14IEnableFixturePricing(t, deps, accountRef)
			deps.OrderAuthority = &OrderAuthority{Calendar: n6Calendar{state: map[string]string{
				"krx": "KnownOpen", "nxt": "KnownOpen",
			}}}
			server := n14ICandleServer(t, []storeCandleRow{{Date: tc.storeDate, Open: 70500, High: 70500, Low: 70500, Close: 70500, Volume: 1}})
			defer server.Close()
			deps.RustEngine = server.URL
			quotedAt := "2026-09-18T06:30:00Z"
			deps.LastKnownQuotes = n14IWriteLastKnown(t, t.TempDir(), "70900", "2026-09-18", quotedAt)

			at := time.Date(2026, 9, 18, 6, 31, 0, 0, time.UTC)
			result, status := n14IProjectionAt(t, deps, n14IProjectionRequest(accountRef, "J", "kr", "J", "closed"), at)
			if status != http.StatusOK || len(result.Projections) == 0 {
				t.Fatal(status, result)
			}
			row := result.Projections[0]
			if row.Source != tc.wantSource || row.ProjectionPrice == nil || *row.ProjectionPrice != tc.wantPrice {
				t.Fatalf("source/price=%+v", row)
			}
		})
	}
}

// With no candle, feed, or dated holding snapshot, the display path must
// expose the missing price evidence instead of manufacturing a daily close.
func TestN14IDisplayCompletelyUnpricedAxis(t *testing.T) {
	calendar := n14ICalendar{}
	n14IAddCalendarDays(calendar, "kr", "krx", map[string]string{"20260918": calendarConfirmedOpen})
	deps := &Deps{OrderAuthority: &OrderAuthority{Calendar: calendar}}
	at := time.Date(2026, 9, 18, 7, 0, 0, 0, time.UTC)
	price, state, reason := projectionDisplayPrice(context.Background(), deps,
		portfoliomodel.Account{}, portfoliomodel.Holding{Market: "kr", Symbol: "005930"},
		"J", projectionAxisStateRequest{Market: "kr", Axis: "J", State: "closed"}, at)
	if state != "closed" || reason != "price_time_unknown" || price.TimeKnown || price.Source != "holding_snapshot" {
		t.Fatalf("state=%q reason=%q price=%+v", state, reason, price)
	}
}

func TestN14INextTransitionSkipsKRAndUSHolidays(t *testing.T) {
	kr := n14ICalendar{}
	states := map[string]string{
		"20260918": calendarConfirmedOpen,
		"20260919": calendarConfirmedClosed,
		"20260920": calendarConfirmedClosed,
		"20260921": calendarConfirmedOpen,
	}
	n14IAddCalendarDays(kr, "kr", "krx", states)
	n14IAddCalendarDays(kr, "kr", "nxt", states)
	krAt := time.Date(2026, 9, 18, 20, 30, 0, 0, kstZone)
	for _, tc := range []struct {
		axis string
		want time.Time
	}{{"J", time.Date(2026, 9, 21, 9, 0, 0, 0, kstZone)}, {"NX", time.Date(2026, 9, 21, 8, 0, 0, 0, kstZone)}, {"UN", time.Date(2026, 9, 21, 8, 0, 0, 0, kstZone)}} {
		got, reason := nextProjectionAxisTransition(kr, "kr", tc.axis, krAt)
		if reason != "" || got == nil || !got.Equal(tc.want) {
			t.Fatalf("KR %s got=%v reason=%s want=%v", tc.axis, got, reason, tc.want)
		}
	}

	us := n14ICalendar{}
	n14IAddCalendarDays(us, "us", "regular", map[string]string{
		"20260904": calendarConfirmedOpen,
		"20260905": calendarConfirmedClosed,
		"20260906": calendarConfirmedClosed,
		"20260907": calendarConfirmedClosed,
		"20260908": calendarConfirmedOpen,
	})
	usAt := time.Date(2026, 9, 4, 16, 30, 0, 0, ussession.Location())
	got, reason := nextProjectionAxisTransition(us, "us", "regular", usAt)
	want := time.Date(2026, 9, 8, 9, 30, 0, 0, ussession.Location())
	if reason != "" || got == nil || !got.Equal(want) {
		t.Fatalf("US got=%v reason=%s want=%v", got, reason, want)
	}
}

func TestN14ICalendarAbsenceIsTypedUnknown(t *testing.T) {
	deps, _, accountRef := pricingFixtureDeps(t)
	at := time.Date(2026, 9, 21, 1, 0, 0, 0, time.UTC)
	result, status := n14IProjectionAt(t, deps, n14IProjectionRequest(accountRef, "J", "kr", "J", "open"), at)
	if status != http.StatusOK || result.NextRevaluationAt != nil || result.NextRevaluationState != "unknown" || result.NextRevaluationReason != "calendar_unavailable" {
		t.Fatal(status, result)
	}
	if result.Projections[0].Reason != "axis_state_unknown" || result.Projections[0].Status != "unavailable" {
		t.Fatal(result.Projections)
	}
}

func TestN14IPreviousCloseWithoutPriorCandleStaysUnknown(t *testing.T) {
	deps, _, accountRef := pricingFixtureDeps(t)
	n14IEnableFixturePricing(t, deps, accountRef)
	calendar := n14ICalendar{}
	n14IAddCalendarDays(calendar, "kr", "krx", map[string]string{"20260918": calendarConfirmedOpen})
	deps.OrderAuthority = &OrderAuthority{Calendar: calendar}
	server := n14ICandleServer(t, []storeCandleRow{{Date: "2026-09-18", Open: 90000, High: 90000, Low: 90000, Close: 90000, Volume: 1}})
	defer server.Close()
	deps.RustEngine = server.URL
	at := time.Date(2026, 9, 18, 5, 0, 0, 0, time.UTC)
	quotedAt := at.Add(-time.Minute).Format(time.RFC3339Nano)
	deps.LastKnownQuotes = n14IWriteLastKnown(t, t.TempDir(), "100000", "2026-09-18", quotedAt)
	result, status := n14IProjectionAt(t, deps, n14IProjectionRequest(accountRef, "J", "kr", "J", "open"), at)
	if status != http.StatusOK || result.Projections[0].PrevClose != nil || result.Projections[0].DayChangeDirection != "unknown" {
		t.Fatal(status, result.Projections[0])
	}
}

func TestN14IUSPreviousCloseRequiresFinalStoreProof(t *testing.T) {
	serve := func(t *testing.T, candles []overseasChartEngineCandle) *httptest.Server {
		t.Helper()
		return httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, _ *http.Request) {
			w.Header().Set("Content-Type", "application/json")
			_ = json.NewEncoder(w).Encode(overseasChartEngineResponse{Symbol: "AAPL", Period: "D", Candles: candles})
		}))
	}
	price := validatedProjectionPrice{Price: "33", PriceDate: "2026-09-20", Axis: "regular"}
	holding := portfoliomodel.Holding{Market: "us", Symbol: "AAPL"}

	server := serve(t, []overseasChartEngineCandle{
		{LocalDate: "2026-09-17", Close: 34, Origin: "store", Finality: "final"},
		{LocalDate: "2026-09-18", Close: 35, Origin: "live", Finality: "final"},
		{LocalDate: "2026-09-19", Close: 36, Origin: "store", Finality: "provisional"},
	})
	previous, direction := projectionPreviousClose(&Deps{RustEngine: server.URL}, holding, "regular", price)
	server.Close()
	if previous == nil || *previous != "34" || direction != "down" {
		t.Fatalf("previous=%v direction=%s", previous, direction)
	}

	server = serve(t, []overseasChartEngineCandle{{LocalDate: "2026-09-19", Close: 36, Origin: "store", Finality: "provisional"}})
	previous, direction = projectionPreviousClose(&Deps{RustEngine: server.URL}, holding, "regular", price)
	server.Close()
	if previous != nil || direction != "unknown" {
		t.Fatalf("unproved previous=%v direction=%s", previous, direction)
	}
}

func TestN14IPriceTimeUnknownIsTypedUnavailable(t *testing.T) {
	deps, _, accountRef := pricingFixtureDeps(t)
	calendar := n14ICalendar{}
	n14IAddCalendarDays(calendar, "kr", "krx", map[string]string{"20260921": calendarConfirmedOpen})
	deps.OrderAuthority = &OrderAuthority{Calendar: calendar}
	cache, _ := deps.PortfolioRefresh.Latest()
	cache.Overview.Accounts[0].AsOf = time.Time{}
	if err := deps.PortfolioOverview.Write(cache); err != nil {
		t.Fatal(err)
	}
	deps.PortfolioRefresh = portfoliomodel.NewRefreshCoordinator(nil, deps.PortfolioOverview, nil)
	at := time.Date(2026, 9, 21, 1, 0, 0, 0, time.UTC)
	result, status := n14IProjectionAt(t, deps, n14IProjectionRequest(accountRef, "J", "kr", "J", "open"), at)
	if status != http.StatusOK || result.Projections[0].Reason != "price_time_unknown" || result.Projections[0].Status != "unavailable" {
		t.Fatal(status, result.Projections)
	}
}

func TestN14IStrictBasisStillRequiresActualQuoteTime(t *testing.T) {
	contract, err := pricingmodel.LoadFile("../../contracts/cost-pricing-defaults.json")
	if err != nil {
		t.Fatal(err)
	}
	_, err = contract.Resolve(pricingmodel.ResolveInput{Broker: "kiwoom", Market: "KR", ListingBoard: "KOSPI", InstrumentType: "stock", AccountType: "any", VenueAxis: "KRX", Side: "sell", Currency: "KRW", Price: "100", Quantity: "1", PurchaseAmount: "90", CalculatedAt: time.Now().UTC(), ValuationBasis: "strict"})
	if err == nil {
		t.Fatal("strict valuation accepted a missing projection_as_of")
	}
}

func TestN14IObservedCostExpiryUsesFirstInvalidNanosecond(t *testing.T) {
	contract, err := pricingmodel.LoadFile("../../contracts/cost-pricing-defaults.json")
	if err != nil {
		t.Fatal(err)
	}
	at := time.Date(2026, 9, 21, 1, 0, 0, 0, time.UTC)
	observedAt := at.Add(-10 * time.Second)
	input := pricingmodel.ResolveInput{Market: "KR", CalculatedAt: at, Observed: &pricingmodel.ObservedCost{ObservedAt: observedAt}}
	next := contract.NextRevaluationAt(input)
	want := observedAt.Add(time.Duration(contract.RuntimePolicy.BrokerProjectionTTLSeconds)*time.Second + time.Nanosecond)
	if next == nil || !next.Equal(want) {
		t.Fatal(next, want)
	}
}

func TestN14IObservedCostUpdateChangesValuationGeneration(t *testing.T) {
	deps, _, accountRef := pricingFixtureDeps(t)
	n14IEnableFixturePricing(t, deps, accountRef)
	at := time.Date(2026, 9, 21, 1, 0, 0, 0, time.UTC)
	quoted := at.Format(time.RFC3339Nano)
	request := projectionRequest{AccountRef: accountRef, VenueAxis: "J", ValuationBasis: "strict", Prices: []projectionPriceRequest{{Market: "kr", Symbol: "005930", Price: "100000", QuotedAt: &quoted, Axis: "J"}}}
	first, status := n14IProjectionAt(t, deps, request, at)
	if status != http.StatusOK {
		t.Fatal(status)
	}
	cache, _ := deps.PortfolioRefresh.Latest()
	holding := &cache.Overview.Accounts[0].Holdings[0]
	holding.BrokerProjectedCost = "2.34"
	holding.BrokerProjectionPrice = "100000"
	holding.BrokerProjectionQuantity = "10"
	holding.BrokerProjectionObservedAt = at
	holding.BrokerProjectionMode = "opaque_total"
	if err := deps.PortfolioOverview.Write(cache); err != nil {
		t.Fatal(err)
	}
	deps.PortfolioRefresh = portfoliomodel.NewRefreshCoordinator(nil, deps.PortfolioOverview, nil)
	second, status := n14IProjectionAt(t, deps, request, at)
	if status != http.StatusOK || first.ValuationGeneration == second.ValuationGeneration || first.RecalcIdentity == second.RecalcIdentity {
		t.Fatal(status, first.ValuationGeneration, second.ValuationGeneration)
	}
}
