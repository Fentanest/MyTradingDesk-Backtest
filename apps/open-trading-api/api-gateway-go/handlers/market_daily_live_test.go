package handlers

import (
	"maps"
	"net/http"
	"net/http/httptest"
	"strconv"
	"strings"
	"sync/atomic"
	"testing"
	"time"

	"github.com/koreainvestment/open-trading-api/api-gateway-go/marketdata"
)

// 확정봉 경로(/api/domestic-stock/quote/daily → fetchDailyChartFromStore)는 절대
// include_today 를 붙이지 않는다. 코어엔진 기본값이 0(확정봉만)이므로, 이 테스트가
// 깨지지 않는 한 LEAN 백테스터/NPS 평가/기존 데스크에 미확정 오늘 봉이 새지 않는다.
func TestConfirmedDailyStorePathNeverOptsIntoToday(t *testing.T) {
	resetDailyStoreNegativeCache()
	t.Cleanup(resetDailyStoreNegativeCache)

	var seen atomic.Value
	seen.Store("")
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		seen.Store(r.URL.RequestURI())
		w.Header().Set("Content-Type", "application/json")
		_, _ = w.Write([]byte(`{"candles":[{"date":"20260731","ts":1785456000,"open":1,"high":2,"low":1,"close":2,"volume":10,"unsettled":false}]}`))
	}))
	defer server.Close()

	deps := &Deps{RustEngine: server.URL}
	if rows := fetchDailyChartFromStore(deps, "000660", "J", "D", "", "", 0); len(rows) != 1 {
		t.Fatalf("expected 1 row, got %d", len(rows))
	}
	if uri := seen.Load().(string); strings.Contains(uri, "include_today") {
		t.Fatalf("confirmed-bar path must not opt into today's bar: %s", uri)
	}
}

func TestDailyLiveMdLastSeedRequiresEveryExactAxisGuard(t *testing.T) {
	now := time.Date(2026, 9, 4, 8, 20, 0, 0, time.FixedZone("KST", 9*60*60))
	facts := engineSeriesFacts{
		CurrentBarState: "missing_retryable", TradingDate: "2026-09-04",
		ExpectedSourceAxis: "N", LiveLegOutcome: "no_row",
	}
	status := map[string]string{
		"feed_mode": "nxt", "startup_state": "streaming", "shards": "2",
		"connected_shards": "2", "subscribed": "100",
		"observed_at_unix_ms": strconv.FormatInt(now.UnixMilli(), 10),
	}
	quote := marketdata.Quote{
		Code: "005930", FeedMode: "nxt", Price: 71000, Open: 70000, High: 72000,
		Low: 69000, AccVolume: 1234, Date: "20260904", TZ: "Asia/Seoul",
		RecvTs: now.UnixMilli(), Present: true,
	}
	seeded, source, gotFacts, ok := seedDomesticDailyFromSnapshot(
		[]dailyLiveCandle{{Ts: 1, Date: "20260903", O: 1, H: 1, L: 1, C: 1, V: 1}},
		quote, status, "nxt", "D", 10, facts, now,
	)
	if !ok || source != "md_last_seed" || len(seeded) != 2 || !seeded[1].Unsettled {
		t.Fatalf("valid exact-axis seed rejected: ok=%v source=%q candles=%+v", ok, source, seeded)
	}
	if gotFacts.CurrentBarState != "seeded" || gotFacts.CurrentBarSource != "md_last_seed" ||
		gotFacts.LiveLegOutcome != "no_row" || gotFacts.LiveLegRows != 0 {
		t.Fatalf("seed must preserve provider outcome and mark authority: %+v", gotFacts)
	}

	tests := []struct {
		name   string
		period string
		venue  string
		mutate func(*marketdata.Quote, map[string]string, *engineSeriesFacts)
	}{
		{name: "W is never seeded", period: "W", venue: "nxt"},
		{name: "snapshot axis mismatch", period: "D", venue: "nxt", mutate: func(q *marketdata.Quote, _ map[string]string, _ *engineSeriesFacts) { q.FeedMode = "unified" }},
		{name: "feed status axis mismatch", period: "D", venue: "nxt", mutate: func(_ *marketdata.Quote, s map[string]string, _ *engineSeriesFacts) { s["feed_mode"] = "unified" }},
		{name: "feed status alias is not exact", period: "D", venue: "nxt", mutate: func(_ *marketdata.Quote, s map[string]string, _ *engineSeriesFacts) { s["feed_mode"] = "N" }},
		{name: "feed dead", period: "D", venue: "nxt", mutate: func(_ *marketdata.Quote, s map[string]string, _ *engineSeriesFacts) { s["connected_shards"] = "1" }},
		{name: "feed status stale", period: "D", venue: "nxt", mutate: func(_ *marketdata.Quote, s map[string]string, _ *engineSeriesFacts) {
			s["observed_at_unix_ms"] = strconv.FormatInt(now.Add(-21*time.Second).UnixMilli(), 10)
		}},
		{name: "wrong trading date", period: "D", venue: "nxt", mutate: func(q *marketdata.Quote, _ map[string]string, _ *engineSeriesFacts) { q.Date = "20260903" }},
		{name: "snapshot alias is not exact", period: "D", venue: "nxt", mutate: func(q *marketdata.Quote, _ map[string]string, _ *engineSeriesFacts) { q.FeedMode = "N" }},
		{name: "snapshot stale", period: "D", venue: "nxt", mutate: func(q *marketdata.Quote, _ map[string]string, _ *engineSeriesFacts) {
			q.RecvTs = now.Add(-12*time.Hour - time.Millisecond).UnixMilli()
		}},
		{name: "snapshot from future", period: "D", venue: "nxt", mutate: func(q *marketdata.Quote, _ map[string]string, _ *engineSeriesFacts) {
			q.RecvTs = now.Add(6 * time.Second).UnixMilli()
		}},
		{name: "invalid OHLC", period: "D", venue: "nxt", mutate: func(q *marketdata.Quote, _ map[string]string, _ *engineSeriesFacts) { q.High = q.Price - 1 }},
		{name: "zero volume", period: "D", venue: "nxt", mutate: func(q *marketdata.Quote, _ map[string]string, _ *engineSeriesFacts) { q.AccVolume = 0 }},
		{name: "skipped provider leg", period: "D", venue: "nxt", mutate: func(_ *marketdata.Quote, _ map[string]string, f *engineSeriesFacts) { f.LiveLegOutcome = "skipped" }},
		{name: "requested axis mismatch", period: "D", venue: "krx"},
	}
	for _, tc := range tests {
		t.Run(tc.name, func(t *testing.T) {
			q, s, f := quote, maps.Clone(status), facts
			if tc.mutate != nil {
				tc.mutate(&q, s, &f)
			}
			if _, _, _, ok := seedDomesticDailyFromSnapshot(nil, q, s, tc.venue, tc.period, 10, f, now); ok {
				t.Fatal("guard failure unexpectedly seeded")
			}
		})
	}
}

