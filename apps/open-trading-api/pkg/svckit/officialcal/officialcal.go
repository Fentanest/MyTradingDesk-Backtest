// Package officialcal is the pure official-calendar replay engine shared by
// the gateway services. It contains only parsers, validation and decisions;
// callers supply every file read through ReplayOptions.Read.
package officialcal

// C2: native replay of the frozen C1 published-schedule contract. Admission is
// local to these consumers; a wire kind/state is never an authority token.

import (
	"bytes"
	"encoding/json"
	"fmt"
	"html"
	"math"
	"path/filepath"
	"reflect"
	"regexp"
	"sort"
	"strconv"
	"strings"
	"sync"
	"time"
	"unicode"
	"unicode/utf8"

	"github.com/fentanest/mytradingdesk/pkg/svckit/hashutil"
)

type Object = map[string]any

func AsObject(v any) Object { m, _ := v.(map[string]any); return m }
func AsArray(v any) []any   { a, _ := v.([]any); return a }
func AsString(v any) string { s, _ := v.(string); return s }

func CanonicalJSON(v any) []byte {
	var b bytes.Buffer
	e := json.NewEncoder(&b)
	e.SetEscapeHTML(false)
	_ = e.Encode(v)
	return bytes.ReplaceAll(bytes.ReplaceAll(b.Bytes(), []byte(`\u2028`), []byte("\u2028")), []byte(`\u2029`), []byte("\u2029"))
}

func CanonicalHash(v any) string { return hashutil.SHA256Hex(CanonicalJSON(v)) }

func CloneObject(v any) Object {
	if m, ok := v.(map[string]any); ok {
		if c, ok := plainCopy(m); ok {
			cm, _ := c.(map[string]any)
			return cm
		}
	}
	var m Object
	_ = json.Unmarshal(CanonicalJSON(v), &m)
	return m
}

// WireEqual compares wire (JSON) equality. Exact deep equality implies equal
// JSON, so it only short-circuits the equal case; every unequal or unusual
// value (NaN, invalid UTF-8, unexported-field differences) still goes through
// the JSON comparison, so nothing that compared unequal or equal before changes.
func WireEqual(a, b any) bool {
	if reflect.DeepEqual(a, b) {
		return true
	}
	return bytes.Equal(CanonicalJSON(a), CanonicalJSON(b))
}

// plainCopy deep-copies values built only from the plain JSON types with the
// same result as an encode/decode round trip. ok is false for any other type,
// NaN/Inf or invalid UTF-8, and the caller then uses the JSON path.
func plainCopy(v any) (any, bool) {
	switch x := v.(type) {
	case nil, bool:
		return x, true
	case string:
		return x, utf8.ValidString(x)
	case float64:
		return x, !math.IsNaN(x) && !math.IsInf(x, 0)
	case map[string]any:
		if x == nil {
			return nil, true
		}
		out := make(map[string]any, len(x))
		for k, e := range x {
			if !utf8.ValidString(k) {
				return nil, false
			}
			c, ok := plainCopy(e)
			if !ok {
				return nil, false
			}
			out[k] = c
		}
		return out, true
	case []any:
		if x == nil {
			return nil, true
		}
		out := make([]any, len(x))
		for i, e := range x {
			c, ok := plainCopy(e)
			if !ok {
				return nil, false
			}
			out[i] = c
		}
		return out, true
	}
	return nil, false
}

func MatchAll(s, p string) [][]string { return compiledRegexp(p).FindAllStringSubmatch(s, -1) }

// regexps caches compiled patterns by source text. Patterns are literals or
// year-suffixed literals, so the set is small and fixed.
var regexps sync.Map

func compiledRegexp(p string) *regexp.Regexp {
	if v, ok := regexps.Load(p); ok {
		return v.(*regexp.Regexp)
	}
	v, _ := regexps.LoadOrStore(p, regexp.MustCompile(p))
	return v.(*regexp.Regexp)
}

// Semantic is a pure function of (raw, parser). Successful results are
// memoized under sha256(raw)+parser: any changed byte changes the key, so a
// tampered body is a miss and is fully re-parsed and re-validated. Errors are
// never cached, and callers get a private copy.
const semanticCacheMax = 128

var (
	semanticMu    sync.Mutex
	semanticCache = map[string][]byte{}
)

func Semantic(raw []byte, parser string) ([]byte, error) {
	key := hashutil.SHA256Hex(raw) + "\x00" + parser
	semanticMu.Lock()
	hit, ok := semanticCache[key]
	semanticMu.Unlock()
	if ok {
		return append([]byte(nil), hit...), nil
	}
	out, err := ParseSemantic(raw, parser)
	if err != nil {
		return out, err
	}
	semanticMu.Lock()
	if len(semanticCache) >= semanticCacheMax {
		semanticCache = map[string][]byte{}
	}
	semanticCache[key] = append([]byte(nil), out...)
	semanticMu.Unlock()
	return out, nil
}

