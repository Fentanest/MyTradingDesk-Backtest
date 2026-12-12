package handlers

// C2: native replay of the frozen C1 published-schedule contract. Admission is
// local to these consumers; a wire kind/state is never an authority token.
import (
	"bytes"
	"encoding/json"
	"fmt"
	"html"
	"os"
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
)

type officialObject = map[string]any

func oo(v any) officialObject { m, _ := v.(map[string]any); return m }
func oa(v any) []any          { a, _ := v.([]any); return a }
func osText(v any) string     { s, _ := v.(string); return s }
func oj(v any) []byte {
	var b bytes.Buffer
	e := json.NewEncoder(&b)
	e.SetEscapeHTML(false)
	_ = e.Encode(v)
	return bytes.ReplaceAll(bytes.ReplaceAll(b.Bytes(), []byte(`\u2028`), []byte("\u2028")), []byte(`\u2029`), []byte("\u2029"))
}
func oh(v any) string           { return calendarHash(oj(v)) }
func oc(v any) officialObject   { var m officialObject; _ = json.Unmarshal(oj(v), &m); return m }
func oe(a, b any) bool          { return bytes.Equal(oj(a), oj(b)) }
func om(s, p string) [][]string { return regexp.MustCompile(p).FindAllStringSubmatch(s, -1) }
func plainOfficial(s string) string {
	stripped := regexp.MustCompile(`<[^>]*>`).ReplaceAllString(s, " ")
	decoded := regexp.MustCompile(`&(#[0-9]+;?|#[xX][0-9a-fA-F]+;?|[^\t\n\f <&#;]{1,32};?)`).ReplaceAllStringFunc(stripped, func(ref string) string {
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

func officialDate(s string) (time.Time, error) {
	d, e := time.Parse("20060102", s)
	if e != nil || d.Format("20060102") != s {
		return d, fmt.Errorf("official date invalid")
	}
	return d, nil
}
func officialDays(start, end string) []string {
	d, e := officialDate(start)
	z, f := officialDate(end)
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
func officialKRX(raw []byte, year string) ([]string, error) {
	var doc officialObject
	if !utf8.Valid(raw) || json.Unmarshal(raw, &doc) != nil {
		return nil, fmt.Errorf("KRX annual JSON")
	}
	rows := oa(doc["block1"])
	days := map[string]bool{}
	ends := 0
	if len(rows) == 0 || len(rows) > 100 {
		return nil, fmt.Errorf("KRX annual rows")
	}
	for _, v := range rows {
		r := oo(v)
		ds := osText(r["calnd_dd"])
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
	jan, _ := officialDate(year + "0101")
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
func officialKASI(raw []byte, year string, publication bool) (officialObject, error) {
	s := string(raw)
	if len(om(s, `name="search_year"[^>]*value="`+year+`"`)) == 0 {
		return nil, fmt.Errorf("KASI year")
	}
	if publication {
		if !strings.Contains(s, year+"년 월력요항") || len(om(s, `https://(?:www\.)?gwanbo.go.kr/`)) == 0 {
			return nil, fmt.Errorf("KASI unpublished")
		}
		return officialObject{"year": year, "published": true}, nil
	}
	tables := []string{}
	for _, m := range om(s, `(?s)<table\b.*?</table>`) {
		if strings.Contains(m[0], "대체공휴일") && strings.Contains(m[0], "기독탄신일") {
			tables = append(tables, m[0])
		}
	}
	if len(tables) != 1 {
		return nil, fmt.Errorf("KASI table")
	}
	days := map[string]bool{}
	for _, m := range om(tables[0], `(?s)<td[^>]*>(.*?)</td>`) {
		cell := plainOfficial(m[1])
		if len(om(cell, `^\*\s*\d+월`)) > 0 {
			if !strings.Contains(plainOfficial(s), "국경일이지만 공휴일 아님") {
				return nil, fmt.Errorf("KASI marker")
			}
			continue
		}
		values := []string{}
		for _, p := range om(cell, `(\d+)월\s*(\d+)일`) {
			month, _ := strconv.Atoi(p[1])
			day, _ := strconv.Atoi(p[2])
			ds := fmt.Sprintf("%s%02d%02d", year, month, day)
			if _, e := officialDate(ds); e != nil {
				return nil, e
			}
			values = append(values, ds)
		}
		if strings.Contains(cell, "~") && len(values) == 2 {
			if values[0] > values[1] {
				return nil, fmt.Errorf("KASI range")
			}
			values = officialDays(values[0], values[1])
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
	return officialObject{"year": year, "holidays": out}, nil
}

// officialSemanticCache memoizes officialSemantic by (raw sha256, parser). The
// caller has already verified calendarHash(raw) == h on every read, so a changed
// or tampered raw misses the cache; the semantic hash is still compared per read.
// Re-deriving it for every ledger read cost minutes under -race (#100).
var officialSemanticCache sync.Map

func officialSemanticCached(h string, raw []byte, parser string) ([]byte, error) {
	key := h + "\x00" + parser
	if v, ok := officialSemanticCache.Load(key); ok {
		return v.([]byte), nil
	}
	sem, err := officialSemantic(raw, parser)
	if err == nil {
		officialSemanticCache.Store(key, sem)
	}
	return sem, err
}

func officialSemantic(raw []byte, parser string) ([]byte, error) {
	s := string(raw)
	if strings.HasPrefix(parser, "kasi_") {
		p := strings.Split(parser, ":")
		if len(p) != 2 {
			return nil, fmt.Errorf("KASI parser")
		}
		v, e := officialKASI(raw, p[1], p[0] == "kasi_publication")
		return oj(v), e
	}
	if parser == "html" || parser == "krx_rule" {
		if parser == "krx_rule" && (!strings.Contains(s, `<p class="title">`) || !strings.Contains(s, "layerViewW")) {
			return nil, fmt.Errorf("KRX law")
		}
		return []byte(plainOfficial(s)), nil
	}
	if parser == "nxt_notice" {
		t := om(s, `(?s)<h2 class="tit[^>]*>(.*?)</h2>`)
		b := om(s, `(?s)<div class="board-bx" id="conDiv">(.*?)<!-- E : 관리자`)
		if len(t) == 0 || len(b) == 0 {
			return nil, fmt.Errorf("NXT body")
		}
		imgs := []string{}
		att := [][]string{}
		for _, m := range om(b[0][1], `<img[^>]*src="([^"]+)"`) {
			imgs = append(imgs, m[1])
		}
		for _, m := range om(s, `gfn_fileDown\('([^']+)','([^']+)'`) {
			att = append(att, []string{m[1], m[2]})
		}
		return oj(officialObject{"title": plainOfficial(t[0][1]), "text": plainOfficial(b[0][1]), "images": imgs, "attachments": att}), nil
	}
	if parser == "nxt_list" {
		t := om(s, `총\s*<strong>(\d+)</strong>건`)
		ids := []string{}
		seen := map[string]bool{}
		for _, m := range om(s, `data-nttNo="(\d+)"`) {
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
		for _, m := range om(s, `(?s)<a\b[^>]*data-nttNo="(\d+)"[^>]*>(.*?)</a>`) {
			title := om(m[2], `(?s)<strong[^>]*class="tit"[^>]*>(.*?)</strong>`)
			if len(title) == 0 {
				return nil, fmt.Errorf("NXT list title")
			}
			titles[m[1]] = plainOfficial(title[0][1])
		}
		return oj(officialObject{"total": n, "ids": ids, "titles": titles}), nil
	}
	return raw, nil
}
func officialScopes(c officialObject, id string) []any {
	out := []any{}
	venues := oo(c["venues"])
	for _, venue := range []string{"krx", "nxt"} {
		v := oo(venues[venue])
		years := []string{}
		for y := range oo(v["annual"]) {
			years = append(years, y)
		}
		sort.Strings(years)
		for _, y := range years {
			if officialContains(oo(oo(v["annual"])[y])["sources"], id) {
				out = append(out, officialObject{"start": y + "0101", "end": y + "1231", "axis": "date"})
			}
		}
		for _, g := range []struct{ group, key, axis string }{{"rules", "date_sources", "date"}, {"schedules", "sources", "schedule"}} {
			for _, r := range oa(v[g.group]) {
				r := oo(r)
				if officialContains(r[g.key], id) {
					out = append(out, officialObject{"start": r["start"], "end": r["end"], "axis": g.axis})
				}
			}
		}
		for _, n := range oa(v["notices"]) {
			n := oo(n)
			if officialContains(n["sources"], id) {
				out = append(out, officialObject{"start": n["date"], "end": n["date"], "axis": "date"})
			}
		}
	}
	return out
}
func officialContains(a any, s string) bool {
	for _, v := range oa(a) {
		if v == s {
			return true
		}
	}
	return false
}
func officialAffects(f officialObject, venue, day, axis string) bool {
	if f["kind"] != "semantic" || f["venue"] != venue {
		return false
	}
	scopes, exists := f["scopes"]
	if !exists {
		scopes = []any{f}
	}
	for _, v := range oa(scopes) {
		s := oo(v)
		if s["axis"] == axis && osText(s["start"]) <= day && day <= osText(s["end"]) {
			return true
		}
	}
	return false
}
func officialEntry(day, venue string, c, sources, failures officialObject, holidays map[string][]string) officialObject {
	v := oo(oo(c["venues"])[venue])
	row := officialObject{"venue": venue, "date": day, "state": "unverified", "windows": []any{}, "reason": "outside_evidence", "proof": nil}
	unknown := func(reason string) officialObject { row["reason"] = reason; return row }
	for _, f := range failures {
		if officialAffects(oo(f), venue, day, "date") {
			return unknown("source_review_pending")
		}
	}
	if venue == "nxt" && day < osText(v["launch"]) {
		return unknown("not_launched")
	}
	year := day[:4]
	annual := oo(oo(v["annual"])[year])
	var rule officialObject
	for _, r := range oa(v["rules"]) {
		r := oo(r)
		if osText(r["start"]) <= day && day <= osText(r["end"]) {
			rule = r
			break
		}
	}
	notices := []officialObject{}
	for _, n := range oa(v["notices"]) {
		n := oo(n)
		if n["date"] == day {
			notices = append(notices, n)
		}
	}
	deps := []any{}
	state, kind := "unverified", "official_schedule_v1"
	windows := any([]any{})
	d, _ := officialDate(day)
	if annual != nil {
		deps = append(deps, oa(annual["sources"])...)
		if venue == "krx" {
			listed := false
			for _, h := range holidays[year] {
				listed = listed || h == day
			}
			if listed {
				state, kind = "confirmed_closed", "official_explicit_v1"
			} else if rule != nil {
				deps = append(deps, oa(rule["date_sources"])...)
				state = "rule_projected_open"
				if d.Weekday() == 0 || d.Weekday() == 6 {
					state = "rule_projected_closed"
				}
			}
		} else if rule != nil {
			deps = append(deps, oa(rule["date_sources"])...)
			end, _ := officialDate(year + "1231")
			for {
				ds := end.Format("20060102")
				closed := officialContains(annual["holidays"], ds)
				for _, n := range oa(v["notices"]) {
					n := oo(n)
					closed = closed || n["date"] == ds && strings.HasSuffix(osText(n["state"]), "closed")
				}
				if end.Weekday() != 0 && end.Weekday() != 6 && !closed {
					break
				}
				if ds == year+"1231" && end.Weekday() != 0 && end.Weekday() != 6 && !officialContains(annual["holidays"], ds) {
					break
				}
				end = end.AddDate(0, 0, -1)
			}
			yearEnd := end.Format("20060102")
			if day == yearEnd && day[4:] != "1231" {
				for _, n := range oa(v["notices"]) {
					n := oo(n)
					if yearEnd < osText(n["date"]) && osText(n["date"]) <= year+"1231" {
						deps = append(deps, oa(n["sources"])...)
					}
				}
			}
			state = "rule_projected_open"
			if officialContains(annual["holidays"], day) || d.Weekday() == 0 || d.Weekday() == 6 || rule["labor_day"] == true && day[4:] == "0501" || day == yearEnd {
				state = "rule_projected_closed"
			}
		}
	}
	if len(notices) > 0 {
		for _, n := range notices {
			deps = append(deps, oa(n["sources"])...)
			if !oe(n["windows"], notices[0]["windows"]) || n["state"] != notices[0]["state"] {
				return unknown("official_conflict")
			}
		}
		if strings.HasSuffix(state, "closed") && notices[0]["state"] == "confirmed_open" {
			return unknown("official_conflict")
		}
		state = osText(notices[0]["state"])
		windows = notices[0]["windows"]
		kind = "official_explicit_v1"
	}
	if state == "unverified" {
		return row
	}
	if kind == "official_schedule_v1" && strings.HasSuffix(state, "open") {
		for _, r := range oa(v["schedules"]) {
			r := oo(r)
			if osText(r["start"]) <= day && day <= osText(r["end"]) {
				deps = append(deps, oa(r["sources"])...)
				windows = r["windows"]
				break
			}
		}
	}
	reason := "published_schedule"
	for _, b := range oa(c["review_pending"]) {
		b := oo(b)
		if b["venue"] == venue && osText(b["start"]) <= day && day <= osText(b["end"]) {
			if b["axis"] == "date" {
				return unknown(osText(b["reason"]))
			}
			if strings.HasSuffix(state, "open") {
				windows = []any{}
				reason = osText(b["reason"])
			}
		}
	}
	bad := map[string]bool{}
	for id, f := range failures {
		if officialAffects(oo(f), venue, day, "schedule") {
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
		s := osText(id)
		if !bad[s] {
			set[s] = true
		}
	}
	ids := []string{}
	verified := ""
	for id := range set {
		source := oo(sources[id])
		if source == nil {
			return unknown("source_missing")
		}
		ids = append(ids, id)
		at := osText(source["verified_at"])
		if verified == "" || at < verified {
			verified = at
		}
	}
	sort.Strings(ids)
	var edition any
	if rule != nil {
		edition = rule["id"]
	}
	proof := officialObject{"kind": kind, "evidence_scope": "published_schedule", "venue": venue, "date": day, "year": year, "source_ids": ids, "last_verified_at": verified, "rule_edition": edition, "schedule_revision": oh(windows)}
	row["state"], row["windows"], row["reason"], row["proof"] = state, windows, reason, proof
	proof["proof_sha256"] = oh(row)
	return row
}
func officialCoverage(entries []any) officialObject {
	out := officialObject{}
	for _, venue := range []string{"krx", "nxt"} {
		axes := officialObject{}
		for _, axis := range []string{"date", "schedule"} {
			ranges := []any{}
			for _, v := range entries {
				r := oo(v)
				if r["venue"] != venue || r["state"] == "unverified" || axis == "schedule" && len(oa(r["windows"])) == 0 && !strings.HasSuffix(osText(r["state"]), "closed") {
					continue
				}
				day := osText(r["date"])
				if len(ranges) > 0 {
					last := oo(ranges[len(ranges)-1])
					d, _ := officialDate(osText(last["end"]))
					if d.AddDate(0, 0, 1).Format("20060102") == day {
						last["end"] = day
						continue
					}
				}
				ranges = append(ranges, officialObject{"start": day, "end": day})
			}
			axes[axis] = ranges
		}
		out[venue] = axes
	}
	return out
}

type officialCalendar struct {
	doc           officialObject
	entries       map[[2]string]officialObject
	status        officialObject
	localFailures officialObject
}

func readOfficialCalendar(root, dir string, read func(string) ([]byte, error)) (*officialCalendar, error) {
	raw, e := read(filepath.Join(root, "nxt-archiver/official-calendar.json"))
	if e != nil {
		return nil, e
	}
	var doc officialObject
	if len(raw) > maxMarketLedgerBytes || json.Unmarshal(raw, &doc) != nil {
		return nil, fmt.Errorf("official generation JSON")
	}
	identity := doc["generation_sha256"]
	delete(doc, "generation_sha256")
	if len(doc) != 14 || identity != oh(doc) || doc["schema_version"] != float64(1) || doc["timezone"] != "Asia/Seoul" {
		return nil, fmt.Errorf("official generation identity")
	}
	for _, key := range []string{"catalog", "catalog_sha256", "contract_sha256", "coverage", "entries", "failures", "generated_at", "producer_revision", "review_pending", "schedule_contract_sha256", "schema_sha256", "schema_version", "sources", "timezone"} {
		if _, ok := doc[key]; !ok {
			return nil, fmt.Errorf("official envelope field missing: %s", key)
		}
	}
	if oo(doc["failures"]) == nil || oo(doc["sources"]) == nil {
		return nil, fmt.Errorf("official source/failure map")
	}
	doc["generation_sha256"] = identity
	for field, file := range map[string]string{"contract_sha256": "candle-slot-contract.json", "schedule_contract_sha256": "domestic-session-contract.json", "schema_sha256": "official-calendar-v1.schema.json"} {
		raw, e := read(filepath.Join(dir, file))
		if e != nil || doc[field] != calendarHash(raw) {
			return nil, fmt.Errorf("official contract %s", field)
		}
	}
	readJSON := func(name string) (officialObject, error) {
		raw, e := read(filepath.Join(dir, "fixtures/official-calendar", name))
		var v officialObject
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
	catalog := oo(doc["catalog"])
	known := oc(catalog)
	if known == nil {
		return nil, fmt.Errorf("official catalog missing")
	}
	for _, v := range []string{"krx", "nxt"} {
		kv := oo(oo(known["venues"])[v])
		if kv == nil {
			return nil, fmt.Errorf("official venue missing")
		}
		kv["annual"] = oo(oo(approved["venues"])[v])["annual"]
	}
	if !oe(known, approved) || doc["catalog_sha256"] != oh(catalog) || !oe(doc["review_pending"], catalog["review_pending"]) {
		return nil, fmt.Errorf("unreviewed official catalog")
	}
	manifest, e := readJSON("source-manifest.json")
	if e != nil {
		return nil, e
	}
	specs := officialObject{}
	for _, s := range oa(manifest["assets"]) {
		s := oo(s)
		specs[osText(s["id"])] = s
	}
	sources := oo(doc["sources"])
	failures := oc(doc["failures"])
	localFailures := officialObject{}
	holidays := map[string][]string{}
	raws := map[string][]byte{}
	for id, v := range sources {
		s := oo(v)
		if s["id"] != id {
			return nil, fmt.Errorf("official source key")
		}
		quarantine := oo(failures[id])["reason"] == "raw_integrity"
		scope := oo(s["scope"])
		if quarantine {
			f := oo(failures[id])
			start, end := osText(scope["start"]), osText(scope["end"])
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
			if f["kind"] != "semantic" || f["venue"] != scope["venue"] || f["start"] != start || f["end"] != end || f["axis"] != axis || !oe(f["scopes"], officialScopes(catalog, id)) {
				return nil, fmt.Errorf("official quarantine scope")
			}
		}
		if strings.HasPrefix(id, "krx-annual-") {
			y := strings.TrimPrefix(id, "krx-annual-")
			if len(om(y, `^20\d{2}$`)) != 1 {
				return nil, fmt.Errorf("official year")
			}
			url := "https://open.krx.co.kr/contents/OPN/99/OPN99000001.jspx"
			req := officialObject{"method": "POST", "url": url, "body": officialObject{"search_bas_yy": y, "gridTp": "KRX", "pagePath": "/contents/MKD/01/0110/01100305/MKD01100305.jsp"}}
			if s["url"] != url || s["parser"] != "bytes" || !oe(s["request"], req) || !oe(scope, officialObject{"venue": "krx", "start": y + "0101", "end": y + "1231"}) {
				return nil, fmt.Errorf("KRX source binding")
			}
		} else if strings.HasPrefix(id, "kasi-annual-") || strings.HasPrefix(id, "kasi-publication-") {
			y := id[len(id)-4:]
			if len(om(y, `^20\d{2}$`)) != 1 {
				return nil, fmt.Errorf("KASI year")
			}
			page, parser := "calendarData", "kasi_annual:"
			if strings.Contains(id, "publication") {
				page, parser = "almanac", "kasi_publication:"
			}
			url := "https://astro.kasi.re.kr/kor/life/post/" + page + "?search_year=" + y
			if s["url"] != url || s["parser"] != parser+y || !oe(s["request"], officialObject{"method": "GET", "url": url, "body": officialObject{}}) || !oe(scope, officialObject{"venue": "nxt", "start": y + "0101", "end": y + "1231"}) {
				return nil, fmt.Errorf("KASI source binding")
			}
		} else {
			spec := oo(specs[id])
			if spec == nil {
				return nil, fmt.Errorf("unreviewed official source")
			}
			for _, key := range []string{"request", "scope", "parser", "semantic_sha256"} {
				if !oe(s[key], spec[key]) {
					return nil, fmt.Errorf("official source %s", key)
				}
			}
		}
		if quarantine {
			continue
		}
		h := osText(s["raw_sha256"])
		if len(om(h, `^[0-9a-f]{64}$`)) != 1 {
			return nil, fmt.Errorf("official raw identity")
		}
		raw, e := read(filepath.Join(root, "nxt-archiver/calendar-raw", h+".json"))
		if e != nil || calendarHash(raw) != h {
			start, end := osText(scope["start"]), osText(scope["end"])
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
			f := officialObject{"kind": "semantic", "venue": scope["venue"], "start": start, "end": end, "axis": axis, "scopes": officialScopes(catalog, id), "reason": "raw_integrity"}
			failures[id] = f
			localFailures[id] = f
			continue
		}
		sem, e := officialSemanticCached(h, raw, osText(s["parser"]))
		if e != nil || calendarHash(sem) != s["semantic_sha256"] || oh(s["request"]) != s["request_sha256"] {
			return nil, fmt.Errorf("official semantic/request: %s", id)
		}
		raws[id] = raw
		if strings.HasPrefix(id, "krx-annual-") {
			y := strings.TrimPrefix(id, "krx-annual-")
			holidays[y], e = officialKRX(raw, y)
			if e != nil {
				return nil, e
			}
		}
	}
	for y, a := range oo(oo(oo(catalog["venues"])["krx"])["annual"]) {
		if !oe(a, officialObject{"sources": []string{"krx-annual-" + y}}) {
			return nil, fmt.Errorf("KRX annual binding")
		}
	}
	for y, a := range oo(oo(oo(catalog["venues"])["nxt"])["annual"]) {
		a := oo(a)
		ids := []string{"kasi-annual-" + y, "kasi-publication-" + y}
		if y < "2026" {
			ids = append(ids, "law2023-body.html")
		} else if y == "2026" {
			ids = append(ids, "law2023-body.html", "law-body.html")
		} else {
			ids = append(ids, "law-body.html")
		}
		if !oe(a["sources"], ids) {
			return nil, fmt.Errorf("NXT annual binding")
		}
		for i, id := range ids[:2] {
			if oo(failures[id])["reason"] == "raw_integrity" {
				continue
			}
			parsed, e := officialKASI(raws[id], y, i == 1)
			if e != nil || i == 0 && !oe(a["holidays"], parsed["holidays"]) {
				return nil, fmt.Errorf("NXT annual extraction")
			}
		}
	}
	entries := []any{}
	index := map[[2]string]officialObject{}
	for _, venue := range []string{"krx", "nxt"} {
		years := []string{}
		for y := range oo(oo(oo(catalog["venues"])[venue])["annual"]) {
			if len(om(y, `^20\d{2}$`)) != 1 {
				return nil, fmt.Errorf("official annual year")
			}
			years = append(years, y)
		}
		sort.Strings(years)
		for _, y := range years {
			for _, d := range officialDays(y+"0101", y+"1231") {
				r := officialEntry(d, venue, catalog, sources, failures, holidays)
				entries = append(entries, r)
				index[[2]string{venue, d}] = r
			}
		}
	}
	published := oa(doc["entries"])
	if len(entries) != len(published) || !oe(officialCoverage(published), doc["coverage"]) {
		return nil, fmt.Errorf("official entry/coverage mismatch")
	}
	for i, v := range entries {
		r := oo(v)
		old := oo(published[i])
		affected := false
		for _, f := range localFailures {
			affected = affected || officialAffects(oo(f), osText(r["venue"]), osText(r["date"]), "date") || officialAffects(oo(f), osText(r["venue"]), osText(r["date"]), "schedule")
		}
		if r["venue"] != old["venue"] || r["date"] != old["date"] || !affected && !oe(r, old) {
			return nil, fmt.Errorf("official entry mismatch")
		}
	}
	status := officialObject{}
	if raw, e := read(filepath.Join(root, "nxt-archiver/official-calendar-status.json")); e == nil {
		_ = json.Unmarshal(raw, &status)
	}
	return &officialCalendar{doc: doc, entries: index, status: status, localFailures: localFailures}, nil
}
func (c *officialCalendar) decision(venue, day string, now time.Time) officialObject {
	failures := officialObject{}
	for id, f := range c.localFailures {
		if oo(f)["venue"] == venue {
			failures[id] = f
		}
	}
	for id, f := range oo(c.doc["failures"]) {
		if oo(f)["venue"] == venue {
			failures[id] = f
		}
	}
	if c.status["generation_sha256"] == c.doc["generation_sha256"] {
		for id, f := range oo(c.status["sources"]) {
			if oo(f)["venue"] == venue && oo(f)["state"] != "verified" {
				failures[id] = f
			}
		}
	}
	r := c.entries[[2]string{venue, day}]
	reason := "outside_evidence"
	if r != nil {
		reason = osText(r["reason"])
	}
	result := officialObject{"as_of": nil, "age_seconds": nil, "stale": false, "degraded": len(failures) > 0, "failures": failures, "date_admissible": false, "schedule_admissible": false, "reason": reason}
	p := oo(r["proof"])
	if p == nil {
		return result
	}
	at, e := time.Parse(time.RFC3339Nano, osText(p["last_verified_at"]))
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
	result["schedule_admissible"] = len(oa(r["windows"])) > 0 || strings.HasSuffix(osText(r["state"]), "closed")
	return result
}

// Used only after a generation replay. Private marker cannot be deserialized.
type officialEvidence struct {
	Generation string                     `json:"generation_sha256"`
	Entry      officialObject             `json:"entry"`
	Observed   *marketCalendarLedgerEntry `json:"observed,omitempty"`
	verified   bool
}

func officialAdmitted(e marketCalendarLedgerEntry) bool {
	return officialAdmittedAt(e, time.Now())
}
func officialAdmittedAt(e marketCalendarLedgerEntry, now time.Time) bool {
	p := e.Proof.Official
	if p == nil || !p.verified || e.State == calendarUnverified {
		return false
	}
	if e.Proof.Kind == calendarFrozen {
		return true
	}
	if e.Proof.Kind == calendarImport {
		at, err := time.Parse(time.RFC3339Nano, osText(p.Entry["last_valid_checked_at"]))
		return err == nil && !now.Before(at) && (importPastCovered(e.Market, e.Date, now, at) || now.Sub(at) <= 7*24*time.Hour)
	}
	at, err := time.Parse(time.RFC3339Nano, osText(oo(p.Entry["proof"])["last_verified_at"]))
	return err == nil && !time.Now().Before(at)
}
func officialTagged(e marketCalendarLedgerEntry) bool {
	return e.Proof.Official != nil || strings.HasPrefix(e.Source, "official:") || strings.HasPrefix(e.Proof.Kind, "official_")
}
func (c *officialCalendar) ledgerEntry(venue, day string, now time.Time) marketCalendarLedgerEntry {
	r := c.entries[[2]string{venue, day}]
	h := c.decision(venue, day, now)
	e := marketCalendarLedgerEntry{Market: "kr", Venue: venue, Date: day, State: calendarUnverified, Source: "official:published_schedule"}
	p := oo(r["proof"])
	e.Proof = canonicalCalendarProof(marketCalendarProof{Kind: "official_schedule_v1"})
	e.Proof.Official = &officialEvidence{Generation: osText(c.doc["generation_sha256"]), Entry: r}
	if h["date_admissible"] == true {
		e.State = osText(r["state"])
		e.Proof.Kind = osText(p["kind"])
		e.Proof.ProofID = osText(p["proof_sha256"])
		e.Proof.Official.verified = true
	}
	e.Basis = calendarBasis(e.State)
	return e
}

// Only a clean, self-consistent published copy may cross generations. Its old
// proof is a format check, never authority: replay returns the current raw-backed
// entry in full. Same-generation mismatches and all observations still replay.
func officialGenerationRefreshable(e, current marketCalendarLedgerEntry) bool {
	o := e.Proof.Official
	if o == nil || o.Observed != nil || e.Source != "official:published_schedule" ||
		!officialAdmitted(current) || o.Generation == current.Proof.Official.Generation ||
		len(o.Generation) != 64 || strings.Trim(o.Generation, "0123456789abcdef") != "" {
		return false
	}
	r := oc(o.Entry)
	p := oo(r["proof"])
	if p == nil || r["venue"] != e.Venue || r["date"] != e.Date || r["state"] != e.State ||
		p["venue"] != e.Venue || p["date"] != e.Date || p["evidence_scope"] != "published_schedule" ||
		p["schedule_revision"] != oh(r["windows"]) {
		return false
	}
	kind := "official_schedule_v1"
	if calendarConfirmed(e.State) {
		kind = "official_explicit_v1"
	} else if e.State != calendarRuleOpen && e.State != calendarRuleClosed {
		return false
	}
	proofID := p["proof_sha256"]
	delete(p, "proof_sha256")
	if p["kind"] != kind || proofID != oh(r) {
		return false
	}
	previous := current
	previous.State, previous.Basis = e.State, calendarBasis(e.State)
	previous.Proof = canonicalCalendarProof(marketCalendarProof{Kind: kind})
	previous.Proof.ProofID = osText(proofID)
	previous.Proof.Official = o
	return oe(e, previous)
}

func (s *MarketCalendarService) replayOfficial(ledger *marketCalendarLedger) error {
	s.replayImported(ledger)
	tagged := false
	for _, e := range ledger.Entries {
		tagged = tagged || officialTagged(e) && !importTagged(e)
	}
	root := filepath.Dir(filepath.Dir(s.root))
	hasKR := false
	for _, e := range ledger.Entries {
		hasKR = hasKR || e.Market == "kr"
	}
	// The official generation is needed by the projection pass and by the tagged
	// replay below. Read it once per replay instead of parsing the whole
	// generation twice; both passes are pure readers of the same snapshot.
	var (
		c            *officialCalendar
		officialErr  error
		binding      officialObject
		bindingErr   error
		officialRead bool
	)
	loadOfficial := func() {
		if officialRead {
			return
		}
		officialRead = true
		c, officialErr = readOfficialCalendar(root, slotContractDir(), s.readLedgerReplayFile)
		binding, bindingErr = readOfficialBinding(root, s.readLedgerReplayFile)
	}
	if hasKR {
		raw, _ := s.readLedgerReplayFile(filepath.Join(root, "shared/market-calendar/nxt-cutover.json"))
		var mode officialObject
		_ = json.Unmarshal(raw, &mode)
		if mode["schema_version"] == float64(4) || mode["mode"] == "official" {
			loadOfficial()
			for i, e := range ledger.Entries {
				if e.Market == "kr" && !officialTagged(e) {
					// Project from independently verified official bytes during the
					// binding-to-writer interval; legacy labels grant no authority.
					if officialErr == nil && bindingErr == nil && binding["producer_revision"] == c.doc["producer_revision"] {
						want := c.ledgerEntry(e.Venue, e.Date, time.Now())
						reconcileOfficialObservation(&want, e)
						ledger.Entries[i] = want
						continue
					}
					e.State = calendarUnverified
					e.Basis = calendarUnverified
					e.Proof.ProofID = ""
					e.BoundaryOverrides = nil
					ledger.Entries[i] = e
				}
			}
		}
	}
	if !tagged {
		return nil
	}
	loadOfficial()
	for i, e := range ledger.Entries {
		if !officialTagged(e) || importTagged(e) {
			continue
		}
		valid := officialErr == nil && bindingErr == nil && ledger.SchemaVersion == 3 && binding["producer_revision"] == c.doc["producer_revision"]
		if valid {
			expected := c.ledgerEntry(e.Venue, e.Date, time.Now())
			if officialGenerationRefreshable(e, expected) {
				ledger.Entries[i] = expected
				continue
			}
			if o := e.Proof.Official; o != nil && o.Observed != nil {
				if officialTagged(*o.Observed) {
					valid = false
				} else if officialObservationConflict(expected, *o.Observed) {
					var observed marketCalendarLedgerEntry
					var err error
					observed, err = s.replayHolidayEntry(*o.Observed, ledger.WriterRevision)
					contract, contractErr := loadSlotContract()
					valid = err == nil && contractErr == nil && contract.validate(observed) == nil && oe(observed, *o.Observed)
					expected.Proof.Official.Observed = o.Observed
					if observed.Proof.Kind == "calendar_evidence_conflict" || officialClockConflict(expected, observed) || calendarConfirmed(observed.State) && expected.State != calendarUnverified && (strings.HasSuffix(observed.State, "open") != strings.HasSuffix(expected.State, "open")) {
						expected.State = calendarUnverified
						expected.Basis = calendarUnverified
						expected.Source = "official:conflict"
						expected.Proof.Official.verified = false
					}
				} else {
					// Agreement is retained metadata, not a replayed authority or
					// a dependency on the current U10 Replace target CSV.
					expected.Proof.Official.Observed = o.Observed
				}
			}
			valid = valid && reflect.DeepEqual(oc(e), oc(expected))
			if valid {
				ledger.Entries[i] = expected
				continue
			}
		}
		e.State = calendarUnverified
		e.Basis = calendarUnverified
		e.BoundaryOverrides = nil
		e.Proof.Official = nil
		e.Source = "official:invalid"
		ledger.Entries[i] = e
	}
	return nil
}

func officialObservationConflict(e, o marketCalendarLedgerEntry) bool {
	return o.Proof.Kind == "calendar_evidence_conflict" || officialClockConflict(e, o) ||
		calendarConfirmed(o.State) && e.State != calendarUnverified &&
			(strings.HasSuffix(o.State, "open") != strings.HasSuffix(e.State, "open"))
}

func reconcileOfficialObservation(e *marketCalendarLedgerEntry, o marketCalendarLedgerEntry) {
	if officialObservationConflict(*e, o) {
		e.State, e.Basis, e.Source = calendarUnverified, calendarUnverified, "official:conflict"
		e.Proof.Official.verified = false
	}
}
func readOfficialBinding(root string, read func(string) ([]byte, error)) (officialObject, error) {
	raw, e := read(filepath.Join(root, "shared/market-calendar/nxt-cutover.json"))
	var b officialObject
	if e != nil {
		return nil, e
	}
	if json.Unmarshal(raw, &b) != nil {
		return nil, fmt.Errorf("official binding")
	}
	rev := os.Getenv("IMAGE_REVISION")
	if b["schema_version"] != float64(4) || b["mode"] != "official" || rev == "" || rev == "unversioned" || oo(b["reader_revisions"])["rust"] != rev || oo(b["reader_revisions"])["go"] != rev || b["producer_revision"] != rev || osText(b["verified_at"]) == "" {
		return nil, fmt.Errorf("official reader revision")
	}
	for field, file := range map[string]string{"candle_slot_contract_sha256": "candle-slot-contract.json", "schedule_contract_sha256": "domestic-session-contract.json", "official_schema_sha256": "official-calendar-v1.schema.json"} {
		raw, e := read(filepath.Join(slotContractDir(), file))
		if e != nil || b[field] != calendarHash(raw) {
			return nil, fmt.Errorf("official binding contract")
		}
	}
	return b, nil
}

func officialSchemaHash() string {
	raw, _ := os.ReadFile(filepath.Join(slotContractDir(), "official-calendar-v1.schema.json"))
	return calendarHash(raw)
}
func officialScheduleHash() string {
	raw, _ := os.ReadFile(filepath.Join(slotContractDir(), "domestic-session-contract.json"))
	return calendarHash(raw)
}
func (c *officialCalendar) coverage() officialObject {
	rows := []any{}
	keys := [][2]string{}
	for k := range c.entries {
		keys = append(keys, k)
	}
	sort.Slice(keys, func(i, j int) bool { return keys[i][0]+keys[i][1] < keys[j][0]+keys[j][1] })
	for _, k := range keys {
		rows = append(rows, c.entries[k])
	}
	return officialCoverage(rows)
}

func officialClockConflict(e, o marketCalendarLedgerEntry) bool {
	if o.BoundaryOverrides == nil || !strings.HasSuffix(e.State, "open") || !strings.HasSuffix(o.State, "open") || e.Proof.Official == nil || len(oa(e.Proof.Official.Entry["windows"])) == 0 {
		return false
	}
	c, err := loadSlotContract()
	if err != nil || c.validate(o) != nil {
		return true
	}
	type interval struct {
		Code       string
		Start, End int
	}
	expected, observed := []interval{}, []interval{}
	if e.Venue == "nxt" {
		for _, v := range oa(e.Proof.Official.Entry["windows"]) {
			w := oo(v)
			start, e1 := boundaryClock(osText(w["start"]))
			end, e2 := boundaryClock(osText(w["end"]))
			if e1 != nil || e2 != nil {
				return true
			}
			expected = append(expected, interval{osText(w["window_code"]), start, end})
		}
	} else {
		raw, err := os.ReadFile(filepath.Join(slotContractDir(), c.Sources["kr"].File))
		var source slotSource
		if err != nil || json.Unmarshal(raw, &source) != nil {
			return true
		}
		for _, w := range c.Windows["krx"] {
			if w.Emission == "None" {
				continue
			}
			start, end := source.Boundaries[w.StartBoundary], source.Boundaries[w.EndBoundary]
			if w.Emission == "SinglePrintAtBoundary" {
				start = source.Boundaries[w.Boundary]
				end = start + 1
			}
			expected = append(expected, interval{w.Code, start, end})
		}
	}
	for _, w := range o.BoundaryOverrides.Windows {
		start, e1 := boundaryClock(w.Start)
		end, e2 := boundaryClock(w.End)
		if e1 != nil || e2 != nil {
			return true
		}
		for _, d := range c.Windows[o.Venue] {
			if d.Code == w.WindowCode && d.Emission == "SinglePrintAtBoundary" {
				if end-start != 1 {
					start = end
				}
				end = start + 1
			}
		}
		observed = append(observed, interval{w.WindowCode, start, end})
	}
	sort.Slice(expected, func(i, j int) bool { return expected[i].Code < expected[j].Code })
	sort.Slice(observed, func(i, j int) bool { return observed[i].Code < observed[j].Code })
	return !reflect.DeepEqual(expected, observed)
}
