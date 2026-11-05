package handlers

import (
	"context"
	"encoding/json"
	"fmt"
	"os"
	"path/filepath"
	"sort"
	"strings"
	"sync"
	"time"

	"github.com/gofiber/fiber/v2"
)

// RegisterSymbols wires /api/symbols/* endpoints.
// Catalog input differs by market; search, detail and status share one projection.
func RegisterSymbols(g fiber.Router, d *Deps) {
	stores := map[string]*symbolStore{
		"kr": {root: d.DataRoot},
		"us": {root: d.DataRoot, market: "us"},
	}
	selectStore := func(c *fiber.Ctx) (*symbolStore, error) {
		market := strings.ToLower(strings.TrimSpace(c.Query("market", "kr")))
		store, ok := stores[market]
		if !ok {
			return nil, fmt.Errorf("unsupported market")
		}
		return store, nil
	}
	overseasStore := &lsOverseasSymbolStore{root: d.DataRoot, client: d.LS}

	g.Get("/search", func(c *fiber.Ctx) error {
		q := strings.TrimSpace(c.Query("q"))
		if q == "" {
			q = strings.TrimSpace(c.Query("query"))
		}
		limit := c.QueryInt("limit", 30)
		if limit < 1 {
			limit = 30
		}
		if limit > 50 {
			limit = 50
		}
		exchange := strings.ToLower(strings.TrimSpace(c.Query("exchange")))
		store, err := selectStore(c)
		if err != nil {
			return errJSON(c, fiber.StatusBadRequest, "시장을 확인해 주세요.")
		}
		all, err := store.load()
		if err != nil {
			return errJSON(c, fiber.StatusInternalServerError, "종목 목록을 불러오지 못했습니다. 잠시 후 다시 시도해 주세요.")
		}
		if q == "" {
			return c.JSON(fiber.Map{
				"query": "",
				"total": 0,
				"items": []fiber.Map{},
			})
		}

		out := make([]Symbol, 0, limit)
		query := strings.ToLower(q)
		for _, s := range all {
			if exchange != "" && exchange != "all" && exchange != normalizeExchange(s.Market) {
				continue
			}
			if strings.Contains(strings.ToLower(s.Code), query) || strings.Contains(strings.ToLower(s.Name+" "+s.SearchName), query) {
				out = append(out, s)
				if len(out) >= limit {
					break
				}
			}
		}
		return c.JSON(fiber.Map{
			"query": q,
			"total": len(out),
			"items": normalizeSymbols(out),
		})
	})

	g.Get("/overseas/search", lsOverseasSymbolSearchHandler(overseasStore))

	g.Get("/status", func(c *fiber.Ctx) error {
		store, err := selectStore(c)
		if err != nil {
			return errJSON(c, fiber.StatusBadRequest, "시장을 확인해 주세요.")
		}
		all, err := store.load()
		if err != nil {
			return errJSON(c, fiber.StatusInternalServerError, "종목 목록을 불러오지 못했습니다. 잠시 후 다시 시도해 주세요.")
		}
		kospiCount, kosdaqCount := countExchanges(all)
		var updated any
		if store.updatedAt != "" && store.updatedAt != "seed" {
			updated = store.updatedAt
		}
		return c.JSON(fiber.Map{
			"kospi_count":    kospiCount,
			"kosdaq_count":   kosdaqCount,
			"total_count":    len(all),
			"updated_at":     updated,
			"kospi_updated":  updated,
			"kosdaq_updated": updated,
			"needs_update":   len(all) == 0 || store.updatedAt == "" || store.updatedAt == "seed",
		})
	})

	g.Get("/:code", func(c *fiber.Ctx) error {
		code := strings.ToUpper(strings.TrimSpace(c.Params("code")))
		store, err := selectStore(c)
		if err != nil {
			return errJSON(c, fiber.StatusBadRequest, "시장을 확인해 주세요.")
		}
		all, err := store.load()
		if err != nil {
			return errJSON(c, fiber.StatusInternalServerError, "종목 목록을 불러오지 못했습니다. 잠시 후 다시 시도해 주세요.")
		}
		for _, s := range all {
			if s.Code == code {
				return c.JSON(fiber.Map{
					"status": "success",
					"data":   normalizeSymbol(s),
				})
			}
		}
		return errJSON(c, fiber.StatusNotFound, "종목을 찾을 수 없습니다. 종목 코드를 확인해 주세요.")
	})
}

const (
	lsOverseasSymbolCacheTTL = 24 * time.Hour
	lsOverseasReadCount      = 500
	lsOverseasMaxPages       = 10
)

