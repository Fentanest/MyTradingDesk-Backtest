package handlers

import (
	"bufio"
	"context"
	"encoding/json"
	"fmt"
	"strconv"
	"strings"
	"time"

	"github.com/gofiber/fiber/v2"

	"github.com/koreainvestment/open-trading-api/api-gateway-go/marketdata"
)

// RegisterMarketRedis wires /api/markets/realtime/* served from the LS realtime
// Redis bus (ls-market-feed producer). This is the automatic realtime market-data
// boundary. When MarketData is nil (no REDIS_URL), routes report unavailable.
func RegisterMarketRedis(g fiber.Router, d *Deps) {
	capture := newCandleRequestCaptureFromEnv()
	g.Get("/prices", marketRedisPrices(d))
	g.Get("/candles", capture.wrap("get", marketRedisCandles(d)))
	g.Post("/candles/batch", capture.wrap("batch", marketRedisCandleBatch(d)))
	// 분봉 상세차트: 과거=DB 캔들스토어 + 오늘=LS 피드 병합(KIS 미사용).
	g.Get("/minute-candles/:code", marketMinuteCandles(d))
	// 일/주/월/년봉 상세차트: 과거=DB 캔들스토어 + 오늘=LS t8451 미확정 봉.
	// 무캐시 — /quote/daily의 6시간 캐시에 오늘 봉을 실으면 값이 얼어붙는다.
	g.Get("/daily-candles/:code", marketDailyLiveCandles(d))
	g.Get("/stream", marketRedisStream(d))
	g.Get("/orderbook", marketRedisOrderbook(d))
	g.Get("/orderbook-stream", marketRedisOrderbookStream(d))
	g.Get("/auction-indication", marketAuctionIndication(d))
	g.Get("/session", marketRedisSession(d))
	g.Get("/order-session", func(c *fiber.Ctx) error {
		c.Set("Cache-Control", "no-store")
		return c.JSON(d.OrderAuthority.Session(c.Query("market", "kr"), d.OrderAuthority.now()))
	})
	g.Get("/status", marketRedisStatus(d))
	// F1 A1: 실시간 키 현황·종목 키 이동·지금 반영(market_realtime_keys.go).
	g.Get("/keys", marketRealtimeKeys(d))
	g.Post("/assignments", marketRealtimeAssign(d))
	g.Post("/reconnect", marketRealtimeReconnect(d))
	g.Get("/vi", marketRedisVI(d))
	g.Get("/market-status", marketRedisMarketStatus(d))
	// 시장 전체 투자자 매매추이(LS BMT/UBT) — 조회형 t1602 경로는 그대로 두고
	// 추가되는 실시간 경로다(market_redis_investor.go).
	g.Get("/investor", marketRedisInvestor(d))
	g.Get("/investor-stream", marketRedisInvestorStream(d))
}

// marketRedisCandles serves the realtime 1m bars the feed rolls from live ticks
// (md:candle:{code}:1m). Consumers (core-engine eval/preview) merge these "today"
// bars with the persistent candle store and aggregate to higher timeframes.
func marketRedisCandles(d *Deps) fiber.Handler {
	return func(c *fiber.Ctx) error {
		if d.MarketData == nil {
			return redisUnavailable(c)
		}
		codes := parseRealtimeCodes(c.Query("codes"))
		if len(codes) == 0 {
			return errJSON(c, fiber.StatusBadRequest, "codes query required")
		}
		busVenue := lsBusVenue(c.Context(), d)
		requested := strings.TrimSpace(c.Query("market"))
		requestedVenue := busVenue
		if requested != "" {
			requestedVenue = venueForMarket(requested)
		}
		serving := requested == "" || requestedVenue == busVenue
		if !serving {
			// A rolled candle has no per-row venue dimension. Returning the active
			// bus under another requested axis would turn integrated trades into
			// J/NX evidence, so an exact-axis consumer receives an empty payload.
			return c.JSON(fiber.Map{
				"source": "ls-redis", "candles": fiber.Map{}, "bus_venue": busVenue,
				"requested_venue": requestedVenue, "serving": false,
			})
		}
		bars, err := d.MarketData.BatchCandles(c.Context(), codes)
		if err != nil {
			return errJSON(c, fiber.StatusBadGateway, "redis market-data error: "+err.Error())
		}
		return c.JSON(fiber.Map{
			"source": "ls-redis", "candles": bars, "bus_venue": busVenue,
			"requested_venue": requestedVenue, "serving": true,
		})
	}
}

