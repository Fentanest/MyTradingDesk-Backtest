package handlers

// N7-§9-H is an optional authority object.  The gateway preserves unknown keys
// but validates the required v1 shape before passing it to browser consumers.
// Invalid metadata downgrades only this authority; candle rows remain usable.

import (
	"bytes"
	"encoding/json"
	"math"
	"strings"
)

const persistenceCoverageMaxBytes = 1 << 20

func persistenceCount(value any) bool {
	number, ok := value.(float64)
	return ok && number >= 0 && number <= float64(1<<53-1) && math.Trunc(number) == number
}

func persistenceNullableString(value any) bool { _, ok := value.(string); return value == nil || ok }

func persistenceHash(value any, prefix string) bool {
	text, ok := value.(string)
	if !ok || !strings.HasPrefix(text, prefix) || len(text) != len(prefix)+64 {
		return false
	}
	for _, char := range text[len(prefix):] {
		if !strings.ContainsRune("0123456789abcdef", char) {
			return false
		}
	}
	return true
}

func persistenceIdentity(value any) bool {
	identity, ok := value.(map[string]any)
	if !ok {
		return false
	}
	for _, key := range []string{"asset", "market", "venue", "symbol", "timeframe", "market_timezone"} {
		text, ok := identity[key].(string)
		if !ok || text == "" || len(text) > 128 {
			return false
		}
	}
	return true
}

func persistenceRange(value any, nullable bool) bool {
	rangeValue, ok := value.(map[string]any)
	if !ok {
		return false
	}
	from, fromOK := rangeValue["from_ts"]
	to, toOK := rangeValue["to_ts"]
	if !fromOK || !toOK {
		return false
	}
	if nullable && (from == nil || to == nil) {
		return (from == nil || persistenceCount(from)) && (to == nil || persistenceCount(to))
	}
	return persistenceCount(from) && persistenceCount(to) && from.(float64) <= to.(float64)
}

func persistenceUnavailable(reason string) map[string]any {
	return map[string]any{
		"schema_version": 1, "scope": "returned_confirmed_history",
		"identity":        map[string]any{"asset": "", "market": "", "venue": "", "symbol": "", "timeframe": "", "market_timezone": ""},
		"requested_range": map[string]any{"from_ts": nil, "to_ts": nil}, "evaluated_range": nil,
		"status": "unavailable", "coverage_state": "unavailable", "coverage_complete": false,
		"reason": reason, "observed_at": nil, "historical_rows": nil, "excluded_live_rows": nil,
		"source_mix": nil, "missing_buckets": nil,
		"generation": map[string]any{"snapshot_id": nil, "calendar": nil, "slot_contract": nil},
		"segments":   []any{}, "rows_sha256": nil, "truncated": reason == "metadata_too_large",
	}
}

