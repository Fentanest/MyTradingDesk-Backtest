package handlers

import (
	"bytes"
	"context"
	"encoding/json"
	"fmt"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"strings"
	"sync"
	"testing"
	"time"

	"github.com/koreainvestment/open-trading-api/api-gateway-go/auth"
	"github.com/koreainvestment/open-trading-api/api-gateway-go/config"
	"github.com/koreainvestment/open-trading-api/api-gateway-go/kis"
	lsbroker "github.com/koreainvestment/open-trading-api/api-gateway-go/ls"
)

// CAL-0e fixtures: fake KIS REST and LS coordinator, no network, temp data root.

type usReply struct {
	kind string // "zero", "positive", "5xx", "qrycnt-error"
}

type usCalendarFixture struct {
	t       *testing.T
	mu      sync.Mutex
	kisUS   map[string]int
	lsUS    map[string]int
	krCalls int
	kis     func(date string, call int) usReply
	ls      func(date string, call int) usReply
	service *MarketCalendarService
}

func newUSCalendarFixture(t *testing.T, kisReply, lsReply func(date string, call int) usReply) *usCalendarFixture {
	t.Helper()
	f := &usCalendarFixture{t: t, kisUS: map[string]int{}, lsUS: map[string]int{}, kis: kisReply, ls: lsReply}
	expiresAt := time.Now().In(kstZone).Add(2 * time.Hour).Format("2006-01-02 15:04:05")
	kisServer := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		f.mu.Lock()
		defer f.mu.Unlock()
		switch r.URL.Path {
		case "/oauth2/tokenP":
			_, _ = w.Write([]byte(`{"access_token":"fixture-token","access_token_token_expired":"` + expiresAt + `"}`))
		case krCalendarPath:
			f.krCalls++
			date := r.URL.Query().Get("BASS_DT")
			_, _ = w.Write([]byte(`{"rt_cd":"0","msg1":"ok","output":[{"bass_dt":"` + date + `","opnd_yn":"Y"}]}`))
		case usCalendarPath:
			query := r.URL.Query()
			date := query.Get("FID_INPUT_DATE_1")
			if query.Get("FID_INPUT_ISCD") != ".DJI" || query.Get("FID_INPUT_DATE_2") != date || r.Header.Get("tr_id") != usCalendarTR {
				t.Errorf("unexpected KIS US tuple %v %s", query, r.Header.Get("tr_id"))
			}
			f.kisUS[date]++
			switch f.kis(date, f.kisUS[date]).kind {
			case "positive":
				_, _ = w.Write([]byte(`{"rt_cd":"0","msg1":"ok","output1":{},"output2":[{"xymd":"` + date + `","clos":"46000.10"}]}`))
			case "5xx":
				w.WriteHeader(http.StatusInternalServerError)
				_, _ = w.Write([]byte(`{"rt_cd":"1","msg1":"fixture upstream failure"}`))
			default:
				_, _ = w.Write([]byte(`{"rt_cd":"0","msg1":"ok","output1":{},"output2":[]}`))
			}
		default:
			t.Errorf("unexpected KIS path %s", r.URL.Path)
			http.NotFound(w, r)
		}
	}))
	t.Cleanup(kisServer.Close)
	lsServer := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		f.mu.Lock()
		defer f.mu.Unlock()
		var request struct {
			RequestID string         `json:"request_id"`
			TR        string         `json:"tr"`
			Body      map[string]any `json:"body"`
		}
		if r.URL.Path != "/v2/execute" || json.NewDecoder(r.Body).Decode(&request) != nil || request.TR != usLSCalendarTR {
			t.Errorf("unexpected LS coordinator call %s %s", r.URL.Path, request.TR)
			http.NotFound(w, r)
			return
		}
		in, _ := request.Body["g3204InBlock"].(map[string]any)
		date, _ := in["sdate"].(string)
		if in["keysymbol"] != "81SPY" || in["edate"] != date {
			t.Errorf("unexpected LS g3204 block %v", in)
		}
		if in["qrycnt"] != float64(500) {
			t.Errorf("wire qrycnt must be JSON number 500, got %T(%v)", in["qrycnt"], in["qrycnt"])
		}
		for key, value := range in {
			if _, ok := value.(string); key != "qrycnt" && !ok {
				t.Errorf("wire %s must remain a string, got %T", key, value)
			}
		}
		f.lsUS[date]++
		status, payload := 200, `{"rsp_cd":"00000","rsp_msg":"ok","g3204OutBlock":{"cts_date":"99999999"},"g3204OutBlock1":[]}`
		switch f.ls(date, f.lsUS[date]).kind {
		case "positive":
			payload = `{"rsp_cd":"00000","rsp_msg":"ok","g3204OutBlock":{"cts_date":"99999999"},"g3204OutBlock1":[{"date":"` + date + `","close":"650.10"}]}`
		case "5xx":
			status, payload = 500, `{"rsp_cd":"","rsp_msg":"fixture broker 500"}`
		case "qrycnt-error":
			payload = `{"rsp_cd":"IGW40011","rsp_msg":"요청건수(최대-압축:2000비압축:500)(qrycnt) data type을 확인하세요."}`
		}
		_ = json.NewEncoder(w).Encode(map[string]any{
			"request_id": request.RequestID, "tr": request.TR, "status": status,
			"headers": map[string]string{"tr_cont": "N"}, "payload": json.RawMessage(payload),
			"result": map[bool]string{true: "ok", false: "http_5xx"}[status == 200],
		})
	}))
	t.Cleanup(lsServer.Close)

	root := t.TempDir()
	secret := filepath.Join(root, "synthetic-coordinator-key")
	if err := os.WriteFile(secret, []byte(strings.Repeat("x", 32)), 0o600); err != nil {
		t.Fatal(err)
	}
	t.Setenv("LS_COORDINATOR_URL", lsServer.URL)
	t.Setenv("LS_COORDINATOR_AUTH_SECRET_FILE", secret)
	t.Setenv("API_GATEWAY_CREDENTIALS_DIR", filepath.Join(root, "no-credentials"))
	cfg := &config.Config{MyApp: "app", MySec: "secret", ProdUrl: kisServer.URL, LSProdAccount: "12345678", LSProdAccountPassword: "test-only"}
	manager := auth.NewManager(cfg)
	f.service = NewMarketCalendarService(&Deps{Auth: manager, KIS: kis.NewClient(manager), LS: lsbroker.NewClient(cfg), DataRoot: filepath.Join(root, "data")})
	return f
}