// sseHeartbeatInterval 은 모든 SSE 스트림이 `event: hb` 를 내보내는 주기다.
//
// 소비자의 "파이프가 살아 있나" 임계치는 이 값에서 유도된다(프런트
// `ORDERBOOK_PIPE_FRESHNESS_MS` = 이 주기 × 2 + 여유). **여기를 바꾸면 그쪽도
// 같이 바꿔야 한다** — 임계치가 주기보다 짧아지면 정상 스트림이 끊긴 것으로
// 보인다.
//
// 5초인 이유: 검출 지연이 주기의 두 배 남짓이라 15초면 진짜 끊김을 25초 뒤에야
// 안다. 비용은 접속당 초당 12바이트 수준이라 5초로 줄이는 쪽이 명백히 낫다.
const sseHeartbeatInterval = 5 * time.Second

// sseStream is the per-connection writer state serveSSE hands to its run
// callback: Emit/Ping serialize all frame writes on the body-stream goroutine
// and report `false` once the client disconnected (a write or Flush failed).
type sseStream struct {
	w *bufio.Writer
	// Heartbeat fires every sseHeartbeatInterval; run loops select on it and
	// call Ping.
	Heartbeat <-chan time.Time
}

// Emit writes one SSE frame. event == "" writes a bare `data:` frame (the tick
// stream contract); otherwise a named `event:` + `data:` frame. Payloads that
// fail to marshal are skipped (returns true, keep looping). Returns false when
// the client disconnected.
func (s *sseStream) Emit(event string, payload any) bool {
	data, err := json.Marshal(payload)
	if err != nil {
		return true
	}
	if event == "" {
		if _, err := fmt.Fprintf(s.w, "data: %s\n\n", data); err != nil {
			return false
		}
	} else if _, err := fmt.Fprintf(s.w, "event: %s\ndata: %s\n\n", event, data); err != nil {
		return false
	}
	return s.w.Flush() == nil
}

// Ping writes the heartbeat frame; false on disconnect.
//
// # 왜 주석(`: ping`)이 아니라 명명 이벤트인가
//
// SSE 주석 줄은 명세상 `EventSource` 가 **아무 이벤트도 발생시키지 않는다.**
// 종전 `: ping` 은 선 위로 흐르기는 했지만 브라우저에서 관측할 방법이 없었고,
// 그래서 프런트는 "붙어 있나"를 **데이터 도착 간격**으로 추측할 수밖에 없었다.
// 마감 후 조용한 종목은 호가가 8~9초씩 안 움직여 배지가 `REST 폴백` 으로
// 깜빡였다 — 2026-08-19 16:22 KST 079550 실측에서 공백 9초·8초가 났고, 같은
// 시각 `md:feed:status` 는 `connected_shards=23/23 · reconnects=0` 이었다.
// **WS 는 완벽히 붙어 있었고 배지만 거짓이었다.**
//
// 명명 이벤트로 바꾸면 소비자가 **파이프 생존**과 **데이터 신선도**를 갈라
// 판정할 수 있다. `onopen` 과 달리 이것은 응답 헤더가 아니라 **본문**이라,
// 프록시가 본문을 버퍼링하면 도착하지 않는다 — 도착했다는 사실 자체가 끝까지
// 흐른다는 증거다. `stream.ts` 가 onopen 을 기각한 사유를 정면으로 통과한다.
//
// nginx `proxy_read_timeout` 갱신에는 영향이 없다. 그건 **바이트가 흐르면**
// 되는 것이지 주석이어야 하는 게 아니다.
//
// `t` 는 epoch 밀리초(절대 시각)다 — 달력값을 뽑지 않으므로 존과 무관하다.
func (s *sseStream) Ping() bool {
	if _, err := fmt.Fprintf(s.w, "event: hb\ndata: {\"t\":%d}\n\n", time.Now().UnixMilli()); err != nil {
		return false
	}
	return s.w.Flush() == nil
}

