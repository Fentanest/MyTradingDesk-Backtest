package handlers

import (
	"encoding/json"
	"fmt"
	"os"
	"path/filepath"
	"sort"
	"strconv"
	"strings"
	"time"
)

// P1 test support (2026-10-22): these readers served the removed WTS consumers
// (order sessions, desk freshness). They are no longer reachable from main, so
// they live here only to let the live calendar writer and status tests inspect
// the durable ledger they write.

// Exact venue consumer seam for N2. Reason strings survive instead of silently
// falling back when the calendar is unavailable.
func (s *MarketCalendarService) MarketDateEntry(market, venue, date string) (marketCalendarLedgerEntry, error) {
	var empty marketCalendarLedgerEntry
	if parsed, err := time.ParseInLocation("20060102", date, time.UTC); err != nil || parsed.Format("20060102") != date {
		return empty, fmt.Errorf("invalid calendar date")
	}
	ledger, e := s.readMarketLedger()
	if e != nil {
		return empty, e
	}
	contract, e := loadSlotContract()
	if e != nil {
		return empty, e
	}
	var found *marketCalendarLedgerEntry
	for _, entry := range ledger.Entries {
		if entry.Market == market && entry.Venue == venue && entry.Date == date {
			if found != nil {
				return empty, fmt.Errorf("duplicate calendar date")
			}
			copy := entry
			found = &copy
		}
	}
	if market == "kr" && venue == "nxt" && (found == nil || !importTagged(*found)) {
		c, e := readNxtCutover(s.root)
		_, officialErr := readOfficialBinding(filepath.Dir(filepath.Dir(s.root)), os.ReadFile)
		if officialErr != nil && (e != nil || date > c.Watermark) {
			return empty, fmt.Errorf("nxt_calendar_unready")
		}
	}
	if found != nil && market == "kr" && venue == "nxt" {
		if _, err := readOfficialBinding(filepath.Dir(filepath.Dir(s.root)), os.ReadFile); err == nil && !officialAdmitted(*found) {
			return empty, fmt.Errorf("official date unverified")
		}
	}
	if found != nil && officialTagged(*found) && !officialAdmitted(*found) {
		return empty, fmt.Errorf("official date unverified")
	}
	if found == nil || (!calendarConfirmed(found.State) && !officialAdmitted(*found)) || found.Proof.ProofID == "" {
		return empty, fmt.Errorf("calendar_unverified")
	}
	if e = contract.validate(*found); e != nil {
		return empty, e
	}
	return *found, nil
}

// MarketBoundaryEntry is N2's boundary consumer seam. A legacy open-date seed
// has no exchange boundary history, so ordinary hours cannot be assumed on an
// unverified early-close date. MarketDateEntry preserves date-only consumers.
func (s *MarketCalendarService) MarketBoundaryEntry(market, venue, date string) (marketCalendarLedgerEntry, error) {
	entry, err := s.MarketDateEntry(market, venue, date)
	if err != nil {
		return entry, err
	}
	if officialAdmitted(entry) && strings.HasSuffix(entry.State, "open") && len(officialWindows(entry)) == 0 {
		return entry, fmt.Errorf("boundary_history_unverified")
	}
	if entry.State == calendarConfirmedOpen && entry.BoundaryOverrides == nil && !officialAdmitted(entry) && !(market == "kr" && venue == "nxt") {
		return entry, fmt.Errorf("boundary_history_unverified")
	}
	return entry, nil
}

func (s *MarketCalendarService) krDays() ([]calendarDayEvidence, error) {
	ledger, err := s.readMarketLedger()
	if err != nil {
		return nil, err
	}
	days := make(map[string]calendarDayEvidence)
	for _, entry := range ledger.Entries {
		if entry.Market != "kr" || entry.Venue != "krx" || len(entry.Date) != 8 {
			continue
		}
		if entry.State == calendarUnverified || officialTagged(entry) && !officialAdmitted(entry) {
			continue
		}
		if entry.Proof.ProofID == "" || entry.Source == "" {
			return nil, fmt.Errorf("canonical market calendar entry lacks proof/source")
		}
		openYN := ""
		switch entry.State {
		case calendarConfirmedOpen:
			openYN = "Y"
		case calendarConfirmedClosed:
			openYN = "N"
		case calendarRuleOpen, calendarRuleClosed:
			if !officialAdmitted(entry) {
				continue
			}
			openYN = "N"
			if entry.State == calendarRuleOpen {
				openYN = "Y"
			}
		case calendarUnverified:
			continue
		default:
			return nil, fmt.Errorf("canonical market calendar entry has unknown state %q", entry.State)
		}
		if _, exists := days[entry.Date]; exists {
			return nil, fmt.Errorf("canonical market calendar has duplicate KR date %s", entry.Date)
		}
		days[entry.Date] = calendarDayEvidence{
			Date: entry.Date, OpenYN: openYN, Source: entry.Source, ProofID: entry.Proof.ProofID,
		}
	}
	out := make([]calendarDayEvidence, 0, len(days))
	for _, day := range days {
		out = append(out, day)
	}
	sort.Slice(out, func(i, j int) bool { return out[i].Date < out[j].Date })
	return out, nil
}

func krProviderEntries(root, ref string, r calendarProviderRecord) ([]marketCalendarLedgerEntry, error) {
	return krProviderEntriesWithRead(root, ref, r, os.ReadFile)
}

func asInt(v any) int {
	switch x := v.(type) {
	case int:
		return x
	case int64:
		return int(x)
	case float64:
		return int(x)
	case float32:
		return int(x)
	case json.Number:
		n, _ := x.Int64()
		return int(n)
	case string:
		s := strings.TrimSpace(strings.ReplaceAll(x, ",", ""))
		if s == "" {
			return 0
		}
		if strings.Contains(s, ".") {
			f, _ := strconv.ParseFloat(s, 64)
			return int(f)
		}
		n, _ := strconv.Atoi(s)
		return n
	default:
		return 0
	}
}