func (f *usCalendarFixture) counts(date string) (int, int) {
	f.mu.Lock()
	defer f.mu.Unlock()
	return f.kisUS[date], f.lsUS[date]
}

func (f *usCalendarFixture) totals() (int, int) {
	f.mu.Lock()
	defer f.mu.Unlock()
	kisTotal, lsTotal := 0, 0
	for _, n := range f.kisUS {
		kisTotal += n
	}
	for _, n := range f.lsUS {
		lsTotal += n
	}
	return kisTotal, lsTotal
}

func (f *usCalendarFixture) state(date string) string {
	f.t.Helper()
	kisRecord, _ := f.service.readRecord("kis-us", date)
	lsRecord, _ := f.service.readRecord("ls-us", date)
	return classifyUSCalendar(lsRecord, kisRecord)
}

func (f *usCalendarFixture) read(path string) []byte {
	f.t.Helper()
	raw, err := os.ReadFile(path)
	if err != nil {
		f.t.Fatal(err)
	}
	return raw
}

func cal0eET(t *testing.T, year int, month time.Month, day, hour, minute int) time.Time {
	t.Helper()
	location, err := time.LoadLocation("America/New_York")
	if err != nil {
		t.Fatal(err)
	}
	return time.Date(year, month, day, hour, minute, 0, 0, location)
}

func cal0eAlways(kind string) func(string, int) usReply {
	return func(string, int) usReply { return usReply{kind: kind} }
}

