package handlers

import (
	"bytes"
	"context"
	"encoding/json"
	"errors"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"runtime"
	"strconv"
	"strings"
	"sync"
	"sync/atomic"
	"testing"
	"time"

	"github.com/koreainvestment/open-trading-api/api-gateway-go/auth"
	"github.com/koreainvestment/open-trading-api/api-gateway-go/config"
	"github.com/koreainvestment/open-trading-api/api-gateway-go/kis"
)

func n14AFinnhubFixture(t *testing.T) []byte {
	t.Helper()
	raw, err := os.ReadFile(filepath.Join("..", "..", "contracts", "fixtures", "market-calendar", "finnhub-market-holiday-US.json"))
	if err != nil {
		t.Fatal(err)
	}
	// The tracked text fixture has one packaging newline; replay the preserved
	// 5,636-byte HTTP entity exactly.
	raw = bytes.TrimSuffix(raw, []byte("\n"))
	if got := calendarHash(raw); got != "b3e6cb4e846fd717d1e11f1c2138cf83ea5bb7e702c77e3765dd1cdfa2289367" {
		t.Fatalf("Finnhub fixture hash=%s", got)
	}
	return raw
}

func TestN14AFinnhubCollectsOncePerEasternDateWithoutPersistingSecret(t *testing.T) {
	raw := n14AFinnhubFixture(t)
	var calls atomic.Int32
	const secret = "n14-fixture-secret"
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		calls.Add(1)
		if r.URL.Path != finnhubHolidayPath || r.URL.Query().Get("exchange") != "US" || r.URL.Query().Get("token") != secret {
			t.Errorf("unexpected Finnhub request %s?%s", r.URL.Path, r.URL.RawQuery)
		}
		w.Header().Set("Content-Type", "application/json")
		_, _ = w.Write(raw)
	}))
	defer server.Close()

	dataRoot := t.TempDir()
	credentials := t.TempDir()
	if err := os.WriteFile(filepath.Join(credentials, "finnhub-api-key"), []byte(secret+"\n"), 0o600); err != nil {
		t.Fatal(err)
	}
	service := NewMarketCalendarService(&Deps{DataRoot: dataRoot})
	service.credentialsDir = credentials
	service.finnhubBaseURL = server.URL
	service.finnhubHTTP = newFinnhubCalendarHTTPClient()
	now := time.Date(2026, 9, 8, 4, 30, 0, 0, time.UTC) // 2026-09-08 ET
	if err := service.collectFinnhubHoliday(context.Background(), now); err != nil {
		t.Fatal(err)
	}
	if err := service.collectFinnhubHoliday(context.Background(), now.Add(time.Hour)); err != nil {
		t.Fatal(err)
	}
	if calls.Load() != 1 {
		t.Fatalf("physical requests=%d, want 1", calls.Load())
	}
	record, err := service.readRecord(finnhubHolidayProvider, "20260908")
	if err != nil {
		t.Fatal(err)
	}
	if !record.Completed || !record.SchemaOK || len(record.HolidayObservations) != 62 {
		t.Fatalf("unexpected Finnhub record: %#v", record)
	}
	if got := record.HolidayObservations["20260907"]; got.Kind != "full_close" || got.RegularCloseLocal != nil {
		t.Fatalf("Labor Day observation=%#v", got)
	}
	if got := record.HolidayObservations["20261127"]; got.Kind != "early_close" || got.RegularCloseLocal == nil || *got.RegularCloseLocal != "13:00" || got.AfterCloseLocal != nil {
		t.Fatalf("early-close observation=%#v", got)
	}
	if record.Coverage == nil || len(record.Coverage.CoverageYears) != 0 || record.Coverage.CoverageKind != "explicit_dates_only" {
		t.Fatalf("coverage=%#v", record.Coverage)
	}
	err = filepath.Walk(service.root, func(path string, info os.FileInfo, walkErr error) error {
		if walkErr != nil || info.IsDir() {
			return walkErr
		}
		contents, readErr := os.ReadFile(path)
		if readErr != nil {
			return readErr
		}
		if strings.Contains(string(contents), secret) {
			return errors.New("Finnhub secret was persisted")
		}
		return nil
	})
	if err != nil {
		t.Fatal(err)
	}
}

