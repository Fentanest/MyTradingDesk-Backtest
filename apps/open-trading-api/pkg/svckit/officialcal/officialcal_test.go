package officialcal

import (
	"bytes"
	"encoding/json"
	"fmt"
	"os"
	"regexp"
	"strings"
	"testing"
	"time"

	"github.com/fentanest/mytradingdesk/pkg/svckit/hashutil"
)

func TestStripTagsMatchesRegexp(t *testing.T) {
	re := regexp.MustCompile(`<[^>]*>`)
	for _, in := range []string{"", "plain", "<a>x</a>", "a<b<c>d", "a<b", "a>b<", "<>", "<<>>", "x<a href=\"y\">z", "\xff<\xfe>\xfd", "<a>\n<b\n>", "1<2 and 3>2"} {
		if got, want := StripTags(in), re.ReplaceAllString(in, " "); got != want {
			t.Fatalf("%q: got %q want %q", in, got, want)
		}
	}
}

func TestPlainTextEntities(t *testing.T) {
	if got := PlainText("<b>&copy;&NotEqualTilde;&#x80;&#1;</b><unfinished"); got != "©≂̸€ <unfinished" {
		t.Fatalf("PlainText = %q", got)
	}
}

func TestCloneObjectAndWireEqual(t *testing.T) {
	src := Object{"a": []any{"x", 1.5, nil, Object{"k": true}}, "n": nil, "i": 7, "s": []string{"p"}}
	c := CloneObject(src)
	if !bytes.Equal(CanonicalJSON(c), CanonicalJSON(src)) {
		t.Fatalf("copy wire differs: %s vs %s", CanonicalJSON(c), CanonicalJSON(src))
	}
	if _, isFloat := c["i"].(float64); !isFloat {
		t.Fatalf("int must normalize to float64 like the JSON round trip, got %T", c["i"])
	}
	c["a"].([]any)[0] = "mutated"
	if src["a"].([]any)[0] != "x" {
		t.Fatal("copy must not alias the source")
	}
	if !WireEqual(Object{"k": "a\xff"}, Object{"k": "a\xfe"}) {
		t.Fatal("invalid UTF-8 values that encode alike must still compare equal")
	}
	if WireEqual(Object{"k": "a"}, Object{"k": "b"}) || WireEqual([]any{1.0}, []any{1.0, 2.0}) {
		t.Fatal("different values must compare unequal")
	}
	if CanonicalHash(Object{"a": 1}) != CanonicalHash(Object{"a": 1}) {
		t.Fatal("canonical hash is not stable")
	}
}

func TestParseDateAndDateRange(t *testing.T) {
	d, err := ParseDate("20260102")
	if err != nil || d.Format("20060102") != "20260102" {
		t.Fatalf("ParseDate valid = (%v, %v)", d, err)
	}
	if _, err := ParseDate("2026-01-02"); err == nil {
		t.Fatal("ParseDate accepted non-compact date")
	}
	if _, err := ParseDate("20260230"); err == nil {
		t.Fatal("ParseDate accepted invalid calendar day")
	}
	got := DateRange("20260130", "20260202")
	want := []string{"20260130", "20260131", "20260201", "20260202"}
	if strings.Join(got, ",") != strings.Join(want, ",") {
		t.Fatalf("DateRange = %v, want %v", got, want)
	}
	if DateRange("20260202", "20260130") != nil || DateRange("bad", "20260101") != nil {
		t.Fatal("DateRange accepted invalid range")
	}
}

func testKRXAnnualRaw(t *testing.T) []byte {
	t.Helper()
	raw, err := json.Marshal(Object{
		"block1": []any{
			Object{"calnd_dd": "2026-01-01", "calnd_dd_dy": "2026-01-01", "dy_tp_cd": "THU", "holdy_nm": "신정"},
			Object{"calnd_dd": "2026-12-31", "calnd_dd_dy": "2026-12-31", "dy_tp_cd": "THU", "holdy_nm": "연말휴장일"},
		},
	})
	if err != nil {
		t.Fatal(err)
	}
	return raw
}

