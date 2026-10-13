package handlers

// CAL-0a mirrors Rust weekend_rules.rs. The source reference is canonical rule
// material, not a file path. No local-clock or NXT watermark exceptions apply.
import (
	"encoding/json"
	"fmt"
	"path/filepath"
	"reflect"
	"strings"
	"time"
)

const weekendRuleKind = "calendar_rule_confirmed_weekend"
const weekendRulePrefix = "calendar-rule:weekend|"

// Native counterpart of nxt_calendar.page_dates. Missing/null trade fields
// are not zero rows, and only registDt may differ outside the trade fields.
func nxtPageDates(raw []byte) (map[string]bool, error) {
	var payload struct {
		Rows []map[string]any `json:"dailyInfoList"`
	}
	if err := json.Unmarshal(raw, &payload); err != nil || payload.Rows == nil {
		return nil, fmt.Errorf("NXT response schema")
	}
	tradeFields := []string{"preIsuCnt", "preAccTrval", "preAccTdQty", "mainIsuCnt", "mainAccTrval", "mainAccTdQty", "aftIsuCnt", "aftAccTrval", "aftAccTdQty", "totalIsuCnt", "totalAccTrval", "totalAccTdQty", "mktShr"}
	dates, emptyRows := map[string]bool{}, map[string]bool{}
	metadata := map[string]map[string]any{}
	for _, row := range payload.Rows {
		date, ok := row["aggDd"].(string)
		parsed, err := time.Parse("20060102", date)
		if !ok || err != nil || parsed.Format("20060102") != date {
			return nil, fmt.Errorf("NXT invalid date")
		}
		empty := true
		for _, field := range tradeFields {
			value, numeric := row[field].(float64)
			empty = empty && numeric && value == 0
			delete(row, field)
		}
		delete(row, "registDt")
		if dates[date] && (!(empty || emptyRows[date]) || !reflect.DeepEqual(metadata[date], row)) {
			return nil, fmt.Errorf("NXT duplicate calendar date: conflicting rows")
		}
		if !dates[date] || !empty {
			emptyRows[date], metadata[date] = empty, row
		}
		dates[date] = true
	}
	for date, empty := range emptyRows {
		if empty {
			count := 0
			for _, row := range payload.Rows {
				if row["aggDd"] == date {
					count++
				}
			}
			if count > 1 {
				return nil, fmt.Errorf("NXT duplicate calendar date: conflicting rows")
			}
		}
	}
	return dates, nil
}

func weekendRuleTagged(e marketCalendarLedgerEntry) bool {
	if e.Proof.Kind == weekendRuleKind || e.Source == "calendar-rule:weekend" {
		return true
	}
	for _, r := range e.Proof.SourceRefs {
		if strings.HasPrefix(r, weekendRulePrefix) {
			return true
		}
	}
	return false
}

func weekendRule(market, venue, date, start, end string) (marketCalendarLedgerEntry, error) {
	var e marketCalendarLedgerEntry
	zone := ""
	if market == "kr" && (venue == "krx" || venue == "nxt") {
		zone = "Asia/Seoul"
	}
	if market == "us" && venue == "regular" {
		zone = "America/New_York"
	}
	if zone == "" {
		return e, fmt.Errorf("weekend axis")
	}
	for _, d := range []string{date, start, end} {
		t, err := time.Parse("20060102", d)
		if err != nil || t.Format("20060102") != d {
			return e, fmt.Errorf("weekend date")
		}
	}
	day, _ := time.Parse("20060102", date)
	if start > date || date > end || (day.Weekday() != time.Saturday && day.Weekday() != time.Sunday) {
		return e, fmt.Errorf("weekend range/day")
	}
	material := strings.Join([]string{"calendar-rule:weekend", "v1", market, venue, zone, start, end, date}, "|")
	e = marketCalendarLedgerEntry{Market: market, Venue: venue, Date: date, State: calendarConfirmedClosed, Basis: "confirmed", Source: "calendar-rule:weekend",
		Proof: canonicalCalendarProof(marketCalendarProof{Kind: weekendRuleKind, SourceRefs: []string{material}, SourceRowHashes: []string{calendarHash([]byte(material))}})}
	return e, nil
}

