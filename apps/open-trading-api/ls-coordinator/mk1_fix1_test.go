package main

import (
	"context"
	"errors"
	"net/http"
	"sync"
	"sync/atomic"
	"testing"
	"time"
)

// R1: single-key env. The token single-flight leader's caller cancels while
// OAuth is in flight. Does that quarantine PROD and fail unrelated requests?
func TestMK1Fix1CancelledTokenLeaderPoisonsProd(t *testing.T) {
	var oauth, business atomic.Int64
	e, _ := testEgress(t, func(w http.ResponseWriter, r *http.Request) {
		if r.URL.Path == "/oauth2/token" {
			_, _ = w.Write([]byte(`{"access_token":"tok","expires_in":3600}`))
			return
		}
		business.Add(1)
		_, _ = w.Write([]byte(`{"rsp_cd":"00000","t8451OutBlock":{}}`))
	})
	// Hold the first OAuth transport until cancellation. A successful token can
	// never win a sleep/deadline race and populate the cache in this fixture.
	started := make(chan struct{})
	base := http.DefaultTransport
	e.http.Transport = mkTransport(func(r *http.Request) (*http.Response, error) {
		if r.URL.Path == "/oauth2/token" && oauth.Add(1) == 1 {
			close(started)
			<-r.Context().Done()
			return nil, r.Context().Err()
		}
		return base.RoundTrip(r)
	})
	ctx, cancel := context.WithCancel(context.Background())
	defer cancel()
	done := make(chan error, 1)
	go func() {
		_, err := e.Execute(ctx, chartRequest("cancelled-leader"))
		done <- err
	}()
	<-started
	cancel()
	errA := <-done
	if !errors.Is(errA, context.Canceled) {
		t.Fatalf("cancel error=%v", errA)
	}
	if !e.pool.healthy(keyFingerprint(e.appKey)) {
		t.Error("cancellation quarantined PROD")
	}
	if got := e.credentials.Snapshot(); got.LastFailureAt != "" {
		t.Errorf("cancel recorded credential failure: %+v", got)
	}
	e.coordinator.stateOp(func(states map[string]*trState) {
		if states[rateKey(keyFingerprint(e.appKey), "oauth2-token")].failures != 0 {
			t.Error("cancel incremented OAuth failures")
		}
	})
	b := chartRequest("unrelated-after")
	out, err := e.Execute(context.Background(), b)
	t.Logf("B result=%q all=%v err=%v oauth=%d business=%d healthyProd=%v", out.Result, out.AllEligibleUnavailable, err, oauth.Load(), business.Load(), e.pool.healthy(keyFingerprint(e.appKey)))
	if err != nil || out.Result != "success" {
		t.Errorf("DEFECT: caller cancellation quarantined PROD; unrelated request got credential_unavailable with %d business sends", business.Load())
	}
	if out.Attempts != 1 || business.Load() != 1 || oauth.Load() != 2 {
		t.Fatalf("read recovery: %+v sends=%d oauth=%d", out, business.Load(), oauth.Load())
	}
}

// R2: single-key env. One transient OAuth 5xx; following request.
func TestMK1Fix1TransientOAuth5xxQuarantinesProd(t *testing.T) {
	var oauth, business atomic.Int64
	e, _ := testEgress(t, func(w http.ResponseWriter, r *http.Request) {
		if r.URL.Path == "/oauth2/token" {
			if oauth.Add(1) == 1 {
				w.WriteHeader(http.StatusBadGateway)
				return
			}
			_, _ = w.Write([]byte(`{"access_token":"tok","expires_in":3600}`))
			return
		}
		business.Add(1)
		_, _ = w.Write([]byte(`{"rsp_cd":"00000","t8451OutBlock":{}}`))
	})
	first, err1 := e.Execute(context.Background(), chartRequest("first"))
	second, err2 := e.Execute(context.Background(), chartRequest("second"))
	if err1 == nil || first.Result != "" || err2 != nil || second.Result != "success" || second.Attempts != 1 || oauth.Load() != 2 || business.Load() != 1 {
		t.Errorf("DEFECT: one OAuth 502 (not an auth failure) quarantined the only key; next read got credential_unavailable")
	}
}

