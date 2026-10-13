// U11 forwards the Rust calendar/epoch contract and admits only proven feed
// generations. A venue-less Redis key, current wall time, or old recent-N DTO
// cannot supply missing authority. History and US continue on their old route.
// U11 repair binds epochs and coverage to the supplied server day and slots;
// independently well-typed fields were insufficient to reject stale curves.
package handlers

import (
	"encoding/json"
	"fmt"
	"github.com/koreainvestment/open-trading-api/api-gateway-go/intraday"
	"io"
	"math"
	"net/http"
	"net/url"
	"sort"
	"strings"
	"time"

	"github.com/gofiber/fiber/v2"
)

type todaySlot struct {
	Ts         int64           `json:"ts"`
	End        int64           `json:"ts_end"`
	Settled    int64           `json:"settled_at"`
	Kind       json.RawMessage `json:"kind"`
	Provenance []struct {
		Venue     string  `json:"venue"`
		WindowRef string  `json:"window_ref"`
		Emission  string  `json:"emission"`
		Provider  *string `json:"provider"`
	} `json:"provenance"`
	Policies map[string]string `json:"provider_partial_policies"`
}
type todayWindow struct {
	Venue    string `json:"venue"`
	Ref      string `json:"window_ref"`
	Start    int64  `json:"start_ts"`
	End      int64  `json:"end_ts"`
	Emission string `json:"emission"`
}
type todayCoverage struct {
	Required int             `json:"required_count"`
	Observed int             `json:"observed_count"`
	Missing  []todayMissing  `json:"missing_slots"`
	Rejected []todayRejected `json:"rejected_rows"`
}
type todayMissing struct {
	Ts     int64  `json:"ts"`
	Reason string `json:"reason"`
}
type todayRejected struct {
	Ts     int64  `json:"ts"`
	Source string `json:"source"`
	Reason string `json:"reason"`
}
type todayEnvelope struct {
	Schema   int     `json:"schema_version"`
	Mode     string  `json:"mode"`
	Symbol   string  `json:"symbol"`
	Session  string  `json:"market_session"`
	Venue    string  `json:"venue"`
	Period   string  `json:"period"`
	Date     string  `json:"trading_date"`
	Zone     string  `json:"timezone"`
	AsOf     string  `json:"as_of"`
	DataAsOf *string `json:"data_as_of"`
	Window   struct {
		Start *int64 `json:"start_ts"`
		End   *int64 `json:"end_ts"`
	} `json:"window"`
	State                    string          `json:"calendar_state"`
	Basis                    *string         `json:"calendar_basis"`
	Slots                    []todaySlot     `json:"expected_slots"`
	SourceSlots              []todaySlot     `json:"source_slots"`
	Windows                  []todayWindow   `json:"execution_windows"`
	CoverageStatus           string          `json:"coverage_status"`
	DayFinal                 bool            `json:"day_final"`
	Status                   string          `json:"window_status"`
	Coverage                 todayCoverage   `json:"coverage"`
	CurrentState             string          `json:"current_bar_state"`
	Current                  *int64          `json:"current_bar_ts"`
	Expected                 *int64          `json:"expected_bucket"`
	ProviderFailureReason    *string         `json:"provider_failure_reason"`
	ProviderRetryAfter       *string         `json:"provider_retry_after"`
	ProviderPrefixRetryAfter *string         `json:"provider_prefix_retry_after"`
	ProviderMissingRange     json.RawMessage `json:"provider_missing_range"`
}

