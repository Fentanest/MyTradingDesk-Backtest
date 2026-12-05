package handlers

// CALIMP: independent bundle replay, sharing the P1 vectors with Rust/Python.
import (
	"bytes"
	"encoding/json"
	"fmt"
	"path/filepath"
	"slices"
	"sort"
	"strings"
	"time"
)

const calendarImport = "market-calendar-import-v1"
const calendarFrozen = "market-calendar-frozen-v1"

func importPast(market, day string, now time.Time) bool {
	zone := "Asia/Seoul"
	if market == "us" {
		zone = "America/New_York"
	} else if market != "kr" {
		return false
	}
	loc, err := time.LoadLocation(zone)
	d, de := time.Parse("20060102", day)
	return err == nil && de == nil && d.Format("20060102") == day && day < now.In(loc).Format("20060102")
}

// A': compare calendar days in the market zone, including across DST.
func importPastCovered(market, day string, now, checked time.Time) bool {
	if !importPast(market, day, now) {
		return false
	}
	zone := "Asia/Seoul"
	if market == "us" {
		zone = "America/New_York"
	}
	loc, err := time.LoadLocation(zone)
	return err == nil && day <= checked.In(loc).AddDate(0, 0, 7).Format("20060102")
}

func importTagged(e marketCalendarLedgerEntry) bool {
	return e.Proof.Kind == calendarImport || e.Proof.Kind == calendarFrozen || e.Proof.Official != nil && (e.Proof.Official.Entry["kind"] == calendarImport || e.Proof.Official.Entry["kind"] == calendarFrozen)
}
func importHash(v any) string  { return calendarHash(bytes.TrimSuffix(oj(v), []byte("\n"))) }
func importClock(n int) string { return fmt.Sprintf("%02d:%02d:%02d", n/3600, n%3600/60, n%60) }
func importWindow(code string, start, end int) any {
	return officialObject{"window_code": code, "start": importClock(start), "end": importClock(end)}
}
func sortImportWindows(w []any) {
	sort.Slice(w, func(i, j int) bool {
		a, b := oo(w[i]), oo(w[j])
		return osText(a["start"])+osText(a["end"]) < osText(b["start"])+osText(b["end"])
	})
}

// KRX 점심 휴장일은 같은 regular 코드의 창 2개로 온다. L7-D 와 같은 의미로
// 정규장 외곽 하나와 장중 휴장 구간으로 접는다. 원천 창 밖의 보정은 하지 않는다.
func importRegularWindows(ws []any) []any {
	out := []any{}
	for _, w := range ws {
		if oo(w)["window_code"] == "regular" {
			out = append(out, w)
		}
	}
	return out
}
func importCollapseSplitRegular(ws []any) ([]any, string, bool) {
	regular := importRegularWindows(ws)
	if len(regular) != 2 {
		return nil, "", false
	}
	first, second := oo(regular[0]), oo(regular[1])
	if osText(first["end"]) >= osText(second["start"]) {
		return nil, "", false
	}
	out := []any{}
	for _, w := range ws {
		if oo(w)["window_code"] != "regular" {
			out = append(out, w)
		}
	}
	out = append(out, officialObject{"window_code": "regular", "start": osText(first["start"]), "end": osText(second["end"])})
	sortImportWindows(out)
	prev := ""
	for _, w := range out {
		a, z := osText(oo(w)["start"]), osText(oo(w)["end"])
		if a >= z || a < prev {
			return nil, "", false
		}
		prev = z
	}
	return out, osText(first["end"]) + "/" + osText(second["start"]), true
}
func number(v any) int { n, _ := v.(float64); return int(n) }
func (s *MarketCalendarService) importJSON(path string) (officialObject, error) {
	b, e := s.readLedgerReplayFile(path)
	if e != nil {
		return nil, e
	}
	var v officialObject
	e = json.Unmarshal(b, &v)
	return v, e
}

type importBundle struct {
	state, manifest, kr, us, projectionContract officialObject
	rows                                        map[[2]string]officialObject
	hashes                                      map[[2]string]string
	duplicates                                  map[[2]string]bool
}

