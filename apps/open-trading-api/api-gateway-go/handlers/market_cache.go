// N17: 해외 차트는 이미 정한 절대기한을 잠금 안에서 검사한다. 공용 duration
// caller의 TTL/읽기 의미까지 바꾸거나 대기 뒤 TTL을 재시작하는 방안은 기각한다.
package handlers

import (
	"strings"
	"sync"
	"time"

	"github.com/gofiber/fiber/v2"
)

type marketCacheEntry struct {
	trID       string
	payload    fiber.Map
	expiresAt  time.Time
	staleUntil time.Time
}

var (
	marketDataCache = struct {
		mu    sync.RWMutex
		items map[string]marketCacheEntry
	}{
		items: map[string]marketCacheEntry{},
	}
	investorFlowRateLimiter = struct {
		mu      sync.Mutex
		nextRun time.Time
	}{}
)

// waitInvestorFlowCallSlot: 투자자 수급 TR 을 계정 단위로 `investorFlowCallPause`
// 간격으로 띄운다.
//
// **잠금을 잡은 채 자지 않는다 — 슬롯 예약 방식이다.** 예전 구현은
// `mu.Lock(); defer Unlock()` 안에서 `time.Sleep(350ms)` 을 돌았다. 그래서 0441
// 백필 goroutine 이 종목 루프를 도는 동안(market_investor_aggregate_desk.go 의
// `missing` 루프) 전경 수급 요청이 전부 그 잠금 뒤에 줄을 섰다 — 대기 시간이
// 앞선 대기자 수 × 350ms 로 선형 증가했다. 이제 잠금 안에서는 다음 허용 시각만
// 예약(마이크로초)하고, 잠금을 놓은 뒤 자기 몫만 잔다. 초당 호출률은 동일하다.
// 코어엔진 `LsAuth::pace` 와 같은 처방이다.
func waitInvestorFlowCallSlot() {
	investorFlowRateLimiter.mu.Lock()
	now := time.Now()
	slot := investorFlowRateLimiter.nextRun
	if slot.Before(now) {
		slot = now
	}
	investorFlowRateLimiter.nextRun = slot.Add(investorFlowCallPause)
	investorFlowRateLimiter.mu.Unlock()

	if wait := time.Until(slot); wait > 0 {
		time.Sleep(wait)
	}
}

func marketCacheKey(parts ...string) string {
	return strings.Join(parts, "|")
}

func loadFreshMarketCache(key string) (marketCacheEntry, bool) {
	marketDataCache.mu.RLock()
	defer marketDataCache.mu.RUnlock()
	entry, ok := marketDataCache.items[key]
	if !ok || time.Now().After(entry.expiresAt) {
		return marketCacheEntry{}, false
	}
	return entry, true
}

func loadStaleMarketCache(key string) (marketCacheEntry, bool) {
	marketDataCache.mu.RLock()
	defer marketDataCache.mu.RUnlock()
	entry, ok := marketDataCache.items[key]
	if !ok || time.Now().After(entry.staleUntil) {
		return marketCacheEntry{}, false
	}
	return entry, true
}

func storeMarketCache(key, trID string, payload fiber.Map, ttl, staleTTL time.Duration) {
	now := time.Now()
	marketDataCache.mu.Lock()
	defer marketDataCache.mu.Unlock()
	marketDataCache.items[key] = marketCacheEntry{
		trID:       trID,
		payload:    cloneMarketPayload(payload),
		expiresAt:  now.Add(ttl),
		staleUntil: now.Add(staleTTL),
	}
}

// storeOverseasChartCacheUntil never extends acquisition authority after a wait.
func storeOverseasChartCacheUntil(key, trID string, payload fiber.Map, freshUntil, staleUntil time.Time) bool {
	marketDataCache.mu.Lock()
	defer marketDataCache.mu.Unlock()
	now := overseasChartNow()
	if !now.Before(freshUntil) || !now.Before(staleUntil) {
		return false
	}
	marketDataCache.items[key] = marketCacheEntry{trID: trID, payload: cloneMarketPayload(payload), expiresAt: freshUntil, staleUntil: staleUntil}
	return true
}

func loadOverseasChartCache(key string, stale bool) (marketCacheEntry, bool) {
	marketDataCache.mu.RLock()
	defer marketDataCache.mu.RUnlock()
	entry, ok := marketDataCache.items[key]
	deadline := entry.expiresAt
	if stale {
		deadline = entry.staleUntil
	}
	if !ok || !overseasChartNow().Before(deadline) {
		return marketCacheEntry{}, false
	}
	return entry, true
}

func clearMarketCacheForUser(user string, prefixes ...string) {
	if strings.TrimSpace(user) == "" || len(prefixes) == 0 {
		return
	}
	marketDataCache.mu.Lock()
	defer marketDataCache.mu.Unlock()
	for key := range marketDataCache.items {
		for _, prefix := range prefixes {
			if strings.HasPrefix(key, prefix+"|"+user+"|") {
				delete(marketDataCache.items, key)
				break
			}
		}
	}
}

// serveCachedMarket wraps the fresh→build→stale→store envelope shared by market
// handlers whose whole response is one cached fiber.Map: a fresh cache hit is
// served as-is; otherwise build runs, and on build failure the stale copy is
// served with stale=true + stale_reason before surfacing a 502. build returns
// the payload plus the TR ID to store/envelope it under (a constant for most
// callers, dynamic for e.g. investor flow). Handlers with extra per-stage stale
// handling, partial-success merges, or non-envelope response shapes must not be
// routed through this helper.
func serveCachedMarket(
	c *fiber.Ctx,
	cacheKey string,
	ttl, staleTTL time.Duration,
	build func() (fiber.Map, string, error),
) error {
	if entry, ok := loadFreshMarketCache(cacheKey); ok {
		return c.JSON(successEnvelope(entry.trID, cloneMarketPayload(entry.payload)))
	}

	payload, trID, err := build()
	if err != nil {
		if entry, ok := loadStaleMarketCache(cacheKey); ok {
			stale := cloneMarketPayload(entry.payload)
			stale["stale"] = true
			stale["stale_reason"] = err.Error()
			return c.JSON(successEnvelope(entry.trID, stale))
		}
		return errJSON(c, fiber.StatusBadGateway, err.Error())
	}

	storeMarketCache(cacheKey, trID, payload, ttl, staleTTL)
	return c.JSON(successEnvelope(trID, cloneMarketPayload(payload)))
}

func cloneMarketPayload(payload fiber.Map) fiber.Map {
	cloned := fiber.Map{}
	for key, value := range payload {
		cloned[key] = value
	}
	return cloned
}