func todayQuery(raw string) (string, bool, error) {
	q, err := url.ParseQuery(raw)
	if err != nil {
		return "", strings.Contains(raw, "window"), err
	}
	if _, exists := q["window"]; !exists {
		return "", false, nil
	}
	for k, v := range q {
		if (k != "market" && k != "period" && k != "window") || len(v) != 1 || v[0] == "" {
			return "", true, fmt.Errorf("today query permits market/period/window once")
		}
	}
	if q.Get("window") != "today" || q.Get("period") != "3m" || !oneOf(q.Get("market"), "J", "NX", "UN") {
		return "", true, fmt.Errorf("today requires J/NX/UN and period=3m")
	}
	return q.Get("market"), true, nil
}
func oneOf(value string, allowed ...string) bool {
	for _, a := range allowed {
		if value == a {
			return true
		}
	}
	return false
}
func todayRequired(raw map[string]json.RawMessage, keys ...string) error {
	for _, k := range keys {
		if _, ok := raw[k]; !ok {
			return fmt.Errorf("today missing %s", k)
		}
	}
	return nil
}
func todayHash(raw json.RawMessage) bool {
	var s string
	if json.Unmarshal(raw, &s) != nil || len(s) != 64 {
		return false
	}
	for _, c := range s {
		if !strings.ContainsRune("0123456789abcdef", c) {
			return false
		}
	}
	return true
}

// Presence and null are different wire states, including nested required keys.
// Struct zero values alone cannot distinguish a missing observed_count from 0.
func todayWireFields(raw map[string]json.RawMessage) bool {
	for _, k := range []string{"schema_version", "mode", "symbol", "market_session", "venue", "period", "trading_date", "timezone", "as_of", "window", "calendar_state", "calendar_axes", "source_generation", "expected_slots", "source_slots", "execution_windows", "candles", "coverage_status", "day_final", "coverage", "window_status", "empty_kind", "empty_reason", "error", "current_bar_state"} {
		if string(raw[k]) == "null" {
			return false
		}
	}
	object := func(value json.RawMessage, keys ...string) (map[string]json.RawMessage, bool) {
		var m map[string]json.RawMessage
		if json.Unmarshal(value, &m) != nil || m == nil || todayRequired(m, keys...) != nil {
			return nil, false
		}
		return m, true
	}
	if _, ok := object(raw["window"], "start_ts", "end_ts"); !ok {
		return false
	}
	coverage, ok := object(raw["coverage"], "required_count", "observed_count", "missing_slots", "rejected_rows")
	if !ok {
		return false
	}
	for _, v := range coverage {
		if string(v) == "null" {
			return false
		}
	}
	for _, key := range []string{"expected_slots", "source_slots"} {
		var rows []json.RawMessage
		if json.Unmarshal(raw[key], &rows) != nil {
			return false
		}
		for _, r := range rows {
			s, ok := object(r, "ts", "ts_end", "settled_at", "kind", "provenance", "provider_partial_policies")
			if !ok {
				return false
			}
			for _, v := range s {
				if string(v) == "null" {
					return false
				}
			}
			var provenance []json.RawMessage
			if json.Unmarshal(s["provenance"], &provenance) != nil {
				return false
			}
			for _, p := range provenance {
				if _, ok := object(p, "venue", "window_ref", "emission", "provider"); !ok {
					return false
				}
			}
		}
	}
	if string(raw["calendar_proof"]) != "null" {
		p, ok := object(raw["calendar_proof"], "candle_slot_contract_sha256", "provider_fixture_sha256", "proof_id", "dates")
		if !ok || !todayHash(p["candle_slot_contract_sha256"]) || !todayHash(p["provider_fixture_sha256"]) || !todayHash(p["proof_id"]) {
			return false
		}
		var dates []json.RawMessage
		if json.Unmarshal(p["dates"], &dates) != nil || dates == nil {
			return false
		}
		for _, d := range dates {
			if _, ok := object(d, "market", "venue", "date", "proof_id", "boundary_proof_id"); !ok {
				return false
			}
		}
	}
	var axes []json.RawMessage
	if json.Unmarshal(raw["calendar_axes"], &axes) != nil {
		return false
	}
	for _, a := range axes {
		m, ok := object(a, "venue", "state", "basis", "proof_id", "boundary_proof_id")
		if !ok {
			return false
		}
		var state, basis string
		if json.Unmarshal(m["state"], &state) != nil || !oneOf(state, "KnownOpen", "KnownClosed", "Unknown") {
			return false
		}
		if string(m["basis"]) != "null" && (json.Unmarshal(m["basis"], &basis) != nil || !oneOf(basis, "confirmed", "rule_projected", "unverified")) {
			return false
		}
	}
	generation, ok := object(raw["source_generation"], "store", "provider", "feed")
	if !ok {
		return false
	}
	for _, key := range []string{"store", "provider", "feed"} {
		var rows []json.RawMessage
		if json.Unmarshal(generation[key], &rows) != nil || rows == nil {
			return false
		}
		for _, r := range rows {
			m, ok := object(r, "venue", "generation_id")
			if !ok {
				return false
			}
			if string(m["generation_id"]) != "null" {
				var id string
				if json.Unmarshal(m["generation_id"], &id) != nil || id == "" {
					return false
				}
			}
		}
	}
	return true
}
func todaySlotValid(s todaySlot) bool {
	if s.Ts <= 0 || s.End < s.Ts || s.Settled < s.End || len(s.Provenance) == 0 || s.Policies == nil {
		return false
	}
	for _, p := range s.Provenance {
		if !oneOf(p.Venue, "krx", "nxt") || p.WindowRef == "" || !oneOf(p.Emission, "Continuous", "SinglePrintAtBoundary") {
			return false
		}
	}
	for _, p := range s.Policies {
		if !oneOf(p, "Required", "OptionalOrMerged") {
			return false
		}
	}
	if string(s.Kind) == `"Full"` {
		return s.End > s.Ts
	}
	var kind map[string]json.RawMessage
	if json.Unmarshal(s.Kind, &kind) != nil || len(kind) != 1 {
		return false
	}
	if raw, ok := kind["Partial"]; ok {
		var p struct {
			Seconds int64  `json:"covered_seconds"`
			Ref     string `json:"window_ref"`
		}
		return json.Unmarshal(raw, &p) == nil && p.Seconds > 0 && p.Ref != ""
	}
	if raw, ok := kind["SinglePrint"]; ok {
		var p struct {
			Ref string `json:"window_ref"`
		}
		return json.Unmarshal(raw, &p) == nil && p.Ref != "" && s.End == s.Ts
	}
	return false
}