func TestParseKRXAnnual(t *testing.T) {
	raw := testKRXAnnualRaw(t)
	got, err := ParseKRXAnnual(raw, "2026")
	if err != nil {
		t.Fatal(err)
	}
	if strings.Join(got, ",") != "20260101,20261231" {
		t.Fatalf("ParseKRXAnnual = %v", got)
	}
	for _, tc := range []struct {
		name string
		raw  []byte
	}{
		{"invalid json", []byte("{")},
		{"invalid utf8", []byte("{\"block1\":\"\xff\"}")},
		{"empty rows", []byte(`{"block1":[]}`)},
		{"wrong year", []byte(`{"block1":[{"calnd_dd":"2025-01-01","calnd_dd_dy":"2025-01-01","dy_tp_cd":"WED","holdy_nm":"신정"},{"calnd_dd":"2025-12-31","calnd_dd_dy":"2025-12-31","dy_tp_cd":"WED","holdy_nm":"연말휴장일"}]}`)},
		{"missing end marker", []byte(`{"block1":[{"calnd_dd":"2026-01-01","calnd_dd_dy":"2026-01-01","dy_tp_cd":"THU","holdy_nm":"신정"}]}`)},
		{"weekday mismatch", []byte(`{"block1":[{"calnd_dd":"2026-01-01","calnd_dd_dy":"2026-01-01","dy_tp_cd":"FRI","holdy_nm":"신정"},{"calnd_dd":"2026-12-31","calnd_dd_dy":"2026-12-31","dy_tp_cd":"THU","holdy_nm":"연말휴장일"}]}`)},
		{"weekend row", []byte(`{"block1":[{"calnd_dd":"2026-01-03","calnd_dd_dy":"2026-01-03","dy_tp_cd":"SAT","holdy_nm":"주말"},{"calnd_dd":"2026-12-31","calnd_dd_dy":"2026-12-31","dy_tp_cd":"THU","holdy_nm":"연말휴장일"}]}`)},
		{"duplicate day", []byte(`{"block1":[{"calnd_dd":"2026-01-01","calnd_dd_dy":"2026-01-01","dy_tp_cd":"THU","holdy_nm":"신정"},{"calnd_dd":"2026-01-01","calnd_dd_dy":"2026-01-01","dy_tp_cd":"THU","holdy_nm":"신정"},{"calnd_dd":"2026-12-31","calnd_dd_dy":"2026-12-31","dy_tp_cd":"THU","holdy_nm":"연말휴장일"}]}`)},
	} {
		t.Run(tc.name, func(t *testing.T) {
			if _, err := ParseKRXAnnual(tc.raw, "2026"); err == nil {
				t.Fatal("invalid KRX annual accepted")
			}
		})
	}
}

func kasiDays() [][2]int {
	return [][2]int{
		{1, 1}, {2, 17}, {3, 1}, {3, 2}, {4, 5}, {5, 5}, {5, 24}, {6, 6},
		{8, 15}, {9, 24}, {9, 25}, {9, 26}, {10, 3}, {10, 9}, {12, 25},
	}
}

func testKASIAnnualHTML(year string) string {
	var cells strings.Builder
	for _, d := range kasiDays() {
		fmt.Fprintf(&cells, "<tr><td>%d월 %d일</td></tr>", d[0], d[1])
	}
	return `<input name="search_year" value="` + year + `">` +
		`<table><tr><th>대체공휴일</th><th>기독탄신일</th></tr>` + cells.String() + `</table>`
}

func TestParseKASI(t *testing.T) {
	raw := []byte(testKASIAnnualHTML("2026"))
	got, err := ParseKASI(raw, "2026", false)
	if err != nil {
		t.Fatal(err)
	}
	holidays, ok := got["holidays"].([]string)
	if !ok || got["year"] != "2026" || len(holidays) != 15 {
		t.Fatalf("ParseKASI = %#v", got)
	}
	if holidays[0] != "20260101" || holidays[len(holidays)-1] != "20261225" {
		t.Fatalf("KASI holidays = %v", holidays)
	}
	pub := []byte(`<input name="search_year" value="2026">2026년 월력요항 <a href="https://www.gwanbo.go.kr/x">g</a>`)
	pubResult, err := ParseKASI(pub, "2026", true)
	if err != nil || pubResult["published"] != true || pubResult["year"] != "2026" {
		t.Fatalf("ParseKASI publication = (%#v, %v)", pubResult, err)
	}
	for _, tc := range []struct {
		name        string
		raw         []byte
		publication bool
	}{
		{"missing year", []byte(`<table><tr><td>1월 1일</td></tr></table>`), false},
		{"unpublished publication", []byte(`<input name="search_year" value="2026">2026년 월력요항`), true},
		{"missing table", []byte(`<input name="search_year" value="2026"><table><tr><td>1월 1일</td></tr></table>`), false},
		{"incomplete days", []byte(`<input name="search_year" value="2026"><table>대체공휴일 기독탄신일<tr><td>1월 1일</td></tr><tr><td>12월 25일</td></tr></table>`), false},
		{"invalid day", []byte(`<input name="search_year" value="2026"><table>대체공휴일 기독탄신일<tr><td>2월 30일</td></tr></table>`), false},
	} {
		t.Run(tc.name, func(t *testing.T) {
			if _, err := ParseKASI(tc.raw, "2026", tc.publication); err == nil {
				t.Fatal("invalid KASI accepted")
			}
		})
	}
}