// serveSSE wires the SSE scaffolding shared by the realtime stream handlers:
// headers, the body-stream writer with a fresh cancellable lifecycle context
// (the request ctx is not safe once the handler returned; teardown happens when
// a Flush fails on client disconnect), the `: connected` preamble, and the
// heartbeat ticker. run owns the subscription(s) and the select loop, emitting
// frames via s.Emit / s.Ping.
func serveSSE(c *fiber.Ctx, run func(ctx context.Context, s *sseStream)) error {
	return serveSSEWithHeartbeat(c, sseHeartbeatInterval, run)
}

// serveSSEWithHeartbeat 는 serveSSE 와 같되 하트비트 주기를 호출자가 정한다.
// 제품 경로는 전부 sseHeartbeatInterval 을 쓰고, 내부 체결통보 스트림의
// 테스트만 짧은 주기를 주입한다(fill_stream.go). 0 이하이면 기본 주기다.
func serveSSEWithHeartbeat(c *fiber.Ctx, interval time.Duration, run func(ctx context.Context, s *sseStream)) error {
	if interval <= 0 {
		interval = sseHeartbeatInterval
	}
	c.Set("Content-Type", "text/event-stream")
	// no-transform: Next.js 프록시의 gzip 압축(=버퍼링)을 막는다 — X-Accel-Buffering은
	// nginx 전용이라 Next compression에는 안 먹고, no-transform은 honor된다.
	c.Set("Cache-Control", "no-cache, no-transform")
	c.Set("Connection", "keep-alive")
	c.Set("X-Accel-Buffering", "no") // disable proxy buffering (nginx)
	c.Context().SetBodyStreamWriter(func(w *bufio.Writer) {
		ctx, cancel := context.WithCancel(context.Background())
		defer cancel()
		heartbeat := time.NewTicker(interval)
		defer heartbeat.Stop()
		if _, err := fmt.Fprint(w, ": connected\n\n"); err != nil {
			return
		}
		if w.Flush() != nil {
			return
		}
		run(ctx, &sseStream{w: w, Heartbeat: heartbeat.C})
	})
	return nil
}

// marketRedisStream is the push path: instead of polling /prices, a client opens an
// SSE connection and receives each tick the instant the feed publishes it to
// md:tick:{code}. Cuts the ~750ms poll staleness to ~0. One Redis pub/sub
// subscription per connection; `data:` frames carry the same Quote JSON as /prices.
func marketRedisStream(d *Deps) fiber.Handler {
	return func(c *fiber.Ctx) error {
		if d.MarketData == nil {
			return redisUnavailable(c)
		}
		codes := parseRealtimeCodes(c.Query("codes"))
		if len(codes) == 0 {
			return errJSON(c, fiber.StatusBadRequest, "codes query required")
		}
		md := d.MarketData
		// 축 계약: 체결 스트림은 축 분해가 없는 단일 계열(버스 축 하나)이다.
		// `?market=` 이 오면 그 축과 다를 때 **틱을 흘리지 않는다** — J 탭에 통합 틱을
		// 밀어 넣던 것이 CLAUDE.md 12 위반이었다. 클라이언트가 사유를 알 수 있게
		// 연결 직후 `axis` 이벤트로 버스 축과 요청 축을 알린다.
		busVenue := lsBusVenue(c.Context(), d)
		requested := strings.TrimSpace(c.Query("market"))
		axisOK := requested == "" || venueForMarket(requested) == busVenue
		requestedVenue := busVenue
		if requested != "" {
			requestedVenue = venueForMarket(requested)
		}
		return serveSSE(c, func(ctx context.Context, s *sseStream) {
			if !s.Emit("axis", fiber.Map{
				"bus_venue": busVenue, "requested_venue": requestedVenue, "serving": axisOK,
			}) {
				return
			}
			if !axisOK {
				// 이 축은 이 스트림으로 줄 수 없다 — 하트비트만 유지하고 값은 안 준다.
				for range s.Heartbeat {
					if !s.Ping() {
						return
					}
				}
				return
			}
			quotes, cleanup := md.TickStream(ctx, codes)
			defer cleanup()
			for {
				select {
				case q, ok := <-quotes:
					if !ok {
						return
					}
					if !s.Emit("", q) {
						return // client disconnected
					}
				case <-s.Heartbeat:
					if !s.Ping() {
						return
					}
				}
			}
		})
	}
}