func TestP8USCalendarWireAndReplayContract(t *testing.T) {
	for _, tc := range []struct{ kind, state string }{
		{"qrycnt-error", calendarUnverified},
		{"zero", calendarConfirmedClosed},
		{"positive", calendarConfirmedOpen},
	} {
		t.Run(tc.kind, func(t *testing.T) {
			f := newUSCalendarFixture(t, cal0eAlways("zero"), cal0eAlways(tc.kind))
			record, raw, err := f.service.requestUSProvider(context.Background(), "ls-us", "20261005", cal0eET(t, 2026, 10, 5, 20, 13))
			if err != nil {
				t.Fatal(err)
			}
			// The retained request is a string descriptor, not the typed wire body.
			request, _ := json.Marshal(record.Request)
			if record.Request["qrycnt"] != "500" || calendarHash(request) != record.RequestHash {
				t.Fatal("metadata string request/hash contract changed")
			}
			if got := classifyUSCalendar(&record, nil); got != tc.state {
				t.Errorf("producer state=%s want=%s", got, tc.state)
			}
			if tc.kind == "qrycnt-error" {
				if record.SchemaOK || record.Completed || record.ErrorClass != "provider_code" {
					t.Error("HTTP 200 type error was accepted as normal completion")
				}
				// Reproduce a legacy cache falsely claiming valid no-data completion.
				record.SchemaOK, record.Completed, record.ErrorClass = true, true, ""
				record.EndProof = "provider_no_data"
			}
			if err := f.service.persistRecord("ls-us", record, raw); err != nil {
				t.Fatal(err)
			}
			cached, err := f.service.readRecord("ls-us", record.Date)
			if err != nil {
				t.Fatal(err)
			}
			if got := replayUSCalendarRecord("ls-us", *cached, raw); got != (tc.kind != "qrycnt-error") {
				t.Errorf("raw replay accepted=%v", got)
			}
			ref := "shared/market-calendar/provider-cache/ls-us/" + record.Date + ".json"
			entry := marketCalendarLedgerEntry{Market: "us", Venue: "regular", Date: record.Date,
				State: classifyUSCalendar(cached, nil), Basis: "confirmed",
				Proof: providerCalendarProof("us_exact_date_provider", []string{ref}, []calendarProviderRecord{*cached})}
			got, err := f.service.replayHolidayEntry(entry, "")
			if err != nil || got.State != tc.state {
				t.Fatalf("ledger reader state=%s want=%s err=%v", got.State, tc.state, err)
			}
			ledger := marketCalendarLedger{SchemaVersion: 2, Entries: []marketCalendarLedgerEntry{entry}}
			if err := f.service.validateLedgerHolidayObservations(&ledger); err != nil {
				t.Fatal(err)
			}
			if ledger.Entries[0].State != tc.state {
				t.Errorf("ledger replay dispatch state=%s want=%s", ledger.Entries[0].State, tc.state)
			}
			// Exercise the saved-ledger entry point, including old cache schema.
			if tc.kind == "zero" {
				cached.SchemaVersion = 1
				if err := f.service.persistRecord("ls-us", *cached, raw); err != nil {
					t.Fatal(err)
				}
			}
			encoded, _ := json.Marshal(marketCalendarLedger{SchemaVersion: 2, Entries: []marketCalendarLedgerEntry{entry}})
			if err := os.WriteFile(filepath.Join(f.service.root, "market-ledger.json"), encoded, 0o640); err != nil {
				t.Fatal(err)
			}
			loaded, err := f.service.readMarketLedger()
			if err != nil || len(loaded.Entries) != 1 || loaded.Entries[0].State != tc.state {
				t.Fatalf("saved ledger reader=%#v want=%s err=%v", loaded, tc.state, err)
			}
		})
	}
}

func TestCAL0eRequeryEligibility(t *testing.T) {
	zero := func() *calendarProviderRecord {
		return &calendarProviderRecord{SchemaOK: true, Completed: true}
	}
	positive := &calendarProviderRecord{SchemaOK: true, Completed: true, ExactPositiveRows: 1}
	transport := &calendarProviderRecord{ErrorClass: "provider_or_transport"}
	http5xx := &calendarProviderRecord{ErrorClass: "provider_or_transport", HTTPStatus: 503}
	http4xx := &calendarProviderRecord{ErrorClass: "provider_or_transport", HTTPStatus: 403}
	schema := &calendarProviderRecord{ErrorClass: "schema"}
	providerCode := &calendarProviderRecord{ErrorClass: "provider_code", HTTPStatus: 200}
	for _, fixture := range []struct {
		name     string
		kis, ls  *calendarProviderRecord
		eligible bool
	}{
		{"kis zero + ls transport", zero(), transport, true},
		{"kis 5xx + ls zero", http5xx, zero(), false},
		{"kis zero + ls missing", zero(), nil, false},
		{"kis missing + ls transport", nil, transport, true},
		{"kis zero + ls schema error", zero(), schema, false},
		{"positive is final", positive, transport, false},
		{"LS valid zero is final", zero(), zero(), false},
		{"schema + provider code are not transient", schema, providerCode, false},
		{"4xx is not transport", http4xx, schema, false},
		{"nothing collected", nil, nil, false},
	} {
		got := usRequeryReason(fixture.kis, fixture.ls) != ""
		if got != fixture.eligible {
			t.Fatalf("%s: eligible=%v want %v (reason %q)", fixture.name, got, fixture.eligible, usRequeryReason(fixture.kis, fixture.ls))
		}
	}
}