func restoreWeekendRules(e marketCalendarLedgerEntry) ([]marketCalendarLedgerEntry, error) {
	if canonicalCalendarProof(e.Proof).ProofID != e.Proof.ProofID {
		return nil, fmt.Errorf("weekend proof identity")
	}
	rules := []marketCalendarLedgerEntry{}
	for _, ref := range e.Proof.SourceRefs {
		if !strings.HasPrefix(ref, weekendRulePrefix) {
			continue
		}
		p := strings.Split(ref, "|")
		if len(p) != 8 || p[1] != "v1" || p[2] != e.Market || p[3] != e.Venue || p[7] != e.Date {
			return nil, fmt.Errorf("weekend coordinate/revision")
		}
		rule, err := weekendRule(p[2], p[3], p[7], p[5], p[6])
		if err != nil || rule.Proof.SourceRefs[0] != ref || !containsString(e.Proof.SourceRowHashes, rule.Proof.SourceRowHashes[0]) {
			return nil, fmt.Errorf("weekend material")
		}
		rules = append(rules, rule)
	}
	if len(rules) == 0 || e.Basis != calendarBasis(e.State) {
		return nil, fmt.Errorf("weekend missing/basis")
	}
	if e.Proof.Kind == weekendRuleKind && (len(rules) != 1 || !reflect.DeepEqual(e, rules[0])) {
		return nil, fmt.Errorf("weekend standalone")
	}
	return rules, nil
}

func (s *MarketCalendarService) replayKRWeekendComponents(e marketCalendarLedgerEntry) ([]marketCalendarLedgerEntry, error) {
	root := filepath.Dir(filepath.Dir(s.root))
	out := []marketCalendarLedgerEntry{}
	if e.Venue == "krx" {
		for _, ref := range e.Proof.ProviderRecordRefs {
			prefix := "shared/market-calendar/provider-cache/kis-kr/"
			if !strings.HasPrefix(ref, prefix) || strings.Contains(strings.TrimPrefix(ref, prefix), "/") {
				continue
			}
			raw, err := s.readLedgerReplayFile(filepath.Join(root, ref))
			if calendarReadIO(err) {
				return nil, err
			}
			if err != nil {
				continue
			}
			var r calendarProviderRecord
			if json.Unmarshal(raw, &r) != nil || !calendarVersion(PROVIDER_CACHE_READ_VERSIONS, r.SchemaVersion) {
				continue
			}
			p := providerCalendarProof("kis_ctca0903r_opnd_yn", []string{ref}, []calendarProviderRecord{r})
			if !calendarProofBound(p, e.Proof) {
				continue
			}
			components, err := s.krProviderEntries(root, ref, r)
			if err != nil {
				return nil, err
			}
			for _, c := range components {
				if c.Date == e.Date {
					out = append(out, c)
				}
			}
		}
	} else if e.Venue == "nxt" {
		// Candidate directions are retained only when their original proof material
		// is a subset of the published union and every referenced raw still hashes.
		raw, err := s.readLedgerReplayFile(filepath.Join(root, "nxt-archiver/calendar-candidate.json"))
		if calendarReadIO(err) {
			return nil, err
		}
		if err != nil {
			return out, nil
		}
		var candidate struct {
			SchemaVersion int                         `json:"schema_version"`
			Entries       []marketCalendarLedgerEntry `json:"entries"`
		}
		if json.Unmarshal(raw, &candidate) != nil || candidate.SchemaVersion != 2 {
			return out, nil
		}
		for _, c := range candidate.Entries {
			if c.Market != e.Market || c.Venue != e.Venue || c.Date != e.Date || !calendarProofBound(c.Proof, e.Proof) || len(c.Proof.SourceRefs) == 0 || len(c.Proof.SourceRefs) != len(c.Proof.SourceRowHashes) {
				continue
			}
			if c.State == calendarConfirmedClosed && !containsString([]string{"nxt_holiday_rule", "nxt_closure_notice", "nxt_saturday_rule", "nxt_labour_day_rule", "nxt_year_end_rule"}, c.Proof.Kind) {
				continue
			}
			valid := true
			openDate := false
			for i, ref := range c.Proof.SourceRefs {
				h := c.Proof.SourceRowHashes[i]
				if ref != "nxt-archiver/calendar-raw/"+h+".json" || len(h) != 64 {
					valid = false
					break
				}
				b, err := s.readLedgerReplayFile(filepath.Join(root, ref))
				if calendarReadIO(err) {
					return nil, err
				}
				if err != nil || calendarHash(b) != h {
					valid = false
					break
				}
				if c.State == calendarConfirmedOpen && c.Proof.Kind == "nxt_daily_list" {
					dates, err := nxtPageDates(b)
					if err != nil {
						valid = false
						break
					}
					openDate = openDate || dates[c.Date]
				}
			}
			if c.State == calendarConfirmedOpen && c.Proof.Kind == "nxt_daily_list" && !openDate {
				valid = false
			}
			if valid {
				c.Basis = calendarBasis(c.State)
				out = append(out, c)
			}
		}
	}
	return out, nil
}
