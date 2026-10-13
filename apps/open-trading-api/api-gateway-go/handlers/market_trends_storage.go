package handlers

// N9-6 결론: 종목별 시계열은 하루 JSON 전체를 30초마다 다시 쓰지 않고,
// 마지막 compact snapshot 위에 point journal을 append한다. 공개 응답과 캐시는
// journal을 적용한 동일 marketTrendSeriesFile을 계속 돌려준다. 종목별 파일을
// 매 tick 통째로 쓰는 안은 8천 종목 확대 시 쓰기량이 파일 크기에 비례하므로
// 기각했고, journal을 별도 날짜 파일로 노출하는 안도 날짜 목록 계약을 깨므로 기각했다.

import (
	"bufio"
	"encoding/json"
	"fmt"
	"os"
	"path/filepath"
	"sort"
	"strings"
)

type marketTrendSeriesDelta struct {
	UpdatedAt string           `json:"updated_at"`
	Point     MarketTrendPoint `json:"point"`
}

func (r *MarketTrendRecorder) loadConfigs() error {
	root := r.watchlistRoot()
	if err := os.MkdirAll(root, 0o755); err != nil {
		return err
	}

	configs := map[string]marketTrendWatchlistConfig{}
	err := filepath.Walk(root, func(path string, info os.FileInfo, walkErr error) error {
		if walkErr != nil {
			return walkErr
		}
		if info == nil || info.IsDir() || filepath.Ext(path) != ".json" {
			return nil
		}

		raw, err := os.ReadFile(path)
		if err != nil {
			return nil
		}
		var cfg marketTrendWatchlistConfig
		if err := json.Unmarshal(raw, &cfg); err != nil {
			return nil
		}
		cfg.Domestic = normalizeDomesticTrendEntries(cfg.Domestic)
		cfg.Overseas = normalizeOverseasTrendEntries(cfg.Overseas)
		if cfg.User == "" || cfg.Mode == "" {
			return nil
		}
		configs[trendConfigKey(cfg.User, cfg.Mode)] = cfg
		return nil
	})
	if err != nil {
		return err
	}

	r.mu.Lock()
	defer r.mu.Unlock()
	r.config = configs
	return nil
}

func (r *MarketTrendRecorder) saveConfigLocked(cfg marketTrendWatchlistConfig) error {
	path := r.watchlistConfigPath(cfg.User, cfg.Mode)
	if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
		return err
	}
	return writeJSONAtomically(path, cfg)
}

func (r *MarketTrendRecorder) configFor(userID, tradeMode string) marketTrendWatchlistConfig {
	r.mu.RLock()
	defer r.mu.RUnlock()
	return r.config[trendConfigKey(userID, tradeMode)]
}

func (r *MarketTrendRecorder) snapshotConfigs() []marketTrendWatchlistConfig {
	r.mu.RLock()
	defer r.mu.RUnlock()
	configs := make([]marketTrendWatchlistConfig, 0, len(r.config))
	for _, cfg := range r.config {
		if len(cfg.Domestic) == 0 && len(cfg.Overseas) == 0 {
			continue
		}
		configs = append(configs, cfg)
	}
	return configs
}

func (r *MarketTrendRecorder) loadSeriesFile(userID, tradeMode, market, session, exchange, symbol, date string) (marketTrendSeriesFile, bool) {
	cacheKey := trendSeriesCacheKey(userID, tradeMode, market, session, exchange, symbol, date)

	r.mu.RLock()
	if cached, ok := r.cache[cacheKey]; ok {
		r.mu.RUnlock()
		return cached, true
	}
	r.mu.RUnlock()

	path := r.seriesPath(userID, tradeMode, market, session, exchange, symbol, date)
	raw, err := os.ReadFile(path)
	if err != nil {
		return marketTrendSeriesFile{}, false
	}

	var file marketTrendSeriesFile
	if err := json.Unmarshal(raw, &file); err != nil {
		return marketTrendSeriesFile{}, false
	}
	if err := applyMarketTrendSeriesJournal(path, &file); err != nil {
		return marketTrendSeriesFile{}, false
	}
	sort.Slice(file.Points, func(i, j int) bool {
		return file.Points[i].Timestamp < file.Points[j].Timestamp
	})

	r.mu.Lock()
	r.cache[cacheKey] = file
	r.mu.Unlock()
	return file, true
}

