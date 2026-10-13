package handlers

import (
	"context"
	"net/http"
	"net/http/httptest"
	"strings"
	"sync"
	"testing"
	"time"

	"github.com/koreainvestment/open-trading-api/api-gateway-go/auth"
	"github.com/koreainvestment/open-trading-api/api-gateway-go/config"
	"github.com/koreainvestment/open-trading-api/api-gateway-go/kis"
)

func TestClassifyUSCalendarRequiresCompletedLSZeroProof(t *testing.T) {
	completeZero := func(provider string) *calendarProviderRecord {
		return &calendarProviderRecord{Provider: provider, SchemaOK: true, Completed: true}
	}
	positive := &calendarProviderRecord{Provider: "kis", SchemaOK: true, ExactPositiveRows: 1}
	failed := &calendarProviderRecord{Provider: "ls", ErrorClass: "provider_or_transport"}
	if got := classifyUSCalendar(failed, positive); got != calendarConfirmedOpen {
		t.Fatalf("valid positive row must win, got %s", got)
	}
	if got := classifyUSCalendar(completeZero("ls"), completeZero("kis")); got != calendarConfirmedClosed {
		t.Fatalf("completed LS zero proof must close, got %s", got)
	}
	if got := classifyUSCalendar(completeZero("ls"), nil); got != calendarConfirmedClosed {
		t.Fatalf("LS zero alone must close, got %s", got)
	}
	if got := classifyUSCalendar(nil, completeZero("kis")); got != calendarUnverified {
		t.Fatalf("legacy KIS zero without LS must stay unverified, got %s", got)
	}
	if got := classifyUSCalendar(completeZero("ls"), positive); got != calendarConfirmedOpen {
		t.Fatalf("legacy KIS positive must win over LS zero, got %s", got)
	}
	for _, invalid := range []*calendarProviderRecord{{SchemaOK: true}, {Completed: true}} {
		if got := classifyUSCalendar(invalid, nil); got != calendarUnverified {
			t.Fatalf("incomplete or invalid LS zero must stay unverified, got %s", got)
		}
	}
}

func TestUSCalendarRejectsWrongShapedZeroRows(t *testing.T) {
	kisRecord := calendarProviderRecord{Date: "20260904"}
	parseUSKISResponse(&kisRecord, []byte(`{"rt_cd":"0","output1":{},"output2":{}}`))
	if kisRecord.SchemaOK || kisRecord.Completed {
		t.Fatalf("KIS object-shaped zero rows became closed proof: %#v", kisRecord)
	}
	lsRecord := calendarProviderRecord{Date: "20260904", ProviderCode: "00000", TRCont: "N"}
	parseUSLSResponse(&lsRecord, map[string]any{"g3204OutBlock": map[string]any{}, "g3204OutBlock1": map[string]any{}})
	if lsRecord.SchemaOK || lsRecord.Completed {
		t.Fatalf("LS object-shaped zero rows became closed proof: %#v", lsRecord)
	}
}

func TestKRCalendarContinuationCompletesOnlyExactDate(t *testing.T) {
	raw := []byte(`{"rt_cd":"0","output":[{"bass_dt":"20260904","opnd_yn":"Y"}]}`)
	record := calendarProviderRecord{Date: "20260904", TRCont: "M"}
	parseKRCalendarResponse(&record, raw)
	if !record.Completed || !record.SchemaOK || record.ErrorClass != "" {
		t.Fatalf("exact-date continuation was rejected: %#v", record)
	}
	record = calendarProviderRecord{Date: "20260904"}
	parseKRCalendarResponse(&record, raw)
	if !record.Completed || !record.SchemaOK || record.EndProof == "" {
		t.Fatalf("terminal opnd_yn proof was rejected: %#v", record)
	}
}

