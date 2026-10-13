package handlers

import (
	"context"
	"encoding/json"
	"fmt"
	"log"
	"math"
	"os"
	"path/filepath"
	"sort"
	"strconv"
	"strings"
	"sync"
	"time"

	"github.com/koreainvestment/open-trading-api/api-gateway-go/marketdata"
	"github.com/koreainvestment/open-trading-api/api-gateway-go/ussession"

	"github.com/gofiber/fiber/v2"
)

const (
	marketTrendSyncTRID     = "MARKET-TREND-SYNC"
	marketTrendSnapshotTRID = "MARKET-TREND-SNAPSHOT"
	marketTrendHistoryTRID  = "MARKET-TREND-HISTORY"
	marketTrendTickInterval = 30 * time.Second
	marketTrendBucketMS     = 30_000
	// 종목당 하루 보관 상한. 30초 간격이므로 2,880 = **24시간**이다.
	//
	// 종전 2,000 은 16.7시간이라 미장이 매일 상한에 닿았다 — 미장은 KST 기준
	// 프리마켓·정규장·애프터가 밤새 이어지고 국내 주간거래까지 붙어 닫힌 구간이
	// KST 09:00~10:00 한 시간뿐이라 하루 약 23시간(2,760점)을 기록한다. 상한을
	// 넘으면 :629-631 이 **기록 시점에 오래된 앞쪽을 잘라 파일에 저장**하므로
	// 디스크에서 영구히 사라졌고, 사이드바 곡선의 왼쪽 끝이 "세션 시작가"가 아니라
	// 굴러가는 창의 경계가 됐다(조회 파라미터로는 복구할 수 없다 — 없는 값이다).
	// 국장은 08:00~20:00 = 1,440점이라 종전에도 상한 안이었다.
	marketTrendMaxPoints = 2_880
)

type DomesticTrendWatchlistEntry struct {
	Code         string `json:"code"`
	Name         string `json:"name"`
	Exchange     string `json:"exchange,omitempty"`
	ExchangeName string `json:"exchange_name,omitempty"`
}

type OverseasTrendWatchlistEntry struct {
	Symbol   string `json:"symbol"`
	Name     string `json:"name"`
	Exchange string `json:"exchange"`
	Sector   string `json:"sector,omitempty"`
}

type MarketTrendPoint struct {
	Timestamp int64   `json:"timestamp"`
	Price     float64 `json:"price"`
}

type marketTrendSeriesFile struct {
	Market    string             `json:"market"`
	Session   string             `json:"session,omitempty"`
	Symbol    string             `json:"symbol"`
	Name      string             `json:"name,omitempty"`
	Exchange  string             `json:"exchange,omitempty"`
	Date      string             `json:"date"`
	UpdatedAt string             `json:"updated_at,omitempty"`
	Points    []MarketTrendPoint `json:"points"`
}

type marketTrendWatchlistConfig struct {
	User      string                        `json:"user"`
	Mode      string                        `json:"mode"`
	UpdatedAt string                        `json:"updated_at,omitempty"`
	Domestic  []DomesticTrendWatchlistEntry `json:"domestic"`
	Overseas  []OverseasTrendWatchlistEntry `json:"overseas"`
}

type marketTrendSnapshot struct {
	Market  string                  `json:"market"`
	Session string                  `json:"session,omitempty"`
	Date    string                  `json:"date"`
	Series  []marketTrendSeriesFile `json:"series"`
}

type marketTrendHistory struct {
	Market       string                 `json:"market"`
	Session      string                 `json:"session,omitempty"`
	Symbol       string                 `json:"symbol"`
	Exchange     string                 `json:"exchange,omitempty"`
	SelectedDate string                 `json:"selected_date,omitempty"`
	Dates        []string               `json:"dates"`
	Series       *marketTrendSeriesFile `json:"series"`
}

type trendBatchResult struct {
	quotes map[string]marketdata.Quote
	err    error
}

type MarketTrendRecorder struct {
	deps   *Deps
	root   string
	mu     sync.RWMutex
	config map[string]marketTrendWatchlistConfig
	cache  map[string]marketTrendSeriesFile
}

func NewMarketTrendRecorder(d *Deps) *MarketTrendRecorder {
	return &MarketTrendRecorder{
		deps:   d,
		root:   filepath.Join(defaultDataRootValue(d.DataRoot), "shared", "market-trends"),
		config: map[string]marketTrendWatchlistConfig{},
		cache:  map[string]marketTrendSeriesFile{},
	}
}