// Package-level constants: the public path strips the same markup/entities on
// every replay, and compiling per call is pure overhead.
var (
	htmlRef = regexp.MustCompile(`&(#[0-9]+;?|#[xX][0-9a-fA-F]+;?|[^\t\n\f <&#;]{1,32};?)`)
)

// StripTags replaces every `<[^>]*>` match with one space, exactly as the
// regexp did: a '<' pairs with the next '>' (any '<' in between is part of
// the match) and a '<' with no later '>' stays literal. A byte scan avoids the
// regexp NFA, which dominated the calendar replay on large official pages.
func StripTags(s string) string {
	var b strings.Builder
	b.Grow(len(s))
	for {
		i := strings.IndexByte(s, '<')
		if i < 0 {
			break
		}
		j := strings.IndexByte(s[i+1:], '>')
		if j < 0 {
			break
		}
		b.WriteString(s[:i])
		b.WriteByte(' ')
		s = s[i+1+j+1:]
	}
	b.WriteString(s)
	return b.String()
}

func PlainText(s string) string {
	stripped := StripTags(s)
	decoded := htmlRef.ReplaceAllStringFunc(stripped, func(ref string) string {
		if strings.HasPrefix(ref, "&#") {
			number := strings.TrimSuffix(ref[2:], ";")
			base := 10
			if strings.HasPrefix(number, "x") || strings.HasPrefix(number, "X") {
				number = number[1:]
				base = 16
			}
			n, err := strconv.ParseUint(number, base, 32)
			if err != nil || n > 0x10ffff {
				return "�"
			}
			if n >= 1 && n <= 8 || n == 11 || n >= 14 && n <= 31 || n == 127 || n >= 0xfdd0 && n <= 0xfdef || n&0xffff >= 0xfffe {
				return ""
			}
		}
		return html.UnescapeString(ref)
	})
	return strings.Join(strings.FieldsFunc(decoded, func(r rune) bool { return unicode.IsSpace(r) || r >= 0x1c && r <= 0x1f }), " ")
}

func ParseDate(s string) (time.Time, error) {
	d, e := time.Parse("20060102", s)
	if e != nil || d.Format("20060102") != s {
		return d, fmt.Errorf("official date invalid")
	}
	return d, nil
}

func DateRange(start, end string) []string {
	d, e := ParseDate(start)
	z, f := ParseDate(end)
	if e != nil || f != nil || d.After(z) {
		return nil
	}
	out := []string{}
	for !d.After(z) {
		out = append(out, d.Format("20060102"))
		d = d.AddDate(0, 0, 1)
	}
	return out
}

func ParseKRXAnnual(raw []byte, year string) ([]string, error) {
	var doc Object
	if !utf8.Valid(raw) || json.Unmarshal(raw, &doc) != nil {
		return nil, fmt.Errorf("KRX annual JSON")
	}
	rows := AsArray(doc["block1"])
	days := map[string]bool{}
	ends := 0
	if len(rows) == 0 || len(rows) > 100 {
		return nil, fmt.Errorf("KRX annual rows")
	}
	for _, v := range rows {
		r := AsObject(v)
		ds := AsString(r["calnd_dd"])
		d, e := time.Parse("2006-01-02", ds)
		day := d.Format("20060102")
		w := int(d.Weekday())
		name, ok := r["holdy_nm"].(string)
		if e != nil || d.Format("2006-01-02") != ds || !strings.HasPrefix(day, year) || w == 0 || w == 6 || days[day] || r["calnd_dd_dy"] != ds || r["dy_tp_cd"] != []string{"SUN", "MON", "TUE", "WED", "THU", "FRI", "SAT"}[w] || !ok || strings.TrimSpace(name) == "" {
			return nil, fmt.Errorf("KRX annual row identity")
		}
		days[day] = true
		if name == "연말휴장일" {
			ends++
		}
	}
	jan, _ := ParseDate(year + "0101")
	if ends != 1 || jan.Weekday() != 0 && jan.Weekday() != 6 && !days[year+"0101"] {
		return nil, fmt.Errorf("KRX annual incomplete")
	}
	out := []string{}
	for d := range days {
		out = append(out, d)
	}
	sort.Strings(out)
	return out, nil
}

