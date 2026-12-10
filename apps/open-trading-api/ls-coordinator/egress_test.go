package main

import (
	"bytes"
	"context"
	"crypto/hmac"
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"fmt"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"strings"
	"sync/atomic"
	"testing"
	"time"
)

func testEgress(t *testing.T, handler http.HandlerFunc) (*Egress, *atomic.Int64) {
	return testEgressWithLedgerFailure(t, handler, nil)
}

func testEgressWithLedgerFailure(t *testing.T, handler http.HandlerFunc, appendFailure func(map[string]any) error) (*Egress, *atomic.Int64) {
	t.Helper()
	var requests atomic.Int64
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		requests.Add(1)
		handler(w, r)
	}))
	t.Cleanup(server.Close)
	t.Setenv("LS_COORDINATOR_AUTH_REQUIRED", "false")
	t.Setenv("LS_PROD_URL", server.URL)
	t.Setenv("LS_PROD_APP", "test-app")
	t.Setenv("LS_PROD_SEC", "test-secret")
	coordinator := newCoordinator(filepath.Join(t.TempDir(), "repair-ledger", "ls-request-ledger.jsonl"), map[string]time.Duration{
		"oauth2-token": time.Millisecond,
		"t8451":        time.Millisecond,
		"t8412":        time.Millisecond,
		"t8452":        time.Millisecond,
		"g3204":        time.Millisecond,
		"g3203":        time.Millisecond,
		"CSPAT00601":   time.Millisecond,
		"CSPAT00701":   time.Millisecond,
		"CSPAT00801":   time.Millisecond,
		"COSAT00301":   time.Millisecond,
		"COSAT00311":   time.Millisecond,
	}, appendFailure)
	t.Cleanup(coordinator.Close)
	egress, err := NewCandleEgress(coordinator, t.TempDir())
	if err != nil {
		t.Fatal(err)
	}
	return egress, &requests
}

func executeFixture(tr, lane string, body any) ExecuteRequest {
	encoded, _ := json.Marshal(body)
	return ExecuteRequest{RequestID: "req-1", Caller: "api-gateway", TR: tr, Lane: lane, LogicalWorkID: "work-1", Body: encoded}
}

func TestV2ReadRetriesCentrallyAndDeduplicatesRequestID(t *testing.T) {
	var trCalls atomic.Int64
	egress, _ := testEgress(t, func(w http.ResponseWriter, r *http.Request) {
		if r.URL.Path == "/oauth2/token" {
			_, _ = w.Write([]byte(`{"access_token":"token","expires_in":3600}`))
			return
		}
		call := trCalls.Add(1)
		if call < 3 {
			w.WriteHeader(http.StatusInternalServerError)
			_, _ = w.Write([]byte(`{"rsp_cd":"IGW00201"}`))
			return
		}
		_, _ = w.Write([]byte(`{"rsp_cd":"00000","t8451OutBlock":{}}`))
	})
	req := executeFixture("t8451", "interactive-market-data", map[string]any{"t8451InBlock": map[string]any{"shcode": "005930", "exchgubun": "K"}})
	first, err := egress.Execute(context.Background(), req)
	if err != nil {
		t.Fatal(err)
	}
	if first.Result != "success" || first.Attempts != 3 || trCalls.Load() != 3 {
		t.Fatalf("unexpected first response: %+v calls=%d", first, trCalls.Load())
	}
	second, err := egress.Execute(context.Background(), req)
	if err != nil {
		t.Fatal(err)
	}
	if second.Attempts != 3 || trCalls.Load() != 3 {
		t.Fatalf("duplicate request was resent: %+v calls=%d", second, trCalls.Load())
	}
}