func RegisterMarketTrends(g fiber.Router, d *Deps) {
	// 시장 전체 일별 투자자 매매추이(LS t1665) — 0404 의미와 실제 거래일 보존.
	g.Get("/investor-daily-trend", marketInvestorDailyTrend(d))
	// 시장 전체 시간대별 투자자 매매추이(LS t1602) — market_investor_time_trend.go
	g.Get("/investor-time-trend", marketInvestorTimeTrend(d))

	g.Get("/watchlists/domestic", func(c *fiber.Ctx) error {
		if d.Trends == nil {
			return errJSON(c, fiber.StatusBadGateway, "trend recorder not configured")
		}

		cfg := d.Trends.configFor(user(c), mode(c))
		return c.JSON(successEnvelope(marketTrendSyncTRID, fiber.Map{
			"market":     "domestic",
			"configured": cfg.User != "" && cfg.Mode != "",
			"count":      len(cfg.Domestic),
			"entries":    normalizeDomesticTrendEntries(cfg.Domestic),
		}))
	})

	g.Post("/watchlists/domestic", func(c *fiber.Ctx) error {
		if d.Trends == nil {
			return errJSON(c, fiber.StatusBadGateway, "trend recorder not configured")
		}

		var body struct {
			Entries []DomesticTrendWatchlistEntry `json:"entries"`
		}
		if err := json.Unmarshal(c.Body(), &body); err != nil || body.Entries == nil {
			var entries []DomesticTrendWatchlistEntry
			if err := json.Unmarshal(c.Body(), &entries); err != nil {
				return errJSON(c, fiber.StatusBadRequest, "invalid domestic watchlist payload")
			}
			body.Entries = entries
		}

		if err := d.Trends.SyncDomestic(user(c), mode(c), body.Entries); err != nil {
			return errJSON(c, fiber.StatusInternalServerError, err.Error())
		}
		return c.JSON(successEnvelope(marketTrendSyncTRID, fiber.Map{
			"market": "domestic",
			"count":  len(body.Entries),
		}))
	})

	g.Get("/watchlists/overseas", func(c *fiber.Ctx) error {
		if d.Trends == nil {
			return errJSON(c, fiber.StatusBadGateway, "trend recorder not configured")
		}

		cfg := d.Trends.configFor(user(c), mode(c))
		return c.JSON(successEnvelope(marketTrendSyncTRID, fiber.Map{
			"market":     "overseas",
			"configured": cfg.User != "" && cfg.Mode != "",
			"count":      len(cfg.Overseas),
			"entries":    normalizeOverseasTrendEntries(cfg.Overseas),
		}))
	})

	g.Post("/watchlists/overseas", func(c *fiber.Ctx) error {
		if d.Trends == nil {
			return errJSON(c, fiber.StatusBadGateway, "trend recorder not configured")
		}

		var body struct {
			Entries []OverseasTrendWatchlistEntry `json:"entries"`
		}
		if err := json.Unmarshal(c.Body(), &body); err != nil || body.Entries == nil {
			var entries []OverseasTrendWatchlistEntry
			if err := json.Unmarshal(c.Body(), &entries); err != nil {
				return errJSON(c, fiber.StatusBadRequest, "invalid overseas watchlist payload")
			}
			body.Entries = entries
		}

		if err := d.Trends.SyncOverseas(user(c), mode(c), body.Entries); err != nil {
			return errJSON(c, fiber.StatusInternalServerError, err.Error())
		}
		return c.JSON(successEnvelope(marketTrendSyncTRID, fiber.Map{
			"market": "overseas",
			"count":  len(body.Entries),
		}))
	})

	g.Get("/trends/today", func(c *fiber.Ctx) error {
		if d.Trends == nil {
			return errJSON(c, fiber.StatusBadGateway, "trend recorder not configured")
		}

		market := normalizeTrendMarket(c.Query("market", "domestic"))
		session := normalizeTrendSession(market, c.Query("session", ""))
		symbolFilter := parseTrendSymbolFilter(c.Query("symbols", ""))
		snapshot, err := d.Trends.TodaySnapshot(user(c), mode(c), market, session, symbolFilter)
		if err != nil {
			return errJSON(c, fiber.StatusInternalServerError, err.Error())
		}
		// `?points=N` — 종목당 최근 N개만. 사이드바 스파크라인처럼 64px 곡선을
		// 그리는 소비자는 수십 점이면 충분한데, 전량(종목당 최대 2000점)을 주면
		// 미장 워치리스트 기준 응답이 1.2MB 가 되고 30초 폴이 그걸 통째로 반복
		// 수신한다. 자르는 쪽은 **최근**이다 — 곡선의 오른쪽 끝(최신)이 잘리면
		// 안 되고, 왼쪽이 짧아지는 건 소비자가 감수하는 트레이드오프다.
		// 파라미터가 없으면 종전대로 전량이라 기존 소비자(구 데스크)는 무영향.
		if limit := parseTrendPointLimit(c.Query("points", "")); limit > 0 {
			snapshot.Series = trimTrendSeriesPoints(snapshot.Series, limit)
		}
		return c.JSON(successEnvelope(marketTrendSnapshotTRID, fiber.Map{
			"market":  snapshot.Market,
			"session": snapshot.Session,
			"date":    snapshot.Date,
			"series":  snapshot.Series,
		}))
	})

	g.Get("/trends/history", func(c *fiber.Ctx) error {
		if d.Trends == nil {
			return errJSON(c, fiber.StatusBadGateway, "trend recorder not configured")
		}

		market := normalizeTrendMarket(c.Query("market", "domestic"))
		symbol := normalizeTrendSymbol(market, c.Query("symbol", ""))
		if symbol == "" {
			return errJSON(c, fiber.StatusBadRequest, "symbol query required")
		}
		session := normalizeTrendSession(market, c.Query("session", ""))
		exchange := strings.ToUpper(strings.TrimSpace(c.Query("exchange", "")))
		selectedDate := strings.TrimSpace(c.Query("date", ""))
		history, err := d.Trends.History(user(c), mode(c), market, session, symbol, exchange, selectedDate)
		if err != nil {
			return errJSON(c, fiber.StatusInternalServerError, err.Error())
		}
		return c.JSON(successEnvelope(marketTrendHistoryTRID, fiber.Map{
			"market":        history.Market,
			"session":       history.Session,
			"symbol":        history.Symbol,
			"exchange":      history.Exchange,
			"selected_date": history.SelectedDate,
			"dates":         history.Dates,
			"series":        history.Series,
		}))
	})
}