func ParseKASI(raw []byte, year string, publication bool) (Object, error) {
	s := string(raw)
	if len(MatchAll(s, `name="search_year"[^>]*value="`+year+`"`)) == 0 {
		return nil, fmt.Errorf("KASI year")
	}
	if publication {
		if !strings.Contains(s, year+"년 월력요항") || len(MatchAll(s, `https://(?:www\.)?gwanbo.go.kr/`)) == 0 {
			return nil, fmt.Errorf("KASI unpublished")
		}
		return Object{"year": year, "published": true}, nil
	}
	tables := []string{}
	for _, m := range MatchAll(s, `(?s)<table\b.*?</table>`) {
		if strings.Contains(m[0], "대체공휴일") && strings.Contains(m[0], "기독탄신일") {
			tables = append(tables, m[0])
		}
	}
	if len(tables) != 1 {
		return nil, fmt.Errorf("KASI table")
	}
	days := map[string]bool{}
	for _, m := range MatchAll(tables[0], `(?s)<td[^>]*>(.*?)</td>`) {
		cell := PlainText(m[1])
		if len(MatchAll(cell, `^\*\s*\d+월`)) > 0 {
			if !strings.Contains(PlainText(s), "국경일이지만 공휴일 아님") {
				return nil, fmt.Errorf("KASI marker")
			}
			continue
		}
		values := []string{}
		for _, p := range MatchAll(cell, `(\d+)월\s*(\d+)일`) {
			month, _ := strconv.Atoi(p[1])
			day, _ := strconv.Atoi(p[2])
			ds := fmt.Sprintf("%s%02d%02d", year, month, day)
			if _, e := ParseDate(ds); e != nil {
				return nil, e
			}
			values = append(values, ds)
		}
		if strings.Contains(cell, "~") && len(values) == 2 {
			if values[0] > values[1] {
				return nil, fmt.Errorf("KASI range")
			}
			values = DateRange(values[0], values[1])
		}
		for _, d := range values {
			days[d] = true
		}
	}
	if !days[year+"0101"] || !days[year+"1225"] || len(days) < 15 || len(days) > 40 {
		return nil, fmt.Errorf("KASI incomplete")
	}
	out := []string{}
	for d := range days {
		out = append(out, d)
	}
	sort.Strings(out)
	return Object{"year": year, "holidays": out}, nil
}

func ParseSemantic(raw []byte, parser string) ([]byte, error) {
	s := string(raw)
	if strings.HasPrefix(parser, "kasi_") {
		p := strings.Split(parser, ":")
		if len(p) != 2 {
			return nil, fmt.Errorf("KASI parser")
		}
		v, e := ParseKASI(raw, p[1], p[0] == "kasi_publication")
		return CanonicalJSON(v), e
	}
	if parser == "html" || parser == "krx_rule" {
		if parser == "krx_rule" && (!strings.Contains(s, `<p class="title">`) || !strings.Contains(s, "layerViewW")) {
			return nil, fmt.Errorf("KRX law")
		}
		return []byte(PlainText(s)), nil
	}
	if parser == "nxt_notice" {
		t := MatchAll(s, `(?s)<h2 class="tit[^>]*>(.*?)</h2>`)
		b := MatchAll(s, `(?s)<div class="board-bx" id="conDiv">(.*?)<!-- E : 관리자`)
		if len(t) == 0 || len(b) == 0 {
			return nil, fmt.Errorf("NXT body")
		}
		imgs := []string{}
		att := [][]string{}
		for _, m := range MatchAll(b[0][1], `<img[^>]*src="([^"]+)"`) {
			imgs = append(imgs, m[1])
		}
		for _, m := range MatchAll(s, `gfn_fileDown\('([^']+)','([^']+)'`) {
			att = append(att, []string{m[1], m[2]})
		}
		return CanonicalJSON(Object{"title": PlainText(t[0][1]), "text": PlainText(b[0][1]), "images": imgs, "attachments": att}), nil
	}
	if parser == "nxt_list" {
		t := MatchAll(s, `총\s*<strong>(\d+)</strong>건`)
		ids := []string{}
		seen := map[string]bool{}
		for _, m := range MatchAll(s, `data-nttNo="(\d+)"`) {
			if seen[m[1]] {
				return nil, fmt.Errorf("NXT list duplicate")
			}
			seen[m[1]] = true
			ids = append(ids, m[1])
		}
		if len(t) == 0 || len(ids) == 0 {
			return nil, fmt.Errorf("NXT list")
		}
		n, _ := strconv.Atoi(t[0][1])
		titles := map[string]string{}
		for _, m := range MatchAll(s, `(?s)<a\b[^>]*data-nttNo="(\d+)"[^>]*>(.*?)</a>`) {
			title := MatchAll(m[2], `(?s)<strong[^>]*class="tit"[^>]*>(.*?)</strong>`)
			if len(title) == 0 {
				return nil, fmt.Errorf("NXT list title")
			}
			titles[m[1]] = PlainText(title[0][1])
		}
		return CanonicalJSON(Object{"total": n, "ids": ids, "titles": titles}), nil
	}
	return raw, nil
}