func decodeTodayCore(body []byte, code, session string) (map[string]any, todayEnvelope, []minuteOutCandle, error) {
	decode, transport, extractErr := intraday.ReadOnly(body)
	if extractErr != nil {
		return nil, todayEnvelope{}, nil, extractErr
	}
	var raw map[string]json.RawMessage
	var dto todayEnvelope
	fail := func() (map[string]any, todayEnvelope, []minuteOutCandle, error) {
		return nil, dto, nil, fmt.Errorf("today core schema mismatch")
	}
	if decode(&raw) != nil || todayRequired(raw, "schema_version", "mode", "symbol", "market_session", "venue", "period", "trading_date", "timezone", "as_of", "data_as_of", "window", "calendar_state", "calendar_basis", "calendar_proof", "calendar_axes", "candle_slot_contract_sha256", "source_generation", "expected_slots", "source_slots", "execution_windows", "candles", "coverage_status", "day_final", "coverage", "window_status", "empty_kind", "empty_reason", "error", "current_bar_state", "current_bar_ts", "expected_bucket") != nil || !todayWireFields(raw) || decode(&dto) != nil {
		return fail()
	}
	for _, value := range []*string{dto.ProviderRetryAfter, dto.ProviderPrefixRetryAfter} {
		if value != nil {
			if _, e := time.Parse(time.RFC3339Nano, *value); e != nil {
				return fail()
			}
		}
	}
	if len(dto.ProviderMissingRange) > 0 && string(dto.ProviderMissingRange) != "null" {
		var span struct {
			Start int64 `json:"start_ts"`
			End   int64 `json:"end_ts_exclusive"`
		}
		if json.Unmarshal(dto.ProviderMissingRange, &span) != nil || span.Start <= 0 || span.End <= span.Start {
			return fail()
		}
	}
	asof, err := time.Parse(time.RFC3339, dto.AsOf)
	if err != nil || dto.Schema != 1 || dto.Mode != "today" || dto.Symbol != code || dto.Session != session || dto.Venue != venueForMarket(session) || dto.Period != "3m" || dto.Zone != "Asia/Seoul" || dto.Date != asof.In(kstZone).Format("2006-01-02") || !strings.HasSuffix(dto.AsOf, "Z") {
		return fail()
	}
	if !oneOf(dto.State, "KnownOpen", "KnownClosed", "Unknown") || !oneOf(dto.Status, "available", "before_open", "closed_day", "calendar_unavailable", "no_data", "partial", "fetch_failed") || !oneOf(dto.CoverageStatus, "complete", "partial", "unavailable") {
		return fail()
	}
	if dto.Basis != nil && !oneOf(*dto.Basis, "confirmed", "rule_projected", "mixed") {
		return fail()
	}
	if dto.State == "KnownOpen" {
		if dto.Window.Start == nil || dto.Window.End == nil || *dto.Window.Start > *dto.Window.End || dto.Basis == nil || string(raw["calendar_proof"]) == "null" || !todayHash(raw["candle_slot_contract_sha256"]) {
			return fail()
		}
	} else if dto.Window.Start != nil || dto.Window.End != nil {
		return fail()
	}
	if dto.DataAsOf != nil {
		data, e := time.Parse(time.RFC3339, *dto.DataAsOf)
		if e != nil || data.After(asof) {
			return fail()
		}
	}
	for _, name := range []string{"expected_slots", "source_slots", "execution_windows", "candles", "calendar_axes"} {
		if len(raw[name]) == 0 || raw[name][0] != '[' {
			return fail()
		}
	}
	for _, slots := range [][]todaySlot{dto.Slots, dto.SourceSlots} {
		for i, s := range slots {
			if !todaySlotValid(s) || i > 0 && slots[i-1].Ts >= s.Ts {
				return fail()
			}
		}
	}
	for _, w := range dto.Windows {
		if !oneOf(w.Venue, "krx", "nxt") || w.Ref == "" || w.Start <= 0 || w.End < w.Start || !oneOf(w.Emission, "Continuous", "SinglePrintAtBoundary") {
			return fail()
		}
	}
	if dto.Coverage.Required < 0 || dto.Coverage.Observed < 0 || dto.Coverage.Observed > dto.Coverage.Required || dto.Coverage.Missing == nil || dto.Coverage.Rejected == nil {
		return fail()
	}
	var candlesRaw []map[string]json.RawMessage
	if json.Unmarshal(raw["candles"], &candlesRaw) != nil {
		return fail()
	}
	bars := make([]minuteOutCandle, 0, len(candlesRaw))
	for _, r := range candlesRaw {
		if todayRequired(r, "ts", "open", "high", "low", "close", "volume", "finality", "capture_coverage", "source") != nil {
			return fail()
		}
		var b minuteOutCandle
		for key, target := range map[string]*float64{"open": &b.O, "high": &b.H, "low": &b.L, "close": &b.C, "volume": &b.V} {
			if string(r[key]) == "null" || json.Unmarshal(r[key], target) != nil {
				return fail()
			}
		}
		if json.Unmarshal(r["ts"], &b.Ts) != nil || json.Unmarshal(r["finality"], &b.Finality) != nil || json.Unmarshal(r["capture_coverage"], &b.CaptureCoverage) != nil || json.Unmarshal(r["source"], &b.Source) != nil || !todayBarValid(b) {
			return fail()
		}
		if rawStale, ok := r["stale"]; ok && json.Unmarshal(rawStale, &b.Stale) != nil {
			return fail()
		}
		if acquired, ok := r["source_acquired_at"]; ok && json.Unmarshal(acquired, &b.SourceAcquiredAt) != nil {
			return fail()
		}
		if b.SourceAcquiredAt != nil {
			if _, err := time.Parse(time.RFC3339Nano, *b.SourceAcquiredAt); err != nil {
				return fail()
			}
		}
		slot, ok := todayFindSlot(dto.Slots, b.Ts)
		if !ok || todayActualStart(slot, dto.Windows) > asof.Unix() || len(bars) > 0 && bars[len(bars)-1].Ts >= b.Ts || b.Finality == "final" && (slot.Settled > asof.Unix() || b.CaptureCoverage != "complete") {
			return fail()
		}
		bars = append(bars, b)
	}
	if !todayContractConsistent(dto, bars, asof, krCacheExpired(transport)) {
		return fail()
	}
	if string(raw["calendar_proof"]) != "null" {
		var proof struct {
			Contract string `json:"candle_slot_contract_sha256"`
			Dates    []struct {
				Market string `json:"market"`
				Date   string `json:"date"`
				Venue  string `json:"venue"`
			} `json:"dates"`
		}
		var contract string
		if json.Unmarshal(raw["calendar_proof"], &proof) != nil || json.Unmarshal(raw["candle_slot_contract_sha256"], &contract) != nil || proof.Contract != contract {
			return fail()
		}
		for _, date := range proof.Dates {
			if date.Market != "kr" || date.Date != dto.Date || !oneOf(date.Venue, "krx", "nxt") {
				return fail()
			}
		}
	}
	var payload map[string]any
	if decode(&payload) != nil {
		return fail()
	}
	payload["persistence_coverage"] = normalizePersistenceCoverage(raw["persistence_coverage"])
	payload["candles"] = bars
	intraday.Attach(payload, transport.CheckIdentity(intraday.Object{"symbol": code, "market": "KR", "venue": venueForMarket(session), "source_period": "1m"}))
	return payload, dto, bars, nil
}

