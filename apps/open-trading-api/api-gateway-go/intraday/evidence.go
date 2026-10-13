// Package intraday is the unregistered N16-0a preparation boundary. The shared
// schema owns wire types; trusted facts are supplied separately from the wire.
// Unknown extra fields survive. Hash-shaped claims and legacy complete labels
// were rejected as authority. There are no API, cache, broker, or data readers.
package intraday

import (
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"fmt"
	"math"
	"reflect"
	"regexp"
	"sort"
	"strconv"
	"strings"
	"time"
	"unicode/utf8"
)

type Object = map[string]any
type SlotState struct {
	SlotID string `json:"slot_id"`
	State  string `json:"state"`
}
type Result struct {
	WireJSON       *string     `json:"wire_json"`
	Status         string      `json:"status"`
	Reason         any         `json:"reason"`
	Slots          []SlotState `json:"slots"`
	WindowComplete bool        `json:"window_complete"`
	Prefix         any         `json:"verified_prefix_end_ts"`
	Evidence       Object      `json:"evidence"`
}
type Codec struct {
	schema Object
	us     Object
}

func (c *Codec) sameRecord(a any, b Object, definition string) bool {
	shape := obj(obj(c.schema["$defs"])[definition])
	if !c.shape(a, shape) {
		return false
	}
	for key := range obj(shape["properties"]) {
		if !reflect.DeepEqual(obj(a)[key], b[key]) {
			return false
		}
	}
	return true
}

func New(schema, us []byte) (*Codec, error) {
	c := &Codec{}
	if e := json.Unmarshal(schema, &c.schema); e != nil {
		return nil, e
	}
	if e := json.Unmarshal(us, &c.us); e != nil {
		return nil, e
	}
	return c, nil
}
func obj(v any) Object  { o, _ := v.(map[string]any); return o }
func list(v any) []any  { a, _ := v.([]any); return a }
func str(v any) string  { s, _ := v.(string); return s }
func num(v any) float64 { n, _ := v.(float64); return n }
func has(a []any, v any) bool {
	for _, x := range a {
		if reflect.DeepEqual(x, v) {
			return true
		}
	}
	return false
}
func textList(a ...string) []any {
	r := make([]any, len(a))
	for i, s := range a {
		r[i] = s
	}
	return r
}
func hash(s string) string { h := sha256.Sum256([]byte(s)); return hex.EncodeToString(h[:]) }

var identityKeys = []string{"provider", "market", "listing_exchange", "symbol", "venue", "price_basis", "source_period", "label_version", "trading_date"}