func (s *MarketCalendarService) importBundle() (*importBundle, error) {
	state, err := s.importJSON(filepath.Join(s.root, "import/state.json"))
	if err != nil {
		return nil, err
	}
	return s.importBundleWithState(state)
}
func (s *MarketCalendarService) importBundleWithState(state officialObject) (*importBundle, error) {
	current := oo(state["current"])
	id := osText(current["bundle"])
	if len(id) != 64 || strings.Trim(id, "0123456789abcdefABCDEF") != "" {
		return nil, fmt.Errorf("bundle identity")
	}
	dir := filepath.Join(s.root, "import/bundles", id)
	raw, err := s.readLedgerReplayFile(filepath.Join(dir, "manifest.json"))
	if err != nil {
		return nil, err
	}
	var m officialObject
	if json.Unmarshal(raw, &m) != nil || calendarHash(raw) != id || m["schema_version"] != float64(1) || m["generation_id"] != current["generation_id"] || oa(m["files"]) == nil || oa(m["scopes"]) == nil {
		return nil, fmt.Errorf("manifest integrity")
	}
	b := &importBundle{state: state, manifest: m, rows: map[[2]string]officialObject{}, hashes: map[[2]string]string{}, duplicates: map[[2]string]bool{}}
	inventory := officialObject{}
	for _, v := range oa(m["files"]) {
		f := oo(v)
		name := fmt.Sprintf("calendar-%d.json", number(f["year"]))
		if f["path"] != name || inventory[name] != nil {
			return nil, fmt.Errorf("file inventory")
		}
		raw, e := s.readLedgerReplayFile(filepath.Join(dir, name))
		if e != nil {
			return nil, e
		}
		var rows []officialObject
		if calendarHash(raw) != f["sha256"] || json.Unmarshal(raw, &rows) != nil {
			return nil, fmt.Errorf("year hash/schema")
		}
		inventory[name] = f["sha256"]
		for _, r := range rows {
			k := [2]string{osText(r["venue"]), osText(r["date"])}
			if b.rows[k] != nil {
				b.duplicates[k] = true
			}
			b.rows[k] = r
			b.hashes[k] = osText(f["sha256"])
		}
	}
	if !oe(inventory, current["files"]) {
		return nil, fmt.Errorf("file inventory mismatch")
	}
	b.kr, err = s.importJSON(filepath.Join(slotContractDir(), "domestic-session-contract.json"))
	if err != nil {
		return nil, err
	}
	b.us, err = s.importJSON(filepath.Join(slotContractDir(), "us-session-contract.json"))
	if err != nil {
		return nil, err
	}
	b.projectionContract, err = s.importJSON(filepath.Join(slotContractDir(), "calendar-projection-contract.json"))
	return b, err
}
func (b *importBundle) scope(venue string, year int) officialObject {
	key := fmt.Sprintf("%s-%d", venue, year)
	if s := oo(oo(b.state["pending_downgrades"])[key]); s != nil && (s["validity"] != "valid" || s["included"] != true) {
		return s
	}
	for _, v := range oa(b.manifest["scopes"]) {
		s := oo(v)
		if s["venue"] == venue && number(s["year"]) == year {
			return s
		}
	}
	return nil
}
func (b *importBundle) forEntry(s *MarketCalendarService, e marketCalendarLedgerEntry, now time.Time, retained map[string]*importBundle) (*importBundle, error) {
	if !importPast(e.Market, e.Date, now) {
		return b, nil
	}
	venues := []string{e.Venue}
	if e.Market == "us" {
		venues = []string{"nyse", "nasdaq"}
	}
	d, err := time.Parse("20060102", e.Date)
	if err != nil {
		return nil, err
	}
	missing := false
	for _, v := range venues {
		scope := b.scope(v, d.Year())
		unpublished := e.Market == "us" && scope["validity"] == "held" && scope["unpublished"] == true && len(oa(scope["unpublished_evidence"])) > 0
		if !unpublished && b.rows[[2]string{v, e.Date}] == nil {
			missing = true
		}
	}
	if !missing {
		return b, nil
	}
	for _, v := range venues {
		scope := b.scope(v, d.Year())
		if scope != nil && (scope["validity"] != "valid" || scope["included"] != true) {
			return nil, fmt.Errorf("retained import scope revoked")
		}
	}
	if e.Proof.Official == nil {
		return nil, fmt.Errorf("retained proof absent")
	}
	id := e.Proof.Official.Generation
	if len(id) != 64 || strings.Trim(id, "0123456789abcdefABCDEF") != "" {
		return nil, fmt.Errorf("retained identity")
	}
	if old := retained[id]; old != nil {
		return old, nil
	}
	m, err := s.importJSON(filepath.Join(s.root, "import/bundles", id, "manifest.json"))
	if err != nil {
		return nil, err
	}
	files := officialObject{}
	for _, fv := range oa(m["files"]) {
		f := oo(fv)
		files[osText(f["path"])] = f["sha256"]
	}
	proof := oo(oo(e.Proof.Official.Entry["projection"])["proof"])
	old, err := s.importBundleWithState(officialObject{"current": officialObject{"bundle": id, "generation_id": m["generation_id"], "files": files, "downloaded_at": proof["downloaded_at"]}})
	if err == nil {
		retained[id] = old
	}
	return old, err
}