func (r *MarketTrendRecorder) Start() {
	if r == nil {
		return
	}
	if err := os.MkdirAll(r.root, 0o755); err != nil {
		log.Printf("market trends mkdir failed: %v", err)
		return
	}
	if err := r.loadConfigs(); err != nil {
		log.Printf("market trends config load failed: %v", err)
	}

	go func() {
		r.recordOnce()
		ticker := time.NewTicker(marketTrendTickInterval)
		defer ticker.Stop()
		for range ticker.C {
			r.recordOnce()
		}
	}()
}

func (r *MarketTrendRecorder) SyncDomestic(userID, tradeMode string, entries []DomesticTrendWatchlistEntry) error {
	r.mu.Lock()
	defer r.mu.Unlock()

	cfg := r.config[trendConfigKey(userID, tradeMode)]
	cfg.User = userID
	cfg.Mode = tradeMode
	cfg.UpdatedAt = time.Now().Format(time.RFC3339)
	cfg.Domestic = normalizeDomesticTrendEntries(entries)
	r.config[trendConfigKey(userID, tradeMode)] = cfg
	return r.saveConfigLocked(cfg)
}

func (r *MarketTrendRecorder) SyncOverseas(userID, tradeMode string, entries []OverseasTrendWatchlistEntry) error {
	r.mu.Lock()
	defer r.mu.Unlock()

	cfg := r.config[trendConfigKey(userID, tradeMode)]
	cfg.User = userID
	cfg.Mode = tradeMode
	cfg.UpdatedAt = time.Now().Format(time.RFC3339)
	cfg.Overseas = normalizeOverseasTrendEntries(entries)
	r.config[trendConfigKey(userID, tradeMode)] = cfg
	return r.saveConfigLocked(cfg)
}

func (r *MarketTrendRecorder) TodaySnapshot(userID, tradeMode, market, session string, symbolFilter map[string]struct{}) (marketTrendSnapshot, error) {
	cfg := r.configFor(userID, tradeMode)
	if market == "overseas" {
		date := overseasTrendDate(time.Now(), session)
		series := make([]marketTrendSeriesFile, 0, len(cfg.Overseas))
		for _, entry := range cfg.Overseas {
			if len(symbolFilter) > 0 {
				if _, ok := symbolFilter[normalizeTrendSymbol("overseas", entry.Symbol)]; !ok {
					continue
				}
			}
			file, ok := r.loadSeriesFile(userID, tradeMode, market, session, entry.Exchange, normalizeTrendSymbol("overseas", entry.Symbol), date)
			if ok {
				series = append(series, file)
			}
		}
		sort.Slice(series, func(i, j int) bool {
			return series[i].Symbol < series[j].Symbol
		})
		return marketTrendSnapshot{
			Market:  market,
			Session: session,
			Date:    date,
			Series:  series,
		}, nil
	}

	date := currentSeoulTrendDate()
	series := make([]marketTrendSeriesFile, 0, len(cfg.Domestic))
	for _, entry := range cfg.Domestic {
		if len(symbolFilter) > 0 {
			if _, ok := symbolFilter[normalizeTrendSymbol("domestic", entry.Code)]; !ok {
				continue
			}
		}
		file, ok := r.loadSeriesFile(userID, tradeMode, market, session, "", normalizeTrendSymbol("domestic", entry.Code), date)
		if ok {
			series = append(series, file)
		}
	}
	sort.Slice(series, func(i, j int) bool {
		return series[i].Symbol < series[j].Symbol
	})
	return marketTrendSnapshot{
		Market:  market,
		Session: session,
		Date:    date,
		Series:  series,
	}, nil
}

