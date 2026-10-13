package handlers

// CAL-0f: replay immutable first-page bytes, never cached Days or a later page.
import (
	"encoding/json"
	"fmt"
	"os"
	"path/filepath"
	"strings"
	"time"
)

const krProviderPrefix = "shared/market-calendar/provider-cache/kis-kr/"

func krProviderTagged(e marketCalendarLedgerEntry) bool {
	if e.Market != "kr" || e.Venue != "krx" {
		return false
	}
	for _, ref := range e.Proof.ProviderRecordRefs {
		if strings.HasPrefix(ref, krProviderPrefix) {
			return true
		}
	}
	return false
}

func parseKRCalendarPage(raw []byte) ([]calendarDayEvidence, error) {
	var payload struct {
		Code   string          `json:"rt_cd"`
		Output json.RawMessage `json:"output"`
	}
	if json.Unmarshal(raw, &payload) != nil || payload.Code != "0" {
		return nil, fmt.Errorf("KIS KR unsuccessful object")
	}
	var rows []struct {
		Date string `json:"bass_dt"`
		Open string `json:"opnd_yn"`
	}
	if len(payload.Output) > 0 && payload.Output[0] == '{' {
		payload.Output = append(append([]byte{'['}, payload.Output...), ']')
	}
	if json.Unmarshal(payload.Output, &rows) != nil || len(rows) == 0 {
		return nil, fmt.Errorf("KIS KR missing rows")
	}
	days := make([]calendarDayEvidence, 0, len(rows))
	for _, row := range rows {
		d, err := time.Parse("20060102", row.Date)
		if err != nil || d.Format("20060102") != row.Date || (row.Open != "Y" && row.Open != "N") {
			return nil, fmt.Errorf("KIS KR invalid bass_dt/opnd_yn")
		}
		days = append(days, calendarDayEvidence{Date: row.Date, OpenYN: row.Open})
	}
	return days, nil
}

func krProviderEntries(root, ref string, r calendarProviderRecord) ([]marketCalendarLedgerEntry, error) {
	return krProviderEntriesWithRead(root, ref, r, os.ReadFile)
}

func (s *MarketCalendarService) krProviderEntries(root, ref string, r calendarProviderRecord) ([]marketCalendarLedgerEntry, error) {
	return krProviderEntriesWithRead(root, ref, r, s.readLedgerReplayFile)
}

func krProviderEntriesWithRead(root, ref string, r calendarProviderRecord, readFile func(string) ([]byte, error)) ([]marketCalendarLedgerEntry, error) {
	p := providerCalendarProof("kis_ctca0903r_opnd_yn", []string{ref}, []calendarProviderRecord{r})
	e := marketCalendarLedgerEntry{Market: "kr", Venue: "krx", Date: r.Date, State: calendarUnverified, Basis: calendarUnverified, Source: "kis:CTCA0903R/opnd_yn", Proof: p}
	invalid := []marketCalendarLedgerEntry{e}
	request, _ := json.Marshal(r.Request)
	if !calendarVersion(PROVIDER_CACHE_READ_VERSIONS, r.SchemaVersion) || r.Provider != "kis" || r.Market != "kr" || r.Venue != "krx" || r.Endpoint != krCalendarPath || r.TR != krCalendarTR || r.HTTPStatus != 200 || r.ProviderCode != "0" || r.Request["BASS_DT"] != r.Date || r.Request["CTX_AREA_FK"] != "" || r.Request["CTX_AREA_NK"] != "" || calendarHash(request) != r.RequestHash || (r.ErrorClass != "" && r.ErrorClass != "incomplete_continuation") || len(r.ResponseHash) != 64 || r.RawResponseRef != "shared/market-calendar/provider-raw/"+r.ResponseHash+".json" {
		return invalid, nil
	}
	raw, err := readFile(filepath.Join(root, r.RawResponseRef))
	if calendarReadIO(err) {
		return nil, err
	}
	if err != nil || calendarHash(raw) != r.ResponseHash {
		return invalid, nil
	}
	days, err := parseKRCalendarPage(raw)
	if err != nil {
		return invalid, nil
	}
	out := []marketCalendarLedgerEntry{}
	seen := map[string]bool{}
	for _, day := range days {
		if day.Date != r.Date || seen[day.OpenYN] {
			continue
		}
		seen[day.OpenYN] = true
		c := e
		c.State, c.Basis = calendarConfirmedClosed, "confirmed"
		if day.OpenYN == "Y" {
			c.State = calendarConfirmedOpen
		}
		out = append(out, c)
	}
	if len(out) == 0 {
		return invalid, nil
	}
	return out, nil
}