func Scopes(c Object, id string) []any {
	out := []any{}
	venues := AsObject(c["venues"])
	for _, venue := range []string{"krx", "nxt"} {
		v := AsObject(venues[venue])
		years := []string{}
		for y := range AsObject(v["annual"]) {
			years = append(years, y)
		}
		sort.Strings(years)
		for _, y := range years {
			if Contains(AsObject(AsObject(v["annual"])[y])["sources"], id) {
				out = append(out, Object{"start": y + "0101", "end": y + "1231", "axis": "date"})
			}
		}
		for _, g := range []struct{ group, key, axis string }{{"rules", "date_sources", "date"}, {"schedules", "sources", "schedule"}} {
			for _, r := range AsArray(v[g.group]) {
				r := AsObject(r)
				if Contains(r[g.key], id) {
					out = append(out, Object{"start": r["start"], "end": r["end"], "axis": g.axis})
				}
			}
		}
		for _, n := range AsArray(v["notices"]) {
			n := AsObject(n)
			if Contains(n["sources"], id) {
				out = append(out, Object{"start": n["date"], "end": n["date"], "axis": "date"})
			}
		}
	}
	return out
}

func Contains(a any, s string) bool {
	for _, v := range AsArray(a) {
		if v == s {
			return true
		}
	}
	return false
}

func Affects(f Object, venue, day, axis string) bool {
	if f["kind"] != "semantic" || f["venue"] != venue {
		return false
	}
	scopes, exists := f["scopes"]
	if !exists {
		scopes = []any{f}
	}
	for _, v := range AsArray(scopes) {
		s := AsObject(v)
		if s["axis"] == axis && AsString(s["start"]) <= day && day <= AsString(s["end"]) {
			return true
		}
	}
	return false
}