func TestUSCalendarCollectionDateWaitsUntil2010Eastern(t *testing.T) {
	et, err := time.LoadLocation("America/New_York")
	if err != nil {
		t.Fatal(err)
	}
	for _, fixture := range []struct {
		now  time.Time
		want string
	}{
		{time.Date(2026, 7, 6, 20, 9, 0, 0, et), "20260705"},
		{time.Date(2026, 7, 6, 20, 10, 0, 0, et), "20260706"},
		{time.Date(2026, 12, 7, 20, 10, 0, 0, et), "20261207"},
	} {
		if got := usCalendarSettledDate(fixture.now); got != fixture.want {
			t.Fatalf("settled date=%s want=%s at %s", got, fixture.want, fixture.now)
		}
	}
}

func TestKRCalendarUsesExactTupleAndClaimsOncePerDay(t *testing.T) {
	var mu sync.Mutex
	tokenRequests := 0
	calendarRequests := 0
	expiresAt := time.Now().In(kstZone).Add(2 * time.Hour).Format("2006-01-02 15:04:05")
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		mu.Lock()
		defer mu.Unlock()
		switch r.URL.Path {
		case "/oauth2/tokenP":
			tokenRequests++
			_, _ = w.Write([]byte(`{"access_token":"fixture-token","access_token_token_expired":"` + expiresAt + `"}`))
		case krCalendarPath:
			calendarRequests++
			if r.Method != http.MethodGet || r.Header.Get("tr_id") != krCalendarTR {
				t.Errorf("unexpected tuple %s %s %s", r.Method, r.URL.Path, r.Header.Get("tr_id"))
			}
			query := r.URL.Query()
			if query.Get("BASS_DT") != "20260904" {
				t.Errorf("BASS_DT=%q", query.Get("BASS_DT"))
			}
			if _, ok := query["CTX_AREA_FK"]; !ok {
				t.Error("CTX_AREA_FK is missing")
			}
			if _, ok := query["CTX_AREA_NK"]; !ok {
				t.Error("CTX_AREA_NK is missing")
			}
			w.Header().Set("tr_cont", "")
			_, _ = w.Write([]byte(`{"rt_cd":"0","msg_cd":"MCA00000","msg1":"정상처리","output":[{"bass_dt":"20260904","opnd_yn":"Y"}]}`))
		default:
			t.Errorf("unexpected path %s", r.URL.Path)
			http.NotFound(w, r)
		}
	}))
	defer server.Close()

	cfg := &config.Config{MyApp: "app", MySec: "secret", ProdUrl: server.URL}
	manager := auth.NewManager(cfg)
	client := kis.NewClient(manager)
	deps := &Deps{Auth: manager, KIS: client, DataRoot: t.TempDir()}
	service := NewMarketCalendarService(deps)
	now := time.Date(2026, 9, 4, 9, 0, 0, 0, kstZone)
	if err := service.collectKR(context.Background(), now); err != nil {
		t.Fatal(err)
	}
	if err := service.collectKR(context.Background(), now.Add(time.Hour)); err != nil {
		t.Fatal(err)
	}
	mu.Lock()
	defer mu.Unlock()
	if tokenRequests != 1 || calendarRequests != 1 {
		t.Fatalf("token=%d calendar=%d, want one of each", tokenRequests, calendarRequests)
	}
	record, err := service.readRecord("kis-kr", "20260904")
	if err != nil {
		t.Fatal(err)
	}
	if !record.Completed || !record.SchemaOK || record.ResponseHash == "" || record.RawResponseRef == "" {
		t.Fatalf("durable proof is incomplete: %#v", record)
	}
}

func TestSanitizeCalendarErrorHandlesMultibyteText(t *testing.T) {
	err := sanitizeCalendarError(assertionError(strings.Repeat("오류", 150)))
	if len([]rune(err)) > 240 {
		t.Fatalf("sanitized error has %d runes", len([]rune(err)))
	}
}

type assertionError string

func (e assertionError) Error() string { return string(e) }