type lsOverseasSymbol struct {
	KeySymbol    string   `json:"keysymbol,omitempty"`
	Symbol       string   `json:"symbol"`
	Exchange     string   `json:"exchange"`
	ExchangeName string   `json:"exchange_name,omitempty"`
	ExchCD       string   `json:"exchcd,omitempty"`
	KoreanName   string   `json:"korean_name,omitempty"`
	EnglishName  string   `json:"english_name,omitempty"`
	Currency     string   `json:"currency,omitempty"`
	Industry     string   `json:"industry,omitempty"`
	ISIN         string   `json:"isin,omitempty"`
	ListedDate   string   `json:"listed_date,omitempty"`
	Suspend      string   `json:"suspend,omitempty"`
	SellOnly     string   `json:"sellonly,omitempty"`
	Fractional   string   `json:"fractional_trading,omitempty"`
	Aliases      []string `json:"aliases,omitempty"`
}

type lsOverseasSymbolCacheFile struct {
	Source    string             `json:"source"`
	Natcode   string             `json:"natcode"`
	Exgubun   string             `json:"exgubun"`
	FetchedAt string             `json:"fetched_at"`
	Items     []lsOverseasSymbol `json:"items"`
}

type lsOverseasSymbolCache struct {
	items     []lsOverseasSymbol
	fetchedAt time.Time
}

type lsOverseasSymbolStore struct {
	root   string
	client interface {
		Call(ctx context.Context, profile string, resourceURL string, trCD string, body map[string]any) ([]byte, map[string]any, error)
		CallWithContinuation(ctx context.Context, profile string, resourceURL string, trCD string, body map[string]any, continuationKey string) ([]byte, map[string]any, error)
	}
	mu    sync.RWMutex
	cache map[string]lsOverseasSymbolCache
}

func lsOverseasSymbolSearchHandler(store *lsOverseasSymbolStore) fiber.Handler {
	return func(c *fiber.Ctx) error {
		q := strings.TrimSpace(c.Query("q"))
		if q == "" {
			q = strings.TrimSpace(c.Query("query"))
		}
		limit := c.QueryInt("limit", 20)
		if limit < 1 {
			limit = 20
		}
		if limit > 50 {
			limit = 50
		}
		if q == "" {
			return c.JSON(fiber.Map{
				"source": "ls",
				"query":  "",
				"total":  0,
				"items":  []fiber.Map{},
			})
		}

		natcode := strings.ToUpper(strings.TrimSpace(c.Query("natcode", "US")))
		if natcode == "" {
			natcode = "US"
		}
		exchangeFilter := strings.TrimSpace(c.Query("exchange", "all"))
		exgubun := lsOverseasExchangeGroup(exchangeFilter)
		profile := "prod"

		scored := make([]scoredLSOverseasSymbol, 0, limit)
		seen := map[string]bool{}
		add := func(row lsOverseasSymbol, score int) {
			row.Symbol = strings.ToUpper(strings.TrimSpace(row.Symbol))
			if row.Symbol == "" {
				return
			}
			if row.Exchange == "" {
				row.Exchange = lsOverseasExchangeFromCodes(row.ExchCD, "", "")
			}
			row = enrichLSOverseasSymbol(row)
			key := strings.TrimSpace(row.KeySymbol)
			if key == "" {
				key = row.Exchange + ":" + row.Symbol
			}
			key = strings.ToUpper(key)
			if seen[key] {
				return
			}
			seen[key] = true
			scored = append(scored, scoredLSOverseasSymbol{score: score, row: row})
		}

		upperQuery := strings.ToUpper(q)
		if looksLikeLSOverseasTicker(upperQuery) {
			for _, exchcd := range lsOverseasProbeExchanges(exgubun) {
				if row, err := store.probeTicker(c.Context(), profile, exchcd, upperQuery); err == nil && row.Symbol != "" {
					add(row, lsOverseasScoreExactSymbol+lsOverseasScoreSubstring)
				}
			}
		}

		items, stale, loadErr := store.load(c.Context(), profile, natcode, exgubun)
		if loadErr == nil {
			for _, row := range items {
				if !lsOverseasContains(row, q) {
					continue
				}
				add(row, lsOverseasScore(row, q, upperQuery))
			}
		}
		for _, row := range lsSearchAssistOverseasSymbols() {
			if !lsOverseasContains(row, q) {
				continue
			}
			add(row, lsOverseasScore(row, q, upperQuery))
		}
		if loadErr != nil && len(scored) == 0 {
			return errJSON(c, fiber.StatusBadGateway, "미국 주식 종목 목록을 불러오지 못했습니다. 잠시 후 다시 시도해 주세요.")
		}

		sort.SliceStable(scored, func(i, j int) bool {
			if scored[i].score != scored[j].score {
				return scored[i].score > scored[j].score
			}
			return scored[i].row.Symbol < scored[j].row.Symbol
		})
		if len(scored) > limit {
			scored = scored[:limit]
		}
		out := make([]fiber.Map, 0, len(scored))
		for _, item := range scored {
			out = append(out, normalizeLSOverseasSymbol(item.row))
		}
		response := fiber.Map{
			"source":          "ls",
			"source_tr":       "g3104+g3190",
			"query":           q,
			"natcode":         natcode,
			"exchange_filter": exchangeFilter,
			"total":           len(out),
			"items":           out,
		}
		if stale {
			response["stale"] = true
		}
		if loadErr != nil {
			response["partial"] = true
			response["warning"] = loadErr.Error()
		}
		return c.JSON(response)
	}
}