func SlotID(id, slot, generation Object) string {
	f := []any{"intraday-slot.v1"}
	for _, k := range identityKeys {
		f = append(f, id[k])
	}
	f = append(f, strconv.FormatFloat(num(slot["ts"]), 'f', 0, 64), strconv.FormatFloat(num(slot["ts_end"]), 'f', 0, 64), generation["slot_contract"], generation["source"])
	var b strings.Builder
	for _, v := range f {
		if v == nil {
			b.WriteString("N;")
		} else {
			s := str(v)
			fmt.Fprintf(&b, "S%d:%s;", len([]byte(s)), s)
		}
	}
	return hash(b.String())
}
func (c *Codec) shape(v any, s Object) bool {
	if r := str(s["$ref"]); r != "" {
		p := strings.Split(r, "/")
		return c.shape(v, obj(obj(c.schema["$defs"])[p[len(p)-1]]))
	}
	if a, ok := s["anyOf"]; ok {
		for _, x := range list(a) {
			if c.shape(v, obj(x)) {
				return true
			}
		}
		return false
	}
	types := list(s["type"])
	if types == nil {
		types = []any{s["type"]}
	}
	match := false
	for _, t := range types {
		switch t {
		case "null":
			match = match || v == nil
		case "object":
			match = match || obj(v) != nil
		case "array":
			_, ok := v.([]any)
			match = match || ok
		case "string":
			_, ok := v.(string)
			match = match || ok
		case "boolean":
			_, ok := v.(bool)
			match = match || ok
		case "integer":
			n, ok := v.(float64)
			match = match || ok && !math.IsNaN(n) && !math.IsInf(n, 0) && math.Trunc(n) == n && math.Abs(n) <= 9007199254740991
		}
	}
	if !match {
		return false
	}
	if v == nil {
		return true
	}
	if x, ok := s["const"]; ok && !reflect.DeepEqual(v, x) {
		return false
	}
	if a, ok := s["enum"]; ok && !has(list(a), v) {
		return false
	}
	if n, ok := v.(float64); ok {
		if x, ok := s["minimum"]; ok && n < num(x) {
			return false
		}
		if x, ok := s["maximum"]; ok && n > num(x) {
			return false
		}
	}
	if x, ok := v.(string); ok {
		if float64(utf8.RuneCountInString(x)) < num(s["minLength"]) {
			return false
		}
		if p := str(s["pattern"]); p != "" {
			r, e := regexp.Compile(p)
			if e != nil || !r.MatchString(x) {
				return false
			}
		}
	}
	if a, ok := v.([]any); ok {
		if max, ok := s["maxItems"]; ok && float64(len(a)) > num(max) {
			return false
		}
		for i, x := range a {
			if !c.shape(x, obj(s["items"])) || s["uniqueItems"] == true && has(a[:i], x) {
				return false
			}
		}
	}
	if o := obj(v); o != nil {
		for _, k := range list(s["required"]) {
			if _, ok := o[str(k)]; !ok {
				return false
			}
		}
		for k, t := range obj(s["properties"]) {
			if x, ok := o[k]; ok && !c.shape(x, obj(t)) {
				return false
			}
		}
	}
	return true
}
func (c *Codec) marketDate(ts float64, market string) string {
	zone := "Asia/Seoul"
	if market == "US" {
		zone = str(c.us["timezone"])
	}
	loc, e := time.LoadLocation(zone)
	if e != nil {
		return ""
	}
	t := time.Unix(int64(ts), 0).In(loc)
	if t.Year() < 1 || t.Year() > 9999 {
		return ""
	}
	if market == "US" {
		evening := 0.
		for _, w := range list(c.us["windows"]) {
			o := obj(w)
			if o["code"] == "daytime" && num(o["start_min"]) > evening {
				evening = num(o["start_min"])
			}
		}
		if float64(t.Hour()*60+t.Minute()) >= evening {
			t = t.AddDate(0, 0, 1)
		}
	}
	return t.Format("2006-01-02")
}
func fail(reason string, e Object, status string) Result {
	return Result{Status: status, Reason: reason, Slots: []SlotState{}, Evidence: e}
}
func (c *Codec) Decode(raw []byte, context Object) Result {
	r := c.decodeValue(raw, context)
	if r.Evidence != nil {
		s := string(raw)
		r.WireJSON = &s
	}
	return r
}
func (c *Codec) decodeValue(raw []byte, context Object) Result {
	if raw == nil {
		return fail("old_server_or_not_supported", nil, "unavailable")
	}
	if len(raw) > 2097152 || !utf8.Valid(raw) {
		return fail("invalid_evidence", nil, "unavailable")
	}
	e, parseError := c.wireProjection(raw)
	if parseError != nil || e == nil {
		return fail("invalid_evidence", nil, "unavailable")
	}
	if n, ok := e["schema_version"].(float64); ok && math.Trunc(n) == n && n > 1 && n <= 9007199254740991 {
		return fail("unsupported_schema", e, "unavailable")
	}
	if !c.shape(e, c.schema) {
		return fail("invalid_evidence", nil, "unavailable")
	}
	id := obj(e["identity"])
	gen := obj(e["generation"])
	timestamps := []any{e["as_of_ts"], e["data_as_of_ts"], e["fetched_at_ts"], e["fresh_until_ts"], e["retry_after_ts"]}
	for _, x := range list(e["slots"]) {
		timestamps = append(timestamps, obj(x)["settled_at"])
	}
	for _, x := range list(e["proofs"]) {
		timestamps = append(timestamps, obj(x)["expires_at_ts"])
	}
	for _, ts := range timestamps {
		if ts != nil && c.marketDate(num(ts), str(id["market"])) == "" {
			return fail("invalid_evidence", nil, "unavailable")
		}
	}
	if num(id["from_ts"]) >= num(id["to_ts"]) || c.marketDate(num(id["from_ts"]), str(id["market"])) != id["trading_date"] || c.marketDate(num(id["to_ts"])-1, str(id["market"])) != id["trading_date"] {
		return fail("invalid_evidence", nil, "unavailable")
	}
	if e["data_as_of_ts"] != nil && num(e["data_as_of_ts"]) > num(e["as_of_ts"]) || e["fetched_at_ts"] != nil && num(e["fetched_at_ts"]) > num(e["as_of_ts"]) || e["fresh_until_ts"] != nil && (e["fetched_at_ts"] == nil || num(e["fresh_until_ts"]) < num(e["fetched_at_ts"])) {
		return fail("invalid_evidence", nil, "unavailable")
	}
	if context == nil {
		return fail("context_unavailable", e, "unavailable")
	}
	if !c.sameRecord(context["identity"], id, "identity") {
		return fail("identity_mismatch", e, "unavailable")
	}
	if !c.sameRecord(context["generation"], gen, "generation") {
		return fail("generation_changed", e, "unavailable")
	}
	for _, v := range list(context["required_capabilities"]) {
		if !has(list(e["capabilities"]), v) {
			return fail("capability_missing", e, "unavailable")
		}
	}
	rows := map[float64]Object{}
	for _, r := range list(context["rows"]) {
		o := obj(r)
		ts := num(o["ts"])
		if ts <= 0 || math.Trunc(ts) != ts || ts > 9007199254740991 {
			continue
		}
		if rows[ts] != nil {
			return fail("duplicate_rows", e, "conflict")
		}
		rows[ts] = o
	}
	proofs := map[string]Object{}
	for _, r := range list(e["proofs"]) {
		p := obj(r)
		pid := str(p["id"])
		if proofs[pid] != nil {
			return fail("duplicate_proofs", e, "conflict")
		}
		if num(p["from_ts"]) >= num(p["to_ts"]) || num(p["from_ts"]) < num(id["from_ts"]) || num(p["to_ts"]) > num(id["to_ts"]) {
			return fail("invalid_evidence", nil, "unavailable")
		}
		proofs[pid] = p
	}
	slotIDs := map[string]bool{}
	times := map[float64]bool{}
	slots := list(e["slots"])
	for _, v := range slots {
		s := obj(v)
		sid := str(s["slot_id"])
		ts, end := num(s["ts"]), num(s["ts_end"])
		if slotIDs[sid] || times[ts] {
			return fail("duplicate_slots", e, "conflict")
		}
		slotIDs[sid] = true
		times[ts] = true
		if ts < num(id["from_ts"]) || ts >= num(id["to_ts"]) || end > num(id["to_ts"]) || num(s["settled_at"]) < end || s["kind"] == "single_print" && end != ts || s["kind"] != "single_print" && end <= ts || sid != SlotID(id, s, gen) || s["row_ts"] != nil && s["row_ts"] != s["ts"] {
			return fail("invalid_evidence", nil, "unavailable")
		}
	}
	states := []SlotState{}
	positive := textList("verified_trade", "verified_no_trade")
	for _, v := range slots {
		s := obj(v)
		state := str(s["state"])
		if state == "before_capture" && (context["observation_epoch"] == nil || !c.sameRecord(context["observation_epoch"], obj(e["observation"]), "observation") || num(s["ts_end"])*1000 > 9007199254740991 || obj(e["observation"])["effective_start_ms"] == nil || num(s["ts_end"])*1000 > num(obj(e["observation"])["effective_start_ms"])) {
			state = "unverified"
		}
		if state == "known_closed" || state == "not_yet_expected" {
			known := false
			for _, r := range list(context["calendar_slots"]) {
				x := obj(r)
				if x["slot_id"] == s["slot_id"] && x["state"] == state {
					known = true
				}
			}
			if !known {
				state = "unverified"
			}
		}
		if has(positive, state) && num(s["settled_at"]) > num(e["as_of_ts"]) {
			state = "unverified"
		}
		if has(positive, state) {
			atomic := false
			for _, value := range list(context["atomic_slots"]) {
				x := obj(value)
				match := true
				for _, k := range []string{"slot_id", "ts", "ts_end", "kind", "settled_at"} {
					match = match && reflect.DeepEqual(x[k], s[k])
				}
				atomic = atomic || match
			}
			if !atomic {
				state = "unverified"
			}
		}
		if has(positive, state) {
			verified := false
			for _, vpid := range list(s["proof_ids"]) {
				pid := str(vpid)
				p := proofs[pid]
				var a Object
				for _, v := range list(context["authorities"]) {
					if obj(v)["id"] == pid {
						a = obj(v)
						break
					}
				}
				if p == nil || a == nil || !c.sameRecord(a["identity"], id, "identity") {
					continue
				}
				match := true
				for _, k := range []string{"kind", "from_ts", "to_ts", "source_generation", "source_id", "price_basis", "expires_at_ts"} {
					if _, exists := a[k]; !exists || !reflect.DeepEqual(a[k], p[k]) {
						match = false
					}
				}
				if !match || p["price_basis"] != id["price_basis"] || p["source_generation"] != gen["source"] || num(p["from_ts"]) > num(s["ts"]) || num(p["to_ts"]) < num(s["ts_end"]) || p["expires_at_ts"] != nil && num(p["expires_at_ts"]) <= num(e["as_of_ts"]) {
					continue
				}
				needed := "capture_intervals.v1"
				if p["kind"] == "provider_row" {
					needed = "provider_rows.v1"
				}
				if p["kind"] == "verified_no_trade" {
					needed = "no_trade_proof.v1"
				}
				if !has(list(e["capabilities"]), needed) || state == "verified_no_trade" && p["kind"] != "verified_no_trade" || state == "verified_trade" && p["kind"] == "verified_no_trade" {
					continue
				}
				payload, pok := a["payload_utf8"].(string)
				contract, cok := a["contract_utf8"].(string)
				if !pok || !cok || hash(payload) != p["payload_sha256"] || hash(contract) != p["contract_sha256"] || a["window_verified"] != true {
					continue
				}
				if state == "verified_trade" {
					r := rows[num(s["row_ts"])]
					if r == nil || s["row_ts"] == nil {
						continue
					}
					valid := true
					for _, k := range []string{"o", "h", "l", "c"} {
						n, ok := r[k].(float64)
						if !ok || math.IsNaN(n) || math.IsInf(n, 0) || n <= 0 {
							valid = false
						}
					}
					vol, ok := r["v"].(float64)
					if !ok || math.IsNaN(vol) || math.IsInf(vol, 0) || vol < 0 || num(r["h"]) < math.Max(num(r["o"]), math.Max(num(r["c"]), num(r["l"]))) || num(r["l"]) > math.Min(num(r["o"]), math.Min(num(r["c"]), num(r["h"]))) {
						valid = false
					}
					if !valid || !reflect.DeepEqual(a["rows"], []any{r}) {
						continue
					}
				}
				if state == "verified_no_trade" {
					for ts, row := range rows {
						if ts >= num(s["ts"]) && (ts < num(s["ts_end"]) || s["ts"] == s["ts_end"] && ts == num(s["ts"])) && num(row["v"]) > 0 && !math.IsInf(num(row["v"]), 0) {
							state = "conflict"
						}
					}
					if state == "conflict" {
						break
					}
				}
				verified = true
			}
			if !verified && state != "conflict" {
				state = "unverified"
			}
		}
		states = append(states, SlotState{SlotID: str(s["slot_id"]), State: state})
	}
	ordered := append([]any{}, slots...)
	sort.Slice(ordered, func(i, j int) bool { return num(obj(ordered[i])["ts"]) < num(obj(ordered[j])["ts"]) })
	next := num(id["from_ts"])
	var prefix any
	for _, v := range ordered {
		s := obj(v)
		state := ""
		for _, x := range states {
			if x.SlotID == s["slot_id"] {
				state = x.State
				break
			}
		}
		if num(s["ts"]) != next || !has(positive, state) {
			break
		}
		next = num(s["ts_end"])
		prefix = next
	}
	complete := e["status"] != "conflict" && len(slots) > 0 && next == num(id["to_ts"]) && e["truncated"] == false
	anyPositive := false
	conflict := e["status"] == "conflict"
	for _, x := range states {
		p := has(positive, x.State)
		complete = complete && p
		anyPositive = anyPositive || p
		conflict = conflict || x.State == "conflict"
	}
	status := "unavailable"
	var reason any = e["reason"]
	if reason == nil {
		reason = "evidence_not_available"
	}
	if conflict {
		status = "conflict"
		reason = "conflicting_evidence"
	} else if complete {
		status = "available"
		reason = nil
	} else if anyPositive {
		status = "partial"
	}
	return Result{Status: status, Reason: reason, Slots: states, WindowComplete: complete, Prefix: prefix, Evidence: e}
}