func (b *importBundle) usWindow(code string) any {
	for _, v := range oa(b.us["windows"]) {
		w := oo(v)
		if w["code"] == code {
			return importWindow(code, number(w["start_min"])*60, number(w["end_min"])*60)
		}
	}
	return nil
}
func (b *importBundle) projection(market, venue, day string, now time.Time) (officialObject, time.Time, error) {
	fail := func() (officialObject, time.Time, error) {
		return nil, time.Time{}, fmt.Errorf("import projection unavailable")
	}
	d, err := time.Parse("20060102", day)
	if err != nil || d.Format("20060102") != day || (venue == "nxt" && day < "20250304") || !(market == "kr" && (venue == "krx" || venue == "nxt") || market == "us" && venue == "regular") {
		return fail()
	}
	venues := []string{venue}
	if market == "us" {
		venues = []string{"nyse", "nasdaq"}
	}
	used, held := []string{}, []string{}
	rowHashes := []string{}
	fileHashes := map[string]bool{}
	at := now
	grades := officialObject{}
	regularBreak := ""
	var status any
	var windows []any
	for _, v := range venues {
		scope := b.scope(v, d.Year())
		if market == "us" && scope["validity"] == "held" && scope["unpublished"] == true && len(oa(scope["unpublished_evidence"])) > 0 {
			held = append(held, v)
			continue
		}
		checked, e := time.Parse(time.RFC3339Nano, osText(scope["last_checked_at"]))
		downloaded, de := time.Parse(time.RFC3339Nano, osText(oo(b.state["current"])["downloaded_at"]))
		if downloaded.Before(checked) {
			checked = downloaded
		}
		if e != nil || de != nil || scope["validity"] != "valid" || scope["included"] != true || now.Before(checked) || (!importPastCovered(market, day, now, checked) && int64(now.Sub(checked).Seconds()) > 7*24*3600) {
			return fail()
		}
		if checked.Before(at) {
			at = checked
		}
		if grade := osText(scope["basis"]); grade != "" {
			grades[v] = grade
		}
		key := [2]string{v, day}
		r := b.rows[key]
		if r == nil || b.duplicates[key] {
			return fail()
		}
		ws := []any{}
		sessions, ok := r["sessions"].([]any)
		if !ok {
			return fail()
		}
		breakPrefix := osText(b.projectionContract["krx_regular_break_note_prefix"])
		if r["status"] == "closed" && (len(sessions) != 0 || slices.ContainsFunc(oa(r["notes"]), func(note any) bool {
			return strings.HasPrefix(osText(note), breakPrefix)
		})) {
			return fail()
		}
		ignored := oa(oo(b.projectionContract["ignored_source_sessions"])[v])
		for _, sv := range sessions {
			s := oo(sv)
			code := osText(s["code"])
			zone := "Asia/Seoul"
			if market == "us" {
				zone = "America/New_York"
			}
			if s["tz"] != zone {
				return fail()
			}
			if slices.Contains(ignored, any(code)) {
				continue
			}
			if venue == "nxt" && code == "after" {
				code = "after_execution"
			}
			allowed := code == "regular"
			if market == "kr" {
				allowed = venue == "krx" && (code == "regular" || code == "opening_auction" || code == "closing_auction") || venue == "nxt" && (code == "pre" || code == "main" || code == "after_execution")
			}
			start, se := boundaryClock(osText(s["start"]))
			end, ee := boundaryClock(osText(s["end"]))
			if !allowed || se != nil || ee != nil || start >= end {
				return fail()
			}
			ws = append(ws, importWindow(code, start, end))
		}
		if venue == "krx" {
			for _, w := range ws {
				if oo(w)["window_code"] == "closing_auction" {
					for _, reg := range ws {
						if oo(reg)["window_code"] == "regular" && osText(oo(reg)["end"]) > osText(oo(w)["start"]) {
							oo(reg)["end"] = oo(w)["start"]
						}
					}
				}
			}
		}
		sortImportWindows(ws)
		if venue == "krx" && r["status"] == "open" {
			if breakPrefix == "" {
				return fail()
			}
			// 새 세대 번들은 정규장 2창으로 점심 휴장을 표현한다. 메모와 2창이
			// 함께 오면 어느 쪽이 정본인지 알 수 없으므로 그 날만 미확인.
			if len(importRegularWindows(ws)) > 1 {
				hasNote := false
				for _, note := range oa(r["notes"]) {
					if strings.HasPrefix(osText(note), breakPrefix) {
						hasNote = true
					}
				}
				collapsed, value, ok := importCollapseSplitRegular(ws)
				if hasNote || !ok {
					return fail()
				}
				ws, regularBreak = collapsed, value
			}
			for _, note := range oa(r["notes"]) {
				value, ok := strings.CutPrefix(osText(note), breakPrefix)
				if !ok {
					continue
				}
				start, end, paired := strings.Cut(value, "/")
				_, e1 := boundaryClock(start)
				_, e2 := boundaryClock(end)
				valid := false
				for _, w := range ws {
					if oo(w)["window_code"] == "regular" && osText(oo(w)["start"]) < start && start < end && end < osText(oo(w)["end"]) {
						valid = true
					}
				}
				if !paired || e1 != nil || e2 != nil || !valid || regularBreak != "" {
					return fail()
				}
				regularBreak = value
			}
		}
		if market == "kr" {
			prev := ""
			for _, w := range ws {
				a, z := osText(oo(w)["start"]), osText(oo(w)["end"])
				if a >= z || a < prev {
					return fail()
				}
				prev = z
			}
		}
		if len(used) > 0 && (!oe(status, r["status"]) || !oe(windows, ws)) {
			return fail()
		}
		status = r["status"]
		windows = ws
		used = append(used, v)
		rowHashes = append(rowHashes, importHash(r))
		fileHashes[b.hashes[key]] = true
	}
	if len(used) == 0 {
		return fail()
	}
	closed := status == "closed" && len(windows) == 0
	if !closed && (status != "open" || len(windows) == 0 || market == "us" && len(windows) != 1) {
		return fail()
	}
	special := false
	unknown := []string{"daytime_previous", "daytime_current"}
	if !closed {
		if market == "kr" {
			bounds := oc(b.kr["boundaries"])
			sel := oo(b.kr["effective_selector"])
			rules := oa(sel["rules"])
			if len(rules) == 0 {
				return fail()
			}
			if day < strings.ReplaceAll(osText(oo(rules[0])["effective_from"]), "-", "") {
				for k, v := range oo(oo(sel["legacy_overrides"])["boundaries"]) {
					bounds[k] = v
				}
			}
			required := []any{}
			for _, wv := range oa(oo(b.kr["official_windows"])[venue]) {
				w := oo(wv)
				code := osText(w["code"])
				if venue == "krx" && (code == "regular" || code == "opening_auction" || code == "closing_auction") || venue == "nxt" && (code == "pre" || code == "main" || code == "after_execution") {
					required = append(required, importWindow(code, number(bounds[osText(w["start_boundary"])]), number(bounds[osText(w["end_boundary"])])))
				}
			}
			sortImportWindows(required)
			special = regularBreak != "" || !oe(required, windows)
		} else {
			special = !oe(windows[0], b.usWindow("regular"))
			if special {
				reg := windows[0]
				windows = []any{reg}
				after := oo(b.projectionContract["us_early_close_after"])
				early := oo(reg)["end"] == after["start"]
				if early && oo(reg)["start"] == oo(b.usWindow("regular"))["start"] {
					windows = []any{b.usWindow("premarket"), reg}
				} else {
					unknown = append(unknown, "premarket")
				}
				start, e1 := boundaryClock(osText(after["start"]))
				end, e2 := boundaryClock(osText(after["end"]))
				if e1 != nil || e2 != nil || start >= end {
					return fail()
				}
				if early {
					windows = append(windows, importWindow("after", start, end))
				} else {
					unknown = slices.Insert(unknown, 1, "after")
				}
			}
		}
	}
	state, reason := "confirmed_open", "external_open"
	if closed {
		state, reason = "confirmed_closed", "external_closed"
	}
	hashes := []string{}
	for h := range fileHashes {
		hashes = append(hashes, h)
	}
	sort.Strings(hashes)
	r := officialObject{"market": market, "venue": venue, "date": day, "state": state, "reason": reason, "special": special, "windows": windows, "boundary_overrides": nil, "proof": officialObject{"kind": calendarImport, "generation_id": b.manifest["generation_id"], "file_sha256": hashes, "source_row_sha256": rowHashes, "converter_version": "calimp-p1-v1", "downloaded_at": oo(b.state["current"])["downloaded_at"]}}
	if len(grades) > 0 {
		oo(r["proof"])["source_grades"] = grades
	}
	if regularBreak != "" {
		r["regular_break"] = regularBreak
	}
	if special {
		zone := "Asia/Seoul"
		if market == "us" {
			zone = "America/New_York"
		}
		r["boundary_overrides"] = officialObject{"timezone": zone, "windows": windows}
	}
	if market == "us" {
		r["us_source"], r["us_unpublished"] = used, held
		if special {
			r["unverified_windows"] = unknown
		}
	}
	return r, at, nil
}
func importEntry(material officialObject, generation string) (marketCalendarLedgerEntry, error) {
	row := oo(material["projection"])
	e := marketCalendarLedgerEntry{Market: osText(row["market"]), Venue: osText(row["venue"]), Date: osText(row["date"]), State: osText(row["state"]), Source: "official:" + osText(material["kind"])}
	e.Basis = calendarBasis(e.State)
	e.Proof = canonicalCalendarProof(marketCalendarProof{Kind: osText(material["kind"])})
	e.Proof.ProofID = importHash(material)
	e.Proof.Official = &officialEvidence{Generation: generation, Entry: material, verified: true}
	if material["kind"] == calendarImport && row["special"] == true {
		c, err := loadSlotContract()
		if err != nil {
			return e, err
		}
		b := &boundaryOverrides{Timezone: osText(oo(row["boundary_overrides"])["timezone"]), ContractSHA256: c.BoundaryProofCompatibility.WriteSHA256}
		if err = json.Unmarshal(oj(row["windows"]), &b.Windows); err != nil {
			return e, err
		}
		e.Proof.SourceRefs = []string{"shared/market-calendar/import/bundles/" + generation + "/manifest.json"}
		e.Proof.SourceRowHashes = []string{generation}
		b.ProofID = boundaryProofID(e.Market, e.Venue, e.Date, b, e.Proof.SourceRefs, e.Proof.SourceRowHashes)
		e.BoundaryOverrides = b
		if err = c.validate(e); err != nil {
			return e, err
		}
	}
	return e, nil
}
func (s *MarketCalendarService) frozenDocument() (officialObject, error) {
	d, err := s.importJSON(filepath.Join(s.root, "frozen-history.json"))
	if err != nil {
		return nil, err
	}
	id := d["content_sha256"]
	delete(d, "content_sha256")
	at, e := time.Parse(time.RFC3339Nano, osText(d["migrated_at"]))
	c, ce := loadSlotContract()
	if importHash(d) != id || d["kind"] != calendarFrozen || d["cutoff"] != "20260101" || e != nil || time.Now().Before(at) || ce != nil || d["slot_contract_sha256"] != c.hash || calendarHash([]byte(osText(d["original_binding_raw"]))) != d["original_binding_sha256"] {
		return nil, fmt.Errorf("frozen integrity")
	}
	seen := map[string]bool{}
	for _, v := range oa(d["entries"]) {
		r := oo(v)
		p := oo(r["projection"])
		day := osText(p["date"])
		key := osText(p["market"]) + "/" + osText(p["venue"]) + "/" + day
		date, e := time.Parse("20060102", day)
		if e != nil || date.Format("20060102") != day || day >= "20260101" || r["kind"] != calendarFrozen || seen[key] {
			return nil, fmt.Errorf("frozen range/duplicate")
		}
		seen[key] = true
	}
	d["content_sha256"] = id
	return d, nil
}
func (s *MarketCalendarService) replayImported(l *marketCalendarLedger) {
	// Contract replacement must invalidate admitted cached rows, including a
	// frozen-only ledger whose live bundle would otherwise not read these files.
	for _, e := range l.Entries {
		if importTagged(e) {
			for _, name := range []string{"candle-slot-contract.json", "domestic-session-contract.json", "us-session-contract.json", "calendar-projection-contract.json"} {
				_, _ = s.readLedgerReplayFile(filepath.Join(slotContractDir(), name))
			}
			break
		}
	}
	var b *importBundle
	var be error
	var f officialObject
	var fe error
	for _, e := range l.Entries {
		if e.Proof.Kind == calendarImport && b == nil && be == nil {
			b, be = s.importBundle()
		}
		if e.Proof.Kind == calendarFrozen && f == nil && fe == nil {
			f, fe = s.frozenDocument()
		}
	}
	retained := map[string]*importBundle{}
	now := time.Now()
	for i, e := range l.Entries {
		if !importTagged(e) {
			continue
		}
		var material officialObject
		generation := ""
		if e.Proof.Kind == calendarImport && b != nil {
			source, err := b.forEntry(s, e, now, retained)
			if err == nil {
				r, at, err := source.projection(e.Market, e.Venue, e.Date, now)
				if err == nil {
					material = officialObject{"kind": calendarImport, "projection": r, "last_valid_checked_at": at.Format(time.RFC3339Nano)}
					generation = osText(oo(source.state["current"])["bundle"])
				}
			}
		}
		if e.Proof.Kind == calendarFrozen && f != nil {
			for _, v := range oa(f["entries"]) {
				r := oo(v)
				p := oo(r["projection"])
				if p["market"] == e.Market && p["venue"] == e.Venue && p["date"] == e.Date {
					material = r
					generation = osText(f["content_sha256"])
				}
			}
		}
		// Rust serializes +00:00 while Go defaults to Z; retain exact checked bytes only after equality of instants.
		if material != nil && e.Proof.Official != nil && e.Proof.Kind == calendarImport {
			want, _ := time.Parse(time.RFC3339Nano, osText(material["last_valid_checked_at"]))
			have, err := time.Parse(time.RFC3339Nano, osText(e.Proof.Official.Entry["last_valid_checked_at"]))
			if err == nil && want.Equal(have) {
				material["last_valid_checked_at"] = e.Proof.Official.Entry["last_valid_checked_at"]
			}
		}
		if material != nil {
			want, err := importEntry(material, generation)
			if err == nil && oe(oc(want), oc(e)) {
				l.Entries[i] = want
				continue
			}
		}
		e.State, e.Basis = calendarUnverified, calendarUnverified
		e.BoundaryOverrides = nil
		if e.Proof.Official != nil {
			e.Proof.Official.verified = false
		}
		l.Entries[i] = e
	}
}