func (r *MarketTrendRecorder) storeSeriesFile(userID, tradeMode string, file marketTrendSeriesFile) error {
	path := r.seriesPath(userID, tradeMode, file.Market, file.Session, file.Exchange, file.Symbol, file.Date)
	if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
		return err
	}
	if err := writeJSONAtomically(path, file); err != nil {
		return err
	}
	// Full writes are explicit compaction/setup operations. The new base already
	// includes every logical point, so an older journal must not be replayed.
	if err := os.Remove(marketTrendSeriesJournalPath(path)); err != nil && !os.IsNotExist(err) {
		return err
	}

	cacheKey := trendSeriesCacheKey(userID, tradeMode, file.Market, file.Session, file.Exchange, file.Symbol, file.Date)
	r.mu.Lock()
	r.cache[cacheKey] = file
	r.mu.Unlock()
	return nil
}

func marketTrendSeriesJournalPath(seriesPath string) string {
	return seriesPath + ".points.ndjson"
}

func applyMarketTrendPoint(file *marketTrendSeriesFile, delta marketTrendSeriesDelta) {
	index := sort.Search(len(file.Points), func(index int) bool {
		return file.Points[index].Timestamp >= delta.Point.Timestamp
	})
	if index < len(file.Points) && file.Points[index].Timestamp == delta.Point.Timestamp {
		file.Points[index] = delta.Point
	} else {
		file.Points = append(file.Points, MarketTrendPoint{})
		copy(file.Points[index+1:], file.Points[index:])
		file.Points[index] = delta.Point
	}
	if len(file.Points) > marketTrendMaxPoints {
		file.Points = file.Points[len(file.Points)-marketTrendMaxPoints:]
	}
	file.UpdatedAt = delta.UpdatedAt
}

func applyMarketTrendSeriesJournal(seriesPath string, file *marketTrendSeriesFile) error {
	journalPath := marketTrendSeriesJournalPath(seriesPath)
	raw, err := os.ReadFile(journalPath)
	if err != nil {
		if os.IsNotExist(err) {
			return nil
		}
		return err
	}
	// A record is durable only with its trailing newline. A crash between write
	// and fsync may leave one incomplete tail; ignore only that tail, never a
	// malformed complete record in the middle.
	complete := raw
	if len(complete) > 0 && complete[len(complete)-1] != '\n' {
		if lastNewline := strings.LastIndexByte(string(complete), '\n'); lastNewline >= 0 {
			complete = complete[:lastNewline+1]
		} else {
			return nil
		}
	}
	scanner := bufio.NewScanner(strings.NewReader(string(complete)))
	line := 0
	for scanner.Scan() {
		line++
		if strings.TrimSpace(scanner.Text()) == "" {
			continue
		}
		var delta marketTrendSeriesDelta
		if err := json.Unmarshal(scanner.Bytes(), &delta); err != nil {
			return fmt.Errorf("market trend journal %s line %d: %w", journalPath, line, err)
		}
		if delta.Point.Timestamp <= 0 || delta.Point.Price <= 0 || strings.TrimSpace(delta.UpdatedAt) == "" {
			return fmt.Errorf("market trend journal %s line %d has invalid point", journalPath, line)
		}
		applyMarketTrendPoint(file, delta)
	}
	return scanner.Err()
}

func (r *MarketTrendRecorder) appendSeriesDelta(userID, tradeMode string, file marketTrendSeriesFile, point MarketTrendPoint) error {
	path := r.seriesPath(userID, tradeMode, file.Market, file.Session, file.Exchange, file.Symbol, file.Date)
	if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
		return err
	}
	if _, err := os.Stat(path); err != nil {
		if os.IsNotExist(err) {
			return r.storeSeriesFile(userID, tradeMode, file)
		}
		return err
	}
	delta := marketTrendSeriesDelta{UpdatedAt: file.UpdatedAt, Point: point}
	raw, err := json.Marshal(delta)
	if err != nil {
		return err
	}
	raw = append(raw, '\n')
	journalPath := marketTrendSeriesJournalPath(path)
	journal, err := os.OpenFile(journalPath, os.O_CREATE|os.O_APPEND|os.O_WRONLY, 0o644)
	if err != nil {
		return err
	}
	if _, err := journal.Write(raw); err != nil {
		_ = journal.Close()
		return err
	}
	if err := journal.Sync(); err != nil {
		_ = journal.Close()
		return err
	}
	if err := journal.Close(); err != nil {
		return err
	}

	cacheKey := trendSeriesCacheKey(userID, tradeMode, file.Market, file.Session, file.Exchange, file.Symbol, file.Date)
	r.mu.Lock()
	r.cache[cacheKey] = file
	r.mu.Unlock()
	return nil
}