// First attempt LS 500 stays unverified; a later re-query with an
// exact-date positive row confirms open, and every earlier proof survives.
func TestCAL0eRequeryTurnsUnverifiedIntoConfirmedOpenAndKeepsHistory(t *testing.T) {
	f := newUSCalendarFixture(t, cal0eAlways("zero"), func(_ string, call int) usReply {
		if call == 1 {
			return usReply{kind: "5xx"}
		}
		return usReply{kind: "positive"}
	})
	date := "20260924"
	first := cal0eET(t, 2026, 9, 24, 20, 13)
	seedUSCalendarOtherWeekdays(t, f.service, first, date)
	_ = f.service.CollectDue(context.Background(), first)
	if kisCalls, lsCalls := f.counts(date); kisCalls != 0 || lsCalls != 1 {
		t.Fatalf("first attempt calls kis=%d ls=%d", kisCalls, lsCalls)
	}
	if got := f.state(date); got != calendarUnverified {
		t.Fatalf("KIS zero + LS 500 must stay unverified, got %s", got)
	}
	originalLS := f.read(f.service.recordPath("ls-us", date))
	var firstLS calendarProviderRecord
	_ = json.Unmarshal(originalLS, &firstLS)

	_ = f.service.CollectDue(context.Background(), first.Add(30*time.Minute))
	if kisCalls, lsCalls := f.counts(date); kisCalls != 0 || lsCalls != 1 {
		t.Fatalf("re-query ignored the spacing cap: kis=%d ls=%d", kisCalls, lsCalls)
	}
	_ = f.service.CollectDue(context.Background(), first.Add(2*time.Hour+time.Minute))
	if kisCalls, lsCalls := f.counts(date); kisCalls != 0 || lsCalls != 2 {
		t.Fatalf("re-query round calls kis=%d ls=%d, want 0/2", kisCalls, lsCalls)
	}
	if got := f.state(date); got != calendarConfirmedOpen {
		t.Fatalf("exact-date positive re-query must confirm open, got %s", got)
	}
	for provider, original := range map[string][]byte{"ls-us": originalLS} {
		if got := f.read(f.service.usAttemptRecordPath(provider, date, 1)); !bytes.Equal(got, original) {
			t.Fatalf("%s original attempt was not preserved byte-for-byte", provider)
		}
		retry := f.read(f.service.usAttemptRecordPath(provider, date, 2))
		if !bytes.Equal(retry, f.read(f.service.recordPath(provider, date))) {
			t.Fatalf("%s pointer is not the newest attempt", provider)
		}
		var claim usRequeryClaim
		if err := json.Unmarshal(f.read(f.service.usAttemptClaimPath(provider, date, 2)), &claim); err != nil ||
			claim.Attempt != 2 || claim.Date != date || claim.Provider != provider || claim.Reason == "" {
			t.Fatalf("%s claim is not durable evidence: %#v %v", provider, claim, err)
		}
	}
	current, err := f.service.readRecord("ls-us", date)
	if err != nil {
		t.Fatal(err)
	}
	for _, ref := range []string{firstLS.RawResponseRef, current.RawResponseRef} {
		if ref == "" {
			t.Fatal("raw response reference missing")
		}
		root := filepath.Dir(filepath.Dir(f.service.root))
		raw := f.read(filepath.Join(root, ref))
		if !strings.Contains(ref, calendarHash(raw)) {
			t.Fatalf("raw %s no longer matches its hash", ref)
		}
	}
	if firstLS.RawResponseRef == current.RawResponseRef {
		t.Fatal("zero-row and positive raw responses collapsed into one reference")
	}
	_ = f.service.CollectDue(context.Background(), first.Add(4*time.Hour+time.Minute))
	if kisCalls, lsCalls := f.counts(date); kisCalls != 0 || lsCalls != 2 {
		t.Fatalf("confirmed date was re-queried: kis=%d ls=%d", kisCalls, lsCalls)
	}
}

// Only a completed, valid LS zero-row reply closes a date.
func TestCAL0eRequeryClosesOnlyOnValidLSZeroRows(t *testing.T) {
	f := newUSCalendarFixture(t, cal0eAlways("zero"), func(_ string, call int) usReply {
		if call < 3 {
			return usReply{kind: "5xx"}
		}
		return usReply{kind: "zero"}
	})
	date := "20260925"
	first := cal0eET(t, 2026, 9, 25, 20, 13)
	seedUSCalendarOtherWeekdays(t, f.service, first, date)
	_ = f.service.collectUS(context.Background(), date, first)
	if got := f.state(date); got != calendarUnverified {
		t.Fatalf("first attempt: %s", got)
	}
	_ = f.service.requeryUS(context.Background(), first.Add(2*time.Hour+time.Minute))
	if got := f.state(date); got != calendarUnverified {
		t.Fatalf("KIS zero + LS 500 again must stay unverified, got %s", got)
	}
	_ = f.service.requeryUS(context.Background(), first.Add(4*time.Hour+2*time.Minute))
	if got := f.state(date); got != calendarConfirmedClosed {
		t.Fatalf("valid LS zero rows must close, got %s", got)
	}
	for _, provider := range usCalendarProviders {
		for attempt := 1; attempt <= 3; attempt++ {
			f.read(f.service.usAttemptRecordPath(provider, date, attempt))
		}
		for attempt := 2; attempt <= 3; attempt++ {
			f.read(f.service.usAttemptClaimPath(provider, date, attempt))
		}
	}
	var second calendarProviderRecord
	_ = json.Unmarshal(f.read(f.service.usAttemptRecordPath("ls-us", date, 2)), &second)
	if second.ErrorClass != "provider_or_transport" || !strings.Contains(second.Error, "status=500") {
		t.Fatalf("second LS failure proof was lost: %#v", second)
	}
	_ = f.service.requeryUS(context.Background(), first.Add(8*time.Hour))
	if kisCalls, lsCalls := f.counts(date); kisCalls != 0 || lsCalls != 3 {
		t.Fatalf("closed date was re-queried: kis=%d ls=%d", kisCalls, lsCalls)
	}
}