func TestParseSemanticParsers(t *testing.T) {
	// html / krx_rule
	if got, err := ParseSemantic([]byte("<b>Hello</b> &amp; world"), "html"); err != nil || string(got) != "Hello & world" {
		t.Fatalf("html parser = (%q, %v)", got, err)
	}
	if _, err := ParseSemantic([]byte("plain"), "krx_rule"); err == nil {
		t.Fatal("krx_rule without law markers accepted")
	}
	if got, err := ParseSemantic([]byte(`<p class="title">Law</p><div id="layerViewW">Body</div>`), "krx_rule"); err != nil || string(got) != "Law Body" {
		t.Fatalf("krx_rule parser = (%q, %v)", got, err)
	}

	// nxt_notice
	notice := []byte(`<h2 class="tit">Notice</h2><div class="board-bx" id="conDiv">Body <img src="a.png"><!-- E : 관리자` + `</div>gfn_fileDown('1','f.pdf')`)
	raw, err := ParseSemantic(notice, "nxt_notice")
	if err != nil {
		t.Fatal(err)
	}
	var noticeObj Object
	if err := json.Unmarshal(raw, &noticeObj); err != nil {
		t.Fatal(err)
	}
	if noticeObj["title"] != "Notice" || noticeObj["text"] != "Body" {
		t.Fatalf("notice = %#v", noticeObj)
	}
	if _, err := ParseSemantic([]byte("no body"), "nxt_notice"); err == nil {
		t.Fatal("nxt_notice without markers accepted")
	}

	// nxt_list
	list := []byte(`총 <strong>1</strong>건 <a href="#" data-nttNo="11"><strong class="tit">Hello</strong></a>`)
	raw, err = ParseSemantic(list, "nxt_list")
	if err != nil {
		t.Fatal(err)
	}
	var listObj Object
	if err := json.Unmarshal(raw, &listObj); err != nil {
		t.Fatal(err)
	}
	if listObj["total"] != float64(1) {
		t.Fatalf("list = %#v", listObj)
	}
	if _, err := ParseSemantic([]byte(`총 <strong>2</strong>건 <a data-nttNo="11"><strong class="tit">a</strong></a><a data-nttNo="11"><strong class="tit">b</strong></a>`), "nxt_list"); err == nil {
		t.Fatal("duplicate nxt list id accepted")
	}
	if _, err := ParseSemantic([]byte(`총 <strong>1</strong>건 <a data-nttNo="11">no title</a>`), "nxt_list"); err == nil {
		t.Fatal("nxt list missing title accepted")
	}

	// kasi parser wiring and raw fallback.
	if _, err := ParseSemantic([]byte(testKASIAnnualHTML("2026")), "kasi_annual:2026"); err != nil {
		t.Fatal(err)
	}
	if _, err := ParseSemantic([]byte(testKASIAnnualHTML("2026")), "kasi_annual"); err == nil {
		t.Fatal("malformed kasi parser accepted")
	}
	if got, err := ParseSemantic([]byte("raw bytes"), "bytes"); err != nil || string(got) != "raw bytes" {
		t.Fatalf("raw parser = (%q, %v)", got, err)
	}
}

func TestSemanticMemoMissesTamperedInput(t *testing.T) {
	good := []byte(`총 <strong>2</strong>건 <a data-nttNo="11"><strong class="tit">a</strong></a> <a data-nttNo="12"><strong class="tit">b</strong></a>`)
	first, err := Semantic(good, "nxt_list")
	if err != nil {
		t.Fatal(err)
	}
	first[0] ^= 0xff // caller mutation must not poison the memo
	again, err := Semantic(good, "nxt_list")
	if err != nil || again[0] == first[0] {
		t.Fatalf("memo returned shared/mutated bytes: %v", err)
	}
	tampered := bytes.Replace(good, []byte(`data-nttNo="12"`), []byte(`data-nttNo="11"`), 1)
	if _, err := Semantic(tampered, "nxt_list"); err == nil {
		t.Fatal("tampered (duplicate id) input must be re-validated and rejected, not served from the memo")
	}
	if _, err := Semantic(good, "nxt_list"); err != nil {
		t.Fatal(err)
	}
}

