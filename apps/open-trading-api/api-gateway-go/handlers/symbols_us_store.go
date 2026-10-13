package handlers

// 미장 전종목 마스터 로더.
//
// `@US`/`@ALL` 유니버스는 종전에 `lsConfiguredOverseasSymbols()` 즉 **LS 실시간
// 피드 구독 목록(env `LS_FEED_OVERSEAS_SYMBOLS`, 23종)**을 반환했다. 그 목록은
// "실시간 시세를 흘리는 종목"이지 "미장 전종목"이 아니다. 그래서 `@US`가 23종,
// `@ALL`이 4,391종(국내 4,368 + 23)으로 나왔다 — 우리가 KIS 마스터로 이미 갖고
// 있는 미장 12,228종과 전혀 맞지 않았다.
//
// 이 스토어는 core-engine 이 수집해 두는 `shared/catalog/us/symbols.json`을
// 국내 `symbols.json` 과 같은 mtime 캐시 방식으로 읽는다.
//
// ⚠ `active` 필드로 거르지 말 것 — 그 값은 "실시간 구독 중인가"라서 12,228 중
// 25종만 true 다. 그걸로 필터하면 고치려던 그 증상으로 되돌아간다.

import (
	"encoding/json"
	"os"
	"path/filepath"
	"strings"
	"sync"
)

// usSymbol is one row of data/us-symbols.json (core-engine us_master collector).
type usSymbol struct {
	Symbol   string `json:"symbol"`
	Exchange string `json:"exchange"`
	NameEn   string `json:"name_en"`
	NameKo   string `json:"name_ko"`
	Active   bool   `json:"active"`
}

type usSymbolStore struct {
	root        string
	mu          sync.RWMutex
	cache       []usSymbol
	cachedMtime int64
}

func newUSSymbolStore(root string) *usSymbolStore {
	return &usSymbolStore{root: root}
}

func (s *usSymbolStore) path() string {
	root := s.root
	if root == "" {
		root = "/app/data"
	}
	return filepath.Join(root, "shared", "catalog", "us", "symbols.json")
}

// load returns the cached US master, reloading when the file mtime changed.
// A missing/unreadable master is not an error: callers fall back to the LS
// subscribed list so the universe never becomes empty.
func (s *usSymbolStore) load() []usSymbol {
	path := s.path()
	info, statErr := os.Stat(path)

	s.mu.RLock()
	cachedMtime := s.cachedMtime
	cached := s.cache
	s.mu.RUnlock()

	if statErr == nil && info.ModTime().UnixNano() == cachedMtime && len(cached) > 0 {
		return cached
	}

	s.mu.Lock()
	defer s.mu.Unlock()
	if statErr != nil {
		return s.cache
	}
	raw, err := os.ReadFile(path)
	if err != nil {
		return s.cache
	}
	var list []usSymbol
	if err := json.Unmarshal(raw, &list); err != nil {
		return s.cache
	}
	out := make([]usSymbol, 0, len(list))
	for _, row := range list {
		symbol := strings.ToUpper(strings.TrimSpace(row.Symbol))
		if symbol == "" {
			continue
		}
		row.Symbol = symbol
		row.Exchange = strings.ToUpper(strings.TrimSpace(row.Exchange))
		out = append(out, row)
	}
	s.cache = out
	s.cachedMtime = info.ModTime().UnixNano()
	return out
}

// overseasUniverseMembers returns the US universe in the order the watch-bot
// should scan it: realtime-subscribed symbols first (they have a live quote
// path), then the rest of the master. Truncation to `cap` therefore keeps the
// symbols we can actually follow tick-by-tick.
//
// Returns the ordered members and the pre-cap total so the caller can report
// how much was cut.
func (s *usSymbolStore) overseasUniverseMembers(capN int) ([]fiber_MapLike, int) {
	return s.overseasUniverseMembersPage(capN, 0)
}

func (s *usSymbolStore) overseasSymbolByCode(code string) (fiber_MapLike, bool) {
	code = strings.ToUpper(strings.TrimSpace(code))
	if code == "" {
		return fiber_MapLike{}, false
	}
	all, _ := s.overseasUniverseMembersPage(0, 0)
	for _, row := range all {
		if strings.EqualFold(row.Code, code) {
			return row, true
		}
	}
	return fiber_MapLike{}, false
}

func (s *usSymbolStore) overseasUniverseMembersPage(capN, offset int) ([]fiber_MapLike, int) {
	subscribed := lsConfiguredOverseasSymbols()
	master := s.load()

	seen := make(map[string]bool, len(master)+len(subscribed))
	out := make([]fiber_MapLike, 0, len(subscribed)+len(master))

	push := func(symbol, exchange, name string) {
		key := strings.ToUpper(strings.TrimSpace(symbol))
		if key == "" || seen[key] {
			return
		}
		seen[key] = true
		if name == "" {
			name = key
		}
		out = append(out, fiber_MapLike{
			Code:         key,
			Name:         name,
			Exchange:     exchange,
			ExchangeName: overseasExchangeLabel(exchange),
		})
	}

	for _, row := range subscribed {
		name := row.EnglishName
		if name == "" {
			name = row.Symbol
		}
		push(row.Symbol, row.Exchange, name)
	}
	for _, row := range master {
		name := row.NameKo
		if name == "" {
			name = row.NameEn
		}
		push(row.Symbol, row.Exchange, name)
	}

	total := len(out)
	if offset < 0 {
		offset = 0
	}
	if offset >= len(out) {
		return []fiber_MapLike{}, total
	}
	out = out[offset:]
	if capN > 0 && len(out) > capN {
		out = out[:capN]
	}
	return out, total
}

// fiber_MapLike keeps the universe member shape in one place so the handler and
// this store cannot drift on key names.
type fiber_MapLike struct {
	Code         string
	Name         string
	Exchange     string
	ExchangeName string
}

func overseasExchangeLabel(exchange string) string {
	switch strings.ToUpper(strings.TrimSpace(exchange)) {
	case "NAS":
		return "나스닥"
	case "NYS":
		return "뉴욕"
	case "AMS":
		return "아멕스"
	}
	return exchange
}