func DeriveEntry(day, venue string, c, sources, failures Object, holidays map[string][]string) Object {
	v := AsObject(AsObject(c["venues"])[venue])
	row := Object{"venue": venue, "date": day, "state": "unverified", "windows": []any{}, "reason": "outside_evidence", "proof": nil}
	unknown := func(reason string) Object { row["reason"] = reason; return row }
	for _, f := range failures {
		if Affects(AsObject(f), venue, day, "date") {
			return unknown("source_review_pending")
		}
	}
	if venue == "nxt" && day < AsString(v["launch"]) {
		return unknown("not_launched")
	}
	year := day[:4]
	annual := AsObject(AsObject(v["annual"])[year])
	var rule Object
	for _, r := range AsArray(v["rules"]) {
		r := AsObject(r)
		if AsString(r["start"]) <= day && day <= AsString(r["end"]) {
			rule = r
			break
		}
	}
	notices := []Object{}
	for _, n := range AsArray(v["notices"]) {
		n := AsObject(n)
		if n["date"] == day {
			notices = append(notices, n)
		}
	}
	deps := []any{}
	state, kind := "unverified", "official_schedule_v1"
	windows := any([]any{})
	d, _ := ParseDate(day)
	if annual != nil {
		deps = append(deps, AsArray(annual["sources"])...)
		if venue == "krx" {
			listed := false
			for _, h := range holidays[year] {
				listed = listed || h == day
			}
			if listed {
				state, kind = "confirmed_closed", "official_explicit_v1"
			} else if rule != nil {
				deps = append(deps, AsArray(rule["date_sources"])...)
				state = "rule_projected_open"
				if d.Weekday() == 0 || d.Weekday() == 6 {
					state = "rule_projected_closed"
				}
			}
		} else if rule != nil {
			deps = append(deps, AsArray(rule["date_sources"])...)
			end, _ := ParseDate(year + "1231")
			for {
				ds := end.Format("20060102")
				closed := Contains(annual["holidays"], ds)
				for _, n := range AsArray(v["notices"]) {
					n := AsObject(n)
					closed = closed || n["date"] == ds && strings.HasSuffix(AsString(n["state"]), "closed")
				}
				if end.Weekday() != 0 && end.Weekday() != 6 && !closed {
					break
				}
				if ds == year+"1231" && end.Weekday() != 0 && end.Weekday() != 6 && !Contains(annual["holidays"], ds) {
					break
				}
				end = end.AddDate(0, 0, -1)
			}
			yearEnd := end.Format("20060102")
			if day == yearEnd && day[4:] != "1231" {
				for _, n := range AsArray(v["notices"]) {
					n := AsObject(n)
					if yearEnd < AsString(n["date"]) && AsString(n["date"]) <= year+"1231" {
						deps = append(deps, AsArray(n["sources"])...)
					}
				}
			}
			state = "rule_projected_open"
			if Contains(annual["holidays"], day) || d.Weekday() == 0 || d.Weekday() == 6 || rule["labor_day"] == true && day[4:] == "0501" || day == yearEnd {
				state = "rule_projected_closed"
			}
		}
	}
	if len(notices) > 0 {
		for _, n := range notices {
			deps = append(deps, AsArray(n["sources"])...)
			if !WireEqual(n["windows"], notices[0]["windows"]) || n["state"] != notices[0]["state"] {
				return unknown("official_conflict")
			}
		}
		if strings.HasSuffix(state, "closed") && notices[0]["state"] == "confirmed_open" {
			return unknown("official_conflict")
		}
		state = AsString(notices[0]["state"])
		windows = notices[0]["windows"]
		kind = "official_explicit_v1"
	}
	if state == "unverified" {
		return row
	}
	if kind == "official_schedule_v1" && strings.HasSuffix(state, "open") {
		for _, r := range AsArray(v["schedules"]) {
			r := AsObject(r)
			if AsString(r["start"]) <= day && day <= AsString(r["end"]) {
				deps = append(deps, AsArray(r["sources"])...)
				windows = r["windows"]
				break
			}
		}
	}
	reason := "published_schedule"
	for _, b := range AsArray(c["review_pending"]) {
		b := AsObject(b)
		if b["venue"] == venue && AsString(b["start"]) <= day && day <= AsString(b["end"]) {
			if b["axis"] == "date" {
				return unknown(AsString(b["reason"]))
			}
			if strings.HasSuffix(state, "open") {
				windows = []any{}
				reason = AsString(b["reason"])
			}
		}
	}
	bad := map[string]bool{}
	for id, f := range failures {
		if Affects(AsObject(f), venue, day, "schedule") {
			bad[id] = true
		}
	}
	if len(bad) > 0 && strings.HasSuffix(state, "open") {
		windows = []any{}
		reason = "schedule_source_review_pending"
	} else {
		bad = map[string]bool{}
	}
	set := map[string]bool{}
	for _, id := range deps {
		s := AsString(id)
		if !bad[s] {
			set[s] = true
		}
	}
	ids := []string{}
	verified := ""
	for id := range set {
		source := AsObject(sources[id])
		if source == nil {
			return unknown("source_missing")
		}
		ids = append(ids, id)
		at := AsString(source["verified_at"])
		if verified == "" || at < verified {
			verified = at
		}
	}
	sort.Strings(ids)
	var edition any
	if rule != nil {
		edition = rule["id"]
	}
	proof := Object{"kind": kind, "evidence_scope": "published_schedule", "venue": venue, "date": day, "year": year, "source_ids": ids, "last_verified_at": verified, "rule_edition": edition, "schedule_revision": CanonicalHash(windows)}
	row["state"], row["windows"], row["reason"], row["proof"] = state, windows, reason, proof
	proof["proof_sha256"] = CanonicalHash(row)
	return row
}

func Coverage(entries []any) Object {
	out := Object{}
	for _, venue := range []string{"krx", "nxt"} {
		axes := Object{}
		for _, axis := range []string{"date", "schedule"} {
			ranges := []any{}
			for _, v := range entries {
				r := AsObject(v)
				if r["venue"] != venue || r["state"] == "unverified" || axis == "schedule" && len(AsArray(r["windows"])) == 0 && !strings.HasSuffix(AsString(r["state"]), "closed") {
					continue
				}
				day := AsString(r["date"])
				if len(ranges) > 0 {
					last := AsObject(ranges[len(ranges)-1])
					d, _ := ParseDate(AsString(last["end"]))
					if d.AddDate(0, 0, 1).Format("20060102") == day {
						last["end"] = day
						continue
					}
				}
				ranges = append(ranges, Object{"start": day, "end": day})
			}
			axes[axis] = ranges
		}
		out[venue] = axes
	}
	return out
}

const (
	DefaultScheduleProofKind = "official_schedule_v1"
	PublishedScheduleSource  = "official:published_schedule"
)

type LedgerResolution struct {
	State      string
	Source     string
	ProofKind  string
	ProofID    string
	Entry      Object
	Generation string
	Health     Object
	Verified   bool
}

type Calendar struct {
	Doc           Object
	Entries       map[[2]string]Object
	Status        Object
	LocalFailures Object
}

