package main

import (
	"context"
	"crypto/hmac"
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"fmt"
	"net/http"
	"os"
	"path/filepath"
	"sync/atomic"
	"testing"
	"time"
)

func n14DWindow(t *testing.T, year int, month time.Month, day int) *ExecutionWindow {
	t.Helper()
	location, err := time.LoadLocation("America/New_York")
	if err != nil {
		t.Fatal(err)
	}
	start := time.Date(year, month, day, 20, 10, 0, 0, location).UTC()
	return &ExecutionWindow{StartUTC: start.Unix(), EndUTC: start.Add(5 * time.Hour).Unix()}
}

func n14DRequest(window *ExecutionWindow) ExecuteRequest {
	body, _ := json.Marshal(map[string]any{
		"g3204InBlock": map[string]any{
			"gubun": "3", "symbol": "AAPL", "exchcd": "82",
		},
	})
	return ExecuteRequest{
		RequestID: "n14-d-request", Caller: "core-engine", TR: "g3204",
		Lane: "background-repair/backfill", LogicalWorkID: "us:regular:AAPL:W:2026-W10",
		ExecutionWindow: window, Body: body,
	}
}

func TestN14DOutsideWindowSendsNothing(t *testing.T) {
	egress, requests := testEgress(t, func(w http.ResponseWriter, _ *http.Request) {
		_, _ = w.Write([]byte(`{"rsp_cd":"00000"}`))
	})
	response, err := egress.Execute(context.Background(), n14DRequest(n14DWindow(t, 2026, time.March, 6)))
	if err != nil {
		t.Fatal(err)
	}
	if response.Result != "queued_outside_window" || !response.Retryable {
		t.Fatalf("unexpected typed result: %+v", response)
	}
	if requests.Load() != 0 {
		t.Fatalf("window-closed request reached OAuth/broker %d times", requests.Load())
	}
}

func TestN14DMissingWindowKeepsOldTransportInactive(t *testing.T) {
	for _, lane := range []string{"background-repair/backfill", "background", "repair", "backfill"} {
		req := n14DRequest(nil)
		req.Lane = lane
		contract := officialTRContracts()[req.TR]
		if err := validateExecuteRequest(req, contract); err == nil {
			t.Fatalf("lane alias %q admitted confirmed W request without a window", lane)
		}
	}

	req := n14DRequest(nil)
	contract := officialTRContracts()[req.TR]
	daily := req
	daily.Body, _ = json.Marshal(map[string]any{"g3204InBlock": map[string]any{"gubun": "2"}})
	if err := validateExecuteRequest(daily, contract); err != nil {
		t.Fatalf("D path was blocked by weekend contract: %v", err)
	}
}

func TestN14DPermitWaitExpiryStopsFinalBrokerSend(t *testing.T) {
	var brokerCalls atomic.Int64
	egress, _ := testEgress(t, func(w http.ResponseWriter, r *http.Request) {
		if r.URL.Path == "/oauth2/token" {
			_, _ = w.Write([]byte(`{"access_token":"token","expires_in":3600}`))
			return
		}
		brokerCalls.Add(1)
		_, _ = w.Write([]byte(`{"rsp_cd":"00000"}`))
	})
	window := n14DWindow(t, 2026, time.March, 6)
	inside := time.Unix(window.StartUTC+1, 0).UTC()
	expired := time.Unix(window.EndUTC, 0).UTC()
	var checks atomic.Int64
	egress.now = func() time.Time {
		if checks.Add(1) >= 3 {
			return expired
		}
		return inside
	}
	response, err := egress.Execute(context.Background(), n14DRequest(window))
	if err != nil {
		t.Fatal(err)
	}
	if response.Result != "queued_outside_window" || !response.Retryable {
		t.Fatalf("unexpected expiry result: %+v", response)
	}
	if brokerCalls.Load() != 0 {
		t.Fatalf("expired request reached final broker send %d times", brokerCalls.Load())
	}
}