func todayContractConsistent(d todayEnvelope, bars []minuteOutCandle, asof time.Time, expired ...bool) bool {
	day, err := time.ParseInLocation("2006-01-02", d.Date, kstZone)
	if err != nil {
		return false
	}
	inDay := func(ts int64) bool { return ts >= day.Unix() && ts < day.AddDate(0, 0, 1).Unix() }
	if d.DataAsOf != nil {
		at, e := time.Parse(time.RFC3339, *d.DataAsOf)
		if e != nil || !inDay(at.Unix()) {
			return false
		}
	}
	if d.State != "KnownOpen" {
		if len(d.Slots)+len(d.SourceSlots)+len(d.Windows)+len(bars) != 0 {
			return false
		}
	} else {
		if d.Window.Start == nil || d.Window.End == nil || !inDay(*d.Window.Start) || !inDay(*d.Window.End) || len(d.Windows) == 0 {
			return false
		}
		start, end := d.Windows[0].Start, d.Windows[0].End
		for _, w := range d.Windows {
			start = min(start, w.Start)
			end = max(end, w.End)
		}
		if *d.Window.Start != start || *d.Window.End != end {
			return false
		}
	}
	for _, slots := range [][]todaySlot{d.Slots, d.SourceSlots} {
		for _, s := range slots {
			if !inDay(s.Ts) || !inDay(s.End) || !inDay(s.Settled) || d.Window.End == nil || s.End > *d.Window.End || todayActualStart(s, d.Windows) < *d.Window.Start {
				return false
			}
		}
	}
	for _, w := range d.Windows {
		if !inDay(w.Start) || !inDay(w.End) {
			return false
		}
	}
	byTS := map[int64]minuteOutCandle{}
	for _, b := range bars {
		byTS[b.Ts] = b
	}
	missing := map[int64]bool{}
	for _, m := range d.Coverage.Missing {
		if missing[m.Ts] || m.Reason == "" {
			return false
		}
		missing[m.Ts] = true
	}
	required, observed, expectedMissing := 0, 0, 0
	for _, s := range d.Slots {
		b, ok := byTS[s.Ts]
		needMissing := false
		if s.Settled <= asof.Unix() {
			required++
			if ok && b.CaptureCoverage == "complete" && b.Finality == "final" {
				observed++
			} else {
				needMissing = true
			}
		} else if todayActualStart(s, d.Windows) <= asof.Unix() && (!ok || b.CaptureCoverage != "complete") {
			needMissing = true
		}
		if needMissing {
			expectedMissing++
			if !missing[s.Ts] {
				return false
			}
		}
	}
	if required != d.Coverage.Required || observed != d.Coverage.Observed || expectedMissing != len(missing) {
		return false
	}
	if d.CoverageStatus == "complete" && (d.State != "KnownOpen" || d.Status != "available" || len(bars) == 0 || len(missing) != 0 || len(d.Coverage.Rejected) != 0 || required != observed) {
		return false
	}
	if d.Status == "available" && d.CoverageStatus != "complete" {
		return false
	}
	if d.DayFinal {
		if d.CoverageStatus != "complete" || d.Window.End == nil || *d.Window.End > asof.Unix() {
			return false
		}
		for _, s := range d.Slots {
			if s.Settled > asof.Unix() {
				return false
			}
		}
	}
	var expected, current *int64
	state := "not_expected"
	for _, s := range d.Slots {
		if todayActualStart(s, d.Windows) <= asof.Unix() && asof.Unix() < s.End {
			ts := s.Ts
			expected = &ts
			state = "missing_retryable"
			if _, ok := byTS[ts]; ok {
				current = &ts
				state = "present"
			}
			break
		}
	}
	// Only current authority differs; all preceding day/slot/row/coverage checks remain mandatory.
	if len(expired) > 0 && expired[0] {
		return d.CurrentState == "missing_retryable" && d.Current == nil && d.Expected == nil && !d.DayFinal && ((len(bars) > 0 && d.CoverageStatus == "partial" && d.Status == "partial") || (len(bars) == 0 && d.CoverageStatus == "unavailable" && oneOf(d.Status, "no_data", "fetch_failed")))
	}
	same := func(a, b *int64) bool { return a == nil && b == nil || a != nil && b != nil && *a == *b }
	if !same(expected, d.Expected) || !same(current, d.Current) || state != d.CurrentState {
		return false
	}
	return !oneOf(d.Status, "before_open", "closed_day", "calendar_unavailable") || d.CoverageStatus == "unavailable" && !d.DayFinal && len(bars) == 0
}
func todaySameOHLCV(a, b minuteOutCandle) bool {
	return a.Ts == b.Ts && a.O == b.O && a.H == b.H && a.L == b.L && a.C == b.C && a.V == b.V
}
func todayBarValid(b minuteOutCandle) bool {
	return b.Ts > 0 && b.O > 0 && b.L > 0 && b.H >= math.Max(b.O, b.C) && b.L <= math.Min(b.O, b.C) && b.V >= 0 && b.Source != "" && oneOf(b.Finality, "final", "forming", "provisional") && oneOf(b.CaptureCoverage, "complete", "partial")
}
func todayFindSlot(slots []todaySlot, ts int64) (todaySlot, bool) {
	i := sort.Search(len(slots), func(i int) bool { return slots[i].Ts >= ts })
	if i < len(slots) && slots[i].Ts == ts {
		return slots[i], true
	}
	return todaySlot{}, false
}
func todayActualStart(s todaySlot, windows []todayWindow) int64 {
	start := s.End
	for _, w := range windows {
		if w.Emission == "Continuous" && w.Start < s.End && w.End > s.Ts {
			v := w.Start
			if v < s.Ts {
				v = s.Ts
			}
			if v < start {
				start = v
			}
		}
	}
	return start
}