// marketRedisOrderbookStream is the push path for the 호가창: instead of polling
// /orderbook, a client opens an SSE connection and receives every 호가 frame the
// instant the feed publishes it to md:obtick:{code}. The same connection also relays
// the trade ticks (md:tick:{code}) of the requested codes so the panel can keep 현재가
// fresh without a second connection. Named SSE events:
//
//	event: orderbook  data: {Orderbook JSON — same shape as /orderbook entries}
//	event: tick       data: {Quote JSON — same shape as /prices entries}
//	event: hb         data: {"t":<epoch ms>} — 5초 하트비트. 파이프 생존 신호이며
//	                  데이터 신선도와 별개다(빈 시장에도 계속 온다).
func marketRedisOrderbookStream(d *Deps) fiber.Handler {
	return func(c *fiber.Ctx) error {
		if d.MarketData == nil {
			return redisUnavailable(c)
		}
		codes := parseRealtimeCodes(c.Query("codes"))
		if len(codes) == 0 {
			return errJSON(c, fiber.StatusBadRequest, "codes query required")
		}
		md := d.MarketData
		// 호가는 축 분해가 되므로(UH1 krx_/nxt_/unt_) `?market=` 축으로 걸러 보낸다.
		// 체결(tick)은 분해가 없어 버스 축과 같을 때만 흘린다 — 다른 축의 현재가가
		// 호가창 헤더에 찍히면 CLAUDE.md 12 위반이다.
		busVenue := lsBusVenue(c.Context(), d)
		requested := strings.TrimSpace(c.Query("market"))
		requestedVenue := busVenue
		if requested != "" {
			requestedVenue = venueForMarket(requested)
		}
		tickAxisOK := requestedVenue == busVenue
		return serveSSE(c, func(ctx context.Context, s *sseStream) {
			if !s.Emit("axis", fiber.Map{
				"bus_venue": busVenue, "requested_venue": requestedVenue, "tick_serving": tickAxisOK, "capabilities": auctionCapabilities(),
			}) {
				return
			}
			var auctionChanges <-chan struct{}
			if auctionEnabled() {
				noteDeskAuctionDemand(d, codes, requestedVenue, time.Now())
				var cleanup func()
				auctionChanges, cleanup = md.AuctionChanges(ctx, requestedVenue, codes)
				defer cleanup()
			}
			emitter := auctionEmitter{}
			emitAuctions := func() bool { return emitter.emit(s, readAuctions(ctx, d, codes, requestedVenue, time.Now())) }
			var auctionTimer *time.Timer
			var auctionTick <-chan time.Time
			if auctionEnabled() {
				if !emitAuctions() {
					return
				}
				initialSession, _ := md.Session(ctx)
				auctionTimer = time.NewTimer(auctionWakeDelay(initialSession, requestedVenue, time.Now()))
				auctionTick = auctionTimer.C
				defer auctionTimer.Stop()
			}
			noteDeskOrderbookDemand(d, codes)
			books, cleanupBooks := md.OrderbookStream(ctx, codes)
			defer cleanupBooks()
			quotes, cleanupTicks := md.TickStream(ctx, codes)
			defer cleanupTicks()
			for {
				select {
				case <-ctx.Done():
					return
				case _, ok := <-auctionChanges:
					if !ok {
						auctionChanges = nil
					}
					if !emitAuctions() {
						return
					}
				case <-auctionTick:
					if !emitAuctions() {
						return
					}
					session, _ := md.Session(ctx)
					auctionTimer.Reset(auctionWakeDelay(session, requestedVenue, time.Now()))
				case book, ok := <-books:
					if !ok {
						return
					}
					if requested != "" {
						view := orderbookForVenue(book, book.Code, requestedVenue)
						if !view.Present {
							continue // 그 축이 없는 프레임은 흘리지 않는다
						}
						book = view
					}
					if !s.Emit("orderbook", book) {
						return
					}
				case q, ok := <-quotes:
					if !ok {
						return
					}
					if !tickAxisOK {
						continue
					}
					if !s.Emit("tick", q) {
						return
					}
				case <-s.Heartbeat:
					if auctionEnabled() {
						noteDeskAuctionDemand(d, codes, requestedVenue, time.Now())
					}
					// The open desk keeps its KIS reserved orderbook slot (F1 D3).
					noteDeskOrderbookDemand(d, codes)
					if !s.Ping() {
						return
					}
				}
			}
		})
	}
}