type scoredLSOverseasSymbol struct {
	score int
	row   lsOverseasSymbol
}

const (
	lsOverseasScoreExactSymbol  = 1000
	lsOverseasScoreExactName    = 800
	lsOverseasScoreEngStarts    = 400
	lsOverseasScoreSymbolStarts = 200
	lsOverseasScoreSubstring    = 50
)

func (s *lsOverseasSymbolStore) probeTicker(ctx context.Context, profile string, exchcd string, symbol string) (lsOverseasSymbol, error) {
	if s == nil || s.client == nil {
		return lsOverseasSymbol{}, fmt.Errorf("ls client not configured")
	}
	exchcd = strings.TrimSpace(exchcd)
	body := map[string]any{
		"g3104InBlock": map[string]any{
			"delaygb":   "R",
			"keysymbol": exchcd + symbol,
			"exchcd":    exchcd,
			"symbol":    symbol,
		},
	}
	_, raw, err := s.client.Call(ctx, profile, "/overseas-stock/market-data", "g3104", body)
	if err != nil {
		return lsOverseasSymbol{}, err
	}
	if lsOverseasNoSuchSymbol(raw) {
		return lsOverseasSymbol{}, fmt.Errorf("ls g3104 returned no such symbol")
	}
	block := asMap(raw["g3104OutBlock"])
	hasExchangeHint := firstNonEmptyString(
		asString(block["exchcd"]),
		asString(block["exchange"]),
		asString(block["exchange_id"]),
		asString(block["exchange_name"]),
		asString(block["exchname"]),
	) != ""
	row := parseLSOverseasSymbol(block)
	if row.Symbol == "" {
		row.Symbol = symbol
	}
	if row.KeySymbol == "" {
		row.KeySymbol = exchcd + symbol
	}
	if row.ExchCD == "" {
		row.ExchCD = exchcd
	}
	if row.Exchange == "" || !hasExchangeHint {
		row.Exchange = lsOverseasExchangeFromCodes(row.ExchCD, "", "")
		row.ExchangeName = lsOverseasExchangeName(row.Exchange)
	}
	if strings.TrimSpace(row.KoreanName) == "" && strings.TrimSpace(row.EnglishName) == "" {
		row.EnglishName = symbol
	}
	if row.Currency == "" {
		row.Currency = "USD"
	}
	if row.Industry == "" {
		row.Industry = "LS VERIFIED TICKER"
	}
	return row, nil
}

func (s *lsOverseasSymbolStore) load(ctx context.Context, profile string, natcode string, exgubun string) ([]lsOverseasSymbol, bool, error) {
	if s == nil {
		return nil, false, fmt.Errorf("ls overseas symbol store not configured")
	}
	if s.cache == nil {
		s.mu.Lock()
		if s.cache == nil {
			s.cache = map[string]lsOverseasSymbolCache{}
		}
		s.mu.Unlock()
	}
	key := natcode + ":" + exgubun
	now := time.Now()

	s.mu.RLock()
	if entry, ok := s.cache[key]; ok && now.Sub(entry.fetchedAt) < lsOverseasSymbolCacheTTL {
		items := append([]lsOverseasSymbol(nil), entry.items...)
		s.mu.RUnlock()
		return items, false, nil
	}
	s.mu.RUnlock()

	if items, fetchedAt, ok := s.loadDisk(natcode, exgubun); ok && now.Sub(fetchedAt) < lsOverseasSymbolCacheTTL {
		s.storeMemory(key, items, fetchedAt)
		return append([]lsOverseasSymbol(nil), items...), false, nil
	}

	items, err := s.fetch(ctx, profile, natcode, exgubun)
	if err == nil {
		fetchedAt := time.Now()
		s.storeMemory(key, items, fetchedAt)
		_ = s.storeDisk(natcode, exgubun, items, fetchedAt)
		return append([]lsOverseasSymbol(nil), items...), false, nil
	}
	if items, fetchedAt, ok := s.loadDisk(natcode, exgubun); ok {
		s.storeMemory(key, items, fetchedAt)
		return append([]lsOverseasSymbol(nil), items...), true, err
	}
	return nil, false, err
}