func (r *MarketTrendRecorder) History(userID, tradeMode, market, session, symbol, exchange, selectedDate string) (marketTrendHistory, error) {
	result := marketTrendHistory{
		Market:   market,
		Session:  session,
		Symbol:   symbol,
		Exchange: exchange,
		Dates:    []string{},
		Series:   nil,
	}

	dates, err := r.availableDates(userID, tradeMode, market, session, exchange, symbol)
	if err != nil {
		return result, err
	}
	result.Dates = dates
	if len(dates) == 0 {
		return result, nil
	}

	if selectedDate == "" {
		selectedDate = dates[0]
	}
	result.SelectedDate = selectedDate
	file, ok := r.loadSeriesFile(userID, tradeMode, market, session, exchange, symbol, selectedDate)
	if ok {
		result.Series = &file
		if result.Exchange == "" {
			result.Exchange = file.Exchange
		}
	}
	return result, nil
}

func (r *MarketTrendRecorder) recordOnce() {
	configs := r.snapshotConfigs()
	if len(configs) == 0 || r.deps == nil || r.deps.MarketData == nil {
		return
	}

	now := time.Now()
	regularOpen, nxtOpen := describeDomesticTrendSessions(now)
	usSession := overseasTrendSession(now)
	// 같은 30초 tick에서 prod/paper 또는 여러 사용자 config가 같은 종목 묶음을
	// 공유하면 Redis BatchLast를 한 번만 읽는다. 저장 파일은 사용자/모드별로 계속
	// 분리하며 캐시는 이 recordOnce 호출을 벗어나지 않는다.
	batchCache := map[string]trendBatchResult{}

	for _, cfg := range configs {
		if len(cfg.Domestic) > 0 {
			if regularOpen {
				if err := r.recordDomesticBatch(cfg.User, cfg.Mode, "regular", "J", cfg.Domestic, batchCache); err != nil {
					log.Printf("market trends domestic regular failed (%s/%s): %v", cfg.User, cfg.Mode, err)
				}
			}
			if nxtOpen {
				if err := r.recordDomesticBatch(cfg.User, cfg.Mode, "nxt", "NX", cfg.Domestic, batchCache); err != nil {
					log.Printf("market trends domestic nxt failed (%s/%s): %v", cfg.User, cfg.Mode, err)
				}
			}
			if regularOpen || nxtOpen {
				if err := r.recordDomesticBatch(cfg.User, cfg.Mode, "integrated", "UN", cfg.Domestic, batchCache); err != nil {
					log.Printf("market trends domestic integrated failed (%s/%s): %v", cfg.User, cfg.Mode, err)
				}
			}
		}

		// 미장도 국장처럼 **세션별로** 기록한다. 국장이 regular/nxt/integrated 세
		// 계열을 각자 열린 구간에만 적는 것과 같은 규약이고, 세션 코드는
		// usSession 하나에서 나오므로 닫힌 세션에 값이 섞일 수 없다.
		if usSession.Open && len(cfg.Overseas) > 0 {
			if err := r.recordOverseasQuotes(cfg.User, cfg.Mode, cfg.Overseas, usSession, batchCache); err != nil {
				log.Printf("market trends overseas failed (%s/%s): %v", cfg.User, cfg.Mode, err)
			}
		}
	}
}

// recordDomesticBatch records one sparkline point per watchlist symbol for the given
// session from the LS realtime bus. 누락 종목은 건너뛰며 KIS로 보강하지 않는다.
//
// 세션 규칙(11~13) 유지: 세션별 개장 게이트(describeDomesticTrendSessions)와 세션별
// 시리즈 파일(regular/nxt/integrated)은 그대로다. LS 피드는 통합(UN) 단일 스냅샷이라
// 열려 있는 세션들이 같은 스냅샷을 읽지만, 각 세션 시리즈는 그 세션이 열린 구간에만
// 기록되므로 통합/NXT가 정규장으로 강등되거나 닫힌 세션에 값이 섞여 들어가지 않는다.
func (r *MarketTrendRecorder) recordDomesticBatch(userID, tradeMode, session, market string, entries []DomesticTrendWatchlistEntry, batchCache map[string]trendBatchResult) error {
	codes := make([]string, 0, len(entries))
	names := make(map[string]DomesticTrendWatchlistEntry, len(entries))
	for _, entry := range entries {
		code := normalizeTrendSymbol("domestic", entry.Code)
		trimmedCode := strings.TrimPrefix(code, "A")
		if len(trimmedCode) != 6 {
			continue
		}
		codes = append(codes, trimmedCode)
		names[code] = entry
	}
	if len(codes) == 0 {
		return nil
	}

	date := currentSeoulTrendDate()
	recordedAt := time.Now()

	// md:last는 피드가 구독한 축 하나만 담는다. 다른 축 요청에는 아무 점도 적지
	// 않아 통합 스냅샷이 regular/nxt 파일에 복제되는 일을 막는다.
	cacheKey := "domestic|" + market + "|" + strings.Join(codes, ",")
	batch, cached := batchCache[cacheKey]
	if !cached {
		ctx, cancel := context.WithTimeout(context.Background(), 5*time.Second)
		if !lsBusServesVenue(ctx, r.deps, venueForMarket(market)) {
			cancel()
			batchCache[cacheKey] = trendBatchResult{}
			return nil
		}
		batch.quotes, batch.err = r.deps.MarketData.BatchLast(ctx, codes)
		cancel()
		batchCache[cacheKey] = batch
	}
	if batch.err != nil {
		return batch.err
	}
	for _, code := range codes {
		quote := batch.quotes[code]
		if !quote.Present || quote.Price <= 0 || !quote.FromTradingDay(recordedAt) {
			continue
		}
		fullCode := "A" + code
		entry, ok := names[fullCode]
		if !ok {
			continue
		}
		if err := r.appendSeriesPoint(userID, tradeMode, "domestic", session, fullCode, entry.Name, entry.Exchange, date, recordedAt, quote.Price); err != nil {
			return err
		}
	}

	return nil
}