// Proven feed candidates carry the receive generation and actual coverage end.
// Current MinuteBar JSON does not carry these facts (N16 owner is Go-only), so
// production cannot construct a candidate from that legacy wire shape.
type todayFeedCandidate struct {
	Bar               minuteOutCandle
	Venue, Generation string
	ObservedUntil     int64
}

func overlayToday(payload map[string]any, dto todayEnvelope, bars []minuteOutCandle, candidates []todayFeedCandidate, busVenue string) {
	if krCacheExpired(intraday.FromPayload(payload)) {
		return
	}
	asof, _ := time.Parse(time.RFC3339, dto.AsOf)
	byTS := map[int64]minuteOutCandle{}
	for _, b := range bars {
		byTS[b.Ts] = b
	}
	feed := map[int64]todayFeedCandidate{}
	conflicts := map[int64]bool{}
	usedGeneration := map[string]bool{}
	var adoptedEnd int64
	for _, c := range candidates {
		slot, ok := todayFindSlot(dto.SourceSlots, c.Bar.Ts)
		reason := ""
		if busVenue != dto.Venue || c.Venue != dto.Venue {
			reason = "axis_mismatch"
		} else if c.Generation == "" || c.ObservedUntil <= 0 {
			reason = "feed_generation_unavailable"
		} else if !ok {
			reason = "outside_source_slot"
		} else if c.ObservedUntil > asof.Unix() || todayActualStart(slot, dto.Windows) > asof.Unix() {
			reason = "future_observation"
		} else if !todayBarValid(c.Bar) {
			reason = "invalid_ohlcv"
		}
		if reason != "" {
			dto.Coverage.Rejected = append(dto.Coverage.Rejected, todayRejected{c.Bar.Ts, c.Bar.Source, reason})
			continue
		}
		if conflicts[c.Bar.Ts] {
			continue
		}
		if old, ok := feed[c.Bar.Ts]; ok && !todaySameOHLCV(old.Bar, c.Bar) {
			conflicts[c.Bar.Ts] = true
			delete(feed, c.Bar.Ts)
			dto.Coverage.Rejected = append(dto.Coverage.Rejected, todayRejected{c.Bar.Ts, c.Bar.Source, "source_conflict"})
			continue
		}
		feed[c.Bar.Ts] = c
	}
	for _, slot := range dto.Slots {
		if todayActualStart(slot, dto.Windows) > asof.Unix() {
			continue
		}
		pieces := []minuteOutCandle{}
		adopted := []todayFeedCandidate{}
		complete := true
		for _, s := range dto.SourceSlots {
			belongs := s.Ts >= slot.Ts && s.Ts < slot.End
			if slot.End == slot.Ts {
				belongs = s.End == slot.End && s.Ts == s.End
			}
			if !belongs || todayActualStart(s, dto.Windows) > asof.Unix() {
				continue
			}
			c, ok := feed[s.Ts]
			if !ok {
				complete = false
				continue
			}
			if c.Bar.CaptureCoverage != "complete" || c.ObservedUntil < min(s.End, asof.Unix()) {
				complete = false
			}
			pieces = append(pieces, c.Bar)
			adopted = append(adopted, c)
		}
		old, found := byTS[slot.Ts]
		if len(pieces) == 0 || !complete && (slot.Settled <= asof.Unix() || found && old.CaptureCoverage == "complete") {
			continue
		} // partial feed cannot damage provider prefix
		b := pieces[0]
		b.Ts = slot.Ts
		b.V = 0
		for _, p := range pieces {
			b.H = math.Max(b.H, p.H)
			b.L = math.Min(b.L, p.L)
			b.C = p.C
			b.V += p.V
		}
		b.Finality = "forming"
		if slot.Settled <= asof.Unix() {
			b.Finality = "final"
		}
		b.CaptureCoverage = "complete"
		if !complete {
			b.CaptureCoverage = "partial"
		}
		if old, ok := byTS[slot.Ts]; ok && !todaySameOHLCV(old, b) && old.Finality == "final" {
			delete(byTS, slot.Ts)
			dto.Coverage.Rejected = append(dto.Coverage.Rejected, todayRejected{slot.Ts, b.Source, "source_conflict"})
			continue
		}
		byTS[slot.Ts] = b
		for _, c := range adopted {
			usedGeneration[c.Generation] = true
			if c.ObservedUntil > adoptedEnd {
				adoptedEnd = c.ObservedUntil
			}
		}
	}
	if len(usedGeneration) > 0 {
		entries := []map[string]any{}
		keys := []string{}
		for id := range usedGeneration {
			keys = append(keys, id)
		}
		sort.Strings(keys)
		for _, id := range keys {
			entries = append(entries, map[string]any{"venue": dto.Venue, "generation_id": id})
		}
		if generation, ok := payload["source_generation"].(map[string]any); ok {
			generation["feed"] = entries
		}
		if dto.DataAsOf != nil {
			previous, err := time.Parse(time.RFC3339, *dto.DataAsOf)
			if err == nil && previous.Unix() > adoptedEnd {
				adoptedEnd = previous.Unix()
			}
		}
		if adoptedEnd > 0 {
			payload["data_as_of"] = time.Unix(adoptedEnd, 0).UTC().Format(time.RFC3339)
		}
	}
	out := make([]minuteOutCandle, 0, len(byTS))
	for _, b := range byTS {
		out = append(out, b)
	}
	sort.Slice(out, func(i, j int) bool { return out[i].Ts < out[j].Ts })
	dto.Coverage.Required = 0
	dto.Coverage.Observed = 0
	dto.Coverage.Missing = []todayMissing{}
	for _, s := range dto.Slots {
		if s.Settled <= asof.Unix() {
			dto.Coverage.Required++
			if b, ok := byTS[s.Ts]; ok && b.CaptureCoverage == "complete" && b.Finality == "final" {
				dto.Coverage.Observed++
			} else {
				dto.Coverage.Missing = append(dto.Coverage.Missing, todayMissing{s.Ts, "missing_required_source_slot"})
			}
		} else if todayActualStart(s, dto.Windows) <= asof.Unix() {
			if b, ok := byTS[s.Ts]; !ok || b.CaptureCoverage != "complete" {
				dto.Coverage.Missing = append(dto.Coverage.Missing, todayMissing{s.Ts, "forming_capture_incomplete"})
			}
		}
	}
	payload["candles"] = out
	payload["coverage"] = dto.Coverage
	if len(dto.Coverage.Rejected) > 0 || len(dto.Coverage.Missing) > 0 || dto.Coverage.Required != dto.Coverage.Observed {
		payload["day_final"] = false
		if len(out) > 0 {
			payload["coverage_status"] = "partial"
			payload["window_status"] = "partial"
		} else {
			payload["coverage_status"] = "unavailable"
		}
	}
	payload["current_bar_ts"] = nil
	payload["expected_bucket"] = nil
	payload["current_bar_state"] = "not_expected"
	for _, s := range dto.Slots {
		if todayActualStart(s, dto.Windows) <= asof.Unix() && asof.Unix() < s.End {
			payload["expected_bucket"] = s.Ts
			payload["current_bar_state"] = "missing_retryable"
			if b, ok := byTS[s.Ts]; ok {
				payload["current_bar_ts"] = b.Ts
				payload["current_bar_state"] = "present"
			}
		}
	}
}