func (s *lsOverseasSymbolStore) fetch(ctx context.Context, profile string, natcode string, exgubun string) ([]lsOverseasSymbol, error) {
	if s == nil || s.client == nil {
		return nil, fmt.Errorf("ls client not configured")
	}
	out := []lsOverseasSymbol{}
	cursor := ""
	seen := map[string]bool{}
	for page := 0; page < lsOverseasMaxPages; page++ {
		body := map[string]any{
			"g3190InBlock": map[string]any{
				"delaygb":   "R",
				"natcode":   natcode,
				"exgubun":   exgubun,
				"readcnt":   lsOverseasReadCount,
				"cts_value": cursor,
			},
		}
		_, raw, err := s.client.CallWithContinuation(ctx, profile, "/overseas-stock/market-data", "g3190", body, cursor)
		if err != nil {
			return nil, err
		}
		rows := asArray(raw["g3190OutBlock1"])
		if len(rows) == 0 {
			break
		}
		for _, value := range rows {
			row := parseLSOverseasSymbol(asMap(value))
			if row.Symbol == "" {
				continue
			}
			key := strings.ToUpper(strings.TrimSpace(row.KeySymbol))
			if key == "" {
				key = row.Exchange + ":" + row.Symbol
			}
			if seen[key] {
				continue
			}
			seen[key] = true
			out = append(out, row)
		}
		next := asString(asMap(raw["g3190OutBlock"])["cts_value"])
		if next == "" || next == cursor {
			break
		}
		cursor = next
	}
	return out, nil
}

func (s *lsOverseasSymbolStore) storeMemory(key string, items []lsOverseasSymbol, fetchedAt time.Time) {
	s.mu.Lock()
	defer s.mu.Unlock()
	if s.cache == nil {
		s.cache = map[string]lsOverseasSymbolCache{}
	}
	s.cache[key] = lsOverseasSymbolCache{items: append([]lsOverseasSymbol(nil), items...), fetchedAt: fetchedAt}
}

func (s *lsOverseasSymbolStore) rootDir() string {
	if strings.TrimSpace(s.root) == "" {
		return "/app/data"
	}
	return s.root
}

func (s *lsOverseasSymbolStore) cachePath(natcode string, exgubun string) string {
	name := fmt.Sprintf("ls_overseas_symbols_%s_%s.json", strings.ToUpper(natcode), exgubun)
	return filepath.Join(s.rootDir(), name)
}

func (s *lsOverseasSymbolStore) loadDisk(natcode string, exgubun string) ([]lsOverseasSymbol, time.Time, bool) {
	path := s.cachePath(natcode, exgubun)
	info, err := os.Stat(path)
	if err != nil {
		return nil, time.Time{}, false
	}
	raw, err := os.ReadFile(path)
	if err != nil {
		return nil, time.Time{}, false
	}
	var payload lsOverseasSymbolCacheFile
	if err := json.Unmarshal(raw, &payload); err != nil {
		return nil, time.Time{}, false
	}
	fetchedAt := info.ModTime()
	if parsed, err := time.Parse(time.RFC3339, payload.FetchedAt); err == nil {
		fetchedAt = parsed
	}
	return payload.Items, fetchedAt, true
}

func (s *lsOverseasSymbolStore) storeDisk(natcode string, exgubun string, items []lsOverseasSymbol, fetchedAt time.Time) error {
	if err := os.MkdirAll(s.rootDir(), 0o755); err != nil {
		return err
	}
	payload := lsOverseasSymbolCacheFile{
		Source:    "ls-g3190",
		Natcode:   natcode,
		Exgubun:   exgubun,
		FetchedAt: fetchedAt.Format(time.RFC3339),
		Items:     items,
	}
	raw, err := json.MarshalIndent(payload, "", "  ")
	if err != nil {
		return err
	}
	return os.WriteFile(s.cachePath(natcode, exgubun), raw, 0o644)
}

func parseLSOverseasSymbol(row map[string]any) lsOverseasSymbol {
	symbol := strings.ToUpper(asString(row["symbol"]))
	exchcd := asString(row["exchcd"])
	rawExchange := firstNonEmptyString(asString(row["exchange"]), asString(row["exchange_id"]))
	exchangeName := firstNonEmptyString(asString(row["exchange_name"]), asString(row["exchname"]))
	exchange := lsOverseasExchangeFromCodes(exchcd, rawExchange, exchangeName)
	return lsOverseasSymbol{
		KeySymbol:    firstNonEmptyString(asString(row["keysymbol"]), exchcd+symbol),
		Symbol:       symbol,
		Exchange:     exchange,
		ExchangeName: firstNonEmptyString(exchangeName, lsOverseasExchangeName(exchange)),
		ExchCD:       exchcd,
		KoreanName:   asString(row["korname"]),
		EnglishName:  asString(row["engname"]),
		Currency:     firstNonEmptyString(asString(row["currency"]), "USD"),
		Industry:     firstNonEmptyString(asString(row["induname"]), asString(row["industry"])),
		ISIN:         asString(row["isin"]),
		ListedDate:   asString(row["listed_date"]),
		Suspend:      asString(row["suspend"]),
		SellOnly:     asString(row["sellonly"]),
		Fractional:   asString(row["point"]),
	}
}