func seedUSRecord(t *testing.T, s *MarketCalendarService, provider, date, kind string, at time.Time) {
	t.Helper()
	var record calendarProviderRecord
	var raw []byte
	if provider == "kis-us" {
		record = newCalendarProviderRecord("kis", "us", "regular", date, usCalendarPath, usCalendarTR, map[string]string{"FID_INPUT_DATE_1": date}, at)
	} else {
		record = newCalendarProviderRecord("ls", "us", "regular", date, "/overseas-stock/chart", usLSCalendarTR, map[string]string{"sdate": date, "edate": date}, at)
	}
	switch kind {
	case "zero":
		record.SchemaOK, record.Completed = true, true
		raw = []byte(fmt.Sprintf(`{"seed":"zero","provider":%q,"date":%q}`, provider, date))
	case "positive":
		record.SchemaOK, record.Completed, record.ExactPositiveRows, record.RowsTotal = true, true, 1, 1
		raw = []byte(fmt.Sprintf(`{"seed":"positive","provider":%q,"date":%q}`, provider, date))
	case "5xx":
		record.ErrorClass, record.Error = "provider_or_transport", "ls request failed: status=500 result=http_5xx"
		raw = []byte(fmt.Sprintf(`{"seed":"5xx","provider":%q,"date":%q}`, provider, date))
	}
	if provider == "ls-us" && (kind == "zero" || kind == "positive") {
		rows := []any{}
		if kind == "positive" {
			rows = append(rows, map[string]any{"date": date, "close": "650.10"})
		}
		payload := map[string]any{"rsp_cd": "00000", "g3204OutBlock": map[string]any{"cts_date": "99999999"}, "g3204OutBlock1": rows}
		raw, _ = json.Marshal(payload)
		record.HTTPStatus, record.ProviderCode, record.TRCont = 200, "00000", "N"
		record.ExactPositiveRows = 0
		parseUSLSResponse(&record, payload)
	}
	if err := s.persistRecord(provider, record, raw); err != nil {
		t.Fatal(err)
	}
	encoded, _ := json.Marshal(map[string]any{"schema_version": 1, "provider": provider, "date": date, "claimed_at": at.UTC().Format(time.RFC3339Nano)})
	if err := os.WriteFile(s.attemptPath(provider, date), append(encoded, '\n'), 0o640); err != nil {
		t.Fatal(err)
	}
}

