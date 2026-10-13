// AX-2 consumes the core AX contract without aggregating or reclassifying it.
// AX always reaches the core: its observation cache owns renewal, configuration
// reassessment and client fences. Gateway caching is only a base-data fallback.
package handlers

import (
	"bytes"
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"time"

	"github.com/gofiber/fiber/v2"
)

const (
	overseasAXContract       = "ax_after_extension_v1"
	overseasAXRenewToken     = "ax_after_extension_renew_v1"
	overseasAXGatewayVersion = "ax-gateway-v1"
)

func overseasAXToken(token string) bool {
	return token == overseasAXContract || token == overseasAXRenewToken
}

func overseasAXBlock(block map[string]any) bool {
	return block["contract"] == overseasAXContract && block["capability"] == overseasAXContract
}

func overseasAXUnavailable(reason string, now time.Time) map[string]any {
	return map[string]any{
		"contract": overseasAXContract, "capability": overseasAXContract, "schema_version": 1,
		"identity_key": nil, "discard_previous": true, "state": "regular",
		"notice_key": "after_not_applied", "reason": reason, "forming_bar": nil,
		"display": nil, "socket_eligible": false, "socket_preserve": false,
		"after_observation_asof": nil, "as_of": now.Unix(),
		"valid_until": now.Add(overseasSessionFormingFailureTTL).Unix(),
	}
}

func overseasAXFromCore(raw json.RawMessage, now time.Time) map[string]any {
	var block map[string]any
	if json.Unmarshal(bytes.TrimSpace(raw), &block) != nil || block == nil {
		return overseasAXUnavailable("core_capability_missing", now)
	}
	if block["contract"] != overseasAXContract {
		// Old cores answer unknown AX tokens with their existing UC unavailable
		// envelope. Keep that response on the UC path; never stamp it as AX.
		return overseasSessionFormingFromCore(raw, now)
	}
	if !overseasAXBlock(block) {
		return overseasAXUnavailable("core_capability_missing", now)
	}
	if _, ok := overseasSessionFormingValidUntil(block); !ok {
		return overseasAXUnavailable("core_block_invalid", now)
	}
	// Reasons and query outcomes are open strings, including future core codes.
	return block
}

func overseasAXAtServe(out map[string]any, now time.Time) map[string]any {
	out["gateway_contract"] = overseasAXContract
	if deadline, ok := overseasSessionFormingValidUntil(out); ok && now.Before(deadline) {
		return out
	}
	// Replace the entire expired display envelope. Clearing only forming_bar
	// would leave display/socket_preserve able to resurrect an extension.
	withdrawn := overseasAXUnavailable("response_expired", now)
	for _, field := range []string{"as_of", "valid_until", "request_generation", "served_at", "served_at_ms", "gateway_contract"} {
		if value, ok := out[field]; ok {
			withdrawn[field] = value
		}
	}
	return withdrawn
}

// The response key contains the actual core contract/capability and termination
// state, in addition to the version, token, listing and client request key.
// A separately locked index resolves the last variant only for stale fallback.
func overseasAXResponseCacheKey(key string, block map[string]any) string {
	data, _ := json.Marshal([]any{block["contract"], block["capability"], block["state"],
		block["supply_ended"], block["supply_end_boundary"], block["effective_supply_end"], block["config_hash"]})
	sum := sha256.Sum256(data)
	return key + "|ax-response=" + hex.EncodeToString(sum[:])
}