// Boundary readers use normalized published windows; frozen records preserve resolutions.
func officialWindows(e marketCalendarLedgerEntry) []any {
	if e.Proof.Official == nil {
		return nil
	}
	p := e.Proof.Official.Entry
	if e.Proof.Kind == calendarImport {
		return oa(oo(p["projection"])["windows"])
	}
	if e.Proof.Kind == calendarFrozen {
		out := []any{}
		for _, v := range oa(p["resolved_windows"]) {
			w := oo(v)
			out = append(out, importWindow(osText(w["code"]), number(w["start"]), number(w["end"])))
		}
		return out
	}
	return oa(p["windows"])
}

// Import diagnostics judge from the validated generation metadata. The bundle
// is read and the ledger rows are scanned once when the generation is built,
// never again on each health probe.
func (s *MarketCalendarService) importReadiness(now time.Time) officialObject {
	g, err := s.currentLedgerGeneration()
	if err != nil {
		// The failure path reads state/bundle without a generation. Hold the
		// same lock so it cannot race a concurrent generation's files map.
		s.ledgerMu.Lock()
		out := s.buildImportReadiness(nil).output(now)
		s.ledgerMu.Unlock()
		out["reason"] = err.Error()
		return out
	}
	return g.importReadiness.output(now)
}

type importReadinessSnapshot struct {
	state          officialObject
	scopes         map[string]officialObject
	bundleOK       bool
	bundleErr      string
	ledgerOK       bool
	rows           int
	legacy         int
	never          int
	intervalRows   int
	admittedStarts []int64
	admittedEnds   []int64
	warningStarts  []int64
	warningEnds    []int64
}