// The bounded queue finds past unverified dates, skips confirmed, exhausted and
// out-of-window dates, and never sends more than the per-cycle cap.
func TestCAL0eRequeryQueueFindsPastDatesAndRespectsCaps(t *testing.T) {
	f := newUSCalendarFixture(t, cal0eAlways("zero"), cal0eAlways("5xx"))
	s := f.service
	for _, date := range []string{"20260912", "20260915", "20260916", "20260917", "20260922", "20260923"} {
		day, _ := time.ParseInLocation("20060102", date, time.UTC)
		at := cal0eET(t, day.Year(), day.Month(), day.Day(), 20, 13)
		seedUSRecord(t, s, "kis-us", date, "zero", at)
		seedUSRecord(t, s, "ls-us", date, "5xx", at)
	}
	seedUSRecord(t, s, "kis-us", "20260918", "positive", cal0eET(t, 2026, 9, 18, 20, 13))
	seedUSRecord(t, s, "ls-us", "20260918", "5xx", cal0eET(t, 2026, 9, 18, 20, 13))
	for attempt := 2; attempt <= usRequeryMaxAttempts; attempt++ {
		for _, provider := range usCalendarProviders {
			if claimed, err := s.claimUSRequery(provider, "20260922", attempt, "seed", "seed-round", cal0eET(t, 2026, 9, 23, 1, 0)); err != nil || !claimed {
				t.Fatalf("seed exhausted claim: %v %v", claimed, err)
			}
		}
	}
	ledger := `{"schema_version":1,"generated_at":"2026-09-27T00:00:00Z","entries":[{"market":"us","venue":"regular","date":"20260923","state":"confirmed_open","source":"ls:SPX-DJI-intersection","proof":{"proof_id":"fixture","kind":"ls_us_spx_dji_intersection"}}]}`
	if err := os.WriteFile(filepath.Join(s.root, "market-ledger.json"), []byte(ledger), 0o640); err != nil {
		t.Fatal(err)
	}

	now := cal0eET(t, 2026, 9, 27, 21, 0)
	seedUSCalendarOtherWeekdays(t, s, now, "20260915", "20260916", "20260917", "20260918", "20260922", "20260923")
	_ = s.requeryUS(context.Background(), now)
	kisTotal, lsTotal := f.totals()
	if kisTotal != 0 || lsTotal != usRequeryMaxDatesPerCycle {
		t.Fatalf("cycle sent kis=%d ls=%d, cap is %d dates", kisTotal, lsTotal, usRequeryMaxDatesPerCycle)
	}
	for _, date := range []string{"20260915", "20260916"} {
		if kisCalls, lsCalls := f.counts(date); kisCalls != 0 || lsCalls != 1 {
			t.Fatalf("oldest unverified date %s was not picked first: kis=%d ls=%d", date, kisCalls, lsCalls)
		}
	}
	_ = s.requeryUS(context.Background(), now.Add(30*time.Minute))
	if kisCalls, lsCalls := f.counts("20260917"); kisCalls != 0 || lsCalls != 1 {
		t.Fatalf("next cycle did not reach the remaining past date: kis=%d ls=%d", kisCalls, lsCalls)
	}
	_ = s.requeryUS(context.Background(), now.Add(60*time.Minute))
	if kisTotal, lsTotal := f.totals(); kisTotal != 0 || lsTotal != 3 {
		t.Fatalf("spacing cap violated: kis=%d ls=%d", kisTotal, lsTotal)
	}
	for _, date := range []string{"20260912", "20260918", "20260922", "20260923"} {
		if kisCalls, lsCalls := f.counts(date); kisCalls != 0 || lsCalls != 0 {
			t.Fatalf("ineligible date %s was re-queried: kis=%d ls=%d", date, kisCalls, lsCalls)
		}
	}

	// Drive many cycles: per-cycle and per-date caps both hold.
	for cycle := 3; cycle < 120; cycle++ {
		beforeKIS, beforeLS := f.totals()
		_ = s.requeryUS(context.Background(), now.Add(time.Duration(cycle)*30*time.Minute))
		afterKIS, afterLS := f.totals()
		if afterKIS-beforeKIS > usRequeryMaxDatesPerCycle || afterLS-beforeLS > usRequeryMaxDatesPerCycle {
			t.Fatalf("cycle %d exceeded the per-cycle cap", cycle)
		}
	}
	for _, date := range []string{"20260915", "20260916", "20260917"} {
		for _, provider := range usCalendarProviders {
			state, err := s.usProviderAttemptState(provider, date)
			if err != nil {
				t.Fatal(err)
			}
			if state.used > usRequeryMaxAttempts {
				t.Fatalf("%s/%s used %d attempts, cap %d", provider, date, state.used, usRequeryMaxAttempts)
			}
		}
		if _, lsCalls := f.counts(date); lsCalls > usRequeryMaxAttempts-1 {
			t.Fatalf("%s re-queried %d times, cap %d", date, lsCalls, usRequeryMaxAttempts-1)
		}
	}
}

// A crash after a claim never reuses that attempt number; a crash after the
// history record but before the pointer is repaired from history.
func TestCAL0eRequeryCrashRecovery(t *testing.T) {
	f := newUSCalendarFixture(t, cal0eAlways("zero"), cal0eAlways("5xx"))
	s := f.service
	date := "20260924"
	first := cal0eET(t, 2026, 9, 24, 20, 13)
	seedUSCalendarOtherWeekdays(t, f.service, first, date)
	_ = s.collectUS(context.Background(), date, first)
	crashAt := first.Add(2*time.Hour + time.Minute)
	if claimed, err := s.claimUSRequery("ls-us", date, 2, "crash-fixture", "crash-round", crashAt); err != nil || !claimed {
		t.Fatalf("claim fixture: %v %v", claimed, err)
	}
	_ = s.requeryUS(context.Background(), crashAt.Add(time.Minute))
	if kisCalls, lsCalls := f.counts(date); kisCalls != 0 || lsCalls != 1 {
		t.Fatalf("orphan claim did not count as an attempt: kis=%d ls=%d", kisCalls, lsCalls)
	}
	_ = s.requeryUS(context.Background(), crashAt.Add(2*time.Hour+time.Minute))
	if _, err := os.Stat(s.usAttemptRecordPath("ls-us", date, 2)); !os.IsNotExist(err) {
		t.Fatalf("orphan attempt 02 was reused: %v", err)
	}
	f.read(s.usAttemptRecordPath("ls-us", date, 3))

	// Crash after writing attempt 04 but before replacing the pointer.
	positive := newCalendarProviderRecord("ls", "us", "regular", date, "/overseas-stock/chart", usLSCalendarTR, map[string]string{"sdate": date}, crashAt.Add(5*time.Hour))
	positive.SchemaOK, positive.Completed, positive.ExactPositiveRows = true, true, 1
	prepared, err := s.prepareRecord(positive, []byte(`{"seed":"positive-after-crash"}`))
	if err != nil {
		t.Fatal(err)
	}
	encoded, _ := json.MarshalIndent(prepared, "", "  ")
	if err := writeCalendarBytesExclusive(s.usAttemptRecordPath("ls-us", date, 4), append(encoded, '\n')); err != nil {
		t.Fatal(err)
	}
	before := f.read(s.recordPath("ls-us", date))
	if _, err := s.usProviderAttemptState("ls-us", date); err != nil {
		t.Fatal(err)
	}
	if got := f.state(date); got != calendarConfirmedOpen {
		t.Fatalf("pointer was not repaired from the newest attempt, got %s", got)
	}
	if !bytes.Equal(before, f.read(s.usAttemptRecordPath("ls-us", date, 3))) {
		t.Fatal("the replaced pointer is not preserved in history")
	}
	if err := writeCalendarBytesExclusive(s.usAttemptRecordPath("ls-us", date, 4), []byte("{}\n")); err == nil {
		t.Fatal("history record was overwritten")
	}
}