func redisUnavailable(c *fiber.Ctx) error {
	return errJSON(c, fiber.StatusServiceUnavailable, "realtime market-data bus is not configured (REDIS_URL unset)")
}

// marketRedisPrices — `?market=J|NX|UN` 이 오면 **그 축을 버스가 실제로 싣고 있을
// 때만** 스냅샷을 준다. 체결(US3/S3_/NS3)은 축 분해가 없는 단일 계열이라, 축이
// 어긋나면 통합값에 J 라벨만 붙는 꼴이 된다(CLAUDE.md 12). 그럴 땐 `present:false`
// 로 정직하게 비우고 `bus_venue` 로 사유를 알린다 — 다른 원천으로 자동 폴백하지 않는다.
func marketRedisPrices(d *Deps) fiber.Handler {
	return func(c *fiber.Ctx) error {
		includeStale := strings.ToLower(strings.TrimSpace(c.Query("include_stale")))
		if includeStale != "" && includeStale != "true" && includeStale != "false" {
			return errJSON(c, fiber.StatusBadRequest, "include_stale must be true or false")
		}
		if includeStale == "true" {
			return marketRedisLastKnownPrices(c, d)
		}
		if d.MarketData == nil {
			return redisUnavailable(c)
		}
		codes := parseRealtimeCodes(c.Query("codes"))
		if len(codes) == 0 {
			return errJSON(c, fiber.StatusBadRequest, "codes query required")
		}
		busVenue := lsBusVenue(c.Context(), d)
		requested := strings.TrimSpace(c.Query("market"))
		if requested != "" && venueForMarket(requested) != busVenue {
			out := make([]any, 0, len(codes))
			for _, code := range codes {
				out = append(out, marketdata.Quote{Code: code, Present: false})
			}
			return c.JSON(fiber.Map{
				"source": "ls-redis", "quotes": out,
				"bus_venue": busVenue, "requested_venue": venueForMarket(requested),
				"note": "LS 실시간 버스가 이 세션 축을 싣지 않는다(축별 원본으로 조회할 것)",
			})
		}
		quotes, err := d.MarketData.BatchLast(c.Context(), codes)
		if err != nil {
			return errJSON(c, fiber.StatusBadGateway, "redis market-data error: "+err.Error())
		}
		// preserve request order
		//
		// 전일 스냅샷은 `present:false` 로 내린다. md:last TTL 이 26h 라 개장 전에는
		// 전일 값이 그대로 살아 있는데, 이 엔드포인트는 KIS 폴백이 없어 그대로
		// 내보내면 데스크가 어제 종가를 오늘 실시간으로 그린다. 종전 TTL(1h)에서
		// 자연 만료로 없던 것과 같은 상태를 명시적으로 만든다.
		now := time.Now()
		out := make([]any, 0, len(codes))
		for _, code := range codes {
			quote := quotes[code]
			if !quote.FromTradingDay(now) {
				quote = marketdata.Quote{Code: code}
			}
			out = append(out, quote)
		}
		return c.JSON(fiber.Map{"source": "ls-redis", "quotes": out, "bus_venue": busVenue})
	}
}