// recordOverseasQuotes 는 워치리스트 종목마다 스파크라인 점 하나를 적는다.
//
// 계열을 **둘** 쓰되 LS Redis batch snapshot은 설정 묶음당 한 번만 읽는다:
//
//  1. session=""  … 종전 계열. 세션 구분 없이 하루가 이어 붙는다. 세션 파라미터
//     없이 부르는 구 데스크(OverseasStocksPage)가 이걸 그대로 읽으므로 경로도
//     날짜(ET 달력일)도 바꾸지 않는다.
//  2. session=<code> … 신규. 세션별로 갈라 적고 날짜는 **거래일**을 쓴다.
//     야간 주간거래는 ET 자정을 넘기므로 달력일로 적으면 한 세션이 두 파일로
//     쪼개진다(월요일 21:00~24:00 과 화요일 00:00~04:00 이 다른 날짜가 된다).
func (r *MarketTrendRecorder) recordOverseasQuotes(userID, tradeMode string, entries []OverseasTrendWatchlistEntry, sess ussession.State, batchCache map[string]trendBatchResult) error {
	legacyDate := currentNewYorkTrendDate()
	sessionDate := sess.TradingDate
	recordedAt := time.Now()
	codes := make([]string, 0, len(entries))
	bySymbol := make(map[string]OverseasTrendWatchlistEntry, len(entries))
	for _, entry := range entries {
		symbol := normalizeTrendSymbol("overseas", entry.Symbol)
		if symbol == "" || entry.Exchange == "" {
			continue
		}
		codes = append(codes, symbol)
		bySymbol[symbol] = entry
	}
	if len(codes) == 0 {
		return nil
	}
	cacheKey := "overseas|" + strings.Join(codes, ",")
	batch, cached := batchCache[cacheKey]
	if !cached {
		ctx, cancel := context.WithTimeout(context.Background(), 5*time.Second)
		batch.quotes, batch.err = r.deps.MarketData.BatchLast(ctx, codes)
		cancel()
		batchCache[cacheKey] = batch
	}
	if batch.err != nil {
		return batch.err
	}
	for _, symbol := range codes {
		entry := bySymbol[symbol]
		quote := batch.quotes[symbol]
		if !quote.Present || quote.Price <= 0 || !quote.FromTradingDay(recordedAt) {
			continue
		}
		// 최신 스냅샷이 세션을 자기서술하면 현재 recorder 세션과 반드시 같아야 한다.
		// 구버전 피드처럼 session_code가 없으면 거래일 가드까지만 적용한다.
		if quote.SessionCode != "" && quote.SessionCode != string(sess.Code) {
			continue
		}

		// 1) 레거시(세션 없음) — 구 데스크가 읽는 경로·날짜 그대로.
		if err := r.appendSeriesPoint(userID, tradeMode, "overseas", "", symbol, entry.Name, entry.Exchange, legacyDate, recordedAt, quote.Price); err != nil {
			return err
		}
		// 2) 세션별 — 규칙 12(세션별 분리 표시). 닫힌 세션에는 애초에 오지 않는다.
		if sess.Open && sessionDate != "" {
			if err := r.appendSeriesPoint(userID, tradeMode, "overseas", string(sess.Code), symbol, entry.Name, entry.Exchange, sessionDate, recordedAt, quote.Price); err != nil {
				return err
			}
		}
	}
	return nil
}

