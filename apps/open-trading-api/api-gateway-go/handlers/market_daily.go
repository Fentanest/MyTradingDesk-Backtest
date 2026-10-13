// Package handlers exposes the desk daily-chart adapter.
//
// P4b conclusion: confirmed history comes only from the core candle-store.
// A miss remains unavailable while core records a typed consumer backfill
// request; restoring a gateway/core synchronous LS fallback was rejected.
package handlers

import (
	"encoding/json"
	"fmt"
	"io"
	"net/http"
	"strconv"
	"strings"
	"sync"
	"time"

	"github.com/gofiber/fiber/v2"
)

// venueForMarket maps the desk session selector (J=정규장/KRX, NX=NXT, UN=통합) to
// the candle-store venue. The store accumulates the deep LS history per venue.
func venueForMarket(market string) string {
	switch strings.ToUpper(strings.TrimSpace(market)) {
	case "NX", "NXT":
		return "nxt"
	case "UN", "UNIFIED":
		return "unified"
	default:
		return "krx"
	}
}

type storeCandleRow struct {
	Date   string  `json:"date"`
	Open   float64 `json:"open"`
	High   float64 `json:"high"`
	Low    float64 `json:"low"`
	Close  float64 `json:"close"`
	Volume float64 `json:"volume"`
}

type storeCandleResponse struct {
	Candles []storeCandleRow `json:"candles"`
}

// Negative cache for the candle-store hop: when the store definitively answered
// "no candles" (HTTP 2xx + valid JSON + empty candles array) for a query, skip
// the core-engine round-trip for a short TTL and return the same unavailable state.
// Transient failures (network error, non-2xx, decode error) are NOT
// cached so a briefly unreachable engine is retried on the next request. The
// TTL is short so freshly backfilled codes surface quickly, and any successful
// store hit clears its entry immediately.
const (
	dailyStoreNegativeTTL        = 3 * time.Minute
	dailyStoreNegativeMaxEntries = 8192
)

var dailyStoreNegativeCache = struct {
	mu    sync.Mutex
	items map[string]time.Time
}{items: map[string]time.Time{}}

// dailyStoreNegativeKey mirrors the exact store query identity (normalized the
// same way the request URL is built) so only identical queries skip the hop —
// a different range/period/venue for the same code still consults the store.
func dailyStoreNegativeKey(code, market, period, from, to string, limit int) string {
	return strings.Join([]string{code, venueForMarket(market), strings.ToUpper(period), from, to, strconv.Itoa(limit)}, "|")
}

func normalizeDailyChartLimit(raw string) int {
	limit, err := strconv.Atoi(strings.TrimSpace(raw))
	if err != nil || limit <= 0 {
		return 0
	}
	if limit > 200000 {
		return 200000
	}
	return limit
}

func dailyStoreNegativeActive(key string) bool {
	dailyStoreNegativeCache.mu.Lock()
	defer dailyStoreNegativeCache.mu.Unlock()
	until, ok := dailyStoreNegativeCache.items[key]
	if !ok {
		return false
	}
	if time.Now().After(until) {
		delete(dailyStoreNegativeCache.items, key)
		return false
	}
	return true
}

func dailyStoreNegativeSet(key string) {
	now := time.Now()
	dailyStoreNegativeCache.mu.Lock()
	defer dailyStoreNegativeCache.mu.Unlock()
	// Opportunistic sweep keeps the map bounded even if clients vary from/to
	// ranges; entries expire in minutes so one pass reclaims almost everything.
	if len(dailyStoreNegativeCache.items) >= dailyStoreNegativeMaxEntries {
		for k, until := range dailyStoreNegativeCache.items {
			if now.After(until) {
				delete(dailyStoreNegativeCache.items, k)
			}
		}
	}
	dailyStoreNegativeCache.items[key] = now.Add(dailyStoreNegativeTTL)
}

func dailyStoreNegativeClear(key string) {
	dailyStoreNegativeCache.mu.Lock()
	defer dailyStoreNegativeCache.mu.Unlock()
	delete(dailyStoreNegativeCache.items, key)
}