func lsOverseasNoSuchSymbol(raw map[string]any) bool {
	msg := strings.ToLower(firstNonEmptyString(asString(raw["rsp_msg"]), asString(raw["message"])))
	return strings.Contains(msg, "해당종목") || strings.Contains(msg, "no such") || strings.Contains(msg, "not found")
}

func normalizeLSOverseasSymbol(row lsOverseasSymbol) fiber.Map {
	name := firstNonEmptyString(row.KoreanName, row.EnglishName, row.Symbol)
	sector := firstNonEmptyString(row.Industry, "기타")
	return fiber.Map{
		"symbol":             row.Symbol,
		"code":               row.Symbol,
		"name":               name,
		"korean_name":        row.KoreanName,
		"english_name":       row.EnglishName,
		"exchange":           row.Exchange,
		"exchange_name":      firstNonEmptyString(row.ExchangeName, lsOverseasExchangeName(row.Exchange)),
		"exchcd":             row.ExchCD,
		"keysymbol":          row.KeySymbol,
		"sector":             sector,
		"industry":           row.Industry,
		"currency":           firstNonEmptyString(row.Currency, "USD"),
		"isin":               row.ISIN,
		"listed_date":        row.ListedDate,
		"trading_status":     row.Suspend,
		"sellonly":           row.SellOnly,
		"fractional_trading": row.Fractional,
		"aliases":            row.Aliases,
	}
}

func lsOverseasExchangeGroup(exchange string) string {
	switch strings.ToLower(strings.TrimSpace(exchange)) {
	case "nas", "nasd", "nasdaq", "82", "2":
		return "2"
	case "nys", "nyse", "ams", "amex", "81", "1":
		return "1"
	default:
		return "0"
	}
}

func lsOverseasProbeExchanges(exgubun string) []string {
	switch exgubun {
	case "2":
		return []string{"82"}
	case "1":
		return []string{"81"}
	default:
		return []string{"82", "81"}
	}
}

func lsAssistSymbol(symbol string, exchange string, englishName string, koreanName string, industry string, aliases ...string) lsOverseasSymbol {
	symbol = strings.ToUpper(strings.TrimSpace(symbol))
	exchange = strings.ToUpper(strings.TrimSpace(exchange))
	if exchange == "" {
		exchange = "NAS"
	}
	normalizedExchange := lsOverseasExchangeFromCodes(lsOverseasExchCDForInput(exchange), exchange, "")
	exchcd := lsOverseasExchCDForInput(normalizedExchange)
	cleanAliases := []string{}
	for _, alias := range aliases {
		if strings.TrimSpace(alias) != "" {
			cleanAliases = append(cleanAliases, strings.TrimSpace(alias))
		}
	}
	return lsOverseasSymbol{
		KeySymbol:    exchcd + symbol,
		Symbol:       symbol,
		Exchange:     normalizedExchange,
		ExchangeName: lsOverseasExchangeName(normalizedExchange),
		ExchCD:       exchcd,
		KoreanName:   koreanName,
		EnglishName:  englishName,
		Currency:     "USD",
		Industry:     industry,
		Aliases:      cleanAliases,
	}
}