func (r *MarketTrendRecorder) appendSeriesPoint(userID, tradeMode, market, session, symbol, name, exchange, date string, recordedAt time.Time, price float64) error {
	if price <= 0 {
		return nil
	}

	series, ok := r.loadSeriesFile(userID, tradeMode, market, session, exchange, symbol, date)
	if !ok {
		series = marketTrendSeriesFile{
			Market:   market,
			Session:  session,
			Symbol:   symbol,
			Name:     name,
			Exchange: strings.ToUpper(strings.TrimSpace(exchange)),
			Date:     date,
			Points:   []MarketTrendPoint{},
		}
	}
	if series.Name == "" {
		series.Name = name
	}
	if series.Exchange == "" {
		series.Exchange = strings.ToUpper(strings.TrimSpace(exchange))
	}

	normalizedPoint := MarketTrendPoint{
		Timestamp: normalizeTrendTimestamp(recordedAt),
		Price:     normalizeTrendPrice(market, price),
	}
	if normalizedPoint.Price <= 0 {
		return nil
	}

	if size := len(series.Points); size > 0 {
		last := series.Points[size-1]
		if last.Timestamp == normalizedPoint.Timestamp {
			if last.Price == normalizedPoint.Price {
				return nil
			}
			series.Points[size-1] = normalizedPoint
		} else {
			series.Points = append(series.Points, normalizedPoint)
		}
	} else {
		series.Points = append(series.Points, normalizedPoint)
	}
	if len(series.Points) > marketTrendMaxPoints {
		series.Points = series.Points[len(series.Points)-marketTrendMaxPoints:]
	}
	series.UpdatedAt = time.Now().Format(time.RFC3339)
	return r.appendSeriesDelta(userID, tradeMode, series, normalizedPoint)
}

func normalizeTrendMarket(value string) string {
	if strings.EqualFold(strings.TrimSpace(value), "overseas") {
		return "overseas"
	}
	return "domestic"
}

func normalizeTrendSession(market, value string) string {
	if market == "overseas" {
		// 종전에는 미장이면 무조건 "" 를 돌려줘 세션을 죽였다 — 미장 세션 탭이
		// 표시 전용으로 남은 원인 중 하나다. 이제 데스크 탭 id(pre)든 버스
		// 코드(premarket)든 받아서 그 세션 계열로 보낸다.
		//
		// **빈 값·미상은 여전히 ""** 다. 세션 없이 부르는 구 데스크는 종전과
		// 똑같은 레거시 계열(하루 전 구간이 이어 붙은 것)을 그대로 받는다.
		if code, ok := ussession.Parse(value); ok && code != ussession.Closed {
			return string(code)
		}
		return ""
	}
	switch strings.ToLower(strings.TrimSpace(value)) {
	case "regular":
		return "regular"
	case "nxt":
		return "nxt"
	default:
		return "integrated"
	}
}

func normalizeTrendSymbol(market, value string) string {
	trimmed := strings.TrimSpace(value)
	if trimmed == "" {
		return ""
	}
	if market == "overseas" {
		return strings.ToUpper(trimmed)
	}
	trimmed = normalizeStockCode(trimmed)
	if len(trimmed) != 6 {
		return ""
	}
	return "A" + trimmed
}

func parseTrendSymbolFilter(raw string) map[string]struct{} {
	if strings.TrimSpace(raw) == "" {
		return nil
	}
	filter := map[string]struct{}{}
	for _, field := range strings.FieldsFunc(raw, func(r rune) bool {
		return r == ',' || r == ';' || r == '|' || r == '\n' || r == '\r' || r == '\t' || r == ' '
	}) {
		field = strings.TrimSpace(field)
		if field == "" {
			continue
		}
		normalized := field
		if strings.HasPrefix(strings.ToUpper(field), "A") || len(field) == 6 {
			normalized = normalizeTrendSymbol("domestic", field)
			if normalized == "" {
				normalized = normalizeTrendSymbol("overseas", field)
			}
		} else {
			normalized = normalizeTrendSymbol("overseas", field)
		}
		if normalized != "" {
			filter[normalized] = struct{}{}
		}
	}
	return filter
}

func normalizeDomesticTrendEntries(entries []DomesticTrendWatchlistEntry) []DomesticTrendWatchlistEntry {
	seen := map[string]struct{}{}
	normalized := make([]DomesticTrendWatchlistEntry, 0, len(entries))
	for _, entry := range entries {
		code := normalizeTrendSymbol("domestic", entry.Code)
		if code == "" {
			continue
		}
		if _, ok := seen[code]; ok {
			continue
		}
		seen[code] = struct{}{}
		normalized = append(normalized, DomesticTrendWatchlistEntry{
			Code:         code,
			Name:         strings.TrimSpace(entry.Name),
			Exchange:     normalizeDomesticTrendExchange(entry.Exchange),
			ExchangeName: normalizeDomesticTrendExchangeName(entry.ExchangeName, entry.Exchange),
		})
	}
	sort.Slice(normalized, func(i, j int) bool {
		return normalized[i].Code < normalized[j].Code
	})
	return normalized
}