func anyStrings(values []string) []any {
	out := make([]any, len(values))
	for i, v := range values {
		out[i] = v
	}
	return out
}

func testCatalog(nxtHolidays []any) Object {
	return Object{
		"venues": Object{
			"krx": Object{
				"annual": Object{"2026": Object{"sources": []any{"krx-annual-2026"}}},
				"rules": []any{Object{
					"id": "krx-2026", "start": "20260101", "end": "20261231",
					"date_sources": []any{"krx-annual-2026"}, "labor_day": true,
				}},
				"schedules": []any{Object{
					"start": "20260101", "end": "20261231", "sources": []any{"krx-annual-2026"},
					"windows": []any{Object{"window_code": "regular", "start": "09:00:00", "end": "15:30:00"}},
				}},
				"notices": []any{},
			},
			"nxt": Object{
				"launch": "20250101",
				"annual": Object{"2026": Object{
					"sources":  []any{"kasi-annual-2026", "kasi-publication-2026", "law2023-body.html", "law-body.html"},
					"holidays": nxtHolidays,
				}},
				"rules": []any{Object{
					"id": "nxt-2026", "start": "20260101", "end": "20261231",
					"date_sources": []any{"kasi-annual-2026", "law-body.html"}, "labor_day": true,
				}},
				"schedules": []any{Object{
					"start": "20260101", "end": "20261231", "sources": []any{"law-body.html"},
					"windows": []any{},
				}},
				"notices": []any{},
			},
		},
		"review_pending": []any{},
	}
}

func testEntrySources(verifiedAt string) Object {
	out := Object{}
	for _, id := range []string{"krx-annual-2026", "krx-rule-2026", "krx-session-2026", "kasi-annual-2026", "kasi-publication-2026", "law2023-body.html", "law-body.html", "nxt-session-2026"} {
		out[id] = Object{"verified_at": verifiedAt}
	}
	return out
}

func TestDeriveEntry(t *testing.T) {
	holidays := map[string][]string{"2026": {"20260101", "20261231"}}
	catalog := testCatalog(anyStrings([]string{"20260101", "20260217", "20261225"}))
	sources := testEntrySources("2026-01-02T00:00:00Z")
	failures := Object{}

	krxOpen := DeriveEntry("20260102", "krx", catalog, sources, failures, holidays)
	if krxOpen["state"] != "rule_projected_open" || krxOpen["reason"] != "published_schedule" {
		t.Fatalf("krx open = %#v", krxOpen)
	}
	if proof := AsObject(krxOpen["proof"]); proof == nil || len(AsString(proof["proof_sha256"])) != 64 || proof["rule_edition"] != "krx-2026" {
		t.Fatalf("krx proof = %#v", krxOpen["proof"])
	}
	krxClosed := DeriveEntry("20260101", "krx", catalog, sources, failures, holidays)
	if krxClosed["state"] != "confirmed_closed" || AsObject(krxClosed["proof"])["kind"] != "official_explicit_v1" {
		t.Fatalf("krx holiday = %#v", krxClosed)
	}
	nxtOpen := DeriveEntry("20260102", "nxt", catalog, sources, failures, holidays)
	if nxtOpen["state"] != "rule_projected_open" || nxtOpen["reason"] != "published_schedule" {
		t.Fatalf("nxt open = %#v", nxtOpen)
	}
	nxtEarly := DeriveEntry("20241231", "nxt", catalog, sources, failures, holidays)
	if nxtEarly["reason"] != "not_launched" {
		t.Fatalf("nxt before launch = %#v", nxtEarly)
	}
	unknown := DeriveEntry("20270102", "krx", catalog, sources, failures, holidays)
	if unknown["state"] != "unverified" || unknown["reason"] != "outside_evidence" {
		t.Fatalf("outside evidence = %#v", unknown)
	}
	failed := Object{"bad": Object{"kind": "semantic", "venue": "krx", "start": "20260101", "end": "20260101", "axis": "date"}}
	if got := DeriveEntry("20260101", "krx", catalog, sources, failed, holidays); got["reason"] != "source_review_pending" {
		t.Fatalf("date failure not applied: %#v", got)
	}
	missing := DeriveEntry("20260102", "krx", catalog, Object{}, failures, holidays)
	if missing["reason"] != "source_missing" {
		t.Fatalf("missing source = %#v", missing)
	}
}