func TestN14AFinnhubRejectsWholeInvalidSnapshotsAndRedirects(t *testing.T) {
	now := time.Date(2026, 9, 8, 0, 0, 0, 0, time.UTC)
	cases := map[string]string{
		"html":       `<html>ok</html>`,
		"empty":      `{"exchange":"US","timezone":"America/New_York","data":[]}`,
		"wrong-zone": `{"exchange":"US","timezone":"UTC","data":[{"eventName":"x","atDate":"2026-09-07","tradingHour":"","postMarket":""}]}`,
		"bad-time":   `{"exchange":"US","timezone":"America/New_York","data":[{"eventName":"x","atDate":"2026-09-07","tradingHour":"09:30-25:00","postMarket":""}]}`,
		"duplicate":  `{"exchange":"US","timezone":"America/New_York","data":[{"eventName":"x","atDate":"2026-09-07","tradingHour":"","postMarket":""},{"eventName":"y","atDate":"2026-09-07","tradingHour":"","postMarket":""}]}`,
	}
	for name, body := range cases {
		t.Run(name, func(t *testing.T) {
			observations, _, err := parseFinnhubHolidayResponse([]byte(body), now, "raw", calendarHash([]byte(body)), finnhubHolidaySemanticRequestHash())
			if err == nil || len(observations) != 0 {
				t.Fatalf("invalid snapshot was partially published: observations=%d err=%v", len(observations), err)
			}
		})
	}

	var hits atomic.Int32
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		hits.Add(1)
		if r.URL.Path == finnhubHolidayPath {
			w.Header().Set("Location", "/redirect-target")
			w.WriteHeader(http.StatusTemporaryRedirect)
			_, _ = w.Write([]byte(`redirect-body`))
			return
		}
		t.Error("redirect was followed")
	}))
	defer server.Close()
	credentials := t.TempDir()
	_ = os.WriteFile(filepath.Join(credentials, "finnhub-api-key"), []byte("fixture"), 0o600)
	service := NewMarketCalendarService(&Deps{DataRoot: t.TempDir()})
	service.credentialsDir = credentials
	service.finnhubBaseURL = server.URL
	err := service.collectFinnhubHoliday(context.Background(), now)
	if err == nil || hits.Load() != 1 {
		t.Fatalf("redirect err=%v physical requests=%d", err, hits.Load())
	}
	record, readErr := service.readRecord(finnhubHolidayProvider, "20260907")
	if readErr != nil || record.HTTPStatus != http.StatusTemporaryRedirect || record.ResponseHash == "" {
		t.Fatalf("original redirect response was not retained: record=%#v err=%v", record, readErr)
	}
}