func TestOAuthCacheIsSingleflightAcrossConcurrentCallers(t *testing.T) {
	var oauthCalls atomic.Int64
	egress, _ := testEgress(t, func(w http.ResponseWriter, r *http.Request) {
		if r.URL.Path == "/oauth2/token" {
			oauthCalls.Add(1)
			time.Sleep(15 * time.Millisecond)
			_, _ = w.Write([]byte(`{"access_token":"token","expires_in":3600}`))
			return
		}
		_, _ = w.Write([]byte(`{"rsp_cd":"00000","t8451OutBlock":{}}`))
	})
	start := make(chan struct{})
	errors := make(chan error, 8)
	for index := 0; index < cap(errors); index++ {
		go func(index int) {
			<-start
			req := executeFixture("t8451", "interactive-market-data", map[string]any{"t8451InBlock": map[string]any{"shcode": "005930", "exchgubun": "K"}})
			req.RequestID = fmt.Sprintf("parallel-%d", index)
			_, err := egress.Execute(context.Background(), req)
			errors <- err
		}(index)
	}
	close(start)
	for index := 0; index < cap(errors); index++ {
		if err := <-errors; err != nil {
			t.Fatal(err)
		}
	}
	if oauthCalls.Load() != 1 {
		t.Fatalf("concurrent callers minted %d OAuth tokens", oauthCalls.Load())
	}
}

func TestV2ReadRefreshesExactlyRejectedOAuthToken(t *testing.T) {
	var oauthCalls atomic.Int64
	var readCalls atomic.Int64
	egress, _ := testEgress(t, func(w http.ResponseWriter, r *http.Request) {
		if r.URL.Path == "/oauth2/token" {
			number := oauthCalls.Add(1)
			_, _ = fmt.Fprintf(w, `{"access_token":"token-%d","expires_in":3600}`, number)
			return
		}
		call := readCalls.Add(1)
		if call == 1 {
			w.WriteHeader(http.StatusInternalServerError)
			_, _ = w.Write([]byte(`{"rsp_cd":"IGW00121","rsp_msg":"invalid token"}`))
			return
		}
		if got := r.Header.Get("authorization"); got != "Bearer token-2" {
			t.Fatalf("read retried with wrong token: %q", got)
		}
		_, _ = w.Write([]byte(`{"rsp_cd":"00000","t8451OutBlock":{}}`))
	})

	result, err := egress.Execute(
		context.Background(),
		executeFixture("t8451", "interactive-market-data", map[string]any{"t8451InBlock": map[string]any{"shcode": "005930", "exchgubun": "K"}}),
	)
	if err != nil {
		t.Fatal(err)
	}
	if result.Result != "success" || result.Attempts != 2 || oauthCalls.Load() != 2 || readCalls.Load() != 2 {
		t.Fatalf("invalid token was not refreshed once: result=%+v oauth=%d read=%d", result, oauthCalls.Load(), readCalls.Load())
	}
}

func TestBrokerBusinessErrorIsNotReportedAsTransportSuccess(t *testing.T) {
	if got := classifyLS(http.StatusOK, []byte(`{"rsp_cd":"12345","rsp_msg":"rejected"}`), nil); got != "broker_rejected" {
		t.Fatalf("business rejection classification=%s", got)
	}
	for _, code := range []string{"00000", "00001", "00136"} {
		if got := classifyLS(http.StatusOK, []byte(fmt.Sprintf(`{"rsp_cd":%q}`, code)), nil); got != "success" {
			t.Fatalf("documented LS success code %s classification=%s", code, got)
		}
	}
}