func TestScopesContainsAffects(t *testing.T) {
	catalog := testCatalog(anyStrings([]string{"20260101"}))
	scopes := Scopes(catalog, "kasi-publication-2026")
	if len(scopes) != 1 || AsObject(scopes[0])["start"] != "20260101" || AsObject(scopes[0])["axis"] != "date" {
		t.Fatalf("scopes = %#v", scopes)
	}
	if !Contains([]any{"a", "b"}, "b") || Contains([]any{"a"}, "b") {
		t.Fatal("Contains mismatch")
	}
	affected := Object{"kind": "semantic", "venue": "krx", "scopes": scopes}
	if !Affects(affected, "krx", "20260601", "date") || Affects(affected, "krx", "20260601", "schedule") || Affects(affected, "nxt", "20260601", "date") {
		t.Fatal("Affects mismatch")
	}
}

func TestCoverage(t *testing.T) {
	entries := []any{
		Object{"venue": "krx", "date": "20260101", "state": "confirmed_closed", "windows": []any{}},
		Object{"venue": "krx", "date": "20260102", "state": "rule_projected_open", "windows": []any{Object{"window_code": "regular"}}},
		Object{"venue": "krx", "date": "20260103", "state": "unverified", "windows": []any{}},
		Object{"venue": "nxt", "date": "20260102", "state": "rule_projected_open", "windows": []any{}},
	}
	got := Coverage(entries)
	krx := AsObject(got["krx"])
	dateRanges := AsArray(krx["date"])
	scheduleRanges := AsArray(krx["schedule"])
	if len(dateRanges) != 1 || AsObject(dateRanges[0])["start"] != "20260101" || AsObject(dateRanges[0])["end"] != "20260102" {
		t.Fatalf("krx date coverage = %#v", dateRanges)
	}
	if len(scheduleRanges) != 1 || AsObject(scheduleRanges[0])["end"] != "20260102" {
		t.Fatalf("krx schedule coverage = %#v", scheduleRanges)
	}
	nxt := AsObject(got["nxt"])
	if len(AsArray(nxt["date"])) != 1 || len(AsArray(nxt["schedule"])) != 0 {
		t.Fatalf("nxt coverage = %#v", nxt)
	}
}

func TestCalendarDecisionAndCoverage(t *testing.T) {
	verified := "2026-01-02T00:00:00Z"
	entry := Object{
		"venue": "krx", "date": "20260102", "state": "rule_projected_open", "reason": "published_schedule",
		"windows": []any{Object{"window_code": "regular"}},
		"proof":   Object{"kind": "official_schedule_v1", "last_verified_at": verified, "proof_sha256": strings.Repeat("a", 64)},
	}
	c := &Calendar{
		Doc:           Object{"generation_sha256": "gen-1", "failures": Object{}},
		Entries:       map[[2]string]Object{{"krx", "20260102"}: entry},
		Status:        Object{"generation_sha256": "gen-1", "sources": Object{}},
		LocalFailures: Object{},
	}
	now := time.Date(2026, 1, 2, 1, 0, 0, 0, time.UTC)
	got := c.Decision("krx", "20260102", now)
	if got["date_admissible"] != true || got["schedule_admissible"] != true || got["stale"] != false || got["degraded"] != false || got["age_seconds"] != int64(3600) {
		t.Fatalf("decision = %#v", got)
	}
	if got := c.Decision("krx", "20260103", now); got["reason"] != "outside_evidence" || got["date_admissible"] != false {
		t.Fatalf("outside decision = %#v", got)
	}
	if got := c.Decision("krx", "20260102", time.Date(2026, 1, 1, 23, 0, 0, 0, time.UTC)); got["reason"] != "verification_in_future" {
		t.Fatalf("future decision = %#v", got)
	}
	if got := c.Decision("krx", "20260102", time.Date(2026, 1, 4, 1, 0, 0, 0, time.UTC)); got["stale"] != true || got["degraded"] != true {
		t.Fatalf("stale decision = %#v", got)
	}
	c.Status = Object{"generation_sha256": "gen-1", "sources": Object{"src": Object{"venue": "krx", "state": "error"}}}
	if got := c.Decision("krx", "20260102", now); got["degraded"] != true || len(AsObject(got["failures"])) != 1 {
		t.Fatalf("status failure decision = %#v", got)
	}
	entry["proof"] = Object{"last_verified_at": "not-a-time"}
	if got := c.Decision("krx", "20260102", now); got["reason"] != "verification_time_invalid" {
		t.Fatalf("invalid time decision = %#v", got)
	}
	if coverage := c.Coverage(); coverage["krx"] == nil || coverage["nxt"] == nil {
		t.Fatalf("calendar coverage = %#v", coverage)
	}
}