// fetchDailyChartFromStore pulls accumulated history from the core-engine candle
// store (LS-sourced, venue-split, deep). A positive limit is forwarded so callers
// that need only the latest rows do not transfer the core-engine default window.
// Returns KIS-shaped output2 rows (newest first) or nil when the LS-backed store
// has nothing / is unreachable. The core-engine records an E1 typed backfill
// request for an unbackfilled KRX daily series; the gateway never falls through
// to a broker.
func fetchDailyChartFromStore(d *Deps, code, market, period, from, to string, limit int) []any {
	if d.RustEngine == "" {
		return nil
	}
	negKey := dailyStoreNegativeKey(code, market, period, from, to, limit)
	if dailyStoreNegativeActive(negKey) {
		return nil
	}
	q := make([]string, 0, 4)
	q = append(q, "period="+strings.ToUpper(period))
	q = append(q, "venue="+venueForMarket(market))
	if from != "" {
		q = append(q, "from="+from)
	}
	if to != "" {
		q = append(q, "to="+to)
	}
	if limit > 0 {
		q = append(q, "limit="+strconv.Itoa(limit))
	}
	url := strings.TrimRight(d.RustEngine, "/") + "/api/candles/" + code + "?" + strings.Join(q, "&")

	req, err := http.NewRequest(http.MethodGet, url, nil)
	if err != nil {
		return nil
	}
	client := httpClientFactory(10 * time.Second)
	resp, err := client.Do(req)
	if err != nil {
		return nil
	}
	defer resp.Body.Close()
	if resp.StatusCode < http.StatusOK || resp.StatusCode >= http.StatusMultipleChoices {
		return nil
	}
	body, err := io.ReadAll(resp.Body)
	if err != nil {
		return nil
	}
	var decoded storeCandleResponse
	if err := json.Unmarshal(body, &decoded); err != nil {
		return nil
	}
	if len(decoded.Candles) == 0 {
		// Definitive "store/LS has nothing" — remember briefly so repeat requests
		// do not hammer the core-engine LS on-demand leg.
		dailyStoreNegativeSet(negKey)
		return nil
	}
	dailyStoreNegativeClear(negKey)
	// Store is ascending; KIS output2 is newest-first. Emit descending to match.
	rows := make([]any, 0, len(decoded.Candles))
	for i := len(decoded.Candles) - 1; i >= 0; i-- {
		c := decoded.Candles[i]
		rows = append(rows, map[string]any{
			"stck_bsop_date": c.Date,
			"stck_oprc":      fmt.Sprintf("%.0f", c.Open),
			"stck_hgpr":      fmt.Sprintf("%.0f", c.High),
			"stck_lwpr":      fmt.Sprintf("%.0f", c.Low),
			"stck_clpr":      fmt.Sprintf("%.0f", c.Close),
			"acml_vol":       fmt.Sprintf("%.0f", c.Volume),
			"acml_tr_pbmn":   fmt.Sprintf("%.0f", c.Close*c.Volume),
		})
		if limit > 0 && len(rows) >= limit {
			break
		}
	}
	return rows
}

const (
	dailyChartTRID          = "FHKST03010100"
	dailyChartCacheTTL      = 6 * time.Hour
	dailyChartCacheStaleTTL = 7 * 24 * time.Hour
)

func marketDailyChart(d *Deps) fiber.Handler {
	return func(c *fiber.Ctx) error {
		code := normalizeStockCode(c.Params("code"))
		if code == "" {
			return errJSON(c, fiber.StatusBadRequest, "stock code required")
		}

		market := strings.ToUpper(strings.TrimSpace(c.Query("market", "J")))
		from := strings.TrimSpace(c.Query("from", ""))
		to := strings.TrimSpace(c.Query("to", ""))
		period := strings.ToUpper(strings.TrimSpace(c.Query("period", "D")))
		adjusted := strings.TrimSpace(c.Query("adjusted", "0"))
		if adjusted == "" {
			adjusted = "0"
		}
		limit := normalizeDailyChartLimit(c.Query("limit", ""))

		cacheKey := marketCacheKey("daily-chart", user(c), mode(c), market, code, from, to, period, adjusted, strconv.Itoa(limit))
		if entry, ok := loadFreshMarketCache(cacheKey); ok {
			return c.JSON(cloneMarketPayload(entry.payload))
		}

		// Core-engine candle store only. A source miss stays explicit while the
		// core's typed backfill request is visible through ingestion status.
		if storeRows := fetchDailyChartFromStore(d, code, market, period, from, to, limit); len(storeRows) > 0 {
			result := fiber.Map{
				"rt_cd":   "0",
				"msg_cd":  "STORE",
				"msg1":    "candle-store",
				"output2": storeRows,
				"source":  "candle-store",
			}
			storeMarketCache(cacheKey, dailyChartTRID, result, dailyChartCacheTTL, dailyChartCacheStaleTTL)
			return c.JSON(cloneMarketPayload(result))
		}

		if entry, ok := loadStaleMarketCache(cacheKey); ok {
			stale := cloneMarketPayload(entry.payload)
			stale["stale"] = true
			stale["stale_reason"] = "candle-store daily series is unavailable; backfill requested"
			return c.JSON(stale)
		}
		return c.Status(fiber.StatusServiceUnavailable).JSON(fiber.Map{
			"rt_cd":              "1",
			"msg_cd":             "LS_UNAVAILABLE",
			"msg1":               "candle-store daily series is unavailable; backfill requested",
			"output2":            []any{},
			"source":             "candle-store",
			"unavailable":        true,
			"unavailable_reason": "no same-source daily series is available",
		})
	}
}