func TestN14DInsideWindowReachesFinalBrokerBoundary(t *testing.T) {
	var brokerCalls atomic.Int64
	egress, _ := testEgress(t, func(w http.ResponseWriter, r *http.Request) {
		if r.URL.Path == "/oauth2/token" {
			_, _ = w.Write([]byte(`{"access_token":"token","expires_in":3600}`))
			return
		}
		brokerCalls.Add(1)
		_, _ = w.Write([]byte(`{"rsp_cd":"00000"}`))
	})
	window := n14DWindow(t, 2026, time.October, 30)
	egress.now = func() time.Time { return time.Unix(window.StartUTC+1, 0).UTC() }
	response, err := egress.Execute(context.Background(), n14DRequest(window))
	if err != nil {
		t.Fatal(err)
	}
	if response.Result != "success" || brokerCalls.Load() != 1 {
		t.Fatalf("inside-window transport result=%+v broker_calls=%d", response, brokerCalls.Load())
	}
}

func TestN14DPhysicalAttemptCapStopsAfterFirst503(t *testing.T) {
	var brokerCalls atomic.Int64
	egress, _ := testEgress(t, func(w http.ResponseWriter, r *http.Request) {
		if r.URL.Path == "/oauth2/token" {
			_, _ = w.Write([]byte(`{"access_token":"token","expires_in":3600}`))
			return
		}
		brokerCalls.Add(1)
		w.WriteHeader(http.StatusServiceUnavailable)
		_, _ = w.Write([]byte(`{"rsp_cd":"IGW00201"}`))
	})
	window := n14DWindow(t, 2026, time.October, 30)
	egress.now = func() time.Time { return time.Unix(window.StartUTC+1, 0).UTC() }
	req := n14DRequest(window)
	req.MaxPhysicalAttempts = 1
	response, err := egress.Execute(context.Background(), req)
	if err != nil {
		t.Fatal(err)
	}
	if response.Attempts != 1 || brokerCalls.Load() != 1 {
		t.Fatalf("physical cap was exceeded: response=%+v broker_calls=%d", response, brokerCalls.Load())
	}
}

func TestN7S92FKRPageCapCountsPhysicalEgressSends(t *testing.T) {
	var brokerCalls atomic.Int64
	egress, _ := testEgress(t, func(w http.ResponseWriter, r *http.Request) {
		if r.URL.Path == "/oauth2/token" {
			_, _ = w.Write([]byte(`{"access_token":"token","expires_in":3600}`))
			return
		}
		brokerCalls.Add(1)
		w.WriteHeader(http.StatusServiceUnavailable)
		_, _ = w.Write([]byte(`{"rsp_cd":"IGW00201"}`))
	})

	remaining := 8
	pages := 0
	for remaining > 0 {
		req := executeFixture("t8451", "background", map[string]any{
			"t8451InBlock": map[string]any{"shcode": "005930", "gubun": "2"},
		})
		req.RequestID = fmt.Sprintf("n7s9-2f-kr-page-%d", pages)
		req.LogicalWorkID = fmt.Sprintf("kr:krx:005930:D:page-%d", pages)
		req.MaxPhysicalAttempts = remaining
		response, err := egress.Execute(context.Background(), req)
		if err != nil {
			t.Fatal(err)
		}
		if response.Attempts < 1 || response.Attempts > remaining {
			t.Fatalf("invalid physical attempts: remaining=%d response=%+v", remaining, response)
		}
		remaining -= response.Attempts
		pages++
	}
	if got := brokerCalls.Load(); got != 8 {
		t.Fatalf("eight reserved sends became page-local retries: pages=%d broker_sends=%d", pages, got)
	}
	if pages != 3 {
		t.Fatalf("eight-send budget should be consumed as 3+3+2, pages=%d", pages)
	}

	before := brokerCalls.Load()
	if remaining != 0 {
		t.Fatalf("budget was not exhausted: %d", remaining)
	}
	if got := brokerCalls.Load() - before; got != 0 {
		t.Fatalf("exhausted KR page budget sent %d additional requests", got)
	}

	var oneSendCalls atomic.Int64
	oneSend, _ := testEgress(t, func(w http.ResponseWriter, r *http.Request) {
		if r.URL.Path == "/oauth2/token" {
			_, _ = w.Write([]byte(`{"access_token":"token","expires_in":3600}`))
			return
		}
		oneSendCalls.Add(1)
		w.WriteHeader(http.StatusServiceUnavailable)
		_, _ = w.Write([]byte(`{"rsp_cd":"IGW00201"}`))
	})
	req := executeFixture("t8451", "background", map[string]any{
		"t8451InBlock": map[string]any{"shcode": "005930", "gubun": "2"},
	})
	req.RequestID = "n7s9-2f-kr-first-503"
	req.MaxPhysicalAttempts = 1
	response, err := oneSend.Execute(context.Background(), req)
	if err != nil {
		t.Fatal(err)
	}
	if response.Attempts != 1 || oneSendCalls.Load() != 1 {
		t.Fatalf("first 503 was retried after a one-send grant: response=%+v broker_sends=%d", response, oneSendCalls.Load())
	}
}