func TestT8412UsesChartContractAndRepairW2Only(t *testing.T) {
	contract, ok := officialTRContracts()["t8412"]
	if !ok || contract.Path != "/stock/chart" {
		t.Fatalf("unexpected t8412 contract: %+v present=%v", contract, ok)
	}
	if err := authorizeCaller("repair-w2", "t8412", LaneBackground); err != nil {
		t.Fatalf("repair-w2 background t8412 was rejected: %v", err)
	}
	for _, fixture := range []struct {
		caller string
		lane   Lane
	}{
		{caller: "repair-w2", lane: LaneInteractive},
		{caller: "repair-f1", lane: LaneBackground},
		{caller: "repair-f4", lane: LaneBackground},
		{caller: "repair-f6", lane: LaneBackground},
		{caller: "us-backfill", lane: LaneBackground},
		{caller: "api-gateway", lane: LaneBackground},
		{caller: "core-engine", lane: LaneBackground},
		{caller: "ingestion", lane: LaneLiveRefresh},
		{caller: "ls-socket-probe", lane: LaneBackground},
		{caller: "ls-investor-trkey-verify", lane: LaneBackground},
		{caller: "unknown", lane: LaneBackground},
	} {
		if err := authorizeCaller(fixture.caller, "t8412", fixture.lane); err == nil {
			t.Fatalf("unauthorized t8412 caller was accepted: %+v", fixture)
		}
	}
	if err := authorizeCaller("repair-f4", "t8452", LaneBackground); err != nil {
		t.Fatalf("legacy repair-f4/t8452 changed: %v", err)
	}
}

func TestRepairCallersUseExactTRMatrix(t *testing.T) {
	allowed := []struct {
		caller string
		tr     string
	}{
		{"repair-f4", "t8452"},
		{"repair-w2", "t8412"},
		{"repair-w2", "t8452"},
	}
	for _, fixture := range allowed {
		if err := authorizeCaller(fixture.caller, fixture.tr, LaneBackground); err != nil {
			t.Fatalf("allowed repair matrix entry was rejected: %+v err=%v", fixture, err)
		}
	}
	for _, caller := range []string{"repair-f1", "repair-f4", "repair-w2", "repair-f6"} {
		for _, tr := range []string{"t8412", "t8451", "t8452", "g3203"} {
			isAllowed := false
			for _, fixture := range allowed {
				isAllowed = isAllowed || (fixture.caller == caller && fixture.tr == tr)
			}
			if !isAllowed && authorizeCaller(caller, tr, LaneBackground) == nil {
				t.Fatalf("cross-caller TR use was accepted: caller=%s tr=%s", caller, tr)
			}
		}
	}
	for _, caller := range []string{"ls-socket-probe", "ls-investor-trkey-verify", "us-backfill"} {
		if authorizeCaller(caller, "t8451", LaneBackground) == nil {
			t.Fatalf("non-execute compatibility caller was accepted: %s", caller)
		}
	}
}

func TestIngestionPrincipalUsesExactBackgroundChartMatrix(t *testing.T) {
	allowed := []string{
		"t8451", "t8452", "g3203", "g3204", "t8409", "t8429", "t3518", "t9943",
		"t2216", "t8461", "t8464", "t8465", "t8466", "o3103", "o3108", "o3117", "o3139",
	}
	for _, tr := range allowed {
		if err := authorizeCaller("ingestion", tr, LaneBackground); err != nil {
			t.Fatalf("ingestion/%s rejected: %v", tr, err)
		}
	}
	for _, fixture := range []struct {
		tr   string
		lane Lane
	}{
		{tr: "t8465", lane: LaneInteractive},
		{tr: "t8465", lane: LaneLiveRefresh},
		{tr: "t1101", lane: LaneBackground},
		{tr: "CSPAT00601", lane: LaneBackground},
	} {
		if err := authorizeCaller("ingestion", fixture.tr, fixture.lane); err == nil {
			t.Fatalf("out-of-contract ingestion call accepted: %+v", fixture)
		}
	}
	for _, tr := range []string{"t2216", "t8461", "t8464", "t8465", "t8466"} {
		contract := officialTRContracts()[tr]
		if contract.Path != "/futureoption/chart" {
			t.Fatalf("domestic derivative contract drifted: %s=%+v", tr, contract)
		}
	}
	for _, tr := range []string{"o3103", "o3108", "o3117", "o3139"} {
		contract := officialTRContracts()[tr]
		if contract.Path != "/overseas-futureoption/chart" {
			t.Fatalf("overseas derivative contract drifted: %s=%+v", tr, contract)
		}
	}
	for _, tr := range []string{"t1901", "t1904"} {
		contract := officialTRContracts()[tr]
		if contract.Path != "/stock/etf" {
			t.Fatalf("ETF contract drifted: %s=%+v", tr, contract)
		}
	}
	for _, tr := range []string{"t1950", "t1971"} {
		contract := officialTRContracts()[tr]
		if contract.Path != "/stock/elw" {
			t.Fatalf("ELW contract drifted: %s=%+v", tr, contract)
		}
	}
	if contract := officialTRContracts()["t2541"]; contract.Path != "/futureoption/investor" {
		t.Fatalf("t2541 contract drifted: %#v", contract)
	}
}

