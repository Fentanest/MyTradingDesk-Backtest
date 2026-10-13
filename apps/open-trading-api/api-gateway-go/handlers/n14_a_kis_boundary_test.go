package handlers

// Loopback acceptance tests count OAuth and CTCA at their physical owners and
// inspect the fsynced claim from inside the receiving HTTP handler.
import (
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"net/http"
	"net/http/httptest"
	"os"
	"reflect"
	"strconv"
	"sync/atomic"
	"testing"
	"time"

	"github.com/koreainvestment/open-trading-api/api-gateway-go/auth"
	"github.com/koreainvestment/open-trading-api/api-gateway-go/config"
	"github.com/koreainvestment/open-trading-api/api-gateway-go/kis"
)

func n14TokenBody() string {
	return `{"access_token":"fixture-token","access_token_token_expired":"` + time.Now().In(kstZone).Add(2*time.Hour).Format("2006-01-02 15:04:05") + `"}`
}
func n14CampaignForServer(t *testing.T, url string) (*MarketCalendarService, time.Time) {
	t.Helper()
	manager := auth.NewManager(&config.Config{MyApp: "app", MySec: "secret", ProdUrl: url})
	service := NewMarketCalendarService(&Deps{DataRoot: t.TempDir(), Auth: manager, KIS: kis.NewClient(manager)})
	now := time.Date(2026, 9, 8, 0, 0, 0, 0, time.UTC)
	clock := now
	service.kisCampaignNow = func() time.Time { return clock }
	service.kisCampaignWait = func(_ context.Context, d time.Duration) error { clock = clock.Add(d); return nil }
	return service, now
}
func n14ReadClaim(t *testing.T, s *MarketCalendarService) kisCalendarCampaignClaim {
	t.Helper()
	raw, err := os.ReadFile(s.kisCampaignClaimPath("20260908"))
	if err != nil {
		t.Fatal(err)
	}
	var claim kisCalendarCampaignClaim
	if err = json.Unmarshal(raw, &claim); err != nil {
		t.Fatal(err)
	}
	return claim
}
func n14Terminal(header, fk, nk string) bool { return header == "E" && fk == "" && nk == "" }
func TestN14AKISAuthenticationDoesNotSpendBusinessBudget(t *testing.T) {
	for _, name := range []string{"oauth-401", "invalid-token", "missing-config", "missing-credentials"} {
		t.Run(name, func(t *testing.T) {
			var oauth, business, observed atomic.Int32
			server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
				if r.URL.Path == "/oauth2/tokenP" {
					oauth.Add(1)
					if name == "oauth-401" {
						w.WriteHeader(401)
					}
					_, _ = w.Write([]byte(`{"error":"invalid token"}`))
					return
				}
				business.Add(1)
			}))
			defer server.Close()
			service, now := n14CampaignForServer(t, server.URL)
			if name == "missing-config" {
				service.deps.Auth = auth.NewManager(nil)
				service.deps.KIS = kis.NewClient(service.deps.Auth)
			}
			if name == "missing-credentials" {
				service.deps.Auth = auth.NewManager(&config.Config{ProdUrl: server.URL})
				service.deps.KIS = kis.NewClient(service.deps.Auth)
			}
			service.deps.Auth.SetOutboundObserver(func(o auth.OutboundObservation) { observed.Add(1); service.deps.KIS.ObserveAuthOutbound(o) })
			for i := 0; i < 2; i++ {
				if err := service.collectKRCampaign(context.Background(), now, n14Terminal); err != nil {
					t.Fatal(err)
				}
			}
			claim := n14ReadClaim(t, service)
			wantOAuth := int32(1)
			if name == "missing-config" || name == "missing-credentials" {
				wantOAuth = 0
			}
			if oauth.Load() != wantOAuth || observed.Load() != wantOAuth || business.Load() != 0 || claim.SentCount != 0 || len(claim.PageAttempts) != 0 || !claim.Stopped || claim.ErrorClass != "auth" {
				t.Fatalf("oauth=%d observed=%d business=%d claim=%+v", oauth.Load(), observed.Load(), business.Load(), claim)
			}
		})
	}
}
func TestN14AKISRetriesPreservePageIdentityAndDurableCount(t *testing.T) {
	for _, continuation := range []bool{false, true} {
		t.Run(fmt.Sprintf("continuation-%t", continuation), func(t *testing.T) {
			var service *MarketCalendarService
			var oauth, business atomic.Int32
			identities := []string{}
			server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
				if r.URL.Path == "/oauth2/tokenP" {
					oauth.Add(1)
					_, _ = w.Write([]byte(n14TokenBody()))
					return
				}
				hit := int(business.Add(1))
				claim := n14ReadClaim(t, service)
				if claim.SentCount != hit {
					t.Errorf("physical send preceded durable count: hits=%d claim=%+v", hit, claim)
				}
				identities = append(identities, r.URL.RawQuery+"|tr_cont="+r.Header.Get("tr_cont"))
				if continuation && hit == 1 {
					w.Header().Set("tr_cont", "M")
					_, _ = w.Write([]byte(`{"rt_cd":"0","output":[{"bass_dt":"20260924","opnd_yn":"N"}],"ctx_area_fk":"A","ctx_area_nk":"B"}`))
					return
				}
				failedHit := 1
				if continuation {
					failedHit = 2
				}
				if hit == failedHit {
					conn, _, err := w.(http.Hijacker).Hijack()
					if err != nil {
						t.Error(err)
						return
					}
					_ = conn.Close()
					return
				}
				w.Header().Set("tr_cont", "E")
				_, _ = w.Write([]byte(`{"rt_cd":"0","output":[{"bass_dt":"20260928","opnd_yn":"Y"}],"ctx_area_fk":"","ctx_area_nk":""}`))
			}))
			defer server.Close()
			var now time.Time
			service, now = n14CampaignForServer(t, server.URL)
			if err := service.collectKRCampaign(context.Background(), now, n14Terminal); err != nil {
				t.Fatal(err)
			}
			claim := n14ReadClaim(t, service)
			want := 2
			if continuation {
				want = 3
			}
			if business.Load() != int32(want) || oauth.Load() != 1 || claim.SentCount != want || !claim.Completed {
				t.Fatalf("oauth=%d hits=%d claim=%+v", oauth.Load(), business.Load(), claim)
			}
			if !reflect.DeepEqual(identities[len(identities)-1], identities[len(identities)-2]) {
				t.Fatalf("retry identity changed: %v", identities)
			}
			expectedHeader := ""
			if continuation {
				expectedHeader = "N"
			}
			expectedQuery := "BASS_DT=20260908&CTX_AREA_FK=&CTX_AREA_NK="
			if continuation {
				expectedQuery = "BASS_DT=20260908&CTX_AREA_FK=A&CTX_AREA_NK=B"
			}
			if identities[len(identities)-1] != expectedQuery+"|tr_cont="+expectedHeader {
				t.Fatal(identities)
			}
		})
	}
}
func TestN14AKISOneSendRedirectTransportAndBeforeSendFailure(t *testing.T) {
	for _, name := range []string{"307", "308", "transport", "claim-failure"} {
		t.Run(name, func(t *testing.T) {
			var oauth, business, hook atomic.Int32
			server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
				if r.URL.Path == "/oauth2/tokenP" {
					oauth.Add(1)
					_, _ = w.Write([]byte(n14TokenBody()))
					return
				}
				business.Add(1)
				if hook.Load() != 1 {
					t.Error("business sent before hook")
				}
				if r.URL.Path != krCalendarPath {
					t.Errorf("redirect followed: %s", r.URL.Path)
				}
				if name == "transport" {
					conn, _, err := w.(http.Hijacker).Hijack()
					if err != nil {
						t.Error(err)
						return
					}
					_ = conn.Close()
					return
				}
				status, _ := strconv.Atoi(name)
				w.Header().Set("Location", "/must-not-follow")
				w.Header().Add("X-Original", "one")
				w.Header().Add("X-Original", "two")
				w.WriteHeader(status)
				_, _ = w.Write([]byte("original-" + name))
			}))
			defer server.Close()
			service, _ := n14CampaignForServer(t, server.URL)
			raw, headers, err := service.deps.KIS.CallCalendarOnceBeforeSend(auth.WithKISOrigin(context.Background(), "calendar"), "market-calendar", "prod", http.MethodGet, krCalendarPath, krCalendarTR, nil, nil, func() error {
				hook.Add(1)
				if name == "claim-failure" {
					return errors.New("fixture fsync failure")
				}
				return nil
			})
			var staged *kis.CalendarCallError
			if !errors.As(err, &staged) || oauth.Load() != 1 || hook.Load() != 1 {
				t.Fatalf("oauth=%d hook=%d error=%v", oauth.Load(), hook.Load(), err)
			}
			if name == "claim-failure" {
				if business.Load() != 0 || staged.Stage != kis.CalendarStageBeforeSend {
					t.Fatal("claim failure crossed business boundary")
				}
				return
			}
			if business.Load() != 1 || staged.Stage != kis.CalendarStageBusiness {
				t.Fatalf("hits=%d error=%v", business.Load(), err)
			}
			if name != "transport" && (string(raw) != "original-"+name || headers.Get("X-MTD-HTTP-Status") != name || !reflect.DeepEqual(headers.Values("X-Original"), []string{"one", "two"})) {
				t.Fatalf("raw=%q headers=%v", raw, headers)
			}
		})
	}
}