func TestDailyLiveMdLastSeedNeverRelabelsAnyExactAxis(t *testing.T) {
	now := time.Date(2026, 9, 4, 9, 1, 0, 0, time.FixedZone("KST", 9*60*60))
	for _, tc := range []struct {
		venue string
		axis  string
	}{{"krx", "K"}, {"nxt", "N"}, {"unified", "U"}} {
		t.Run(tc.venue, func(t *testing.T) {
			facts := engineSeriesFacts{
				CurrentBarState: "missing_retryable", TradingDate: "2026-09-04",
				ExpectedSourceAxis: tc.axis, LiveLegOutcome: "error",
			}
			status := map[string]string{
				"feed_mode": tc.venue, "startup_state": "streaming", "shards": "1",
				"connected_shards": "1", "subscribed": "1",
				"observed_at_unix_ms": strconv.FormatInt(now.UnixMilli(), 10),
			}
			quote := marketdata.Quote{
				Present: true, FeedMode: tc.venue, Date: "20260904", TZ: "Asia/Seoul",
				RecvTs: now.UnixMilli(), Open: 100, High: 110, Low: 90, Price: 105, AccVolume: 1,
			}
			_, _, _, ok := seedDomesticDailyFromSnapshot(nil, quote, status, tc.venue, "D", 10, facts, now)
			if !ok {
				t.Fatal("exact axis was not seeded")
			}
			for _, wrongVenue := range []string{"krx", "nxt", "unified"} {
				if wrongVenue == tc.venue {
					continue
				}
				if _, _, _, wrongOK := seedDomesticDailyFromSnapshot(nil, quote, status, wrongVenue, "D", 10, facts, now); wrongOK {
					t.Fatalf("%s snapshot was relabeled as %s", tc.venue, wrongVenue)
				}
			}
		})
	}
}