const readinessMaxTime int64 = 1 << 62

func (s *MarketCalendarService) buildImportReadiness(ledger *marketCalendarLedger) *importReadinessSnapshot {
	snap := &importReadinessSnapshot{scopes: map[string]officialObject{}}
	state, err := s.importJSON(filepath.Join(s.root, "import/state.json"))
	if err == nil {
		snap.state = state
	} else {
		snap.bundleErr = err.Error()
	}
	if snap.state != nil {
		b, berr := s.importBundleWithState(snap.state)
		if berr != nil {
			snap.bundleErr = berr.Error()
		} else {
			snap.bundleOK = true
			for _, v := range oa(b.manifest["scopes"]) {
				r := oo(v)
				key := fmt.Sprintf("%s-%d", osText(r["venue"]), number(r["year"]))
				snap.scopes[key] = b.scope(osText(r["venue"]), number(r["year"]))
			}
			for key, v := range oo(snap.state["pending_downgrades"]) {
				r := oo(v)
				if r["validity"] != "valid" || r["included"] != true {
					snap.scopes[key] = r
				}
			}
		}
	}
	if ledger != nil {
		snap.ledgerOK = true
		snap.rows = len(ledger.Entries)
		snap.countRows(ledger)
		sort.Slice(snap.admittedStarts, func(i, j int) bool { return snap.admittedStarts[i] < snap.admittedStarts[j] })
		sort.Slice(snap.admittedEnds, func(i, j int) bool { return snap.admittedEnds[i] < snap.admittedEnds[j] })
		sort.Slice(snap.warningStarts, func(i, j int) bool { return snap.warningStarts[i] < snap.warningStarts[j] })
		sort.Slice(snap.warningEnds, func(i, j int) bool { return snap.warningEnds[i] < snap.warningEnds[j] })
	}
	return snap
}