// ---- CAL-0e fix 1 (Astra CAL0E-R1): round mixing and crash boundaries ----

const cal0eRoundFixture = "cal0e-requery-rounds.json"

type cal0eFixtureCase struct {
	Name          string            `json:"name"`
	Date          string            `json:"date"`
	ExpectedState string            `json:"expected_state"`
	Files         map[string]string `json:"files"`
}

type cal0eFixture struct {
	SchemaVersion int                `json:"schema_version"`
	Note          string             `json:"note"`
	Cases         []cal0eFixtureCase `json:"cases"`
}

// snapshotUSDate captures every durable US provider-cache file of one date,
// keyed by its path relative to the data root.
func snapshotUSDate(t *testing.T, s *MarketCalendarService, date string) map[string]string {
	t.Helper()
	files := map[string]string{}
	dataRoot := filepath.Dir(filepath.Dir(s.root))
	for _, provider := range []string{"kis-us", "ls-us"} {
		base := filepath.Join(s.root, "provider-cache", provider)
		candidates := []string{filepath.Join(base, date+".json"), filepath.Join(base, date+".attempt.json")}
		if entries, err := os.ReadDir(filepath.Join(base, "attempts", date)); err == nil {
			for _, entry := range entries {
				candidates = append(candidates, filepath.Join(base, "attempts", date, entry.Name()))
			}
		}
		for _, path := range candidates {
			raw, err := os.ReadFile(path)
			if os.IsNotExist(err) {
				continue
			}
			if err != nil {
				t.Fatal(err)
			}
			rel, _ := filepath.Rel(dataRoot, path)
			files[filepath.ToSlash(rel)] = string(raw)
			var record calendarProviderRecord
			if json.Unmarshal(raw, &record) == nil && record.RawResponseRef != "" {
				response, err := os.ReadFile(filepath.Join(dataRoot, record.RawResponseRef))
				if err != nil {
					t.Fatal(err)
				}
				files[record.RawResponseRef] = string(response)
			}
		}
	}
	return files
}

func cal0eRoundReplies(kisByDate, lsByDate map[string][]string) (func(string, int) usReply, func(string, int) usReply) {
	pick := func(table map[string][]string) func(string, int) usReply {
		return func(date string, call int) usReply {
			script := table[date]
			if len(script) == 0 {
				return usReply{kind: "zero"}
			}
			if call > len(script) {
				call = len(script)
			}
			return usReply{kind: script[call-1]}
		}
	}
	return pick(kisByDate), pick(lsByDate)
}