type replayFixture struct {
	files      map[string][]byte
	docPath    string
	rawDir     string
	statusPath string
	contract   string
	generation string
}

func buildReplayFixture(t *testing.T) replayFixture {
	t.Helper()
	const (
		docPath    = "/virtual/official-calendar.json"
		rawDir     = "/virtual/raw"
		statusPath = "/virtual/status.json"
		contract   = "/contracts"
		verifiedAt = "2026-01-02T00:00:00Z"
	)
	files := map[string][]byte{}
	docPathFull := docPath

	krxRaw := testKRXAnnualRaw(t)
	krxHolidays, err := ParseKRXAnnual(krxRaw, "2026")
	if err != nil {
		t.Fatal(err)
	}
	kasiAnnualRaw := []byte(testKASIAnnualHTML("2026"))
	kasiParsed, err := ParseKASI(kasiAnnualRaw, "2026", false)
	if err != nil {
		t.Fatal(err)
	}
	kasiHolidays := anyStrings(kasiParsed["holidays"].([]string))
	kasiPubRaw := []byte(`<input name="search_year" value="2026">2026년 월력요항 <a href="https://www.gwanbo.go.kr/x">g</a>`)
	lawOldRaw := []byte("<html><body>old law</body></html>")
	lawNewRaw := []byte("<html>new law</html>")

	catalog := testCatalog(kasiHolidays)
	sources := Object{}
	holidays := map[string][]string{"2026": krxHolidays}
	addSource := func(id string, src Object, raw []byte, parser string) {
		h := hashutil.SHA256Hex(raw)
		sem, err := Semantic(raw, parser)
		if err != nil {
			t.Fatalf("semantic %s: %v", id, err)
		}
		src["raw_sha256"] = h
		src["semantic_sha256"] = hashutil.SHA256Hex(sem)
		src["request_sha256"] = CanonicalHash(src["request"])
		src["verified_at"] = verifiedAt
		sources[id] = src
		files[rawDir+"/"+h+".json"] = raw
	}
	krxURL := "https://open.krx.co.kr/contents/OPN/99/OPN99000001.jspx"
	krxReq := Object{"method": "POST", "url": krxURL, "body": Object{"search_bas_yy": "2026", "gridTp": "KRX", "pagePath": "/contents/MKD/01/0110/01100305/MKD01100305.jsp"}}
	addSource("krx-annual-2026", Object{
		"id": "krx-annual-2026", "url": krxURL, "parser": "bytes", "request": krxReq,
		"scope": Object{"venue": "krx", "start": "20260101", "end": "20261231"},
	}, krxRaw, "bytes")

	annualURL := "https://astro.kasi.re.kr/kor/life/post/calendarData?search_year=2026"
	addSource("kasi-annual-2026", Object{
		"id": "kasi-annual-2026", "url": annualURL, "parser": "kasi_annual:2026",
		"request": Object{"method": "GET", "url": annualURL, "body": Object{}},
		"scope":   Object{"venue": "nxt", "start": "20260101", "end": "20261231"},
	}, kasiAnnualRaw, "kasi_annual:2026")
	pubURL := "https://astro.kasi.re.kr/kor/life/post/almanac?search_year=2026"
	addSource("kasi-publication-2026", Object{
		"id": "kasi-publication-2026", "url": pubURL, "parser": "kasi_publication:2026",
		"request": Object{"method": "GET", "url": pubURL, "body": Object{}},
		"scope":   Object{"venue": "nxt", "start": "20260101", "end": "20261231"},
	}, kasiPubRaw, "kasi_publication:2026")

	specs := []any{}
	lawURL := "https://example.invalid/law"
	lawSpec := func(id string, raw []byte) {
		req := Object{"method": "GET", "url": lawURL, "body": Object{}}
		scope := Object{"venue": "nxt", "start": "20260101", "end": "20261231"}
		parser := "html"
		sem, err := Semantic(raw, parser)
		if err != nil {
			t.Fatal(err)
		}
		spec := Object{
			"id": id, "url": lawURL, "parser": parser, "request": req, "scope": scope,
			"semantic_sha256": hashutil.SHA256Hex(sem),
		}
		specs = append(specs, spec)
		addSource(id, Object{
			"id": id, "url": lawURL, "parser": parser, "request": req, "scope": scope,
		}, raw, parser)
	}
	lawSpec("law2023-body.html", lawOldRaw)
	lawSpec("law-body.html", lawNewRaw)

	failures := Object{}
	entries := []any{}
	for _, venue := range []string{"krx", "nxt"} {
		for _, day := range DateRange("20260101", "20261231") {
			entries = append(entries, DeriveEntry(day, venue, catalog, sources, failures, holidays))
		}
	}
	contractRaw := []byte(`{"candle":"contract"}`)
	scheduleRaw := []byte(`{"schedule":"contract"}`)
	schemaRaw := []byte(`{"schema":"contract"}`)
	contractHash := hashutil.SHA256Hex(contractRaw)
	scheduleHash := hashutil.SHA256Hex(scheduleRaw)
	schemaHash := hashutil.SHA256Hex(schemaRaw)

	doc := Object{
		"catalog":                  catalog,
		"catalog_sha256":           CanonicalHash(catalog),
		"contract_sha256":          contractHash,
		"coverage":                 Coverage(entries),
		"entries":                  entries,
		"failures":                 failures,
		"generated_at":             "2026-01-02T00:00:00Z",
		"producer_revision":        "test-rev",
		"review_pending":           catalog["review_pending"],
		"schedule_contract_sha256": scheduleHash,
		"schema_sha256":            schemaHash,
		"schema_version":           1,
		"sources":                  sources,
		"timezone":                 "Asia/Seoul",
	}
	identity := CanonicalHash(doc)
	doc["generation_sha256"] = identity
	document, err := json.Marshal(doc)
	if err != nil {
		t.Fatal(err)
	}

	files[docPathFull] = document
	files[statusPath] = []byte(`{"generation_sha256":"` + identity + `","sources":{}}`)
	files[contract+"/candle-slot-contract.json"] = contractRaw
	files[contract+"/domestic-session-contract.json"] = scheduleRaw
	files[contract+"/official-calendar-v1.schema.json"] = schemaRaw
	files[contract+"/fixtures/official-calendar/catalog.json"] = CanonicalJSON(catalog)
	files[contract+"/fixtures/official-calendar/source-manifest.json"] = CanonicalJSON(Object{"assets": specs})
	return replayFixture{
		files: files, docPath: docPathFull, rawDir: rawDir,
		statusPath: statusPath, contract: contract, generation: identity,
	}
}