func normalizeOverseasTrendEntries(entries []OverseasTrendWatchlistEntry) []OverseasTrendWatchlistEntry {
	seen := map[string]struct{}{}
	normalized := make([]OverseasTrendWatchlistEntry, 0, len(entries))
	for _, entry := range entries {
		symbol := normalizeTrendSymbol("overseas", entry.Symbol)
		exchange := strings.ToUpper(strings.TrimSpace(entry.Exchange))
		if symbol == "" || exchange == "" {
			continue
		}
		key := exchange + "|" + symbol
		if _, ok := seen[key]; ok {
			continue
		}
		seen[key] = struct{}{}
		normalized = append(normalized, OverseasTrendWatchlistEntry{
			Symbol:   symbol,
			Name:     strings.TrimSpace(entry.Name),
			Exchange: exchange,
			Sector:   strings.TrimSpace(entry.Sector),
		})
	}
	sort.Slice(normalized, func(i, j int) bool {
		if normalized[i].Exchange == normalized[j].Exchange {
			return normalized[i].Symbol < normalized[j].Symbol
		}
		return normalized[i].Exchange < normalized[j].Exchange
	})
	return normalized
}

func normalizeDomesticTrendExchange(value string) string {
	if strings.EqualFold(strings.TrimSpace(value), "kosdaq") {
		return "kosdaq"
	}
	return "kospi"
}

func normalizeDomesticTrendExchangeName(value, exchange string) string {
	if strings.TrimSpace(value) != "" {
		return strings.TrimSpace(value)
	}
	if normalizeDomesticTrendExchange(exchange) == "kosdaq" {
		return "KOSDAQ"
	}
	return "KOSPI"
}

func normalizeTrendTimestamp(recordedAt time.Time) int64 {
	millis := recordedAt.UnixMilli()
	return (millis / marketTrendBucketMS) * marketTrendBucketMS
}

func normalizeTrendPrice(market string, value float64) float64 {
	if value <= 0 {
		return 0
	}
	if market == "domestic" {
		return math.Round(value)
	}
	return math.Round(value*10_000) / 10_000
}

func describeDomesticTrendSessions(now time.Time) (bool, bool) {
	seoul := convertToTimezone(now, "Asia/Seoul")
	weekday := seoul.Weekday()
	if weekday == time.Saturday || weekday == time.Sunday {
		return false, false
	}

	seconds := seoul.Hour()*3600 + seoul.Minute()*60 + seoul.Second()
	regularOpen := seconds >= 9*3600 && seconds < 15*3600+20*60
	nxtOpen := (seconds >= 8*3600 && seconds < 8*3600+50*60) ||
		(seconds >= 9*3600+30 && seconds < 15*3600+20*60) ||
		(seconds >= 15*3600+40*60 && seconds < 20*3600)
	return regularOpen, nxtOpen
}

// overseasTrendSession 은 종전 isOverseasTrendSessionOpen(bool) 을 **세션 enum**
// 으로 확장한 것이다. 판정은 ussession 단일 진실원에 위임한다.
//
// 종전 구현이 왜 틀렸는지(둘 다 이 함수 안에서 사라진다):
//
//  1. 기준 혼용 — weekday 는 ET, minutes 는 KST 였다. 그래서 한국 월요일 10:00
//     (= ET 일요일 21:00) 주간거래가 weekday==Sunday 에 걸려 **통째로 누락**됐다.
//  2. DST 분기가 상수 일부에만 걸려 있었다 — regularStart 만 22:30 KST 로 고정이라
//     겨울(EST)에는 정규장이 ET 08:30 에 열린 것으로 판정됐다(5개월간).
//
// 이제 경계는 ET 벽시계뿐이고 주말 판정도 **거래일** 기준이다.
func overseasTrendSession(now time.Time) ussession.State {
	return ussession.At(now)
}

// isOverseasDaytimeWindow reports whether the US 주간거래(데이마켓) session is the
// active one. 창은 ussession 표(ET 20:00 ~ 익일 04:00) 하나에서만 나온다.
//
// 종전 KST 표(10:00 ~ 17:00 EDT / 18:00 EST)와의 차이: 끝(ET 04:00)은 같고,
// 시작만 여름에 ET 21:00 이었던 것이 ET 20:00 로 한 시간 당겨진다. 세션 사실
// (Blue Ocean ATS 는 20:00 ET 개시)에 맞추는 쪽을 택했고, 이 창이 고르는 것은
// KIS 조회 거래소(BAQ/BAY/BAA)뿐이라 그 한 시간에 주간거래 시세가 아직 없으면
// recordOverseasQuotes 의 `price <= 0 → continue` 가 그냥 건너뛴다 — 없는 값을
// 지어내지 않는다(가짜 데이터 금지).
func isOverseasDaytimeWindow(now time.Time) bool {
	return overseasTrendSession(now).Code == ussession.Daytime
}