// 라이브 경로만 명시적으로 옵트인하고, 요청 축(market)을 그대로 venue 로 넘긴다 —
// UN 라이브를 J 시리즈에 칠하는 축 혼입이 게이트웨이에서 생기지 않아야 한다.
func TestDailyLiveCandlesOptsInAndKeepsTheRequestedVenue(t *testing.T) {
	for _, tc := range []struct{ market, venue string }{
		{"J", "krx"},
		{"NX", "nxt"},
		{"UN", "unified"},
	} {
		var seen atomic.Value
		seen.Store("")
		server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
			seen.Store(r.URL.RequestURI())
			w.Header().Set("Content-Type", "application/json")
			_, _ = w.Write([]byte(`{"unsettled_count":1,"unsettled_source":"ls_t8451_exchgubun_K","candles":[
				{"date":"20260731","ts":1785456000,"open":1,"high":2,"low":1,"close":2,"volume":10,"unsettled":false},
				{"date":"20260803","ts":1785715200,"open":2,"high":3,"low":2,"close":3,"volume":4,"unsettled":true}]}`))
		}))

		candles, source, fetchErr, _ := fetchDailyLiveCandles(&Deps{RustEngine: server.URL}, "000660", tc.venue, "D", 4000, "", "")
		server.Close()

		if fetchErr != "" {
			t.Fatalf("%s: 정상 응답인데 실패 사유가 붙었다: %q", tc.market, fetchErr)
		}

		uri := seen.Load().(string)
		if !strings.Contains(uri, "include_today=1") {
			t.Fatalf("%s: live path must opt in: %s", tc.market, uri)
		}
		if !strings.Contains(uri, "venue="+tc.venue) {
			t.Fatalf("%s: venue must stay %s: %s", tc.market, tc.venue, uri)
		}
		if len(candles) != 2 || !candles[1].Unsettled || candles[0].Unsettled {
			t.Fatalf("%s: unsettled flag must survive the hop: %+v", tc.market, candles)
		}
		if source != "ls_t8451_exchgubun_K" {
			t.Fatalf("%s: unsettled_source must be passed through, got %q", tc.market, source)
		}
	}
}

// venueForMarket 이 데스크 세션 선택(J/NX/UN)을 축 그대로 옮기는지 고정.
func TestDailyLiveVenueMappingKeepsSessionAxis(t *testing.T) {
	for market, want := range map[string]string{"J": "krx", "NX": "nxt", "UN": "unified", "": "krx"} {
		if got := venueForMarket(market); got != want {
			t.Fatalf("venueForMarket(%q) = %q, want %q", market, got, want)
		}
	}
}

// 일봉 계열 period 정규화 — 분봉 토큰이 흘러들어와도 D 로 떨어져 이 경로가 분봉을
// 흉내내지 않는다(분봉은 /minute-candles 가 따로 처리).
func TestNormalizeDailyPeriod(t *testing.T) {
	for raw, want := range map[string]string{
		"": "D", "d": "D", "D": "D", "1d": "D",
		"w": "W", "weekly": "W", "1mo": "M", "M": "M", "y": "Y", "1y": "Y",
		"15m": "D",
	} {
		if got := normalizeDailyPeriod(raw); got != want {
			t.Fatalf("normalizeDailyPeriod(%q) = %q, want %q", raw, got, want)
		}
	}
}

// 코어엔진이 응답하지 않으면 **빈 배열이 아니라 사유**가 나가야 한다.
// 사유 없이 빈 배열을 주면 클라이언트가 "이 축엔 봉이 없다"로 읽고 세션 폴백을
// 타서 통합 차트가 말없이 정규장 차트로 바뀐다(CLAUDE.md 11).
func TestDailyLiveReportsFetchFailureInsteadOfSilentlyEmptying(t *testing.T) {
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		w.WriteHeader(http.StatusInternalServerError)
	}))
	defer server.Close()

	candles, _, fetchErr, _ := fetchDailyLiveCandles(&Deps{RustEngine: server.URL}, "000660", "unified", "D", 6000, "", "")
	if len(candles) != 0 {
		t.Fatalf("실패했는데 봉이 나왔다: %+v", candles)
	}
	if fetchErr == "" {
		t.Fatal("실패 사유가 비어 있다 — 조용한 세션 폴백이 다시 생긴다")
	}
	if !strings.Contains(fetchErr, "500") {
		t.Fatalf("사유에 상태코드가 없다: %q", fetchErr)
	}
}