func TestN14AKISOAuthDeadlinePreventsBusinessSend(t *testing.T) {
	var oauth, business, hooks atomic.Int32
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if r.URL.Path == "/oauth2/tokenP" {
			oauth.Add(1)
			// MK-4 removes short token retries; cancel an actual in-flight OAuth request.
			select {
			case <-r.Context().Done():
			case <-time.After(100 * time.Millisecond):
			}
			return
		}
		business.Add(1)
	}))
	defer server.Close()
	service, _ := n14CampaignForServer(t, server.URL)
	ctx, cancel := context.WithTimeout(auth.WithKISOrigin(context.Background(), "calendar"), 20*time.Millisecond)
	defer cancel()
	started := time.Now()
	_, _, err := service.deps.KIS.CallCalendarOnceBeforeSend(ctx, "market-calendar", "prod", http.MethodGet, krCalendarPath, krCalendarTR, nil, nil, func() error { hooks.Add(1); return nil })
	var stage *kis.CalendarCallError
	if !errors.As(err, &stage) || stage.Stage != kis.CalendarStageAuth || !errors.Is(err, context.DeadlineExceeded) || time.Since(started) > 250*time.Millisecond || oauth.Load() != 1 || business.Load() != 0 || hooks.Load() != 0 {
		t.Fatalf("err=%v oauth=%d business=%d hooks=%d elapsed=%s", err, oauth.Load(), business.Load(), hooks.Load(), time.Since(started))
	}
}