func TestN14DPhysicalCapContractFixtureRoundTrips(t *testing.T) {
	raw, err := os.ReadFile(filepath.Join("..", "contracts", "fixtures", "ls-execute-physical-cap.json"))
	if err != nil { t.Fatal(err) }
	var req ExecuteRequest
	if err := json.Unmarshal(raw, &req); err != nil { t.Fatal(err) }
	if req.MaxPhysicalAttempts != 1 || req.TR != "g3204" { t.Fatalf("fixture decoded incorrectly: %+v", req) }
	roundTrip, err := json.Marshal(req)
	if err != nil { t.Fatal(err) }
	var decoded map[string]any
	if err := json.Unmarshal(roundTrip, &decoded); err != nil { t.Fatal(err) }
	if decoded["max_physical_attempts"] != float64(1) { t.Fatalf("cap lost in Go round trip: %s", roundTrip) }
}

func TestN14DWindowIsBoundToCallerSignature(t *testing.T) {
	egress, requests := testEgress(t, func(w http.ResponseWriter, _ *http.Request) {
		_, _ = w.Write([]byte(`{"rsp_cd":"00000"}`))
	})
	secret := []byte("01234567890123456789012345678901")
	egress.authRequired = true
	egress.authSecrets = map[string][]byte{"core-engine": secret}
	req := n14DRequest(n14DWindow(t, 2026, time.March, 6))
	body, err := json.Marshal(req)
	if err != nil {
		t.Fatal(err)
	}
	mac := hmac.New(sha256.New, secret)
	_, _ = mac.Write(body)
	valid := hex.EncodeToString(mac.Sum(nil))
	if !egress.Authenticate(body, valid, req.Caller) {
		t.Fatal("valid signed execution window was rejected")
	}

	var changed map[string]any
	if err := json.Unmarshal(body, &changed); err != nil {
		t.Fatal(err)
	}
	changed["execution_window"].(map[string]any)["end_utc"] = float64(req.ExecutionWindow.EndUTC + 1)
	mutated, _ := json.Marshal(changed)
	if egress.Authenticate(mutated, valid, req.Caller) {
		t.Fatal("window mutation retained the original request signature")
	}
	if requests.Load() != 0 {
		t.Fatalf("signature verification unexpectedly sent %d requests", requests.Load())
	}
}

func TestN14DPermitPreservesWindowIdentity(t *testing.T) {
	window := n14DWindow(t, 2026, time.October, 30)
	coordinator := NewCoordinator("", map[string]time.Duration{"g3204": time.Millisecond})
	defer coordinator.Close()
	permit, err := coordinator.Acquire(context.Background(), AcquireRequest{
		Caller: "core-engine", TR: "g3204", Lane: "background", WorkUnit: "bucket", ExecutionWindow: window,
	})
	if err != nil {
		t.Fatal(err)
	}
	if !sameExecutionWindow(window, permit.ExecutionWindow) {
		t.Fatalf("permit lost execution window: request=%+v permit=%+v", window, permit.ExecutionWindow)
	}
}