// lsSearchAssistOverseasSymbolsTable is built once at package init; the
// previous per-call rebuild ran inside per-row search/enrich loops. The slice
// and its entries (including each Aliases backing array) are shared across
// requests and MUST be treated as read-only: callers may copy row structs
// (range does this), but must copy Aliases before mutating it — see
// enrichLSOverseasSymbol, which clones with append([]string(nil), ...).
var lsSearchAssistOverseasSymbolsTable = []lsOverseasSymbol{
	lsAssistSymbol("SPCX", "NAS", "Space Exploration Technologies Corp", "스페이스X", "우주항공/통신", "SpaceX", "스페이스엑스", "Starlink", "스타링크"),
	lsAssistSymbol("AAPL", "NAS", "Apple Inc", "애플", "빅테크", "Apple"),
	lsAssistSymbol("MSFT", "NAS", "Microsoft Corp", "마이크로소프트", "빅테크", "Microsoft"),
	lsAssistSymbol("NVDA", "NAS", "NVIDIA Corp", "엔비디아", "반도체", "Nvidia"),
	lsAssistSymbol("TSLA", "NAS", "Tesla Inc", "테슬라", "자동차/전기차", "Tesla"),
	lsAssistSymbol("AMZN", "NAS", "Amazon.com Inc", "아마존", "플랫폼/소비", "Amazon"),
	lsAssistSymbol("GOOGL", "NAS", "Alphabet Inc Class A", "알파벳", "빅테크", "Google", "구글"),
	lsAssistSymbol("META", "NAS", "Meta Platforms Inc", "메타", "플랫폼", "Facebook", "페이스북"),
	lsAssistSymbol("AVGO", "NAS", "Broadcom Inc", "브로드컴", "반도체", "Broadcom"),
	lsAssistSymbol("AMD", "NAS", "Advanced Micro Devices Inc", "AMD", "반도체", "Advanced Micro Devices"),
	lsAssistSymbol("PLTR", "NAS", "Palantir Technologies Inc", "팔란티어", "소프트웨어/AI", "Palantir"),
	lsAssistSymbol("NFLX", "NAS", "Netflix Inc", "넷플릭스", "미디어", "Netflix"),
	lsAssistSymbol("INTC", "NAS", "Intel Corp", "인텔", "반도체", "Intel"),
	lsAssistSymbol("MU", "NAS", "Micron Technology Inc", "마이크론", "반도체", "Micron"),
	lsAssistSymbol("SNDK", "NAS", "Sandisk Corp", "샌디스크", "반도체/스토리지", "SanDisk", "Sandisk"),
	lsAssistSymbol("ORCL", "NYS", "Oracle Corp", "오라클", "소프트웨어", "Oracle"),
	lsAssistSymbol("CRM", "NYS", "Salesforce Inc", "세일즈포스", "소프트웨어", "Salesforce"),
	lsAssistSymbol("IBM", "NYS", "International Business Machines Corp", "IBM", "소프트웨어/인프라", "International Business Machines"),
	lsAssistSymbol("UBER", "NYS", "Uber Technologies Inc", "우버", "모빌리티", "Uber"),
	lsAssistSymbol("DIS", "NYS", "Walt Disney Co", "디즈니", "미디어", "Disney"),
	lsAssistSymbol("NKE", "NYS", "Nike Inc", "나이키", "소비재", "Nike"),
	lsAssistSymbol("BA", "NYS", "Boeing Co", "보잉", "항공우주", "Boeing"),
	lsAssistSymbol("GE", "NYS", "GE Aerospace", "GE 에어로스페이스", "산업재", "General Electric"),
	lsAssistSymbol("MCD", "NYS", "McDonald's Corp", "맥도날드", "소비재", "McDonalds"),
	lsAssistSymbol("HD", "NYS", "Home Depot Inc", "홈디포", "소비재", "Home Depot"),
	lsAssistSymbol("COST", "NAS", "Costco Wholesale Corp", "코스트코", "소비재", "Costco"),
	lsAssistSymbol("WMT", "NYS", "Walmart Inc", "월마트", "소비재", "Walmart"),
	lsAssistSymbol("KO", "NYS", "Coca-Cola Co", "코카콜라", "소비재", "Coca Cola"),
	lsAssistSymbol("JPM", "NYS", "JPMorgan Chase & Co", "JP모건", "금융", "JPMorgan"),
	lsAssistSymbol("XOM", "NYS", "Exxon Mobil Corp", "엑슨모빌", "에너지", "Exxon"),
	lsAssistSymbol("LLY", "NYS", "Eli Lilly and Co", "일라이릴리", "헬스케어", "Eli Lilly"),
	lsAssistSymbol("UNH", "NYS", "UnitedHealth Group Inc", "유나이티드헬스", "헬스케어", "UnitedHealth"),
	lsAssistSymbol("V", "NYS", "Visa Inc", "비자", "금융", "Visa"),
	lsAssistSymbol("MA", "NYS", "Mastercard Inc", "마스터카드", "금융", "Mastercard"),
	lsAssistSymbol("QQQ", "NAS", "Invesco QQQ Trust", "인베스코 QQQ", "ETF", "Nasdaq 100 ETF", "나스닥 ETF"),
	lsAssistSymbol("SOXX", "NAS", "iShares Semiconductor ETF", "아이셰어즈 반도체 ETF", "ETF", "Semiconductor ETF", "반도체 ETF"),
	lsAssistSymbol("SPY", "AMS", "SPDR S&P 500 ETF Trust", "SPDR S&P 500 ETF", "ETF", "S&P 500 ETF"),
	lsAssistSymbol("DIA", "AMS", "SPDR Dow Jones Industrial Average ETF Trust", "다우존스 ETF", "ETF", "Dow Jones ETF", "다우 ETF"),
	lsAssistSymbol("IWM", "AMS", "iShares Russell 2000 ETF", "러셀2000 ETF", "ETF", "Russell 2000 ETF"),
}

// lsSearchAssistOverseasSymbols returns the shared read-only assist table.
// Do not mutate the returned slice or its entries in place.
func lsSearchAssistOverseasSymbols() []lsOverseasSymbol {
	return lsSearchAssistOverseasSymbolsTable
}

