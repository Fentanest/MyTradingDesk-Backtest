package handlers

import (
	"context"
	"encoding/json"
	"errors"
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
	overseasStore := &lsOverseasSymbolStore{root: d.DataRoot}
	if d.LS != nil {
		overseasStore.client = d.LS
	}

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
		all, fetchedAt, stale, err := store.load()
		if err != nil {
			return errJSON(c, fiber.StatusInternalServerError, "종목 목록을 불러오지 못했습니다. 잠시 후 다시 시도해 주세요.")
		}
		state := fiber.Map{"partial": fetchedAt.IsZero(), "stale": stale}
		if !fetchedAt.IsZero() {
			state["master_fetched_at"] = fetchedAt.UTC().Format(time.RFC3339)
		}
		if q == "" {
			state["query"], state["total"], state["items"] = "", 0, []fiber.Map{}
			return c.JSON(state)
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
		state["query"], state["total"], state["items"] = q, len(out), normalizeSymbols(out)
		return c.JSON(state)
	})

	g.Get("/overseas/search", lsOverseasSymbolSearchHandler(overseasStore))

	g.Get("/status", func(c *fiber.Ctx) error {
		store, err := selectStore(c)
		if err != nil {
			return errJSON(c, fiber.StatusBadRequest, "시장을 확인해 주세요.")
		}
		all, fetchedAt, stale, err := store.load()
		if err != nil {
			return errJSON(c, fiber.StatusInternalServerError, "종목 목록을 불러오지 못했습니다. 잠시 후 다시 시도해 주세요.")
		}
		var updated any
		if !fetchedAt.IsZero() {
			updated = fetchedAt.UTC().Format(time.RFC3339)
		}
		market := store.market
		if market == "" {
			market = "kr"
		}
		status := fiber.Map{
			"market":       market,
			"total_count":  len(all),
			"updated_at":   updated,
			"needs_update": len(all) == 0 || fetchedAt.IsZero() || stale,
		}
		// 코스피/코스닥 구분은 국장 전용이다. 미장에는 이 키를 싣지 않는다.
		if market == "kr" {
			status["kospi_count"], status["kosdaq_count"] = countExchanges(all)
			status["kospi_updated"], status["kosdaq_updated"] = updated, updated
		}
		return c.JSON(status)
	})

	g.Get("/:code", func(c *fiber.Ctx) error {
		code := strings.ToUpper(strings.TrimSpace(c.Params("code")))
		store, err := selectStore(c)
		if err != nil {
			return errJSON(c, fiber.StatusBadRequest, "시장을 확인해 주세요.")
		}
		all, _, _, err := store.load()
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
	// Legacy BT snapshots could contain truncated or empty master reads.
	lsOverseasCacheSource = "ls-g3190-complete-v2"
	// 2026-10-20: NAS 11 pages/5,191 rows; NYS 6 pages/2,813 rows.
	lsOverseasMaxPages = 20 // 10,000 rows per group, with incomplete reads rejected.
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

var (
	errLSOverseasSymbolsLoading = errors.New("ls overseas symbol master loading")
	errLSOverseasSymbolNotFound = errors.New("ls overseas symbol not found")
	errLSOverseasNoClient       = errors.New("ls client not configured")
)

const (
	// With a master loaded, a search waits this long at most for g3104; a
	// later probe result is kept for the next search (live probe pair ~0.2 s).
	lsOverseasProbeWait = 300 * time.Millisecond
	lsOverseasProbeTTL  = 10 * time.Minute
)

// lsOverseasProbe is one g3104 ticker check shared by concurrent searches.
// Its fields are written before done is closed.
type lsOverseasProbe struct {
	done chan struct{}
	at   time.Time
	row  lsOverseasSymbol
	err  error
}

type lsOverseasSymbolRefresh struct {
	loading bool
	retryAt time.Time
	err     error
}

type lsOverseasSymbolStore struct {
	root   string
	client interface {
		Call(ctx context.Context, profile string, resourceURL string, trCD string, body map[string]any) ([]byte, map[string]any, error)
		CallWithContinuation(ctx context.Context, profile string, resourceURL string, trCD string, body map[string]any, continuationKey string) ([]byte, map[string]any, error)
	}
	mu      sync.RWMutex
	cache   map[string]lsOverseasSymbolCache
	refresh map[string]lsOverseasSymbolRefresh
	probes  map[string]*lsOverseasProbe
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

		natcode, natcodeOK := parseOverseasNatcode(c.Query("natcode", "US"))
		if !natcodeOK {
			return errJSON(c, fiber.StatusBadRequest, "invalid natcode")
		}
		exchangeFilter := strings.TrimSpace(c.Query("exchange", "all"))
		exgubun := lsOverseasExchangeGroup(exchangeFilter)
		venue := lsOverseasSearchVenue(exchangeFilter)
		matchesExchange := func(row lsOverseasSymbol) bool {
			if venue != "" {
				return row.Exchange == venue
			}
			if exgubun == "0" {
				return true
			}
			return lsOverseasRowGroup(row) == exgubun
		}
		profile := "prod"

		scored := make([]scoredLSOverseasSymbol, 0, limit)
		seen := map[string]int{}
		add := func(row lsOverseasSymbol, score int) {
			row.Symbol = strings.ToUpper(strings.TrimSpace(row.Symbol))
			if row.Symbol == "" {
				return
			}
			if row.Exchange == "" {
				row.Exchange = lsOverseasExchangeFromCodes(row.ExchCD, "", "")
			}
			row = enrichLSOverseasSymbol(row)
			// Every source (master, probe, assist table) obeys the requested venue.
			if !matchesExchange(row) {
				return
			}
			key := strings.TrimSpace(row.KeySymbol)
			if key == "" {
				key = row.Exchange + ":" + row.Symbol
			}
			key = strings.ToUpper(key)
			if at, dup := seen[key]; dup {
				// A confirmed venue completes an unconfirmed row with the same key.
				if scored[at].row.Exchange == "" && row.Exchange != "" {
					scored[at].row.Exchange = row.Exchange
					scored[at].row.ExchangeName = row.ExchangeName
					if score > scored[at].score {
						scored[at].score = score
					}
				}
				return
			}
			seen[key] = len(scored)
			scored = append(scored, scoredLSOverseasSymbol{score: score, row: row})
		}

		upperQuery := strings.ToUpper(q)
		items, fetchedAt, stale, loadErr := store.load(c.Context(), profile, natcode, exgubun)
		// A master (fresh or expired) is a complete listing; without one only
		// the probe and assist table were searched.
		hasMaster := loadErr == nil || stale
		// g3104 only verifies the exact ticker. When the loaded master (fresh or
		// expired) already has it there is no probe. Otherwise the probe is for
		// listings g3190 omits (2026-10-21 live master: no SPY, DIA, IWM, GLD,
		// VOO, ARKK) and for a cold master: with a master the search waits at most
		// lsOverseasProbeWait and a later result is merged by the next search;
		// without one it waits for the probe as before.
		masterHasTicker := false
		probeIncomplete, probeFound := false, false
		for _, row := range items {
			if strings.EqualFold(row.Symbol, upperQuery) && row.Exchange != "" && matchesExchange(row) {
				masterHasTicker = true
				break
			}
		}
		if !masterHasTicker && looksLikeLSOverseasTicker(upperQuery) {
			var timeout <-chan struct{} // nil: wait (cold); closed: stop waiting
			if hasMaster {
				wait, cancel := context.WithTimeout(context.Background(), lsOverseasProbeWait)
				defer cancel()
				timeout = wait.Done()
			}
			probes := []*lsOverseasProbe{}
			for _, exchcd := range lsOverseasProbeExchanges(exgubun) {
				probes = append(probes, store.probe(profile, exchcd, upperQuery))
			}
			for _, probe := range probes {
				select {
				case <-probe.done:
				default:
					select {
					case <-probe.done:
					case <-timeout:
						// Still running in store.probes; the next same search
						// merges its result.
						probeIncomplete = true
						continue
					}
				}
				if errors.Is(probe.err, errLSOverseasSymbolNotFound) {
					continue
				}
				if probe.err != nil {
					// Not kept by store.probe, so the next same search asks LS again.
					probeIncomplete = true
					continue
				}
				if confirmed := enrichLSOverseasSymbol(probe.row); confirmed.Exchange == "" {
					// g3104 named no venue: the listing exists but its venue is unconfirmed.
					probeIncomplete = true
				} else {
					probeFound = probeFound || matchesExchange(confirmed)
				}
				add(probe.row, lsOverseasScoreExactSymbol+lsOverseasScoreSubstring)
			}
		}
		for _, row := range items {
			if !lsOverseasContains(row, q) {
				continue
			}
			add(row, lsOverseasScore(row, q, upperQuery))
		}
		for _, row := range lsSearchAssistOverseasSymbols() {
			if !lsOverseasContains(row, q) {
				continue
			}
			add(row, lsOverseasScore(row, q, upperQuery))
		}
		if !hasMaster && loadErr != errLSOverseasSymbolsLoading && len(scored) == 0 {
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
		if hasMaster {
			response["master_fetched_at"] = fetchedAt.Format(time.RFC3339)
		}
		if stale {
			response["stale"] = true
		}
		if !hasMaster {
			response["partial"] = true
			response["warning"] = loadErr.Error()
		} else if probeIncomplete && !probeFound {
			response["partial"] = true
		}
		// Rows without a confirmed venue are listings, not misses: say so.
		unconfirmed := 0
		for _, item := range scored {
			if item.row.Exchange == "" {
				unconfirmed++
			}
		}
		if unconfirmed > 0 {
			response["partial"] = true
			if response["warning"] == nil {
				response["warning"] = fmt.Sprintf("거래소 미확인 %d건 — 티커로 검색하면 거래소를 확인합니다", unconfirmed)
			}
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

// probe returns the shared g3104 check for exchcd+symbol, starting it in the
// background unless one is in flight or a listing or confirmed miss is cached
// within lsOverseasProbeTTL. Failures are retried by the next search.
func (s *lsOverseasSymbolStore) probe(profile string, exchcd string, symbol string) *lsOverseasProbe {
	key := exchcd + symbol
	now := time.Now()
	s.mu.Lock()
	defer s.mu.Unlock()
	if s.probes == nil {
		s.probes = map[string]*lsOverseasProbe{}
	}
	if probe := s.probes[key]; probe != nil {
		select {
		case <-probe.done:
			if now.Sub(probe.at) < lsOverseasProbeTTL &&
				(probe.err == nil || errors.Is(probe.err, errLSOverseasSymbolNotFound)) {
				return probe
			}
		default:
			return probe
		}
	}
	for old, probe := range s.probes {
		select {
		case <-probe.done:
			if now.Sub(probe.at) >= lsOverseasProbeTTL {
				delete(s.probes, old)
			}
		default:
		}
	}
	probe := &lsOverseasProbe{done: make(chan struct{})}
	s.probes[key] = probe
	symbol = strings.Clone(symbol) // Fiber query storage is request-scoped.
	go func() {
		probe.row, probe.err = s.probeTicker(context.Background(), profile, exchcd, symbol)
		probe.at = time.Now()
		close(probe.done)
	}()
	return probe
}

func (s *lsOverseasSymbolStore) probeTicker(ctx context.Context, profile string, exchcd string, symbol string) (lsOverseasSymbol, error) {
	if s == nil || s.client == nil {
		return lsOverseasSymbol{}, errLSOverseasNoClient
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
	// Check the broker status for both listings and confirmed misses.
	if transport, ok := raw["_ls_transport"]; ok {
		if status := asString(asMap(transport)["http_status"]); status != "200" {
			if err != nil {
				return lsOverseasSymbol{}, err
			}
			return lsOverseasSymbol{}, fmt.Errorf("ls g3104 unexpected HTTP status %q", status)
		}
	}
	if lsG3104ConfirmsSymbolAbsent(raw, err) {
		return lsOverseasSymbol{}, errLSOverseasSymbolNotFound
	}
	if err != nil {
		return lsOverseasSymbol{}, err
	}
	block := asMap(raw["g3104OutBlock"])
	// The client passes IGW40011 without an OutBlock check; it is not a
	// documented g3104 reply, and an empty or null block names no listing.
	blockSymbol, isString := block["symbol"].(string)
	blockSymbol = strings.TrimSpace(blockSymbol)
	if code := asString(raw["rsp_cd"]); code == "IGW40011" || !isString || blockSymbol == "" {
		return lsOverseasSymbol{}, fmt.Errorf("ls g3104 reply without listing data (rsp_cd %s)", code)
	}
	if !strings.EqualFold(blockSymbol, strings.TrimSpace(symbol)) {
		return lsOverseasSymbol{}, errors.New("ls g3104 reply with a different symbol")
	}
	hasExchangeHint := firstNonEmptyString(
		asString(block["exchcd"]),
		asString(block["exchange"]),
		asString(block["exchange_id"]),
		asString(block["exchange_name"]),
		asString(block["exchname"]),
	) != ""
	row := parseLSOverseasSymbol(block)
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
	return row, nil
}

// M1 observed this g3104 reply on both exchange groups. The shared LS client
// returns the parsed reply alongside a schema error for the missing block.
func lsG3104ConfirmsSymbolAbsent(raw map[string]any, err error) bool {
	if raw == nil || (err != nil && err.Error() != "ls response schema: expected g3104 OutBlock is missing") {
		return false
	}
	blockValue := raw["g3104OutBlock"]
	block := asMap(blockValue)
	return asString(raw["rsp_cd"]) == "00000" &&
		asString(raw["rsp_msg"]) == "[g3104] 해당종목이 없습니다." &&
		(blockValue == nil || (block != nil && len(block) == 0))
}

// load returns the last complete master immediately (with its fetch time) and
// starts at most one refresh per key. A failed refresh keeps the old master and
// is retried only on a later request after a cooldown; per-call retries remain
// owned by the LS client. The NAS ("2") and NYS+AMS ("1") groups are subsets of
// the all-exchanges master ("0"), so a group is filtered from it whenever it is
// in memory or on disk; the group's own g3190 master is read only without it.
func (s *lsOverseasSymbolStore) load(_ context.Context, profile string, natcode string, exgubun string) ([]lsOverseasSymbol, time.Time, bool, error) {
	if s == nil {
		return nil, time.Time{}, false, fmt.Errorf("ls overseas symbol store not configured")
	}
	s.mu.Lock()
	defer s.mu.Unlock()
	if s.cache == nil {
		s.cache = map[string]lsOverseasSymbolCache{}
	}
	if s.refresh == nil {
		s.refresh = map[string]lsOverseasSymbolRefresh{}
	}
	if exgubun != "0" {
		if _, ok := s.cachedLocked(natcode, "0"); ok {
			all, fetchedAt, stale, err := s.loadLocked(profile, natcode, "0")
			group := make([]lsOverseasSymbol, 0, len(all))
			for _, row := range all {
				if lsOverseasRowGroup(row) == exgubun {
					group = append(group, row)
				}
			}
			return group, fetchedAt, stale, err
		}
	}
	return s.loadLocked(profile, natcode, exgubun)
}

// cachedLocked returns the memory entry, adopting a disk cache file first.
func (s *lsOverseasSymbolStore) cachedLocked(natcode string, exgubun string) (lsOverseasSymbolCache, bool) {
	key := natcode + ":" + exgubun
	entry, ok := s.cache[key]
	if !ok {
		if items, fetchedAt, found := s.loadDisk(natcode, exgubun); found {
			entry = lsOverseasSymbolCache{items: items, fetchedAt: fetchedAt}
			s.cache[key] = entry
			ok = true
		}
	}
	return entry, ok
}

func (s *lsOverseasSymbolStore) loadLocked(profile string, natcode string, exgubun string) ([]lsOverseasSymbol, time.Time, bool, error) {
	if !isValidOverseasNatcode(natcode) || !isValidOverseasExgubun(exgubun) {
		return nil, time.Time{}, false, errors.New("invalid overseas symbol scope")
	}
	key := natcode + ":" + exgubun
	entry, ok := s.cachedLocked(natcode, exgubun)
	items := append([]lsOverseasSymbol(nil), entry.items...)
	now := time.Now()
	if ok && now.Sub(entry.fetchedAt) < lsOverseasSymbolCacheTTL {
		return items, entry.fetchedAt, false, nil
	}
	if s.client == nil {
		return items, entry.fetchedAt, ok, errLSOverseasNoClient
	}
	state := s.refresh[key]
	if !state.loading && !now.Before(state.retryAt) {
		s.refresh[key] = lsOverseasSymbolRefresh{loading: true}
		natcode = strings.Clone(natcode) // The refresh can outlive the HTTP request.
		go func() {
			items, err := s.fetch(context.Background(), profile, natcode, exgubun)
			if err == nil {
				fetchedAt := time.Now().UTC()
				s.storeMemory(key, items, fetchedAt)
				_ = s.storeDisk(natcode, exgubun, items, fetchedAt)
			}
			s.mu.Lock()
			defer s.mu.Unlock()
			state := lsOverseasSymbolRefresh{err: err}
			if err != nil {
				state.retryAt = time.Now().Add(30 * time.Second)
			}
			s.refresh[key] = state
		}()
		state = s.refresh[key]
	}
	if state.err != nil {
		return items, entry.fetchedAt, ok, state.err
	}
	return items, entry.fetchedAt, ok, errLSOverseasSymbolsLoading
}

func (s *lsOverseasSymbolStore) fetch(ctx context.Context, profile string, natcode string, exgubun string) ([]lsOverseasSymbol, error) {
	if s == nil || s.client == nil {
		return nil, errLSOverseasNoClient
	}
	// g3190 does not accept the UI's all-exchanges group ("0"): LS returns
	// empty rsp_cd/rsp_msg without OutBlocks. Load the two supported groups.
	if exgubun == "0" {
		nasdaq, err := s.fetch(ctx, profile, natcode, "2")
		if err != nil {
			return nil, err
		}
		nyse, err := s.fetch(ctx, profile, natcode, "1")
		if err != nil {
			return nil, err
		}
		return append(nasdaq, nyse...), nil
	}
	out := []lsOverseasSymbol{}
	cursor := ""
	seen := map[string]bool{}
	seenCursors := map[string]bool{"": true}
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
		// The client passes IGW40011 without an OutBlock check; it is not a
		// documented g3190 reply, so it must not end the master as complete.
		if code := strings.TrimSpace(asString(raw["rsp_cd"])); code == "IGW40011" {
			return nil, fmt.Errorf("ls g3190 incomplete group %s: rsp_cd %s at page %d", exgubun, code, page+1)
		}
		// Every documented page carries a header object and a row array (the
		// last page's array may be empty); null or mistyped blocks are not a page.
		header, headerOK := raw["g3190OutBlock"].(map[string]any)
		rows, rowsOK := raw["g3190OutBlock1"].([]any)
		if !headerOK || !rowsOK {
			return nil, fmt.Errorf("ls g3190 incomplete group %s: missing or malformed OutBlock at page %d", exgubun, page+1)
		}
		for _, value := range rows {
			fields, ok := value.(map[string]any)
			if !ok {
				return nil, fmt.Errorf("ls g3190 incomplete group %s: malformed row at page %d", exgubun, page+1)
			}
			row := parseLSOverseasSymbol(fields)
			if row.Symbol == "" {
				// Unlike an empty last page ([]), a row naming no symbol cannot be
				// identified; dropping it would finish the group short.
				return nil, fmt.Errorf("ls g3190 incomplete group %s: row without symbol at page %d", exgubun, page+1)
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
		next := asString(header["cts_value"])
		continuation := asString(asMap(raw["_ls_transport"])["tr_cont"])
		// LS resets the body cursor to 1 on the final page; its N header wins.
		if continuation == "N" || (next == "" && continuation != "Y") {
			return out, nil
		}
		if len(rows) == 0 || next == "" || seenCursors[next] {
			return nil, fmt.Errorf("ls g3190 incomplete group %s: empty page or non-progressing cursor at page %d", exgubun, page+1)
		}
		seenCursors[next] = true
		cursor = next
	}
	return nil, fmt.Errorf("ls g3190 incomplete group %s: page limit %d reached", exgubun, lsOverseasMaxPages)
}

func (s *lsOverseasSymbolStore) storeMemory(key string, items []lsOverseasSymbol, fetchedAt time.Time) {
	s.mu.Lock()
	defer s.mu.Unlock()
	if s.cache == nil {
		s.cache = map[string]lsOverseasSymbolCache{}
	}
	s.cache[key] = lsOverseasSymbolCache{items: append([]lsOverseasSymbol(nil), items...), fetchedAt: fetchedAt}
}

// parseOverseasNatcode normalizes the natcode query. LS g3190 is US-only today;
// anything else must never reach the cache path, refresh map or LS goroutines.
func parseOverseasNatcode(raw string) (string, bool) {
	natcode := strings.ToUpper(strings.TrimSpace(raw))
	if natcode == "" {
		natcode = "US"
	}
	return natcode, isValidOverseasNatcode(natcode)
}

func isValidOverseasNatcode(natcode string) bool { return natcode == "US" }

func isValidOverseasExgubun(exgubun string) bool {
	return exgubun == "0" || exgubun == "1" || exgubun == "2"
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
	if !isValidOverseasNatcode(natcode) || !isValidOverseasExgubun(exgubun) {
		return nil, time.Time{}, false
	}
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
	if err := json.Unmarshal(raw, &payload); err != nil || payload.Source != lsOverseasCacheSource {
		return nil, time.Time{}, false
	}
	fetchedAt := info.ModTime()
	if parsed, err := time.Parse(time.RFC3339, payload.FetchedAt); err == nil {
		fetchedAt = parsed
	}
	return payload.Items, fetchedAt, true
}

func (s *lsOverseasSymbolStore) storeDisk(natcode string, exgubun string, items []lsOverseasSymbol, fetchedAt time.Time) error {
	if !isValidOverseasNatcode(natcode) || !isValidOverseasExgubun(exgubun) {
		return errors.New("invalid overseas symbol scope")
	}
	if err := os.MkdirAll(s.rootDir(), 0o755); err != nil {
		return err
	}
	payload := lsOverseasSymbolCacheFile{
		Source:    lsOverseasCacheSource,
		Natcode:   natcode,
		Exgubun:   exgubun,
		FetchedAt: fetchedAt.UTC().Format(time.RFC3339),
		Items:     items,
	}
	raw, err := json.MarshalIndent(payload, "", "  ")
	if err != nil {
		return err
	}
	tmp, err := os.CreateTemp(s.rootDir(), ".ls_overseas_symbols_*.tmp")
	if err != nil {
		return err
	}
	tmpPath := tmp.Name()
	if _, err := tmp.Write(raw); err != nil {
		_ = tmp.Close()
		_ = os.Remove(tmpPath)
		return err
	}
	if err := tmp.Sync(); err != nil {
		_ = tmp.Close()
		_ = os.Remove(tmpPath)
		return err
	}
	if err := tmp.Close(); err != nil {
		_ = os.Remove(tmpPath)
		return err
	}
	if err := os.Chmod(tmpPath, 0o644); err != nil {
		_ = os.Remove(tmpPath)
		return err
	}
	if err := os.Rename(tmpPath, s.cachePath(natcode, exgubun)); err != nil {
		_ = os.Remove(tmpPath)
		return err
	}
	return nil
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

// lsOverseasRowGroup is the LS group of a row: its confirmed venue, else the
// transport group of its exchcd (a venue-less group 81 row is still group 1).
func lsOverseasRowGroup(row lsOverseasSymbol) string {
	if row.Exchange != "" {
		return lsOverseasExchangeGroup(row.Exchange)
	}
	return lsOverseasExchangeGroup(row.ExchCD)
}

// LS uses one transport group for NYSE and AMEX. A named venue is
// narrower; raw LS group aliases (1 and 81) still select both venues.
func lsOverseasSearchVenue(exchange string) string {
	switch strings.ToLower(strings.TrimSpace(exchange)) {
	case "nyse", "nys":
		return "NYS"
	case "amex", "ams":
		return "AMS"
	default:
		return ""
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
		if rowExchange == "" {
			// Only a verified assist venue in the row's own LS group completes it.
			if group := lsOverseasExchangeGroup(row.ExchCD); group == "0" || lsOverseasExchangeGroup(assist.Exchange) != group {
				continue
			}
			row.Exchange = assist.Exchange
			rowExchange = assist.Exchange
		}
		if row.KoreanName == "" {
			row.KoreanName = assist.KoreanName
		}
		if row.EnglishName == "" || strings.EqualFold(row.EnglishName, row.Symbol) {
			row.EnglishName = assist.EnglishName
		}
		if row.Industry == "" {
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
	// LS g3104 names the venue in Korean (2026-10-21 live: SPY/DIA/IWM 81
	// "아멕스", AAPL 82 "나스닥", KO 81 "뉴욕"); exchcd 81 alone does not
	// separate NYSE from AMEX/Arca.
	haystack := strings.ToUpper(strings.TrimSpace(rawExchange + " " + exchangeName))
	if strings.Contains(haystack, "AMEX") || strings.Contains(haystack, "ARCA") || strings.Contains(haystack, "AMS") || strings.Contains(haystack, "아멕스") {
		return "AMS"
	}
	if strings.Contains(haystack, "NAS") || strings.Contains(haystack, "나스닥") {
		return "NAS"
	}
	if strings.Contains(haystack, "NYSE") || strings.Contains(haystack, "NYS") || strings.Contains(haystack, "뉴욕") {
		return "NYS"
	}
	switch strings.TrimSpace(exchcd) {
	case "82":
		return "NAS"
	default:
		// 81 is one LS group for NYSE and AMEX: without a venue name it stays
		// unconfirmed ("") and only a named venue is ever reported.
		return "" // unknown exchange: not guessed
	}
}

func lsOverseasExchangeName(exchange string) string {
	switch strings.ToUpper(strings.TrimSpace(exchange)) {
	case "NAS":
		return "NASDAQ"
	case "AMS":
		return "AMEX"
	case "NYS":
		return "NYSE"
	default:
		return ""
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
	case "kospi":
		return "kospi"
	default:
		return ""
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
	mu          sync.Mutex
	cache       []Symbol
	cachedMtime time.Time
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
func (s *symbolStore) load() ([]Symbol, time.Time, bool, error) {
	s.mu.Lock()
	defer s.mu.Unlock()

	path := s.path()
	info, statErr := os.Stat(path)
	if statErr != nil {
		if !os.IsNotExist(statErr) {
			return nil, time.Time{}, false, statErr
		}
		if !s.cachedMtime.IsZero() {
			return s.cache, s.cachedMtime, true, nil
		}
		if s.cache != nil {
			return s.cache, time.Time{}, false, nil
		}
		// Fallback minimal seed list — UI is usable even before collection runs.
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
		return seed, time.Time{}, false, nil
	}
	if info.ModTime().Equal(s.cachedMtime) {
		return s.cache, s.cachedMtime, false, nil
	}

	raw, err := os.ReadFile(path)
	if err != nil {
		return nil, time.Time{}, false, err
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
		return nil, time.Time{}, false, err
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
	s.cachedMtime = info.ModTime()
	s.cache = list
	return list, s.cachedMtime, false, nil
}