func normalizePersistenceCoverage(raw json.RawMessage) any {
	trimmed := bytes.TrimSpace(raw)
	if len(trimmed) == 0 {
		return persistenceUnavailable("old_server_or_not_supported")
	}
	if string(trimmed) == "null" || len(trimmed) > persistenceCoverageMaxBytes {
		if len(trimmed) > persistenceCoverageMaxBytes {
			return persistenceUnavailable("metadata_too_large")
		}
		return persistenceUnavailable("invalid_metadata")
	}
	var value map[string]any
	if json.Unmarshal(trimmed, &value) != nil || value == nil {
		return persistenceUnavailable("invalid_metadata")
	}
	version, ok := value["schema_version"].(float64)
	if !ok || version != 1 {
		if ok && version > 1 {
			return persistenceUnavailable("unsupported_version")
		}
		return persistenceUnavailable("invalid_metadata")
	}
	required := []string{"scope", "identity", "requested_range", "evaluated_range", "status", "coverage_state", "coverage_complete", "reason", "observed_at", "historical_rows", "excluded_live_rows", "source_mix", "missing_buckets", "generation", "segments", "rows_sha256", "truncated"}
	for _, key := range required {
		if _, exists := value[key]; !exists {
			return persistenceUnavailable("invalid_metadata")
		}
	}
	status, statusOK := value["status"].(string)
	coverage, coverageOK := value["coverage_state"].(string)
	complete, completeOK := value["coverage_complete"].(bool)
	segments, segmentsOK := value["segments"].([]any)
	if !statusOK || !coverageOK || !completeOK || !persistenceIdentity(value["identity"]) || !segmentsOK || len(segments) > 256 || value["scope"] != "returned_confirmed_history" {
		return persistenceUnavailable("invalid_metadata")
	}
	if !oneOf(status, "verified", "partial", "unavailable", "conflict", "empty") || !oneOf(coverage, "complete", "incomplete", "unavailable", "conflict", "empty") {
		return persistenceUnavailable("invalid_metadata")
	}
	if !persistenceRange(value["requested_range"], true) || (value["evaluated_range"] != nil && !persistenceRange(value["evaluated_range"], false)) ||
		!persistenceNullableString(value["reason"]) || !persistenceNullableString(value["observed_at"]) ||
		!(value["historical_rows"] == nil || persistenceCount(value["historical_rows"])) || !(value["excluded_live_rows"] == nil || persistenceCount(value["excluded_live_rows"])) {
		return persistenceUnavailable("invalid_metadata")
	}
	if _, ok := value["truncated"].(bool); !ok {
		return persistenceUnavailable("invalid_metadata")
	}
	if value["source_mix"] != nil {
		mix, ok := value["source_mix"].(map[string]any)
		if !ok || mix["unit"] != "returned_historical_row" {
			return persistenceUnavailable("invalid_metadata")
		}
		var total float64
		for _, key := range []string{"total", "ls", "kis", "legacy_unattributed", "unknown"} {
			if !persistenceCount(mix[key]) {
				return persistenceUnavailable("invalid_metadata")
			}
			if key != "total" {
				total += mix[key].(float64)
			}
		}
		if mix["total"].(float64) != total {
			return persistenceUnavailable("invalid_metadata")
		}
	}
	if value["missing_buckets"] != nil {
		missing, ok := value["missing_buckets"].([]any)
		if !ok || len(missing) > 4096 {
			return persistenceUnavailable("invalid_metadata")
		}
		for _, raw := range missing {
			item, ok := raw.(map[string]any)
			bucket, bok := item["bucket_id"].(string)
			reason, rok := item["reason"].(string)
			if !ok || !persistenceHash(item["coordinate_id"], "coord1:") || !bok || bucket == "" || !rok || reason == "" {
				return persistenceUnavailable("invalid_metadata")
			}
		}
	}
	generation, generationOK := value["generation"].(map[string]any)
	if !generationOK {
		return persistenceUnavailable("invalid_metadata")
	}
	for _, key := range []string{"snapshot_id", "calendar", "slot_contract"} {
		if raw, exists := generation[key]; !exists || !persistenceNullableString(raw) {
			return persistenceUnavailable("invalid_metadata")
		}
	}
	proofCount := 0
	for _, rawSegment := range segments {
		segment, ok := rawSegment.(map[string]any)
		if !ok {
			return persistenceUnavailable("invalid_metadata")
		}
		for _, key := range []string{"identity", "from_ts", "to_ts", "ledger_epoch", "metadata_generation", "coordinate_snapshot_id", "rows_sha256", "proof_ids", "tx_ids"} {
			if _, exists := segment[key]; !exists {
				return persistenceUnavailable("invalid_metadata")
			}
		}
		if !persistenceIdentity(segment["identity"]) || !persistenceCount(segment["from_ts"]) || !persistenceCount(segment["to_ts"]) || segment["from_ts"].(float64) > segment["to_ts"].(float64) || !persistenceNullableString(segment["ledger_epoch"]) || !(segment["metadata_generation"] == nil || persistenceCount(segment["metadata_generation"])) || !persistenceHash(segment["coordinate_snapshot_id"], "csnap1:") || !persistenceHash(segment["rows_sha256"], "") {
			return persistenceUnavailable("invalid_metadata")
		}
		proofs, proofsOK := segment["proof_ids"].([]any)
		txs, txsOK := segment["tx_ids"].([]any)
		if !proofsOK || !txsOK || len(proofs) > 1024 || len(txs) > 1024 {
			return persistenceUnavailable("metadata_too_large")
		}
		for _, item := range append(proofs, txs...) {
			text, ok := item.(string)
			if !ok || text == "" || len(text) > 256 {
				return persistenceUnavailable("invalid_metadata")
			}
		}
		proofCount += len(proofs) + len(txs)
		if proofCount > 1024 {
			return persistenceUnavailable("metadata_too_large")
		}
		if complete && len(proofs) == 0 {
			return persistenceUnavailable("invalid_metadata")
		}
	}
	if !(value["rows_sha256"] == nil || persistenceHash(value["rows_sha256"], "")) {
		return persistenceUnavailable("invalid_metadata")
	}
	if complete && (status != "verified" || coverage != "complete" || value["reason"] != nil || value["evaluated_range"] == nil || value["historical_rows"] == nil || value["excluded_live_rows"] == nil || value["source_mix"] == nil || len(segments) == 0 || !persistenceHash(value["rows_sha256"], "") || value["truncated"] != false) {
		return persistenceUnavailable("invalid_metadata")
	}
	return value
}
