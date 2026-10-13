package handlers

// N17 current-authority withdrawal consumes the existing typed producer failure.
// Retained provider rows are observations, not permission to seed or overlay a
// new current bar. Generic missing/unknown optional metadata remains compatible.
import "github.com/koreainvestment/open-trading-api/api-gateway-go/intraday"

func krCacheExpired(t intraday.Transport) bool {
	return t.Wire == nil && t.Failure != nil && t.Failure.Error == "cache_authority_expired"
}
func krExpiredCurrent(out map[string]any) {
	out["current_bar_state"] = "missing_retryable"
	out["current_bar_ts"] = nil
	out["current_bar_finality"] = nil
	out["provider_finality"] = "unknown"
	out["current_bar_capture_coverage"] = nil
	out["expected_bucket"] = ""
	out["current_bar_source"] = ""
	out["client_ttl_sec"] = int64(0)
	out["stale"] = true
	out["stale_reason"] = "cache_authority_expired"
}