func enrichLSOverseasSymbol(row lsOverseasSymbol) lsOverseasSymbol {
	symbol := strings.ToUpper(strings.TrimSpace(row.Symbol))
	if symbol == "" {
		return row
	}
	rowExchange := strings.ToUpper(strings.TrimSpace(row.Exchange))
	for _, assist := range lsSearchAssistOverseasSymbols() {
		if assist.Symbol != symbol {
			continue
		}
		if rowExchange != "" && assist.Exchange != rowExchange {
			continue
		}
		if row.KoreanName == "" {
			row.KoreanName = assist.KoreanName
		}
		if row.EnglishName == "" || strings.EqualFold(row.EnglishName, row.Symbol) {
			row.EnglishName = assist.EnglishName
		}
		if row.Industry == "" || row.Industry == "LS VERIFIED TICKER" {
			row.Industry = assist.Industry
		}
		if len(row.Aliases) == 0 {
			row.Aliases = append([]string(nil), assist.Aliases...)
		}
		if row.ExchangeName == "" {
			row.ExchangeName = assist.ExchangeName
		}
		return row
	}
	return row
}

func lsOverseasExchCDForInput(exchange string) string {
	switch strings.ToUpper(strings.TrimSpace(exchange)) {
	case "82", "NAS", "NASD", "NASDAQ":
		return "82"
	default:
		return "81"
	}
}

func lsOverseasExchangeFromCodes(exchcd string, rawExchange string, exchangeName string) string {
	haystack := strings.ToUpper(strings.TrimSpace(rawExchange + " " + exchangeName))
	if strings.Contains(haystack, "AMEX") || strings.Contains(haystack, "ARCA") || strings.Contains(haystack, "AMS") {
		return "AMS"
	}
	if strings.Contains(haystack, "NAS") {
		return "NAS"
	}
	if strings.Contains(haystack, "NYSE") || strings.Contains(haystack, "NYS") {
		return "NYS"
	}
	switch strings.TrimSpace(exchcd) {
	case "82":
		return "NAS"
	case "81":
		return "NYS"
	default:
		return "NAS"
	}
}

func lsOverseasExchangeName(exchange string) string {
	switch strings.ToUpper(strings.TrimSpace(exchange)) {
	case "NAS":
		return "NASDAQ"
	case "AMS":
		return "AMEX"
	default:
		return "NYSE"
	}
}

func looksLikeLSOverseasTicker(query string) bool {
	query = strings.TrimSpace(query)
	if len(query) < 1 || len(query) > 16 {
		return false
	}
	for _, r := range query {
		if (r >= 'A' && r <= 'Z') || (r >= '0' && r <= '9') || r == '.' || r == '-' {
			continue
		}
		return false
	}
	return true
}

func lsOverseasContains(row lsOverseasSymbol, query string) bool {
	needle := strings.ToLower(strings.TrimSpace(query))
	if needle == "" {
		return true
	}
	if strings.Contains(strings.ToLower(row.Symbol), needle) ||
		strings.Contains(strings.ToLower(row.KeySymbol), needle) ||
		strings.Contains(strings.ToLower(row.KoreanName), needle) ||
		strings.Contains(strings.ToLower(row.EnglishName), needle) ||
		strings.Contains(strings.ToLower(row.Industry), needle) {
		return true
	}
	for _, alias := range row.Aliases {
		if strings.Contains(strings.ToLower(alias), needle) {
			return true
		}
	}
	return false
}

func lsOverseasScore(row lsOverseasSymbol, query string, upperQuery string) int {
	score := 0
	if strings.EqualFold(row.Symbol, upperQuery) || strings.EqualFold(row.KeySymbol, upperQuery) {
		score += lsOverseasScoreExactSymbol
	}
	if row.KoreanName != "" && row.KoreanName == query {
		score += lsOverseasScoreExactName
	}
	if row.KoreanName != "" && strings.HasPrefix(strings.ToLower(row.KoreanName), strings.ToLower(query)) {
		score += lsOverseasScoreEngStarts
	}
	if row.EnglishName != "" {
		upperName := strings.ToUpper(row.EnglishName)
		if upperName == upperQuery || strings.HasPrefix(upperName, upperQuery+" ") {
			score += lsOverseasScoreEngStarts
		}
	}
	for _, alias := range row.Aliases {
		upperAlias := strings.ToUpper(alias)
		if upperAlias == upperQuery {
			score += lsOverseasScoreExactName
			continue
		}
		if strings.HasPrefix(upperAlias, upperQuery) {
			score += lsOverseasScoreEngStarts
		}
	}
	if strings.HasPrefix(strings.ToUpper(row.Symbol), upperQuery) {
		score += lsOverseasScoreSymbolStarts
	}
	score += lsOverseasScoreSubstring
	return score
}