func storeOverseasAXCache(key string, payload fiber.Map, freshUntil, staleUntil time.Time) bool {
	block, ok := payload["session_forming"].(map[string]any)
	if !ok || block["reason"] == "superseded_response" ||
		!overseasSessionFormingFresh(block, overseasChartNow()) {
		return false
	}
	variant := overseasAXResponseCacheKey(key, block)
	index := key + "|ax-latest"
	marketDataCache.mu.Lock()
	defer marketDataCache.mu.Unlock()
	now := overseasChartNow()
	if !now.Before(freshUntil) || !now.Before(staleUntil) {
		return false
	}
	if previous, ok := marketDataCache.items[index]; ok {
		previousKey, _ := previous.payload["response_key"].(string)
		prior := marketDataCache.items[previousKey]
		priorBlock, _ := prior.payload["session_forming"].(map[string]any)
		oldGeneration, _ := priorBlock["request_generation"].(float64)
		newGeneration, _ := block["request_generation"].(float64)
		if priorBlock["contract"] == block["contract"] && priorBlock["capability"] == block["capability"] &&
			overseasSessionFormingFresh(priorBlock, now) && newGeneration < oldGeneration {
			return false
		}
		delete(marketDataCache.items, previousKey)
	}
	marketDataCache.items[variant] = marketCacheEntry{trID: "ls-overseas-chart", payload: cloneMarketPayload(payload), expiresAt: freshUntil, staleUntil: staleUntil}
	marketDataCache.items[index] = marketCacheEntry{payload: fiber.Map{"response_key": variant}, expiresAt: freshUntil, staleUntil: staleUntil}
	return true
}

func loadOverseasFormingCache(key string, ax bool) (marketCacheEntry, bool) {
	if !ax {
		return loadOverseasChartCache(key, true)
	}
	marketDataCache.mu.RLock()
	defer marketDataCache.mu.RUnlock()
	index, ok := marketDataCache.items[key+"|ax-latest"]
	if !ok {
		return marketCacheEntry{}, false
	}
	variant, _ := index.payload["response_key"].(string)
	entry, ok := marketDataCache.items[variant]
	return entry, ok && overseasChartNow().Before(entry.staleUntil)
}

// Renewal may withdraw the query fallback's display authority, but never writes
// base data or advances the query generation/deadlines. A query completed since
// renewal began owns its new evidence and must not be withdrawn by that renewal.
func withdrawOverseasAXCache(key string, before marketCacheEntry, raw any) {
	renewal, ok := raw.(map[string]any)
	if !ok || !overseasAXBlock(renewal) || renewal["state"] != "regular" ||
		renewal["reason"] == "superseded_response" || renewal["display"] != nil ||
		renewal["forming_bar"] != nil || renewal["socket_eligible"] == true || renewal["socket_preserve"] == true {
		return
	}
	prior, _ := before.payload["session_forming"].(map[string]any)
	queryGeneration, queryOK := prior["request_generation"].(float64)
	renewalGeneration, renewalOK := renewal["request_generation"].(float64)
	if !overseasAXBlock(prior) || !queryOK || !renewalOK || renewalGeneration < queryGeneration {
		return
	}
	if evidence, ok := renewal["evidence_generation"].(float64); ok {
		if previous, ok := prior["evidence_generation"].(float64); ok && evidence < previous {
			return
		}
	}
	marketDataCache.mu.Lock()
	defer marketDataCache.mu.Unlock()
	index, ok := marketDataCache.items[key+"|ax-latest"]
	if !ok {
		return
	}
	variant, _ := index.payload["response_key"].(string)
	entry := marketDataCache.items[variant]
	current, _ := entry.payload["session_forming"].(map[string]any)
	if current["request_generation"] != queryGeneration || !overseasAXBlock(current) {
		return
	}
	withdrawn := overseasAXUnavailable("authority_revoked", overseasChartNow())
	for _, field := range []string{"request_generation", "evidence_generation", "as_of", "valid_until"} {
		withdrawn[field] = current[field]
	}
	entry.payload = cloneMarketPayload(entry.payload)
	entry.payload["session_forming"] = withdrawn
	newVariant := overseasAXResponseCacheKey(key, withdrawn)
	delete(marketDataCache.items, variant)
	marketDataCache.items[newVariant] = entry
	index.payload = fiber.Map{"response_key": newVariant}
	marketDataCache.items[key+"|ax-latest"] = index
}