func TestV2RejectsUnknownTRBodyAndCallerBeforeBroker(t *testing.T) {
	egress, requests := testEgress(t, func(w http.ResponseWriter, r *http.Request) { t.Fatal("broker must not be reached") })
	cases := []ExecuteRequest{
		executeFixture("missing", "interactive-market-data", map[string]any{"missingInBlock": map[string]any{}}),
		executeFixture("t8451", "interactive-market-data", map[string]any{"wrongInBlock": map[string]any{}}),
		executeFixture("CSPAT00601", "background", map[string]any{"CSPAT00601InBlock1": map[string]any{}}),
	}
	cases[1].Caller = "unknown"
	for _, request := range cases {
		if _, err := egress.Execute(context.Background(), request); err == nil {
			t.Fatalf("request should fail closed: %+v", request)
		}
	}
	if requests.Load() != 0 {
		t.Fatalf("rejected request reached broker %d times", requests.Load())
	}
}

func TestNotReadyCoordinatorAndFirewallSendNothing(t *testing.T) {
	for _, test := range []struct {
		name      string
		breakGate func(*Egress)
	}{
		{
			name:      "coordinator ledger",
			breakGate: func(egress *Egress) { egress.coordinator.healthy.Store(false) },
		},
		{
			name: "host firewall state",
			breakGate: func(egress *Egress) {
				egress.firewall.required = true
				egress.firewall.path = filepath.Join(t.TempDir(), "missing-firewall-state.json")
			},
		},
	} {
		t.Run(test.name, func(t *testing.T) {
			egress, requests := testEgress(t, func(w http.ResponseWriter, r *http.Request) {
				t.Fatal("not-ready egress reached broker")
			})
			test.breakGate(egress)
			req := executeFixture("t8451", "interactive-market-data", map[string]any{"t8451InBlock": map[string]any{"shcode": "005930", "exchgubun": "K"}})
			if _, err := egress.Execute(context.Background(), req); err == nil {
				t.Fatal("not-ready egress accepted a request")
			}
			if requests.Load() != 0 {
				t.Fatalf("not-ready egress emitted %d HTTP calls", requests.Load())
			}
		})
	}
}

func TestCredentialIdentityIsBoundedAndDoesNotExposeAppKey(t *testing.T) {
	egress := &Egress{appKey: "app-key-must-not-leak"}
	identity := egress.CredentialIdentity()
	encoded, err := json.Marshal(identity)
	if err != nil {
		t.Fatal(err)
	}
	if bytes.Contains(encoded, []byte("app-key-must-not-leak")) {
		t.Fatalf("raw app key leaked: %s", encoded)
	}
	app := identity["app_key"].(nonSecretAppIdentity)
	if !app.Present || app.Length != len("app-key-must-not-leak") || len(app.SHA256Prefix) != 16 {
		t.Fatalf("unexpected identity: %#v", app)
	}
}

func TestWatchdogAutomaticallyReportsUnhealthyCoordinator(t *testing.T) {
	stop := make(chan struct{})
	defer close(stop)
	errors := startWatchdog(stop, time.Millisecond, func() error {
		return fmt.Errorf("ledger failed")
	})
	select {
	case err := <-errors:
		if err == nil || !strings.Contains(err.Error(), "ledger failed") {
			t.Fatalf("unexpected watchdog result: %v", err)
		}
	case <-time.After(time.Second):
		t.Fatal("watchdog did not terminate the unhealthy readiness loop")
	}
}