// marketRedisOrderbook — `?market=` 축의 잔량만 돌려준다. 통합(UH1) 프레임은 한 장에
// krx_/nxt_/unt_ 세 계열을 실어 오므로 세 탭이 추가 구독 없이 각자 축을 받는다.
// 그 축이 없으면 다른 축으로 채우지 않고 `present:false` + `axes` 로 비운다.
func marketRedisOrderbook(d *Deps) fiber.Handler {
	return func(c *fiber.Ctx) error {
		if d.MarketData == nil {
			return redisUnavailable(c)
		}
		codes := parseRealtimeCodes(c.Query("codes"))
		if len(codes) == 0 {
			return errJSON(c, fiber.StatusBadRequest, "codes query required")
		}
		noteDeskOrderbookDemand(d, codes)
		books, err := d.MarketData.BatchOrderbook(c.Context(), codes)
		if err != nil {
			return errJSON(c, fiber.StatusBadGateway, "redis market-data error: "+err.Error())
		}
		requested := strings.TrimSpace(c.Query("market"))
		obNow := time.Now()
		out := make([]any, 0, len(codes))
		for _, code := range codes {
			book := books[code]
			// 시세와 같은 규약 — 전일 호가를 오늘 호가로 내보내지 않는다.
			if !book.FromTradingDay(obNow) {
				out = append(out, marketdata.Orderbook{Code: code})
				continue
			}
			if requested == "" {
				out = append(out, book)
				continue
			}
			out = append(out, orderbookForVenue(book, code, venueForMarket(requested)))
		}
		return c.JSON(fiber.Map{"source": "ls-redis", "orderbooks": out})
	}
}

// orderbookForVenue: 축 뷰를 꺼내되, 없으면 **지어내지 않고** 빈 스냅샷을 준다.
func orderbookForVenue(book marketdata.Orderbook, code, venue string) marketdata.Orderbook {
	if !book.Present {
		return book
	}
	if view, ok := book.AxisView(venue); ok {
		return view
	}
	return marketdata.Orderbook{Code: code, Present: false, Axis: venue, Axes: book.Axes}
}

func marketRedisSession(d *Deps) fiber.Handler {
	return func(c *fiber.Ctx) error {
		if d.MarketData == nil {
			return redisUnavailable(c)
		}
		state, err := d.MarketData.Session(c.Context())
		if err != nil {
			return errJSON(c, fiber.StatusBadGateway, "redis session error: "+err.Error())
		}
		return c.JSON(state)
	}
}

func marketRedisStatus(d *Deps) fiber.Handler {
	return func(c *fiber.Ctx) error {
		if d.MarketData == nil {
			return statusWithObservations(c, d, fiber.Map{"configured": false})
		}
		status, err := d.MarketData.FeedStatus(c.Context())
		if err != nil {
			return statusWithObservations(c, d, fiber.Map{
				"configured": true,
				"reachable":  false,
				"error":      err.Error(),
			})
		}
		reachable := realtimeFeedReachable(status)
		return statusWithObservations(c, d, fiber.Map{
			"configured": true,
			"reachable":  reachable,
			"status":     status,
			"slo": fiber.Map{
				"measurement_window":    "feed status publish interval",
				"read_gap_max_us":       status["read_gap_max_us"],
				"publish_errors":        status["publish_errs"],
				"reconnects":            status["reconnects"],
				"startup_state":         status["startup_state"],
				"token_last_success_at": status["last_success_at"],
			},
		})
	}
}