// R3: single-key env. Concurrency per (key,TR): the held permit is released at
// the send boundary, so three same-TR requests must all reach the broker while
// none of them has been answered. Each broker handler holds its response until
// all three sends have arrived (event, not wall-clock). A serialized
// implementation never reaches three arrivals and the bounded wait fails.
func TestMK1Fix1HeldPermitSerializesSameTR(t *testing.T) {
	const sends = 3
	var arrived atomic.Int64
	allArrived := make(chan struct{})
	var serialized atomic.Bool
	e, _ := testEgress(t, func(w http.ResponseWriter, r *http.Request) {
		if r.URL.Path == "/oauth2/token" {
			_, _ = w.Write([]byte(`{"access_token":"tok","expires_in":3600}`))
			return
		}
		if arrived.Add(1) == sends {
			close(allArrived)
		}
		select {
		case <-allArrived:
		case <-time.After(10 * time.Second):
			serialized.Store(true)
		}
		_, _ = w.Write([]byte(`{"rsp_cd":"00000","t8451OutBlock":{}}`))
	})
	if _, err := e.token(context.Background(), "prod"); err != nil {
		t.Fatal(err)
	}
	var wg sync.WaitGroup
	for i := 0; i < sends; i++ {
		wg.Add(1)
		go func(i int) {
			defer wg.Done()
			out, err := e.Execute(context.Background(), chartRequest("ser-"+string(rune('a'+i))))
			if err != nil || out.Result != "success" {
				t.Errorf("concurrent request: %+v err=%v", out, err)
			}
		}(i)
	}
	wg.Wait()
	if got := arrived.Load(); got != sends {
		t.Fatalf("business sends=%d", got)
	}
	if serialized.Load() {
		t.Errorf("same-TR sends waited for broker responses: not all %d sends arrived before any response", sends)
	}
}

func TestMK1Fix1OAuthFailureClassification(t *testing.T) {
	for _, scenario := range []string{"transport", "ready", "401", "403", "malformed"} {
		t.Run(scenario, func(t *testing.T) {
			var oauth, business atomic.Int64
			e, _ := testEgress(t, func(w http.ResponseWriter, r *http.Request) {
				if r.URL.Path == "/oauth2/token" {
					if oauth.Add(1) == 1 {
						switch scenario {
						case "401":
							w.WriteHeader(http.StatusUnauthorized)
							return
						case "403":
							w.WriteHeader(http.StatusForbidden)
							return
						case "malformed":
							_, _ = w.Write([]byte(`{}`))
							return
						}
					}
					_, _ = w.Write([]byte(`{"access_token":"tok","expires_in":3600}`))
					return
				}
				business.Add(1)
				_, _ = w.Write([]byte(`{"rsp_cd":"00000"}`))
			})
			base := e.http.Transport
			if base == nil {
				base = http.DefaultTransport
			}
			if scenario == "transport" {
				var once atomic.Bool
				e.http.Transport = mkTransport(func(r *http.Request) (*http.Response, error) {
					if !once.Swap(true) {
						return nil, errors.New("mock OAuth connection failure")
					}
					return base.RoundTrip(r)
				})
			}
			if scenario == "ready" {
				e.coordinator.healthy.Store(false)
			}
			_, err := e.tokenLease(context.Background(), e.appKey, e.appSecret, "ls:prod", false, false)
			if err == nil {
				t.Fatal("expected OAuth failure")
			}
			auth := scenario == "401" || scenario == "403"
			if errors.Is(err, errCredentialUnavailable) != auth || e.pool.healthy(keyFingerprint(e.appKey)) == auth {
				t.Fatalf("incorrect OAuth grade: err=%v healthy=%v", err, e.pool.healthy(keyFingerprint(e.appKey)))
			}
			e.coordinator.healthy.Store(true)
			out, err := e.Execute(context.Background(), chartRequest("following"))
			if auth {
				if err != nil || out.Result != "credential_unavailable" || !out.AllEligibleUnavailable || oauth.Load() != 1 || business.Load() != 0 {
					t.Fatalf("auth rejection escaped quarantine: %+v err=%v", out, err)
				}
			} else if err != nil || out.Result != "success" || business.Load() != 1 {
				t.Fatalf("non-auth failure poisoned next request: %+v err=%v", out, err)
			}
		})
	}
}

func TestMK1Fix1CompletedTransientProbeKeepsPriorQuarantine(t *testing.T) {
	var oauth atomic.Int64
	e, _ := testEgress(t, func(w http.ResponseWriter, r *http.Request) {
		if oauth.Add(1) == 1 {
			w.WriteHeader(http.StatusBadGateway)
			return
		}
		_, _ = w.Write([]byte(`{"access_token":"tok","expires_in":3600}`))
	})
	id := keyFingerprint(e.appKey)
	until := time.Now().Add(-time.Second)
	e.pool.mu.Lock()
	e.pool.health[id] = keyHealth{Until: until}
	e.pool.mu.Unlock()
	if !e.pool.beginProbe(id) {
		t.Fatal("probe not admitted")
	}
	if _, err := e.tokenLease(context.Background(), e.appKey, e.appSecret, "ls:prod", true, false); err == nil || errors.Is(err, errCredentialUnavailable) {
		t.Fatalf("probe grade=%v", err)
	}
	e.pool.mu.Lock()
	health := e.pool.health[id]
	e.pool.mu.Unlock()
	if health.Probing || !health.Until.Equal(until) || e.pool.healthy(id) {
		t.Fatalf("transient probe changed quarantine: %+v", health)
	}
	if !e.pool.beginProbe(id) {
		t.Fatal("completed probe left in-flight ownership")
	}
	if _, err := e.tokenLease(context.Background(), e.appKey, e.appSecret, "ls:prod", true, false); err != nil || !e.pool.healthy(id) {
		t.Fatalf("successful probe did not recover: %v", err)
	}
}