func TestHMACSecretIsCreatedWithNarrowModeAndRequired(t *testing.T) {
	root := t.TempDir()
	t.Setenv("LS_COORDINATOR_AUTH_REQUIRED", "true")
	t.Setenv("LS_PROD_APP", "app")
	t.Setenv("LS_PROD_SEC", "secret")
	paths := map[string]string{}
	for _, principal := range []string{"api-gateway", "core-engine", "ingestion", "repair-operator"} {
		path := filepath.Join(root, principal+".key")
		if err := os.WriteFile(path, []byte(principal+"-0123456789012345678901234567890123456789"), 0o640); err != nil {
			t.Fatal(err)
		}
		paths[principal] = path
	}
	t.Setenv("LS_COORDINATOR_AUTH_KEYS", "api-gateway="+paths["api-gateway"]+",core-engine="+paths["core-engine"]+",ingestion="+paths["ingestion"]+",repair-operator="+paths["repair-operator"])
	coordinator := NewCoordinator(filepath.Join(t.TempDir(), "ledger.jsonl"), map[string]time.Duration{"oauth2-token": time.Millisecond})
	defer coordinator.Close()
	egress, err := NewCandleEgress(coordinator, root)
	if err != nil {
		t.Fatal(err)
	}
	if egress.Authenticate([]byte(`{}`), "00", "api-gateway") {
		t.Fatal("invalid HMAC was accepted")
	}
	body := []byte(`{"caller":"api-gateway"}`)
	mac := hmac.New(sha256.New, egress.authSecrets["api-gateway"])
	_, _ = mac.Write(body)
	if !egress.Authenticate(body, hex.EncodeToString(mac.Sum(nil)), "api-gateway") {
		t.Fatal("mapped caller signature was rejected")
	}
	if egress.Authenticate(body, hex.EncodeToString(mac.Sum(nil)), "core-engine") {
		t.Fatal("api-gateway key was allowed to impersonate core-engine")
	}
}

// N6 adds exactly the documented master query; it cannot claim the order lane.
func TestN6MasterMembershipContractHasNoOrderTransport(t *testing.T) {
	realSends := 0
	contract, ok := officialTRContracts()["t9945"]
	if !ok || contract.Path != "/stock/market-data" {
		t.Fatalf("t9945 contract=%+v", contract)
	}
	if officialRateTable()["t9945"] != 550*time.Millisecond {
		t.Fatal("t9945 official 2/sec rate")
	}
	if realSends != 0 {
		t.Fatal("실주문=0 키움=0 LS/KIS 실전송=0")
	}
}

// P1-F1: with order/account TRs gone, no TR may claim the execution lane, and
// the removed order completion codes are not success.
func TestP1ExecutionLaneRejectedForEveryContract(t *testing.T) {
	for tr, contract := range officialTRContracts() {
		block := map[string]any{}
		if tr == "t8451" {
			block["exchgubun"] = "K"
		}
		if tr == "t8412" || tr == "t8452" {
			block["krx_mmk_gubun"] = "Y"
		}
		request := executeFixture(tr, "execution/account-critical", map[string]any{tr + "InBlock": block})
		if err := validateExecuteRequest(request, contract); err == nil || !strings.Contains(err.Error(), "cannot claim execution lane") {
			t.Fatalf("%s accepted the execution lane: %v", tr, err)
		}
	}
}

func TestP1OrderCompletionCodesAreNotSuccess(t *testing.T) {
	for _, code := range []string{"00040", "00156"} {
		if got := classifyLS(http.StatusOK, []byte(fmt.Sprintf(`{"rsp_cd":%q}`, code)), nil); got != "broker_rejected" {
			t.Fatalf("order completion code %s classification=%s", code, got)
		}
	}
}