func (r *MarketTrendRecorder) availableDates(userID, tradeMode, market, session, exchange, symbol string) ([]string, error) {
	dir := filepath.Dir(r.seriesPath(userID, tradeMode, market, session, exchange, symbol, "placeholder"))
	entries, err := os.ReadDir(dir)
	if err != nil {
		if os.IsNotExist(err) {
			return []string{}, nil
		}
		return nil, err
	}

	dates := make([]string, 0, len(entries))
	for _, entry := range entries {
		if entry.IsDir() || filepath.Ext(entry.Name()) != ".json" {
			continue
		}
		name := strings.TrimSuffix(entry.Name(), ".json")
		if name != "" {
			dates = append(dates, name)
		}
	}
	sort.Sort(sort.Reverse(sort.StringSlice(dates)))
	return dates, nil
}

func (r *MarketTrendRecorder) watchlistRoot() string {
	return filepath.Join(r.root, "watchlists")
}

func (r *MarketTrendRecorder) watchlistConfigPath(userID, tradeMode string) string {
	return filepath.Join(r.watchlistRoot(), sanitizeTrendPathSegment(userID), sanitizeTrendPathSegment(tradeMode)+".json")
}

func (r *MarketTrendRecorder) seriesPath(userID, tradeMode, market, session, exchange, symbol, date string) string {
	root := filepath.Join(r.root, "series", sanitizeTrendPathSegment(userID), sanitizeTrendPathSegment(tradeMode), sanitizeTrendPathSegment(market))
	if market == "overseas" {
		base := filepath.Join(root, sanitizeTrendPathSegment(strings.ToUpper(strings.TrimSpace(exchange))), sanitizeTrendPathSegment(symbol))
		// 미장 세션별 계열은 **하위 디렉터리**에 둔다.
		//
		// 종전에는 미장 경로가 session 을 통째로 무시했다(국장만 세션 세그먼트를
		// 썼다). 미장도 세션별로 기록하기 시작하면서 그대로 뒀다면 레거시
		// 계열(session="")과 세션 계열이 **같은 파일**을 서로 덮어쓴다 — 같은
		// 날짜면 경로가 완전히 겹치기 때문이다.
		//
		// session=="" 이면 경로가 종전과 한 바이트도 다르지 않다(구 데스크 무영향).
		// availableDates 는 디렉터리 엔트리를 건너뛰므로 레거시 날짜 목록에
		// "sessions" 가 섞여 들어가지도 않는다.
		if strings.TrimSpace(session) != "" {
			base = filepath.Join(base, "sessions", sanitizeTrendPathSegment(session))
		}
		return filepath.Join(base, sanitizeTrendPathSegment(date)+".json")
	}
	return filepath.Join(root, sanitizeTrendPathSegment(session), sanitizeTrendPathSegment(symbol), sanitizeTrendPathSegment(date)+".json")
}

func trendConfigKey(userID, tradeMode string) string {
	return userID + "|" + tradeMode
}

func trendSeriesCacheKey(userID, tradeMode, market, session, exchange, symbol, date string) string {
	// Mirror seriesPath: domestic series files are keyed by session/symbol/date only
	// (exchange is NOT part of the path), so the cache key must ignore exchange for
	// domestic too. Otherwise writes (exchange="KOSPI") and reads (exchange="") cache
	// under different keys and the read cache is never invalidated by writes — serving
	// a snapshot frozen at the first read forever. Overseas keeps exchange (it IS in
	// the path).
	exchangeKey := ""
	if market == "overseas" {
		exchangeKey = strings.ToUpper(strings.TrimSpace(exchange))
	}
	return strings.Join([]string{userID, tradeMode, market, session, exchangeKey, symbol, date}, "|")
}