func marketTodayMinuteCandles(d *Deps, c *fiber.Ctx, session string) error {
	code := c.Params("code")
	if len(code) != 6 || strings.Trim(code, "0123456789") != "" {
		return errJSON(c, 400, "today requires a six-digit KR symbol")
	}
	reqURL := strings.TrimRight(d.RustEngine, "/") + "/api/candles/" + code + "?venue=" + venueForMarket(session) + "&period=3m&window=today"
	req, err := http.NewRequestWithContext(c.UserContext(), http.MethodGet, reqURL, nil)
	if err != nil {
		return errJSON(c, 502, "today core unavailable")
	}
	resp, err := httpClientFactory(10 * time.Second).Do(req)
	if err != nil {
		return errJSON(c, 502, "today core unavailable")
	}
	defer resp.Body.Close()
	if resp.StatusCode != 200 {
		return errJSON(c, 502, "today core unavailable")
	}
	body, err := io.ReadAll(resp.Body)
	if err != nil {
		return errJSON(c, 502, "today core read failed")
	}
	payload, dto, bars, err := decodeTodayCore(body, code, session)
	if err != nil {
		return errJSON(c, 502, "today core schema mismatch")
	}
	// No extra feed read can recover absent per-row provenance. Existing provider
	// bars remain usable and the unavailable optional overlay is explicit.
	payload["feed_overlay"] = false
	payload["feed_overlay_reason"] = "feed_generation_unavailable"
	overlayToday(payload, dto, bars, nil, "")
	calendarVerified := dto.State != "Unknown" && dto.Basis != nil && !krCacheExpired(intraday.FromPayload(payload))
	payload["aftermarket_support"] = domesticAftermarketSupport(dto.Date, calendarVerified)
	return intradayJSON(c, payload)
}