func TestN14AFinnhubSizeCapAndMissingCredentialStayProviderLocal(t *testing.T) {
	now := time.Date(2026, 9, 8, 0, 0, 0, 0, time.UTC)
	missing := NewMarketCalendarService(&Deps{DataRoot: t.TempDir()})
	missing.credentialsDir = t.TempDir()
	if err := missing.collectFinnhubHoliday(context.Background(), now); err == nil {
		t.Fatal("missing optional credential must report only Finnhub unavailable")
	}
	if _, err := os.Stat(missing.attemptPath(finnhubHolidayProvider, "20260907")); !errors.Is(err, os.ErrNotExist) {
		t.Fatalf("missing credential consumed daily claim: %v", err)
	}
	if _, err := os.Stat(filepath.Join(missing.root, "provider-status", finnhubHolidayProvider+".json")); err != nil {
		t.Fatalf("provider-local status missing: %v", err)
	}

	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, _ *http.Request) {
		_, _ = w.Write([]byte(strings.Repeat("x", finnhubHolidayMaxBytes+1)))
	}))
	defer server.Close()
	credentials := t.TempDir()
	_ = os.WriteFile(filepath.Join(credentials, "finnhub-api-key"), []byte("fixture"), 0o600)
	oversized := NewMarketCalendarService(&Deps{DataRoot: t.TempDir()})
	oversized.credentialsDir = credentials
	oversized.finnhubBaseURL = server.URL
	if err := oversized.collectFinnhubHoliday(context.Background(), now); err == nil {
		t.Fatal("oversized body was accepted")
	}
	record, err := oversized.readRecord(finnhubHolidayProvider, "20260907")
	if err != nil || record.ErrorClass != "raw_size_cap" || record.RawResponseRef != "" {
		t.Fatalf("oversized response record=%#v err=%v", record, err)
	}
}

func TestN14AHolidayProofRejectsAxisTimeAndRawTampering(t *testing.T) {
	service := NewMarketCalendarService(&Deps{DataRoot: t.TempDir()})
	raw := n14AFinnhubFixture(t)
	hash := calendarHash(raw)
	rawRef := filepath.ToSlash(filepath.Join("shared", "market-calendar", "provider-raw", hash+".json"))
	now := time.Date(2026, 9, 8, 0, 0, 0, 0, time.UTC)
	observations, _, err := parseFinnhubHolidayResponse(raw, now, rawRef, hash, finnhubHolidaySemanticRequestHash())
	if err != nil {
		t.Fatal(err)
	}
	if err := service.persistRaw(hash, raw); err != nil {
		t.Fatal(err)
	}
	valid := observations["20260907"]
	if err := service.validateHolidayObservation("us", "regular", "20260907", valid); err != nil {
		t.Fatal(err)
	}
	if err := service.validateHolidayObservation("kr", "regular", "20260907", valid); err == nil {
		t.Fatal("axis tamper was accepted")
	}
	badTime := valid
	badTime.Coverage.ObservedAt = "not-a-time"
	if err := service.validateHolidayObservation("us", "regular", "20260907", badTime); err == nil {
		t.Fatal("time tamper was accepted")
	}
	if err := os.WriteFile(filepath.Join(service.root, "provider-raw", hash+".json"), []byte(`{}`), 0o640); err != nil {
		t.Fatal(err)
	}
	if err := service.validateHolidayObservation("us", "regular", "20260907", valid); err == nil {
		t.Fatal("raw tamper was accepted")
	}
}