// A status hash can exist while shards are still reconnecting. Entry-safety
// consumers must not treat that as a live feed merely because Redis answered.
func realtimeFeedReachable(status map[string]string) bool {
	shards, shardsErr := strconv.Atoi(strings.TrimSpace(status["shards"]))
	connected, connectedErr := strconv.Atoi(strings.TrimSpace(status["connected_shards"]))
	return len(status) > 0 && shardsErr == nil && connectedErr == nil && shards > 0 && connected == shards
}

// marketRedisVI serves 변동성완화장치(VI) state from the LS feed. With ?codes=… it
// returns the latest VI per requested symbol (for badging specific stocks);
// otherwise it returns every currently-active VI.
func marketRedisVI(d *Deps) fiber.Handler {
	return func(c *fiber.Ctx) error {
		if d.MarketData == nil {
			return redisUnavailable(c)
		}
		codes := parseRealtimeCodes(c.Query("codes"))
		if len(codes) > 0 {
			byCode, err := d.MarketData.VIFor(c.Context(), codes)
			if err != nil {
				return errJSON(c, fiber.StatusBadGateway, "redis vi error: "+err.Error())
			}
			out := make([]any, 0, len(codes))
			for _, code := range codes {
				out = append(out, byCode[code])
			}
			return c.JSON(fiber.Map{"source": "ls-redis", "vi": out})
		}
		active, err := d.MarketData.ActiveVIs(c.Context())
		if err != nil {
			return errJSON(c, fiber.StatusBadGateway, "redis vi error: "+err.Error())
		}
		return c.JSON(fiber.Map{"source": "ls-redis", "active": active})
	}
}

// marketRedisMarketStatus serves 장운영정보 (사이드카/서킷브레이커/장상태) per market
// from the LS JIF feed.
func marketRedisMarketStatus(d *Deps) fiber.Handler {
	return func(c *fiber.Ctx) error {
		if d.MarketData == nil {
			return redisUnavailable(c)
		}
		statuses, err := d.MarketData.MarketStatuses(c.Context())
		if err != nil {
			return errJSON(c, fiber.StatusBadGateway, "redis market-status error: "+err.Error())
		}
		return c.JSON(fiber.Map{"source": "ls-redis", "markets": statuses})
	}
}

func parseRealtimeCodes(raw string) []string {
	seen := map[string]bool{}
	var out []string
	for _, field := range strings.FieldsFunc(raw, func(r rune) bool {
		return r == ',' || r == '\n' || r == '\t' || r == ' '
	}) {
		code := normalizeRealtimeCode(field)
		if code == "" || seen[code] {
			continue
		}
		seen[code] = true
		out = append(out, code)
	}
	return out
}

func normalizeRealtimeCode(field string) string {
	code := strings.ToUpper(strings.TrimSpace(field))
	if code == "" {
		return ""
	}
	if strings.Contains(code, ":") {
		parts := strings.Split(code, ":")
		code = strings.TrimSpace(parts[len(parts)-1])
	}
	if len(code) > 2 && (strings.HasPrefix(code, "81") || strings.HasPrefix(code, "82")) {
		code = strings.TrimSpace(code[2:])
	}
	allDigits := true
	for _, r := range code {
		if r < '0' || r > '9' {
			allDigits = false
			break
		}
	}
	if allDigits {
		if normalized := normalizeStockCode(code); normalized != "" {
			return normalized
		}
	}
	if len(code) > 1 && strings.HasPrefix(code, "A") {
		restAllDigits := true
		for _, r := range code[1:] {
			if r < '0' || r > '9' {
				restAllDigits = false
				break
			}
		}
		if restAllDigits {
			if normalized := normalizeStockCode(code); normalized != "" {
				return normalized
			}
		}
	}
	if len(code) > 24 {
		return ""
	}
	return code
}