type Symbol struct {
	Code          string `json:"code"`
	Name          string `json:"name"`
	SearchName    string `json:"-"`
	Market        string `json:"market,omitempty"`
	ETFGubun      string `json:"etf_gubun,omitempty"`
	SecurityGroup string `json:"security_group,omitempty"`
}

func normalizeExchange(market string) string {
	switch strings.ToLower(strings.TrimSpace(market)) {
	case "nas", "nasd", "nasdaq":
		return "nasdaq"
	case "nys", "nyse":
		return "nyse"
	case "ams", "amex":
		return "amex"
	case "kosdaq":
		return "kosdaq"
	default:
		return "kospi"
	}
}

func exchangeName(exchange string) string {
	return strings.ToUpper(exchange)
}

func normalizeSymbol(s Symbol) fiber.Map {
	exchange := normalizeExchange(s.Market)
	return fiber.Map{
		"code":          s.Code,
		"name":          s.Name,
		"exchange":      exchange,
		"exchange_name": exchangeName(exchange),
	}
}

func normalizeSymbols(list []Symbol) []fiber.Map {
	items := make([]fiber.Map, 0, len(list))
	for _, s := range list {
		items = append(items, normalizeSymbol(s))
	}
	return items
}

func countExchanges(list []Symbol) (int, int) {
	kospiCount := 0
	kosdaqCount := 0
	for _, s := range list {
		switch normalizeExchange(s.Market) {
		case "kosdaq":
			kosdaqCount++
		case "kospi":
			kospiCount++
		}
	}
	return kospiCount, kosdaqCount
}

type symbolStore struct {
	market      string
	root        string
	mu          sync.RWMutex
	cache       []Symbol
	cachedMtime int64
	updatedAt   string
}

func (s *symbolStore) path() string {
	root := s.root
	if root == "" {
		root = "/app/data"
	}
	market := s.market
	if market == "" {
		market = "kr"
	}
	return filepath.Join(root, "shared", "catalog", market, "symbols.json")
}

// load returns the cached symbol list, reloading from disk if the file mtime
// changed since the last load. This keeps the cache fresh after a /collect
// invocation without requiring a gateway restart.
func (s *symbolStore) load() ([]Symbol, error) {
	path := s.path()
	info, statErr := os.Stat(path)

	s.mu.RLock()
	currentMtime := s.cachedMtime
	currentLen := len(s.cache)
	s.mu.RUnlock()

	if statErr == nil && info.ModTime().UnixNano() == currentMtime && currentLen > 0 {
		s.mu.RLock()
		defer s.mu.RUnlock()
		return s.cache, nil
	}

	s.mu.Lock()
	defer s.mu.Unlock()

	if statErr != nil {
		// Fallback minimal seed list — UI is usable even before collection runs.
		if !os.IsNotExist(statErr) {
			return nil, statErr
		}
		seed := []Symbol{
			{Code: "005930", Name: "삼성전자", Market: "KOSPI"},
			{Code: "000660", Name: "SK하이닉스", Market: "KOSPI"},
			{Code: "035420", Name: "NAVER", Market: "KOSPI"},
			{Code: "035720", Name: "카카오", Market: "KOSPI"},
			{Code: "207940", Name: "삼성바이오로직스", Market: "KOSPI"},
		}
		if s.market == "us" {
			seed = nil
			for _, row := range lsSearchAssistOverseasSymbols() {
				seed = append(seed, Symbol{Code: row.Symbol, Name: firstNonEmptyString(row.KoreanName, row.EnglishName, row.Symbol), Market: row.Exchange})
			}
		}
		s.cache = seed
		s.cachedMtime = 0
		s.updatedAt = "seed"
		return seed, nil
	}

	raw, err := os.ReadFile(path)
	if err != nil {
		return nil, err
	}
	// The US master promotion retains provider field names. Adapt those inputs
	// here, before the same search/detail/status handlers consume the catalog.
	var rows []struct {
		Symbol
		Ticker   string `json:"symbol"`
		Exchange string `json:"exchange"`
		NameKO   string `json:"name_ko"`
		NameEN   string `json:"name_en"`
	}
	if err := json.Unmarshal(raw, &rows); err != nil {
		return nil, err
	}
	list := make([]Symbol, 0, len(rows))
	for _, row := range rows {
		item := row.Symbol
		if s.market == "us" {
			item.Code = strings.ToUpper(firstNonEmptyString(row.Ticker, item.Code))
			item.Name = firstNonEmptyString(row.NameKO, row.NameEN, item.Name, item.Code)
			item.SearchName = row.NameEN
			item.Market = row.Exchange
		}
		if item.Code != "" {
			list = append(list, item)
		}
	}
	s.cachedMtime = info.ModTime().UnixNano()
	s.updatedAt = info.ModTime().Format("2006-01-02 15:04:05")
	s.cache = list
	return list, nil
}