func TestN14AKISCampaignTwoPagesLoopCrashAndLegacyClaim(t *testing.T) {
	terminal := func(trCont, fk, nk string) bool { return trCont == "E" && fk == "" && nk == "" }
	t.Run("two-pages", func(t *testing.T) {
		service := NewMarketCalendarService(&Deps{DataRoot: t.TempDir()})
		clock := time.Date(2026, 9, 8, 0, 0, 0, 0, time.UTC)
		service.kisCampaignNow = func() time.Time { return clock }
		service.kisCampaignWait = func(_ context.Context, duration time.Duration) error { clock = clock.Add(duration); return nil }
		calls := 0
		sender := func(_ context.Context, query, headers map[string]string, beforeSend func() error) ([]byte, http.Header, error) {
			if err := beforeSend(); err != nil {
				return nil, nil, err
			}
			calls++
			if query["BASS_DT"] != "20260908" {
				t.Fatalf("BASS_DT changed: %#v", query)
			}
			responseHeaders := http.Header{}
			responseHeaders.Set("X-MTD-HTTP-Status", "200")
			if calls == 1 {
				if headers["tr_cont"] != "" {
					t.Fatalf("first page continuation header=%q", headers["tr_cont"])
				}
				responseHeaders.Set("tr_cont", "M")
				return []byte(`{"rt_cd":"0","output":[{"bass_dt":"20260924","opnd_yn":"N"}],"ctx_area_fk":"A","ctx_area_nk":"B"}`), responseHeaders, nil
			}
			if headers["tr_cont"] != "N" || query["CTX_AREA_FK"] != "A" || query["CTX_AREA_NK"] != "B" {
				t.Fatalf("second page wiring query=%#v headers=%#v", query, headers)
			}
			responseHeaders.Set("tr_cont", "E")
			return []byte(`{"rt_cd":"0","output":[{"bass_dt":"20260928","opnd_yn":"Y"}],"ctx_area_fk":"","ctx_area_nk":""}`), responseHeaders, nil
		}
		if err := service.runKRCampaign(context.Background(), clock.In(kstZone), terminal, sender); err != nil {
			t.Fatal(err)
		}
		if calls != 2 {
			t.Fatalf("calls=%d", calls)
		}
		record, err := service.readRecord("kis-kr", "20260908")
		if err != nil || !record.Completed || len(record.Days) != 2 || record.PageRawResponseRefs[0] == "" {
			t.Fatalf("campaign record=%#v err=%v", record, err)
		}
	})

	t.Run("loop", func(t *testing.T) {
		service := NewMarketCalendarService(&Deps{DataRoot: t.TempDir()})
		clock := time.Date(2026, 9, 8, 0, 0, 0, 0, time.UTC)
		service.kisCampaignNow = func() time.Time { return clock }
		service.kisCampaignWait = func(_ context.Context, duration time.Duration) error { clock = clock.Add(duration); return nil }
		calls := 0
		sender := func(_ context.Context, _ map[string]string, _ map[string]string, beforeSend func() error) ([]byte, http.Header, error) {
			if err := beforeSend(); err != nil {
				return nil, nil, err
			}
			calls++
			headers := http.Header{"X-Mtd-Http-Status": []string{"200"}, "Tr_cont": []string{"M"}}
			return []byte(`{"rt_cd":"0","output":[{"bass_dt":"20260924","opnd_yn":"N"}],"ctx_area_fk":"A","ctx_area_nk":"B"}`), headers, nil
		}
		if err := service.runKRCampaign(context.Background(), clock.In(kstZone), terminal, sender); err != nil {
			t.Fatal(err)
		}
		var claim kisCalendarCampaignClaim
		raw, _ := os.ReadFile(service.kisCampaignClaimPath("20260908"))
		_ = jsonUnmarshalForN14(raw, &claim)
		if calls != 2 || !claim.Stopped || claim.ErrorClass != "repeated_cursor" {
			t.Fatalf("calls=%d claim=%#v", calls, claim)
		}
	})

	t.Run("crash-and-old-claim", func(t *testing.T) {
		service := NewMarketCalendarService(&Deps{DataRoot: t.TempDir()})
		clock := time.Date(2026, 9, 8, 0, 0, 0, 0, time.UTC)
		service.kisCampaignNow = func() time.Time { return clock }
		service.kisCampaignWait = func(_ context.Context, duration time.Duration) error { clock = clock.Add(duration); return nil }
		path := service.kisCampaignClaimPath("20260908")
		claim, err := service.loadOrCreateKISCampaignClaim(path, "20260908", clock)
		if err != nil {
			t.Fatal(err)
		}
		claim.SentCount = 1 // physical send happened; process died before response manifest.
		claim.PageAttempts[kisCampaignCursorKey("", "")] = 1
		claim.CampaignRevision = "pre-n14-a-revision"
		if err := writeCalendarAtomic(path, claim); err != nil {
			t.Fatal(err)
		}
		calls := 0
		sender := func(_ context.Context, _ map[string]string, _ map[string]string, beforeSend func() error) ([]byte, http.Header, error) {
			if err := beforeSend(); err != nil {
				return nil, nil, err
			}
			calls++
			headers := http.Header{"X-Mtd-Http-Status": []string{"200"}, "Tr_cont": []string{"E"}}
			return []byte(`{"rt_cd":"0","output":[{"bass_dt":"20260928","opnd_yn":"Y"}],"ctx_area_fk":"","ctx_area_nk":""}`), headers, nil
		}
		if err := service.runKRCampaign(context.Background(), clock.In(kstZone), terminal, sender); err != nil {
			t.Fatal(err)
		}
		if calls != 1 {
			t.Fatalf("resume calls=%d", calls)
		}
		raw, _ := os.ReadFile(path)
		_ = jsonUnmarshalForN14(raw, &claim)
		if claim.SentCount != 2 || !claim.Completed || claim.CampaignRevision != kisCalendarCampaignRevision {
			t.Fatalf("crash budget was reset: %#v", claim)
		}
		if !containsN14String(claim.RevisionHistory, "pre-n14-a-revision") {
			t.Fatalf("old revision was not retained: %#v", claim.RevisionHistory)
		}

		legacy := NewMarketCalendarService(&Deps{DataRoot: t.TempDir()})
		if _, err := legacy.claim("kis-kr", "20260908", clock); err != nil {
			t.Fatal(err)
		}
		legacyCalls := 0
		if err := legacy.runKRCampaign(context.Background(), clock.In(kstZone), terminal, func(_ context.Context, _ map[string]string, _ map[string]string, beforeSend func() error) ([]byte, http.Header, error) {
			if err := beforeSend(); err != nil {
				return nil, nil, err
			}
			legacyCalls++
			return nil, nil, nil
		}); err != nil {
			t.Fatal(err)
		}
		if legacyCalls != 0 {
			t.Fatalf("legacy same-day claim retransmitted %d times", legacyCalls)
		}

		ambiguous := NewMarketCalendarService(&Deps{DataRoot: t.TempDir()})
		ambiguous.kisCampaignNow = func() time.Time { return clock }
		ambiguousPath := ambiguous.kisCampaignClaimPath("20260908")
		ambiguousClaim, err := ambiguous.loadOrCreateKISCampaignClaim(ambiguousPath, "20260908", clock)
		if err != nil {
			t.Fatal(err)
		}
		ambiguousClaim.SentCount = 2
		ambiguousClaim.PageAttempts[kisCampaignCursorKey("", "")] = 2
		if err := writeCalendarAtomic(ambiguousPath, ambiguousClaim); err != nil {
			t.Fatal(err)
		}
		ambiguousCalls := 0
		if err := ambiguous.runKRCampaign(context.Background(), clock.In(kstZone), terminal, func(_ context.Context, _ map[string]string, _ map[string]string, beforeSend func() error) ([]byte, http.Header, error) {
			if err := beforeSend(); err != nil {
				return nil, nil, err
			}
			ambiguousCalls++
			return nil, nil, errors.New("must not send")
		}); err != nil {
			t.Fatal(err)
		}
		raw, _ = os.ReadFile(ambiguousPath)
		_ = jsonUnmarshalForN14(raw, &ambiguousClaim)
		if ambiguousCalls != 0 || !ambiguousClaim.Stopped || ambiguousClaim.ErrorClass != "page_retry_limit" {
			t.Fatalf("ambiguous retry budget reopened: calls=%d claim=%#v", ambiguousCalls, ambiguousClaim)
		}
	})

	t.Run("rate-limit-and-auth-stop", func(t *testing.T) {
		for _, status := range []int{http.StatusTooManyRequests, http.StatusUnauthorized} {
			t.Run(http.StatusText(status), func(t *testing.T) {
				service := NewMarketCalendarService(&Deps{DataRoot: t.TempDir()})
				clock := time.Date(2026, 9, 8, 0, 0, 0, 0, time.UTC)
				service.kisCampaignNow = func() time.Time { return clock }
				calls := 0
				sender := func(_ context.Context, _ map[string]string, _ map[string]string, beforeSend func() error) ([]byte, http.Header, error) {
					if err := beforeSend(); err != nil {
						return nil, nil, err
					}
					calls++
					headers := http.Header{"X-Mtd-Http-Status": []string{strconv.Itoa(status)}}
					return []byte(`{"rt_cd":"1","msg1":"stopped"}`), headers, errors.New("provider rejected request")
				}
				if err := service.runKRCampaign(context.Background(), clock.In(kstZone), terminal, sender); err != nil {
					t.Fatal(err)
				}
				var claim kisCalendarCampaignClaim
				raw, _ := os.ReadFile(service.kisCampaignClaimPath("20260908"))
				_ = jsonUnmarshalForN14(raw, &claim)
				if calls != 1 || !claim.Stopped {
					t.Fatalf("status=%d calls=%d claim=%#v", status, calls, claim)
				}
			})
		}
	})
}