func replayOptions(f replayFixture) ReplayOptions {
	return ReplayOptions{
		MaxDocumentBytes: 10 << 20,
		OfficialDocPath:  f.docPath,
		RawDirPath:       f.rawDir,
		StatusPath:       f.statusPath,
		ContractDir:      f.contract,
		Read: func(path string) ([]byte, error) {
			raw, ok := f.files[path]
			if !ok {
				return nil, os.ErrNotExist
			}
			return raw, nil
		},
	}
}

func TestReplaySuccess(t *testing.T) {
	f := buildReplayFixture(t)
	c, err := Replay(replayOptions(f))
	if err != nil {
		t.Fatal(err)
	}
	if len(c.Entries) != 730 {
		t.Fatalf("entries = %d, want 730", len(c.Entries))
	}
	if c.Doc["producer_revision"] != "test-rev" || c.Doc["generation_sha256"] != f.generation {
		t.Fatalf("doc = %#v", c.Doc)
	}
	if c.Status["generation_sha256"] != f.generation || len(c.LocalFailures) != 0 {
		t.Fatalf("status=%#v localFailures=%#v", c.Status, c.LocalFailures)
	}
	entry := c.Entries[[2]string{"krx", "20260102"}]
	if entry == nil || entry["state"] != "rule_projected_open" {
		t.Fatalf("krx entry = %#v", entry)
	}
	now := time.Date(2026, 1, 2, 1, 0, 0, 0, time.UTC)
	decision := c.Decision("krx", "20260102", now)
	if decision["date_admissible"] != true || decision["age_seconds"] != int64(3600) {
		t.Fatalf("decision = %#v", decision)
	}
	if cov := c.Coverage(); cov["krx"] == nil || cov["nxt"] == nil {
		t.Fatalf("coverage = %#v", cov)
	}
}