func (c *Calendar) ResolveLedger(venue, day string, now time.Time, unverifiedState string) LedgerResolution {
	entry := c.Entries[[2]string{venue, day}]
	health := c.Decision(venue, day, now)
	result := LedgerResolution{
		State:      unverifiedState,
		Source:     PublishedScheduleSource,
		ProofKind:  DefaultScheduleProofKind,
		Entry:      entry,
		Generation: AsString(c.Doc["generation_sha256"]),
		Health:     health,
	}
	if health["date_admissible"] != true {
		return result
	}
	proof := AsObject(entry["proof"])
	result.State = AsString(entry["state"])
	result.ProofKind = AsString(proof["kind"])
	result.ProofID = AsString(proof["proof_sha256"])
	result.Verified = true
	return result
}

func (c *Calendar) Decision(venue, day string, now time.Time) Object {
	failures := Object{}
	for id, f := range c.LocalFailures {
		if AsObject(f)["venue"] == venue {
			failures[id] = f
		}
	}
	for id, f := range AsObject(c.Doc["failures"]) {
		if AsObject(f)["venue"] == venue {
			failures[id] = f
		}
	}
	if c.Status["generation_sha256"] == c.Doc["generation_sha256"] {
		for id, f := range AsObject(c.Status["sources"]) {
			if AsObject(f)["venue"] == venue && AsObject(f)["state"] != "verified" {
				failures[id] = f
			}
		}
	}
	r := c.Entries[[2]string{venue, day}]
	reason := "outside_evidence"
	if r != nil {
		reason = AsString(r["reason"])
	}
	result := Object{"as_of": nil, "age_seconds": nil, "stale": false, "degraded": len(failures) > 0, "failures": failures, "date_admissible": false, "schedule_admissible": false, "reason": reason}
	p := AsObject(r["proof"])
	if p == nil {
		return result
	}
	at, e := time.Parse(time.RFC3339Nano, AsString(p["last_verified_at"]))
	if e != nil {
		result["reason"] = "verification_time_invalid"
		return result
	}
	age := int64(now.Sub(at).Seconds())
	result["as_of"], result["age_seconds"], result["stale"], result["degraded"] = p["last_verified_at"], age, age > 86400, len(failures) > 0 || age > 86400
	if now.Before(at) {
		result["reason"] = "verification_in_future"
		return result
	}
	result["date_admissible"] = true
	result["schedule_admissible"] = len(AsArray(r["windows"])) > 0 || strings.HasSuffix(AsString(r["state"]), "closed")
	return result
}

func (c *Calendar) Coverage() Object {
	rows := []any{}
	keys := [][2]string{}
	for k := range c.Entries {
		keys = append(keys, k)
	}
	sort.Slice(keys, func(i, j int) bool { return keys[i][0]+keys[i][1] < keys[j][0]+keys[j][1] })
	for _, k := range keys {
		rows = append(rows, c.Entries[k])
	}
	return Coverage(rows)
}

type ReplayOptions struct {
	MaxDocumentBytes int
	OfficialDocPath  string
	RawDirPath       string
	StatusPath       string
	ContractDir      string
	Read             func(string) ([]byte, error)
}