// overseasDaytimeExchange maps a regular exchange code to the KIS 주간거래 exchange
// (NYS→BAY, AMS→BAA, NAS→BAQ), matching the live desk's daytime quotes.
func overseasDaytimeExchange(exchange string) string {
	switch strings.ToUpper(strings.TrimSpace(exchange)) {
	case "NYS", "NYSE", "BAY":
		return "BAY"
	case "AMS", "AMEX", "BAA":
		return "BAA"
	default:
		return "BAQ"
	}
}

func currentSeoulTrendDate() string {
	return convertToTimezone(time.Now(), "Asia/Seoul").Format("2006-01-02")
}

func currentNewYorkTrendDate() string {
	return convertToTimezone(time.Now(), "America/New_York").Format("2006-01-02")
}

// overseasTrendDate 는 미장 계열 파일의 날짜 키를 고른다.
//
//	session == ""  → 종전 그대로 ET 달력일. 구 데스크가 이 키로 읽고 있으므로
//	                 한 글자도 바꾸지 않는다.
//	session != ""  → 거래일(TradingDate). 야간 주간거래가 ET 자정을 넘겨도 한
//	                 파일에 이어져야 곡선이 두 조각 나지 않는다.
//
// 기록(recordOverseasQuotes)과 조회(TodaySnapshot)가 같은 함수를 쓰므로 두 쪽이
// 어긋날 수 없다.
func overseasTrendDate(now time.Time, session string) string {
	if strings.TrimSpace(session) == "" {
		return convertToTimezone(now, "America/New_York").Format("2006-01-02")
	}
	return ussession.At(now).TradingDate
}

func convertToTimezone(now time.Time, timezone string) time.Time {
	location, err := time.LoadLocation(timezone)
	if err != nil {
		return now
	}
	return now.In(location)
}

// isNewYorkDST 는 삭제했다. 유일한 용도가 "KST 로 인코딩된 미장 시간표를 계절마다
// 밀어 주는 것" 이었고, 그 분기가 상수 일부에만 걸려 있던 것이 겨울 정규장 1시간
// 오차의 원인이었다. 미장 경계는 이제 ussession 의 ET 표에서만 나오므로 서머타임
// 분기 자체가 불필요하다 — 되살리지 말 것.

func sanitizeTrendPathSegment(value string) string {
	trimmed := strings.TrimSpace(value)
	if trimmed == "" {
		return "default"
	}
	replacer := strings.NewReplacer("/", "_", "\\", "_", ":", "_", "..", "_")
	return replacer.Replace(trimmed)
}

func writeJSONAtomically(path string, payload any) error {
	raw, err := json.MarshalIndent(payload, "", "  ")
	if err != nil {
		return err
	}
	tempPath := path + ".tmp"
	if err := os.WriteFile(tempPath, raw, 0o644); err != nil {
		return err
	}
	return os.Rename(tempPath, path)
}

func defaultDataRootValue(root string) string {
	if strings.TrimSpace(root) != "" {
		return root
	}
	return "/app/data"
}

func formatTrendNumber(value any) string {
	text := strings.TrimSpace(asString(value))
	if text == "" {
		return ""
	}
	cleaned := strings.ReplaceAll(text, ",", "")
	parsed, err := strconv.ParseFloat(cleaned, 64)
	if err != nil {
		return text
	}
	if math.Mod(parsed, 1) == 0 {
		return formatGrouped(int64(math.Round(parsed)))
	}
	return strings.TrimRight(strings.TrimRight(fmt.Sprintf("%.4f", parsed), "0"), ".")
}

// parseTrendPointLimit 은 `?points=` 를 읽는다. 0/빈 값/해석 불가는 "제한 없음"이다
// — 잘못된 값 때문에 조용히 곡선이 잘리는 것보다 전량을 주는 쪽이 안전하다.
func parseTrendPointLimit(raw string) int {
	n, err := strconv.Atoi(strings.TrimSpace(raw))
	if err != nil || n <= 0 {
		return 0
	}
	if n > marketTrendMaxPoints {
		return marketTrendMaxPoints
	}
	return n
}

// trimTrendSeriesPoints 는 각 계열을 **최근 limit 개**로 자른다. 원본 슬라이스를
// 재사용해 복사를 피하되(스냅샷은 이미 호출자 소유의 사본이다) 계열 구조는 유지한다.
func trimTrendSeriesPoints(series []marketTrendSeriesFile, limit int) []marketTrendSeriesFile {
	for i := range series {
		if len(series[i].Points) > limit {
			series[i].Points = series[i].Points[len(series[i].Points)-limit:]
		}
	}
	return series
}