func TestN14AKISSingleSendPreservesRedirectAndAuthWaitIsCancelable(t *testing.T) {
	var calendarHits atomic.Int32
	expiresAt := time.Now().In(kstZone).Add(2 * time.Hour).Format("2006-01-02 15:04:05")
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		switch r.URL.Path {
		case "/oauth2/tokenP":
			_, _ = w.Write([]byte(`{"access_token":"fixture-token","access_token_token_expired":"` + expiresAt + `"}`))
		case krCalendarPath:
			calendarHits.Add(1)
			w.Header().Set("Location", "/second-send")
			w.Header().Set("X-Original", "retained")
			w.WriteHeader(http.StatusTemporaryRedirect)
			_, _ = w.Write([]byte("original-307"))
		default:
			t.Errorf("unexpected redirected path %s", r.URL.Path)
		}
	}))
	defer server.Close()
	manager := auth.NewManager(&config.Config{MyApp: "app", MySec: "secret", ProdUrl: server.URL})
	client := kis.NewClient(manager)
	raw, headers, err := client.CallCalendarOnce(
		auth.WithKISOrigin(context.Background(), "calendar"), "market-calendar", "prod", http.MethodGet,
		krCalendarPath, krCalendarTR, map[string]string{"BASS_DT": "20260908", "CTX_AREA_FK": "", "CTX_AREA_NK": ""}, nil,
	)
	if err == nil || calendarHits.Load() != 1 || string(raw) != "original-307" || headers.Get("X-Original") != "retained" || headers.Get("X-MTD-HTTP-Status") != "307" {
		t.Fatalf("single send lost response: hits=%d raw=%q headers=%v err=%v", calendarHits.Load(), raw, headers, err)
	}

	var tokenHits atomic.Int32
	entered, release := make(chan struct{}), make(chan struct{})
	var enteredOnce sync.Once
	blocking := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, _ *http.Request) {
		tokenHits.Add(1)
		enteredOnce.Do(func() { close(entered) })
		<-release
		_, _ = w.Write([]byte(`{"access_token":"fixture-token","access_token_token_expired":"` + expiresAt + `"}`))
	}))
	defer blocking.Close()
	var releaseOnce sync.Once
	releaseOwner := func() { releaseOnce.Do(func() { close(release) }) }
	defer releaseOwner() // before blocking.Close, also on a failed assertion
	waitManager := auth.NewManager(&config.Config{MyApp: "app", MySec: "secret", ProdUrl: blocking.URL})
	var owner sync.WaitGroup
	owner.Add(1)
	go func() {
		defer owner.Done()
		_, _ = waitManager.Token(auth.WithKISOrigin(context.Background(), "calendar"), "owner", "prod")
	}()
	<-entered
	if tokenHits.Load() != 1 {
		t.Fatalf("owner token send did not start: sends=%d", tokenHits.Load())
	}
	// The owner's send stays blocked until release, and the waiter's deadline is
	// expired deterministically by signal (no wall-clock timer race under load).
	ctx := newN14ManualDeadline(auth.WithKISOrigin(context.Background(), "calendar"))
	started := make(chan struct{})
	waited := make(chan error, 1)
	go func() {
		close(started)
		_, err := waitManager.Token(ctx, "waiter", "prod")
		waited <- err
	}()
	<-started
	for range 8 {
		runtime.Gosched()
	}
	select {
	case err := <-waited:
		t.Fatalf("singleflight waiter returned before deadline expired: err=%v", err)
	default:
	}
	ctx.expire()
	waitErr := <-waited
	if !errors.Is(waitErr, context.DeadlineExceeded) || tokenHits.Load() != 1 {
		t.Fatalf("cancelable singleflight err=%v token sends=%d", waitErr, tokenHits.Load())
	}
	releaseOwner()
	owner.Wait()

	var retryHits atomic.Int32
	retrying := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, _ *http.Request) {
		retryHits.Add(1)
		w.WriteHeader(http.StatusTooManyRequests)
	}))
	defer retrying.Close()
	retryManager := auth.NewManager(&config.Config{MyApp: "app", MySec: "secret", ProdUrl: retrying.URL})
	// MK-4 returns the first tokenP failure immediately and reserves a minute.
	// Using a non-expiring caller context proves the first 429 stops without
	// retrying and never fails by a short wall-clock deadline on a busy host.
	_, retryErr := retryManager.Token(auth.WithKISOrigin(context.Background(), "calendar"), "retry", "prod")
	if retryErr == nil || errors.Is(retryErr, context.DeadlineExceeded) || retryHits.Load() != 1 {
		t.Fatalf("token failure did not stop at the first send: err=%v token sends=%d", retryErr, retryHits.Load())
	}

	if _, err := retryManager.Token(auth.WithKISOrigin(context.Background(), "calendar"), "retry", "prod"); err == nil || retryHits.Load() != 1 {
		t.Fatal("failed tokenP bypassed minute cooldown")
	}

	var staleHits atomic.Int32
	staleExpiry := time.Now().In(kstZone).Add(-time.Hour).Format("2006-01-02 15:04:05")
	stale := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, _ *http.Request) {
		staleHits.Add(1)
		_, _ = w.Write([]byte(`{"access_token":"stale-token","access_token_token_expired":"` + staleExpiry + `"}`))
	}))
	defer stale.Close()
	staleManager := auth.NewManager(&config.Config{MyApp: "app", MySec: "secret", ProdUrl: stale.URL})
	if token, err := staleManager.Token(auth.WithKISOrigin(context.Background(), "calendar"), "stale", "prod"); err == nil || token != "" || staleHits.Load() != 1 {
		t.Fatalf("expired token escaped refresh: token=%q err=%v sends=%d", token, err, staleHits.Load())
	}
}

func jsonUnmarshalForN14(raw []byte, target any) error {
	return json.Unmarshal(raw, target)
}

func containsN14String(values []string, wanted string) bool {
	for _, value := range values {
		if value == wanted {
			return true
		}
	}
	return false
}

// n14ManualDeadline is a context whose deadline expires deterministically on
// signal so singleflight cancellation never races a short wall-clock timer.
type n14ManualDeadline struct {
	context.Context
	done chan struct{}
	once sync.Once
}

func newN14ManualDeadline(parent context.Context) *n14ManualDeadline {
	return &n14ManualDeadline{Context: parent, done: make(chan struct{})}
}

func (c *n14ManualDeadline) Done() <-chan struct{} { return c.done }

func (c *n14ManualDeadline) Err() error {
	select {
	case <-c.done:
		return context.DeadlineExceeded
	default:
		return nil
	}
}

func (c *n14ManualDeadline) expire() { c.once.Do(func() { close(c.done) }) }