// countRows stores only time-invariant admission/warning boundaries. The
// health response evaluates them at the caller's now, so an age crossing while
// the generation is valid is never frozen.
func (snap *importReadinessSnapshot) countRows(ledger *marketCalendarLedger) {
	for _, e := range ledger.Entries {
		p := e.Proof.Official
		var at time.Time
		var midnight int64
		var covered bool
		importAtOK := false
		if e.Proof.Kind == calendarImport && p != nil {
			parsed, err := time.Parse(time.RFC3339Nano, osText(p.Entry["last_valid_checked_at"]))
			if err == nil {
				zone := "Asia/Seoul"
				if e.Market == "us" {
					zone = "America/New_York"
				}
				if loc, err := time.LoadLocation(zone); err == nil {
					if day, err := time.ParseInLocation("20060102", e.Date, loc); err == nil {
						at, midnight, covered, importAtOK = parsed, time.Date(day.Year(), day.Month(), day.Day()+1, 0, 0, 0, 0, loc).Unix(), e.Date <= parsed.In(loc).AddDate(0, 0, 7).Format("20060102"), true
						// Warnings are admission-independent: the old health
						// counted stale import proofs even when unverified.
						warnStart := at.Unix() + 48*3600 + 1
						if covered {
							if warnStart < midnight {
								snap.pushWarning(warnStart, midnight)
							}
						} else {
							snap.pushWarning(warnStart, readinessMaxTime)
						}
					}
				}
			}
		}
		if !importTagged(e) {
			snap.legacy++
			if calendarConfirmed(e.State) && e.Proof.ProofID != "" && snap.pushAdmitted(readinessMinTime(), readinessMaxTime) {
				snap.intervalRows++
			} else {
				snap.never++
			}
			continue
		}
		if p == nil || !p.verified || e.State == calendarUnverified {
			snap.never++
			continue
		}
		rowValid := false
		switch e.Proof.Kind {
		case calendarFrozen:
			rowValid = snap.pushAdmitted(readinessMinTime(), readinessMaxTime)
		case calendarImport:
			if !importAtOK {
				snap.never++
				continue
			}
			atTs := at.Unix()
			if atTs >= midnight {
				rowValid = snap.pushAdmitted(atTs, readinessMaxTime)
			} else {
				end := atTs + 7*24*3600 + 1
				if end < midnight {
					rowValid = snap.pushAdmitted(atTs, end) || rowValid
					rowValid = snap.pushAdmitted(midnight, readinessMaxTime) || rowValid
				} else {
					rowValid = snap.pushAdmitted(atTs, midnight) || rowValid
					rowValid = snap.pushAdmitted(midnight, readinessMaxTime) || rowValid
				}
			}
		default:
			at, err := time.Parse(time.RFC3339Nano, osText(oo(p.Entry["proof"])["last_verified_at"]))
			if err != nil {
				snap.never++
				continue
			}
			rowValid = snap.pushAdmitted(at.Unix(), readinessMaxTime)
		}
		if rowValid {
			snap.intervalRows++
		} else {
			snap.never++
		}
	}
}