// Runs the real writer through both crash boundaries, checks the gateway
// classification, and pins the resulting provider-cache bytes as the shared
// contract fixture that the core reconcile test consumes.
func TestCAL0eRoundMixingAndCrashBoundaries(t *testing.T) {
	kisReply, lsReply := cal0eRoundReplies(
		map[string][]string{"20260921": {"zero"}, "20260922": {"zero"}, "20260923": {"zero"}, "20260924": {"zero"}},
		map[string][]string{"20260921": {"zero"}, "20260922": {"5xx"}, "20260923": {"zero"}, "20260924": {"positive"}},
	)
	f := newUSCalendarFixture(t, kisReply, lsReply)
	s := f.service
	var fixture cal0eFixture
	fixture.SchemaVersion = 1
	fixture.Note = "Generated by api-gateway-go TestCAL0eRoundMixingAndCrashBoundaries (CAL0E_WRITE_FIXTURE=1); consumed by core-engine-rust cal0e_gateway_round_fixture_reconciles_through_core. Paths are relative to the data root."
	record := func(name, date, want string) {
		t.Helper()
		if got := f.state(date); got != want {
			t.Fatalf("%s: gateway classification %s, want %s", name, got, want)
		}
		fixture.Cases = append(fixture.Cases, cal0eFixtureCase{Name: name, Date: date, ExpectedState: want, Files: snapshotUSDate(t, s, date)})
	}
	ctx := context.Background()

	// LS first attempt needs no KIS record or round.
	_ = s.collectUS(ctx, "20260921", cal0eET(t, 2026, 9, 21, 20, 13))
	record("first_attempt_ls_zero", "20260921", calendarConfirmedClosed)

	_ = s.collectUS(ctx, "20260922", cal0eET(t, 2026, 9, 22, 20, 13))
	record("first_attempt_ls_5xx", "20260922", calendarUnverified)

	// Legacy KIS from another round cannot hold back completed LS zero.
	first := cal0eET(t, 2026, 9, 23, 20, 13)
	seedUSRecord(t, s, "kis-us", "20260923", "zero", first)
	_ = s.collectUS(ctx, "20260923", first.Add(2*time.Hour))
	kisBeforeBytes := f.read(s.recordPath("kis-us", "20260923"))
	// An old KIS attempt must not cause pointer repair or a new request.
	if err := writeCalendarBytesExclusive(s.usAttemptRecordPath("kis-us", "20260923", 2), []byte("{}\n")); err != nil {
		t.Fatal(err)
	}
	record("legacy_kis_with_ls_zero", "20260923", calendarConfirmedClosed)
	_ = s.requeryUS(ctx, first.Add(4*time.Hour+time.Minute))
	if !bytes.Equal(kisBeforeBytes, f.read(s.recordPath("kis-us", "20260923"))) {
		t.Fatal("legacy KIS pointer was rewritten")
	}
	record("ls_zero_needs_no_requery", "20260923", calendarConfirmedClosed)

	// A stored LS positive history record must repair its stale zero pointer.
	first = cal0eET(t, 2026, 9, 24, 20, 13)
	seedUSRecord(t, s, "ls-us", "20260924", "zero", first)
	retry := first.Add(2 * time.Hour)
	round := retry.UTC().Format(time.RFC3339Nano)
	if err := s.preserveUSPointer("ls-us", "20260924"); err != nil {
		t.Fatal(err)
	}
	if ok, err := s.claimUSRequery("ls-us", "20260924", 2, "fixture", round, retry); err != nil || !ok {
		t.Fatalf("claim %v %v", ok, err)
	}
	lsPositive, raw, callErr := s.requestUSProvider(ctx, "ls-us", "20260924", retry)
	if callErr != nil {
		t.Fatal(callErr)
	}
	lsPositive.RequeryRound = round
	lsPositive, err := s.prepareRecord(lsPositive, raw)
	if err != nil {
		t.Fatal(err)
	}
	encoded, _ := json.MarshalIndent(lsPositive, "", "  ")
	if err := writeCalendarBytesExclusive(s.usAttemptRecordPath("ls-us", "20260924", 2), append(encoded, '\n')); err != nil {
		t.Fatal(err)
	}
	record("crash_after_history_before_pointer", "20260924", calendarConfirmedClosed)

	// Even a stale canonical ledger that already says closed must not hide the
	// durable positive attempt on restart.
	ledger := `{"schema_version":1,"generated_at":"2026-09-25T04:00:00Z","entries":[{"market":"us","venue":"regular","date":"20260924","state":"confirmed_closed","source":"kis+ls:exact-date-zero","proof":{"proof_id":"stale","kind":"us_exact_date_dual_provider"}}]}`
	if err := os.WriteFile(filepath.Join(s.root, "market-ledger.json"), []byte(ledger), 0o640); err != nil {
		t.Fatal(err)
	}
	kisBefore, lsBefore := f.counts("20260924")
	restarted := NewMarketCalendarService(s.deps)
	_ = restarted.CollectDue(ctx, first.Add(4*time.Hour))
	record("restart_repairs_pointer", "20260924", calendarConfirmedOpen)
	if kisAfter, lsAfter := f.counts("20260924"); kisAfter != kisBefore || lsAfter != lsBefore {
		t.Fatalf("repair must not resend: kis %d->%d ls %d->%d", kisBefore, kisAfter, lsBefore, lsAfter)
	}

	encodedFixture, err := json.MarshalIndent(fixture, "", "  ")
	if err != nil {
		t.Fatal(err)
	}
	encodedFixture = append(encodedFixture, '\n')
	path := filepath.Join("..", "..", "contracts", "fixtures", "market-calendar", cal0eRoundFixture)
	if os.Getenv("CAL0E_WRITE_FIXTURE") == "1" {
		if err := os.WriteFile(path, encodedFixture, 0o644); err != nil {
			t.Fatal(err)
		}
	}
	committed, err := os.ReadFile(path)
	if err != nil {
		t.Fatalf("shared fixture missing (run with CAL0E_WRITE_FIXTURE=1): %v", err)
	}
	if !bytes.Equal(committed, encodedFixture) {
		t.Fatalf("gateway output drifted from %s; regenerate and re-run the core consumer test", path)
	}
}