func Replay(opts ReplayOptions) (*Calendar, error) {
	if opts.Read == nil {
		return nil, fmt.Errorf("official read callback missing")
	}
	maxBytes := opts.MaxDocumentBytes
	if maxBytes <= 0 {
		maxBytes = 53149560
	}
	read := opts.Read
	raw, e := read(opts.OfficialDocPath)
	if e != nil {
		return nil, e
	}
	var doc Object
	if len(raw) > maxBytes || json.Unmarshal(raw, &doc) != nil {
		return nil, fmt.Errorf("official generation JSON")
	}
	identity := doc["generation_sha256"]
	delete(doc, "generation_sha256")
	if len(doc) != 14 || identity != CanonicalHash(doc) || doc["schema_version"] != float64(1) || doc["timezone"] != "Asia/Seoul" {
		return nil, fmt.Errorf("official generation identity")
	}
	for _, key := range []string{"catalog", "catalog_sha256", "contract_sha256", "coverage", "entries", "failures", "generated_at", "producer_revision", "review_pending", "schedule_contract_sha256", "schema_sha256", "schema_version", "sources", "timezone"} {
		if _, ok := doc[key]; !ok {
			return nil, fmt.Errorf("official envelope field missing: %s", key)
		}
	}
	if AsObject(doc["failures"]) == nil || AsObject(doc["sources"]) == nil {
		return nil, fmt.Errorf("official source/failure map")
	}
	doc["generation_sha256"] = identity
	dir := opts.ContractDir
	for field, file := range map[string]string{"contract_sha256": "candle-slot-contract.json", "schedule_contract_sha256": "domestic-session-contract.json", "schema_sha256": "official-calendar-v1.schema.json"} {
		raw, e := read(filepath.Join(dir, file))
		if e != nil || doc[field] != hashutil.SHA256Hex(raw) {
			return nil, fmt.Errorf("official contract %s", field)
		}
	}
	readJSON := func(name string) (Object, error) {
		raw, e := read(filepath.Join(dir, "fixtures/official-calendar", name))
		var v Object
		if e != nil {
			return nil, e
		}
		e = json.Unmarshal(raw, &v)
		return v, e
	}
	approved, e := readJSON("catalog.json")
	if e != nil {
		return nil, e
	}
	catalog := AsObject(doc["catalog"])
	known := CloneObject(catalog)
	if known == nil {
		return nil, fmt.Errorf("official catalog missing")
	}
	for _, v := range []string{"krx", "nxt"} {
		kv := AsObject(AsObject(known["venues"])[v])
		if kv == nil {
			return nil, fmt.Errorf("official venue missing")
		}
		kv["annual"] = AsObject(AsObject(approved["venues"])[v])["annual"]
	}
	if !WireEqual(known, approved) || doc["catalog_sha256"] != CanonicalHash(catalog) || !WireEqual(doc["review_pending"], catalog["review_pending"]) {
		return nil, fmt.Errorf("unreviewed official catalog")
	}
	manifest, e := readJSON("source-manifest.json")
	if e != nil {
		return nil, e
	}
	specs := Object{}
	for _, s := range AsArray(manifest["assets"]) {
		s := AsObject(s)
		specs[AsString(s["id"])] = s
	}
	sources := AsObject(doc["sources"])
	failures := CloneObject(doc["failures"])
	localFailures := Object{}
	holidays := map[string][]string{}
	raws := map[string][]byte{}
	for id, v := range sources {
		s := AsObject(v)
		if s["id"] != id {
			return nil, fmt.Errorf("official source key")
		}
		quarantine := AsObject(failures[id])["reason"] == "raw_integrity"
		scope := AsObject(s["scope"])
		if quarantine {
			f := AsObject(failures[id])
			start, end := AsString(scope["start"]), AsString(scope["end"])
			if start == "" {
				start = "20250101"
			}
			if end == "" {
				end = "99991231"
			}
			axis := "date"
			if scope["kind"] == "time_rule" {
				axis = "schedule"
			}
			if f["kind"] != "semantic" || f["venue"] != scope["venue"] || f["start"] != start || f["end"] != end || f["axis"] != axis || !WireEqual(f["scopes"], Scopes(catalog, id)) {
				return nil, fmt.Errorf("official quarantine scope")
			}
		}
		if strings.HasPrefix(id, "krx-annual-") {
			y := strings.TrimPrefix(id, "krx-annual-")
			if len(MatchAll(y, `^20\d{2}$`)) != 1 {
				return nil, fmt.Errorf("official year")
			}
			url := "https://open.krx.co.kr/contents/OPN/99/OPN99000001.jspx"
			req := Object{"method": "POST", "url": url, "body": Object{"search_bas_yy": y, "gridTp": "KRX", "pagePath": "/contents/MKD/01/0110/01100305/MKD01100305.jsp"}}
			if s["url"] != url || s["parser"] != "bytes" || !WireEqual(s["request"], req) || !WireEqual(scope, Object{"venue": "krx", "start": y + "0101", "end": y + "1231"}) {
				return nil, fmt.Errorf("KRX source binding")
			}
		} else if strings.HasPrefix(id, "kasi-annual-") || strings.HasPrefix(id, "kasi-publication-") {
			y := id[len(id)-4:]
			if len(MatchAll(y, `^20\d{2}$`)) != 1 {
				return nil, fmt.Errorf("KASI year")
			}
			page, parser := "calendarData", "kasi_annual:"
			if strings.Contains(id, "publication") {
				page, parser = "almanac", "kasi_publication:"
			}
			url := "https://astro.kasi.re.kr/kor/life/post/" + page + "?search_year=" + y
			if s["url"] != url || s["parser"] != parser+y || !WireEqual(s["request"], Object{"method": "GET", "url": url, "body": Object{}}) || !WireEqual(scope, Object{"venue": "nxt", "start": y + "0101", "end": y + "1231"}) {
				return nil, fmt.Errorf("KASI source binding")
			}
		} else {
			spec := AsObject(specs[id])
			if spec == nil {
				return nil, fmt.Errorf("unreviewed official source")
			}
			for _, key := range []string{"request", "scope", "parser", "semantic_sha256"} {
				if !WireEqual(s[key], spec[key]) {
					return nil, fmt.Errorf("official source %s: %s", key, id)
				}
			}
		}
		if quarantine {
			continue
		}
		h := AsString(s["raw_sha256"])
		if len(MatchAll(h, `^[0-9a-f]{64}$`)) != 1 {
			return nil, fmt.Errorf("official raw identity")
		}
		raw, e := read(filepath.Join(opts.RawDirPath, h+".json"))
		if e != nil || hashutil.SHA256Hex(raw) != h {
			start, end := AsString(scope["start"]), AsString(scope["end"])
			if start == "" {
				start = "20250101"
			}
			if end == "" {
				end = "99991231"
			}
			axis := "date"
			if scope["kind"] == "time_rule" {
				axis = "schedule"
			}
			f := Object{"kind": "semantic", "venue": scope["venue"], "start": start, "end": end, "axis": axis, "scopes": Scopes(catalog, id), "reason": "raw_integrity"}
			failures[id] = f
			localFailures[id] = f
			continue
		}
		sem, e := Semantic(raw, AsString(s["parser"]))
		if e != nil || hashutil.SHA256Hex(sem) != s["semantic_sha256"] || CanonicalHash(s["request"]) != s["request_sha256"] {
			return nil, fmt.Errorf("official semantic/request: %s", id)
		}
		raws[id] = raw
		if strings.HasPrefix(id, "krx-annual-") {
			y := strings.TrimPrefix(id, "krx-annual-")
			holidays[y], e = ParseKRXAnnual(raw, y)
			if e != nil {
				return nil, e
			}
		}
	}
	for y, a := range AsObject(AsObject(AsObject(catalog["venues"])["krx"])["annual"]) {
		if !WireEqual(a, Object{"sources": []string{"krx-annual-" + y}}) {
			return nil, fmt.Errorf("KRX annual binding")
		}
	}
	for y, a := range AsObject(AsObject(AsObject(catalog["venues"])["nxt"])["annual"]) {
		a := AsObject(a)
		ids := []string{"kasi-annual-" + y, "kasi-publication-" + y}
		if y < "2026" {
			ids = append(ids, "law2023-body.html")
		} else if y == "2026" {
			ids = append(ids, "law2023-body.html", "law-body.html")
		} else {
			ids = append(ids, "law-body.html")
		}
		if !WireEqual(a["sources"], ids) {
			return nil, fmt.Errorf("NXT annual binding")
		}
		for i, id := range ids[:2] {
			if AsObject(failures[id])["reason"] == "raw_integrity" {
				continue
			}
			parsed, e := ParseKASI(raws[id], y, i == 1)
			if e != nil || i == 0 && !WireEqual(a["holidays"], parsed["holidays"]) {
				return nil, fmt.Errorf("NXT annual extraction")
			}
		}
	}
	entries := []any{}
	index := map[[2]string]Object{}
	for _, venue := range []string{"krx", "nxt"} {
		years := []string{}
		for y := range AsObject(AsObject(AsObject(catalog["venues"])[venue])["annual"]) {
			if len(MatchAll(y, `^20\d{2}$`)) != 1 {
				return nil, fmt.Errorf("official annual year")
			}
			years = append(years, y)
		}
		sort.Strings(years)
		for _, y := range years {
			for _, d := range DateRange(y+"0101", y+"1231") {
				r := DeriveEntry(d, venue, catalog, sources, failures, holidays)
				entries = append(entries, r)
				index[[2]string{venue, d}] = r
			}
		}
	}
	published := AsArray(doc["entries"])
	if len(entries) != len(published) || !WireEqual(Coverage(published), doc["coverage"]) {
		return nil, fmt.Errorf("official entry/coverage mismatch")
	}
	for i, v := range entries {
		r := AsObject(v)
		old := AsObject(published[i])
		affected := false
		for _, f := range localFailures {
			affected = affected || Affects(AsObject(f), AsString(r["venue"]), AsString(r["date"]), "date") || Affects(AsObject(f), AsString(r["venue"]), AsString(r["date"]), "schedule")
		}
		if r["venue"] != old["venue"] || r["date"] != old["date"] || !affected && !WireEqual(r, old) {
			return nil, fmt.Errorf("official entry mismatch %s/%s", AsString(r["venue"]), AsString(r["date"]))
		}
	}
	status := Object{}
	if opts.StatusPath != "" {
		if raw, e := read(opts.StatusPath); e == nil {
			_ = json.Unmarshal(raw, &status)
		}
	}
	return &Calendar{Doc: doc, Entries: index, Status: status, LocalFailures: localFailures}, nil
}