func TestReplayErrors(t *testing.T) {
	// Missing callback and missing document.
	f := buildReplayFixture(t)
	opts := replayOptions(f)
	opts.Read = nil
	if _, err := Replay(opts); err == nil {
		t.Fatal("Replay accepted nil Read callback")
	}
	opts = replayOptions(f)
	delete(f.files, f.docPath)
	if _, err := Replay(opts); err == nil {
		t.Fatal("Replay accepted missing official document")
	}

	// Missing contract/fixture/raw files.
	for _, absent := range []string{
		f.contract + "/candle-slot-contract.json",
		f.contract + "/fixtures/official-calendar/catalog.json",
	} {
		f := buildReplayFixture(t)
		delete(f.files, absent)
		opts := replayOptions(f)
		if _, err := Replay(opts); err == nil {
			t.Fatalf("Replay accepted missing file %s", absent)
		}
	}
	{
		// A missing raw input is a local integrity failure, not a parse error:
		// affected entries differ from the published rows and are quarantined.
		f := buildReplayFixture(t)
		var doc Object
		if err := json.Unmarshal(f.files[f.docPath], &doc); err != nil {
			t.Fatal(err)
		}
		source := AsObject(AsObject(doc["sources"])["law-body.html"])
		removed := f.rawDir + "/" + AsString(source["raw_sha256"]) + ".json"
		delete(f.files, removed)
		c, err := Replay(replayOptions(f))
		if err != nil {
			t.Fatalf("missing raw integrity failure rejected: %v", err)
		}
		if len(c.LocalFailures) == 0 || c.LocalFailures["law-body.html"] == nil {
			t.Fatalf("localFailures = %#v", c.LocalFailures)
		}
	}

	// A re-signed forged entry must still fail derived replay comparison.
	f = buildReplayFixture(t)
	var doc Object
	if err := json.Unmarshal(f.files[f.docPath], &doc); err != nil {
		t.Fatal(err)
	}
	delete(doc, "generation_sha256")
	entries := AsArray(doc["entries"])
	AsObject(AsObject(entries[0])["proof"])["proof_sha256"] = strings.Repeat("0", 64)
	doc["generation_sha256"] = CanonicalHash(doc)
	tampered, err := json.Marshal(doc)
	if err != nil {
		t.Fatal(err)
	}
	f.files[f.docPath] = tampered
	if _, err := Replay(replayOptions(f)); err == nil || !strings.Contains(err.Error(), "official entry mismatch") {
		t.Fatalf("forged official entry err = %v", err)
	}
}

func TestResolveLedger(t *testing.T) {
	verifiedAt := "2026-01-02T00:00:00Z"
	calendar := &Calendar{
		Doc: Object{"generation_sha256": "generation-1", "failures": Object{}},
		Entries: map[[2]string]Object{
			{"krx", "20260102"}: {
				"state": "rule_projected_open",
				"proof": Object{"last_verified_at": verifiedAt, "kind": "official_explicit_v1", "proof_sha256": "proof-id"},
			},
		},
		Status: Object{},
	}
	now := time.Date(2026, 1, 2, 1, 0, 0, 0, time.UTC)
	got := calendar.ResolveLedger("krx", "20260102", now, "unverified")
	if !got.Verified || got.State != "rule_projected_open" || got.Source != PublishedScheduleSource ||
		got.ProofKind != "official_explicit_v1" || got.ProofID != "proof-id" || got.Entry["state"] != "rule_projected_open" ||
		got.Generation != "generation-1" || got.Health["date_admissible"] != true {
		t.Fatalf("verified ResolveLedger = %#v", got)
	}

	unverified := calendar.ResolveLedger("nxt", "20260102", now, "not_verified")
	if unverified.Verified || unverified.State != "not_verified" || unverified.Source != PublishedScheduleSource ||
		unverified.ProofKind != DefaultScheduleProofKind || unverified.ProofID != "" || unverified.Entry != nil ||
		unverified.Generation != "generation-1" || unverified.Health["date_admissible"] != false {
		t.Fatalf("unverified ResolveLedger = %#v", unverified)
	}
}