func readinessMinTime() int64 { return -readinessMaxTime }

func (snap *importReadinessSnapshot) pushAdmitted(start, end int64) bool {
	if start >= end {
		return false
	}
	snap.admittedStarts = append(snap.admittedStarts, start)
	if end < readinessMaxTime {
		snap.admittedEnds = append(snap.admittedEnds, end)
	}
	return true
}

func (snap *importReadinessSnapshot) pushWarning(start, end int64) {
	if start >= end {
		return
	}
	snap.warningStarts = append(snap.warningStarts, start)
	if end < readinessMaxTime {
		snap.warningEnds = append(snap.warningEnds, end)
	}
}

func activeIntervals(starts, ends []int64, now int64) int {
	return sort.Search(len(starts), func(i int) bool { return starts[i] > now }) -
		sort.Search(len(ends), func(i int) bool { return ends[i] > now })
}

func (snap *importReadinessSnapshot) output(now time.Time) officialObject {
	state := snap.state
	if state == nil {
		state = officialObject{}
	}
	current, attempt := oo(state["current"]), oo(state["last_attempt"])
	out := officialObject{"status": "input_unavailable", "reader": calendarImport,
		"publication_status": "unpublished", "generation_id": current["generation_id"],
		"manifest_sha256": current["bundle"], "last_attempt": state["last_attempt"],
		"last_success_download_at": state["last_success_download_at"],
		"last_error":               attempt["error"], "latest_manifest": state["latest_manifest"],
		"bundle_status": "unavailable", "bundle_error": nil}
	if snap.bundleErr != "" {
		out["bundle_error"] = snap.bundleErr
	} else if snap.bundleOK {
		out["bundle_status"] = "validated"
	}
	sources := []any{}
	keys := make([]string, 0, len(snap.scopes))
	for key := range snap.scopes {
		keys = append(keys, key)
	}
	sort.Strings(keys)
	for _, key := range keys {
		r := snap.scopes[key]
		checked, ce := time.Parse(time.RFC3339Nano, osText(r["last_checked_at"]))
		downloaded, de := time.Parse(time.RFC3339Nano, osText(current["downloaded_at"]))
		if downloaded.Before(checked) {
			checked = downloaded
		}
		var at, age any
		freshness := "unverified"
		if ce == nil && de == nil {
			at, age = checked.Format(time.RFC3339Nano), int64(now.Sub(checked).Seconds())
			if r["validity"] == "valid" && r["included"] == true && !now.Before(checked) {
				freshness = "fresh"
				if int64(now.Sub(checked).Seconds()) > 7*24*3600 {
					freshness = "expired"
				} else if int64(now.Sub(checked).Seconds()) > 48*3600 {
					freshness = "warning"
				}
			}
		}
		sources = append(sources, officialObject{"venue": r["venue"], "year": r["year"],
			"validity": r["validity"], "included": r["included"],
			"last_valid_checked_at": oo(oo(state["scope_success"])[key])["last_valid_checked_at"],
			"checked_at":            at, "age_seconds": age, "freshness": freshness,
			"unpublished": r["unpublished"], "unpublished_evidence": r["unpublished_evidence"], "reason": r["reason"]})
	}
	out["sources"] = sources
	if !snap.ledgerOK {
		return out
	}
	nowUnix := now.Unix()
	unverified := snap.never + snap.intervalRows - activeIntervals(snap.admittedStarts, snap.admittedEnds, nowUnix)
	warnings := activeIntervals(snap.warningStarts, snap.warningEnds, nowUnix)
	out["publication_status"] = "published"
	out["status"] = "ready"
	if unverified > 0 {
		out["status"] = "degraded"
	}
	out["rows"], out["legacy_rows"], out["unverified"], out["warnings"] = snap.rows, snap.legacy, unverified, warnings
	return out
}