type ProducerResult struct {
	Error    any    `json:"error"`
	Evidence Object `json:"evidence"`
}

func (c *Codec) Unknown(input Object) ProducerResult {
	g := obj(input["generation"])
	for _, k := range []string{"response", "calendar", "slot_contract", "policy"} {
		if str(g[k]) == "" {
			return ProducerResult{Error: "generation_unavailable:" + k}
		}
	}
	reason := input["reason"]
	if reason == nil {
		reason = "evidence_not_available"
	}
	e := Object{"schema_version": float64(1), "capabilities": []any{}, "status": "unavailable", "reason": reason, "identity": input["identity"], "as_of_ts": input["as_of_ts"], "data_as_of_ts": nil, "fetched_at_ts": input["fetched_at_ts"], "fresh_until_ts": nil, "retry_after_ts": nil, "generation": g, "observation": nil, "fetch": input["fetch"], "slots": []any{}, "proofs": []any{}, "coverage": Object{"window_complete": false, "verified_prefix_end_ts": nil}, "truncated": false, "next_from_ts": nil}
	raw, _ := json.Marshal(e)
	r := c.Decode(raw, Object{"identity": e["identity"], "generation": g})
	if r.Evidence == nil {
		return ProducerResult{Error: "invalid_producer_context"}
	}
	return ProducerResult{Evidence: e}
}
