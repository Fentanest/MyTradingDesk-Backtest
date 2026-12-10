package main

import (
	"bytes"
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"sync"
	"sync/atomic"
	"testing"
	"time"
)

type sharedCoordinatorContract struct {
	SchemaVersion int    `json:"schema_version"`
	ContractID    string `json:"contract_id"`
	Ledger        struct {
		RelativePath              string              `json:"relative_path"`
		MaxBytes                  int64               `json:"max_bytes"`
		KeepRotations             int                 `json:"keep_rotations"`
		StallLimitMS              int64               `json:"stall_limit_ms"`
		SchedulerHeartbeatLimitMS int64               `json:"scheduler_heartbeat_limit_ms"`
		MaxPendingRecords         int                 `json:"max_pending_records"`
		SharedKinds               []string            `json:"shared_kinds"`
		RequiredFieldsByKind      map[string][]string `json:"required_fields_by_kind"`
	} `json:"ledger"`
	WireProtocol struct {
		ExecuteResponseSharedFields []string `json:"execute_response_shared_fields"`
		ExecuteHTTPStatus           struct {
			InvalidRequest        int `json:"invalid_request"`
			UnavailableOrCanceled int `json:"unavailable_or_canceled"`
			DeadlineExceeded      int `json:"deadline_exceeded"`
			InternalError         int `json:"internal_error"`
		} `json:"execute_http_status"`
		AuthSignatureHeader string `json:"auth_signature_header"`
	} `json:"wire_protocol"`
	RateAndRetry struct {
		SafetyMarginPercent            int   `json:"safety_margin_percent"`
		ReadMaxAttempts                int   `json:"read_max_attempts"`
		ReadRetryBackoffBaseMS         int   `json:"read_retry_backoff_base_ms"`
		ReadResponseProtectionMS       int64 `json:"read_response_protection_ms"`
		ThrottleBackoffMaxMultiplier   int   `json:"throttle_backoff_max_multiplier"`
		CircuitBreakerFailureThreshold int   `json:"circuit_breaker_failure_threshold"`
		CircuitBreakerOpenMS           int   `json:"circuit_breaker_open_ms"`
		RunawayRepeatedCursorThreshold int   `json:"runaway_repeated_cursor_threshold"`
		CallerCancelTripsCircuit       bool  `json:"caller_cancel_trips_circuit"`
		SharedRates                    map[string]struct {
			RequestsPerSecond int   `json:"requests_per_second"`
			IntervalNS        int64 `json:"interval_ns"`
		} `json:"shared_rates"`
		SharedTRPaths map[string]string `json:"shared_tr_paths"`
	} `json:"rate_and_retry"`
	RequestValidation struct {
		MaxBodyBytes                  int      `json:"max_body_bytes"`
		T8451AllowedExchgubun         []string `json:"t8451_allowed_exchgubun"`
		MinuteChartTRs                []string `json:"minute_chart_trs"`
		MinuteChartAllowedKrxMmkGubun []string `json:"minute_chart_allowed_krx_mmk_gubun"`
	} `json:"request_validation"`
	OAuthToken struct {
		DailyExpiryTimezone  string `json:"daily_expiry_timezone"`
		DailyExpiryHour      int    `json:"daily_expiry_hour"`
		DailyExpiryMinute    int    `json:"daily_expiry_minute"`
		RefreshMarginSeconds int    `json:"refresh_margin_seconds"`
	} `json:"oauth_token"`
	ReadResponseClassification struct {
		ThrottleCode                   string   `json:"throttle_code"`
		EmptyCode                      string   `json:"empty_code"`
		InvalidTokenCode               string   `json:"invalid_token_code"`
		ReadSuccessCodes               []string `json:"read_success_codes"`
		MessageSubstringMatchingAllow  bool     `json:"message_substring_matching_allowed"`
		Vectors                        []struct {
			Name           string `json:"name"`
			Status         int    `json:"status"`
			Payload        string `json:"payload"`
			TransportError bool   `json:"transport_error"`
			Want           string `json:"want"`
		} `json:"vectors"`
	} `json:"read_response_classification"`
}

func loadSharedContract(t *testing.T) sharedCoordinatorContract {
	t.Helper()
	raw, err := os.ReadFile(filepath.Join("..", "contracts", "ls-coordinator-shared-contract.json"))
	if err != nil {
		t.Fatalf("read shared contract: %v", err)
	}
	var c sharedCoordinatorContract
	if err := json.Unmarshal(raw, &c); err != nil {
		t.Fatalf("decode shared contract: %v", err)
	}
	if c.SchemaVersion != 1 || c.ContractID != "ls-coordinator-shared-v1" {
		t.Fatalf("unexpected contract header: version=%d id=%q", c.SchemaVersion, c.ContractID)
	}
	return c
}

func TestOfficialTRContractPathsMatchSpec(t *testing.T) {
	raw, err := os.ReadFile(filepath.Join("..", "..", "..", "docs", "broker-apis", "ls-sec-openapi-tr-field-spec.json"))
	if err != nil {
		t.Fatalf("read broker TR spec: %v", err)
	}
	var groups []struct {
		URL string `json:"url"`
		TRs []struct {
			TRCode string `json:"trCode"`
		} `json:"trs"`
	}
	if err := json.Unmarshal(raw, &groups); err != nil {
		t.Fatalf("decode broker TR spec: %v", err)
	}
	specPaths := map[string]string{}
	for _, group := range groups {
		for _, item := range group.TRs {
			if item.TRCode == "" {
				continue
			}
			if prev, exists := specPaths[item.TRCode]; exists && prev != group.URL {
				t.Fatalf("ambiguous spec URL for %s: %q vs %q", item.TRCode, prev, group.URL)
			}
			specPaths[item.TRCode] = group.URL
		}
	}
	contracts := officialTRContracts()
	if len(contracts) == 0 {
		t.Fatal("officialTRContracts is empty")
	}
	for tr, contract := range contracts {
		specURL, ok := specPaths[tr]
		if !ok {
			t.Errorf("TR %s is missing from official broker spec", tr)
			continue
		}
		if contract.Path != specURL {
			t.Errorf("TR %s path=%q, official broker spec=%q", tr, contract.Path, specURL)
		}
	}
}

func TestSharedContractConstantsRatesAndPaths(t *testing.T) {
	contract := loadSharedContract(t)

	if defaultLedgerMaxBytes != contract.Ledger.MaxBytes {
		t.Errorf("defaultLedgerMaxBytes=%d want %d", defaultLedgerMaxBytes, contract.Ledger.MaxBytes)
	}
	if defaultLedgerKeep != contract.Ledger.KeepRotations {
		t.Errorf("defaultLedgerKeep=%d want %d", defaultLedgerKeep, contract.Ledger.KeepRotations)
	}
	if ledgerStallLimit.Milliseconds() != contract.Ledger.StallLimitMS {
		t.Errorf("ledgerStallLimit=%dms want %dms", ledgerStallLimit.Milliseconds(), contract.Ledger.StallLimitMS)
	}
	if schedulerHeartbeatLimit.Milliseconds() != contract.Ledger.SchedulerHeartbeatLimitMS {
		t.Errorf("schedulerHeartbeatLimit=%dms want %dms", schedulerHeartbeatLimit.Milliseconds(), contract.Ledger.SchedulerHeartbeatLimitMS)
	}
	if maxPendingLedgerRecords != contract.Ledger.MaxPendingRecords {
		t.Errorf("maxPendingLedgerRecords=%d want %d", maxPendingLedgerRecords, contract.Ledger.MaxPendingRecords)
	}
	if runawayRepeatedCursor != contract.RateAndRetry.RunawayRepeatedCursorThreshold {
		t.Errorf("runawayRepeatedCursor=%d want %d", runawayRepeatedCursor, contract.RateAndRetry.RunawayRepeatedCursorThreshold)
	}
	if responseProtectionInterval.Milliseconds() != contract.RateAndRetry.ReadResponseProtectionMS {
		t.Errorf("responseProtectionInterval=%dms want %dms", responseProtectionInterval.Milliseconds(), contract.RateAndRetry.ReadResponseProtectionMS)
	}

	rates := officialRateTable()
	if len(contract.RateAndRetry.SharedRates) != 51 {
		t.Fatalf("expected 51 shared_rates in contract, got %d", len(contract.RateAndRetry.SharedRates))
	}
	for tr, spec := range contract.RateAndRetry.SharedRates {
		got, ok := rates[tr]
		if !ok {
			t.Errorf("officialRateTable missing shared TR %s", tr)
			continue
		}
		if got.Nanoseconds() != spec.IntervalNS {
			t.Errorf("officialRateTable[%s]=%dns want %dns", tr, got.Nanoseconds(), spec.IntervalNS)
		}
	}

	trContracts := officialTRContracts()
	if len(contract.RateAndRetry.SharedTRPaths) != 50 {
		t.Fatalf("expected 50 shared_tr_paths in contract, got %d", len(contract.RateAndRetry.SharedTRPaths))
	}
	for tr, wantPath := range contract.RateAndRetry.SharedTRPaths {
		got, ok := trContracts[tr]
		if !ok {
			t.Errorf("officialTRContracts missing shared TR %s", tr)
			continue
		}
		if got.Path != wantPath {
			t.Errorf("officialTRContracts[%s].Path=%q want %q", tr, got.Path, wantPath)
		}
	}
}

func TestSharedContractRequestValidation(t *testing.T) {
	contract := loadSharedContract(t)
	trContracts := officialTRContracts()

	// t8451 exchgubun in {K, N, U}
	for _, venue := range contract.RequestValidation.T8451AllowedExchgubun {
		req := executeFixture("t8451", "background", map[string]any{
			"t8451InBlock": map[string]any{"shcode": "005930", "gubun": "2", "exchgubun": venue},
		})
		if err := validateExecuteRequest(req, trContracts["t8451"]); err != nil {
			t.Errorf("valid t8451 exchgubun=%q rejected: %v", venue, err)
		}
	}
	for _, bad := range []any{"", "X", "k", 1, nil} {
		block := map[string]any{"shcode": "005930", "gubun": "2"}
		if bad != nil {
			block["exchgubun"] = bad
		}
		req := executeFixture("t8451", "background", map[string]any{"t8451InBlock": block})
		if err := validateExecuteRequest(req, trContracts["t8451"]); err == nil {
			t.Errorf("invalid t8451 exchgubun=%#v was accepted", bad)
		}
	}

	// Minute-chart TRs from contract JSON: krx_mmk_gubun in {" ", "Y"}
	if len(contract.RequestValidation.MinuteChartTRs) != 2 {
		t.Fatalf("expected 2 minute_chart_trs in contract, got %v", contract.RequestValidation.MinuteChartTRs)
	}
	for _, tr := range contract.RequestValidation.MinuteChartTRs {
		for _, gubun := range contract.RequestValidation.MinuteChartAllowedKrxMmkGubun {
			req := executeFixture(tr, "background", map[string]any{
				tr + "InBlock": map[string]any{"shcode": "005930", "ncnt": 1, "krx_mmk_gubun": gubun},
			})
			req.Caller = "repair-w2"
			if err := validateExecuteRequest(req, trContracts[tr]); err != nil {
				t.Errorf("valid %s krx_mmk_gubun=%q rejected: %v", tr, gubun, err)
			}
		}
		for _, bad := range []string{"N", "X", "", "YY", "y"} {
			req := executeFixture(tr, "background", map[string]any{
				tr + "InBlock": map[string]any{"shcode": "005930", "ncnt": 1, "krx_mmk_gubun": bad},
			})
			req.Caller = "repair-w2"
			if err := validateExecuteRequest(req, trContracts[tr]); err == nil {
				t.Errorf("invalid %s krx_mmk_gubun=%q was accepted", tr, bad)
			}
		}
	}
}

func TestSharedContractReadResponseClassificationAndStrictJSON(t *testing.T) {
	contract := loadSharedContract(t)
	if contract.ReadResponseClassification.MessageSubstringMatchingAllow {
		t.Fatal("contract unexpectedly allows message substring matching")
	}
	if len(contract.ReadResponseClassification.Vectors) != 17 {
		t.Fatalf("expected 17 read classification vectors, got %d", len(contract.ReadResponseClassification.Vectors))
	}
	for _, v := range contract.ReadResponseClassification.Vectors {
		var transportErr error
		if v.TransportError {
			transportErr = errors.New("fixture transport failure")
		}
		got := classifyLS(v.Status, []byte(v.Payload), transportErr)
		if got != v.Want {
			t.Errorf("vector %q: classifyLS(%d, %q, %v) = %q, want %q", v.Name, v.Status, v.Payload, v.TransportError, got, v.Want)
		}
	}

	// Strict JSON extraction and lsInvalidToken boundary cases.
	if !lsInvalidToken([]byte(`{"rsp_cd":"IGW00121","rsp_msg":"invalid"}`)) {
		t.Error("exact top-level IGW00121 was not detected")
	}
	falsePositives := []struct {
		name    string
		payload string
	}{
		{"message-only-igw00121", `{"rsp_cd":"00000","rsp_msg":"IGW00121"}`},
		{"message-only-igw00201-quota", `{"rsp_cd":"00000","rsp_msg":"IGW00201 거래건수를 초과"}`},
		{"message-only-igw40011", `{"rsp_cd":"00000","rsp_msg":"IGW40011"}`},
		{"nested-rsp-cd", `{"nested":{"rsp_cd":"IGW00121"}}`},
		{"non-string-rsp-cd", `{"rsp_cd":121}`},
		{"trailing-token", `{"rsp_cd":"IGW00121"} trailing`},
		{"two-json-objects", `{"rsp_cd":"IGW00121"}{}`},
		{"array-payload", `["IGW00121"]`},
		{"plain-text", `IGW00121 IGW00201 거래건수를 초과 IGW40011`},
		{"duplicate-rsp-cd", `{"rsp_cd":"00000","rsp_cd":"IGW00121"}`},
	}
	for _, tc := range falsePositives {
		if lsInvalidToken([]byte(tc.payload)) {
			t.Errorf("lsInvalidToken false positive on %s (%q)", tc.name, tc.payload)
		}
		if tc.name == "plain-text" || tc.name == "trailing-token" || tc.name == "two-json-objects" || tc.name == "array-payload" || tc.name == "duplicate-rsp-cd" || tc.name == "non-string-rsp-cd" {
			if code := lsResponseCode([]byte(tc.payload)); code != "" {
				t.Errorf("lsResponseCode(%s) = %q, want empty", tc.name, code)
			}
		}
	}
}

func TestSharedContractDailyTokenExpiryAndPreCutoffReuse(t *testing.T) {
	contract := loadSharedContract(t)
	kst, err := time.LoadLocation(contract.OAuthToken.DailyExpiryTimezone)
	if err != nil {
		t.Fatal(err)
	}
	ny, err := time.LoadLocation("America/New_York")
	if err != nil {
		t.Fatal(err)
	}

	cases := []struct {
		name string
		now  time.Time
		want time.Time
	}{
		{
			name: "06:59 KST expires same day 07:00 KST",
			now:  time.Date(2026, 12, 10, 6, 59, 0, 0, kst),
			want: time.Date(2026, 12, 10, 7, 0, 0, 0, kst),
		},
		{
			name: "07:00 KST expires next day 07:00 KST",
			now:  time.Date(2026, 12, 10, 7, 0, 0, 0, kst),
			want: time.Date(2026, 12, 11, 7, 0, 0, 0, kst),
		},
		{
			name: "UTC input 21:59 (06:59 KST) expires same KST day 07:00",
			now:  time.Date(2026, 12, 9, 21, 59, 0, 0, time.UTC),
			want: time.Date(2026, 12, 10, 7, 0, 0, 0, kst),
		},
		{
			name: "New York input 17:00 EST (07:00 KST) expires next KST day 07:00",
			now:  time.Date(2026, 12, 9, 17, 0, 0, 0, ny),
			want: time.Date(2026, 12, 11, 7, 0, 0, 0, kst),
		},
	}
	for _, tc := range cases {
		got, err := lsDailyTokenExpiry(tc.now)
		if err != nil {
			t.Fatalf("%s: unexpected error: %v", tc.name, err)
		}
		if !got.Equal(tc.want) {
			t.Errorf("%s: got %s, want %s", tc.name, got.In(kst).Format(time.RFC3339), tc.want.In(kst).Format(time.RFC3339))
		}
	}

	// Token minted at 06:56 KST must be capped at 07:00 KST, reused at 06:58 KST
	// without re-minting, and refreshed once clock reaches 07:00 KST.
	var oauthCalls atomic.Int64
	e, _ := testEgress(t, func(w http.ResponseWriter, r *http.Request) {
		n := oauthCalls.Add(1)
		_, _ = fmt.Fprintf(w, `{"access_token":"tok-%d","expires_in":86400}`, n)
	})
	var clockMu sync.Mutex
	current := time.Date(2026, 12, 10, 6, 56, 0, 0, kst)
	e.now = func() time.Time {
		clockMu.Lock()
		defer clockMu.Unlock()
		return current
	}
	first, err := e.tokenLease(context.Background(), e.appKey, e.appSecret, "ls:prod", false, false)
	if err != nil {
		t.Fatalf("06:56 mint failed: %v", err)
	}
	wantCutoff := time.Date(2026, 12, 10, 7, 0, 0, 0, kst)
	if !first.expires.Equal(wantCutoff) {
		t.Fatalf("06:56 token expires=%s, want %s", first.expires.In(kst), wantCutoff)
	}
	clockMu.Lock()
	current = time.Date(2026, 12, 10, 6, 58, 0, 0, kst)
	clockMu.Unlock()
	reused, err := e.tokenLease(context.Background(), e.appKey, e.appSecret, "ls:prod", false, false)
	if err != nil {
		t.Fatalf("06:58 reuse failed: %v", err)
	}
	if reused.value != first.value || oauthCalls.Load() != 1 {
		t.Fatalf("06:58 re-minted token: first=%s reused=%s oauthCalls=%d", first.value, reused.value, oauthCalls.Load())
	}
	clockMu.Lock()
	current = time.Date(2026, 12, 10, 7, 0, 0, 0, kst)
	clockMu.Unlock()
	refreshed, err := e.tokenLease(context.Background(), e.appKey, e.appSecret, "ls:prod", false, false)
	if err != nil {
		t.Fatalf("07:00 refresh failed: %v", err)
	}
	if refreshed.value == first.value || oauthCalls.Load() != 2 {
		t.Fatalf("07:00 did not refresh expired token: first=%s refreshed=%s oauthCalls=%d", first.value, refreshed.value, oauthCalls.Load())
	}
	wantNextCutoff := time.Date(2026, 12, 11, 7, 0, 0, 0, kst)
	if !refreshed.expires.Equal(wantNextCutoff) {
		t.Fatalf("07:00 token expires=%s, want %s", refreshed.expires.In(kst), wantNextCutoff)
	}
}

func TestSharedContractCallerCancelDoesNotTripCircuit(t *testing.T) {
	contract := loadSharedContract(t)
	if contract.RateAndRetry.CallerCancelTripsCircuit {
		t.Fatal("contract expects caller_cancel_trips_circuit=false")
	}
	c := NewCoordinator(filepath.Join(t.TempDir(), "ledger.jsonl"), map[string]time.Duration{"t8451": time.Millisecond})
	defer c.Close()
	keyID := "fixture-key"

	canceledCtx, cancel := context.WithCancel(context.Background())
	cancel()
	for i := 0; i < 15; i++ {
		c.ReportTransport(canceledCtx, context.Canceled, Report{
			KeyID: keyID, ID: fmt.Sprintf("cancel-%d", i), Caller: "core-engine",
			TR: "t8451", Lane: "background-repair/backfill", Sent: true, Result: "transport_error", Done: true,
			Detail: "request_id=cancel",
		})
	}
	if err := c.stateOp(func(states map[string]*trState) {
		state := poolState(states, keyID, "t8451")
		if state.failures != 0 || !state.circuitOpen.IsZero() {
			t.Fatalf("15 caller cancellations mutated failure/circuit state: failures=%d circuitOpen=%v", state.failures, state.circuitOpen)
		}
	}); err != nil {
		t.Fatal(err)
	}

	// Positive control: 12 real transport errors must open the circuit.
	for i := 0; i < contract.RateAndRetry.CircuitBreakerFailureThreshold; i++ {
		c.ReportTransport(context.Background(), errors.New("dial tcp timeout"), Report{
			KeyID: keyID, ID: fmt.Sprintf("fault-%d", i), Caller: "core-engine",
			TR: "t8451", Lane: "background-repair/backfill", Sent: true, Result: "transport_error", Done: true,
			Detail: "request_id=fault",
		})
	}
	if err := c.stateOp(func(states map[string]*trState) {
		state := poolState(states, keyID, "t8451")
		if state.failures != contract.RateAndRetry.CircuitBreakerFailureThreshold || !state.circuitOpen.After(time.Now()) {
			t.Fatalf("12 real transport errors did not open circuit: failures=%d circuitOpen=%v", state.failures, state.circuitOpen)
		}
	}); err != nil {
		t.Fatal(err)
	}
}

func TestSharedContractLedgerStallWakeupDurabilityAndExecuteHTTPStatus(t *testing.T) {
	contract := loadSharedContract(t)

	// Verify exact HTTP status mapping helper covers all 4 contract codes.
	if got := executeErrorHTTPStatus(executeInvalid{errors.New("bad")}); got != contract.WireProtocol.ExecuteHTTPStatus.InvalidRequest {
		t.Fatalf("invalid status=%d want %d", got, contract.WireProtocol.ExecuteHTTPStatus.InvalidRequest)
	}
	if got := executeErrorHTTPStatus(executeUnavailable{errors.New("down")}); got != contract.WireProtocol.ExecuteHTTPStatus.UnavailableOrCanceled {
		t.Fatalf("unavailable status=%d want %d", got, contract.WireProtocol.ExecuteHTTPStatus.UnavailableOrCanceled)
	}
	if got := executeErrorHTTPStatus(context.Canceled); got != contract.WireProtocol.ExecuteHTTPStatus.UnavailableOrCanceled {
		t.Fatalf("canceled status=%d want %d", got, contract.WireProtocol.ExecuteHTTPStatus.UnavailableOrCanceled)
	}
	if got := executeErrorHTTPStatus(context.DeadlineExceeded); got != contract.WireProtocol.ExecuteHTTPStatus.DeadlineExceeded {
		t.Fatalf("deadline status=%d want %d", got, contract.WireProtocol.ExecuteHTTPStatus.DeadlineExceeded)
	}
	if got := executeErrorHTTPStatus(errors.New("unclassified internal error")); got != contract.WireProtocol.ExecuteHTTPStatus.InternalError {
		t.Fatalf("internal status=%d want %d", got, contract.WireProtocol.ExecuteHTTPStatus.InternalError)
	}

	postExecute := func(t *testing.T, handler http.Handler, ctx context.Context, req ExecuteRequest) *httptest.ResponseRecorder {
		t.Helper()
		raw, err := json.Marshal(req)
		if err != nil {
			t.Fatal(err)
		}
		rec := httptest.NewRecorder()
		handler.ServeHTTP(rec, httptest.NewRequest(http.MethodPost, "/v2/execute", bytes.NewReader(raw)).WithContext(ctx))
		return rec
	}

	// D1 + D2 + D3 over real coordinatorHandler: stall wakeup (recover), durability failure (503),
	// caller cancel (503), deadline exceeded (504), and invalid request / payload reuse (422).
	for _, mode := range []string{"recover", "failed", "canceled", "deadline"} {
		t.Run(mode, func(t *testing.T) {
			entered, release := make(chan struct{}), make(chan struct{})
			e, calls := testEgressWithLedgerFailure(t, func(w http.ResponseWriter, r *http.Request) {
				_, _ = w.Write([]byte(`{"rsp_cd":"00000","t8451OutBlock":{}}`))
			}, func(entry map[string]any) error {
				if entry["kind"] != "fixture_stall" {
					return nil
				}
				close(entered)
				<-release
				if mode == "failed" {
					return errors.New("fixture fsync failure")
				}
				return nil
			})
			unblock := sync.OnceFunc(func() { close(release) })
			defer unblock()
			c := e.coordinator
			handler := coordinatorHandler(c, e)

			// Seed cached token so the request goes straight to business Acquire.
			e.tokens[keyFingerprint(e.appKey)] = tokenEntry{
				keyID: keyFingerprint(e.appKey), value: "fixture-token", expires: time.Now().Add(time.Hour),
			}
			// Queue a non-permit ledger write (complete == nil) and age it past ledgerStallLimit.
			job, err := c.queueLedger(map[string]any{"kind": "fixture_stall"}, nil)
			if err != nil {
				t.Fatal(err)
			}
			select {
			case <-entered:
			case <-time.After(3 * time.Second):
				t.Fatal("writer did not enter stalled non-permit write")
			}
			c.writer.mu.Lock()
			job.at = time.Now().Add(-ledgerStallLimit)
			c.writer.mu.Unlock()
			if st := c.LedgerStatus(); !st.Stalled || !st.Durable {
				t.Fatalf("expected stalled durable ledger, got %+v", st)
			}
			if mode == "recover" {
				readyRec := httptest.NewRecorder()
				handler.ServeHTTP(readyRec, httptest.NewRequest(http.MethodGet, "/health/ready", nil))
				if readyRec.Code != http.StatusServiceUnavailable {
					t.Fatalf("/health/ready during stall = %d %s, want 503", readyRec.Code, readyRec.Body)
				}
			}

			req := chartRequest("stall-" + mode)
			req.MaxPhysicalAttempts = 1
			reqCtx := context.Background()
			var cancel context.CancelFunc
			switch mode {
			case "canceled":
				reqCtx, cancel = context.WithCancel(context.Background())
				defer cancel()
			case "deadline":
				reqCtx, cancel = context.WithTimeout(context.Background(), 150*time.Millisecond)
				defer cancel()
			}
			ended := make(chan *httptest.ResponseRecorder, 1)
			go func() { ended <- postExecute(t, handler, reqCtx, req) }()

			// Wait until request enters the stalled coordinator queue (proving D2 queuing during transient stall).
			deadlineWait := time.After(3 * time.Second)
			for {
				c.mu.RLock()
				q := c.queued
				c.mu.RUnlock()
				if q == 1 {
					break
				}
				select {
				case early := <-ended:
					t.Fatalf("request did not queue during transient stall: %d %s", early.Code, early.Body)
				case <-deadlineWait:
					t.Fatal("request never entered stalled queue")
				case <-time.After(time.Millisecond):
				}
			}
			if calls.Load() != 0 {
				t.Fatalf("broker called during ledger stall: %d", calls.Load())
			}

			switch mode {
			case "recover", "failed":
				unblock()
			case "canceled":
				cancel()
			}
			select {
			case rec := <-ended:
				switch mode {
				case "recover":
					if rec.Code != http.StatusOK || calls.Load() != 1 {
						t.Fatalf("recovered execute = %d %s calls=%d", rec.Code, rec.Body, calls.Load())
					}
					// Verify 422 on payload conflict with same request_id + unknown TR.
					conflict := req
					conflict.Body = json.RawMessage(`{"t8451InBlock":{"shcode":"000660","exchgubun":"K"}}`)
					if cre := postExecute(t, handler, context.Background(), conflict); cre.Code != http.StatusUnprocessableEntity {
						t.Fatalf("request_id payload conflict = %d %s, want 422", cre.Code, cre.Body)
					}
					bad := chartRequest("bad-tr")
					bad.TR = "unknown-tr"
					if bre := postExecute(t, handler, context.Background(), bad); bre.Code != http.StatusUnprocessableEntity {
						t.Fatalf("unknown TR = %d %s, want 422", bre.Code, bre.Body)
					}
				case "failed":
					if rec.Code != http.StatusServiceUnavailable || calls.Load() != 0 {
						t.Fatalf("durability failure execute = %d %s calls=%d, want 503", rec.Code, rec.Body, calls.Load())
					}
				case "canceled":
					if rec.Code != http.StatusServiceUnavailable || calls.Load() != 0 {
						t.Fatalf("canceled execute = %d %s calls=%d, want 503", rec.Code, rec.Body, calls.Load())
					}
				case "deadline":
					if rec.Code != http.StatusGatewayTimeout || calls.Load() != 0 {
						t.Fatalf("deadline execute = %d %s calls=%d, want 504", rec.Code, rec.Body, calls.Load())
					}
				}
			case <-time.After(500 * time.Millisecond):
				t.Fatalf("mode %s did not wake promptly (<500ms) after non-permit ledger completion/cancel", mode)
			}
		})
	}

	// D2: Recovery probe followed by durability failure must return 503 and leave completed cache clean.
	t.Run("probe-failed", func(t *testing.T) {
		entered, release := make(chan struct{}), make(chan struct{})
		e, calls := testEgressWithLedgerFailure(t, func(w http.ResponseWriter, r *http.Request) {
			t.Errorf("unexpected broker call during failed probe: %s", r.URL.Path)
		}, func(entry map[string]any) error {
			if entry["kind"] != "fixture_stall" {
				return nil
			}
			close(entered)
			<-release
			return errors.New("fixture fsync failure")
		})
		unblock := sync.OnceFunc(func() { close(release) })
		defer unblock()
		c := e.coordinator
		handler := coordinatorHandler(c, e)

		// Put the only key in an expired quarantine so Execute enters recoverCredentials -> OAuth probe.
		e.pool.mu.Lock()
		e.pool.health[keyFingerprint(e.appKey)] = keyHealth{Until: time.Now().Add(-time.Minute)}
		e.pool.mu.Unlock()

		job, err := c.queueLedger(map[string]any{"kind": "fixture_stall"}, nil)
		if err != nil {
			t.Fatal(err)
		}
		<-entered
		c.writer.mu.Lock()
		job.at = time.Now().Add(-ledgerStallLimit)
		c.writer.mu.Unlock()

		req := chartRequest("probe-failed")
		req.MaxPhysicalAttempts = 1
		ended := make(chan *httptest.ResponseRecorder, 1)
		go func() { ended <- postExecute(t, handler, context.Background(), req) }()

		waitDeadline := time.After(3 * time.Second)
		for {
			c.mu.RLock()
			q := c.queued
			c.mu.RUnlock()
			if q == 1 {
				break
			}
			select {
			case early := <-ended:
				t.Fatalf("probe did not queue during stall: %d %s", early.Code, early.Body)
			case <-waitDeadline:
				t.Fatal("probe never entered stalled queue")
			case <-time.After(time.Millisecond):
			}
		}
		unblock()
		select {
		case rec := <-ended:
			if rec.Code != http.StatusServiceUnavailable || calls.Load() != 0 {
				t.Fatalf("probe durability failure = %d %s calls=%d, want 503", rec.Code, rec.Body, calls.Load())
			}
		case <-time.After(500 * time.Millisecond):
			t.Fatal("probe durability failure did not resolve within 500ms")
		}
		e.mu.Lock()
		_, cached := e.completed[req.Caller+"|"+req.RequestID]
		e.mu.Unlock()
		if cached {
			t.Fatal("durability failure polluted completed dedupe cache")
		}
	})

	// D2: Non-blocking Release must return promptly even while disk fsync is blocked.
	t.Run("non-blocking-release", func(t *testing.T) {
		entered, release := make(chan struct{}), make(chan struct{})
		c := newCoordinator(filepath.Join(t.TempDir(), "ledger.jsonl"), map[string]time.Duration{"t8451": time.Millisecond}, func(entry map[string]any) error {
			if entry["kind"] != "fixture_block" {
				return nil
			}
			close(entered)
			<-release
			return nil
		})
		defer c.Close()
		unblock := sync.OnceFunc(func() { close(release) })
		defer unblock()

		permit, err := c.Acquire(context.Background(), AcquireRequest{Caller: "core-engine", TR: "t8451", Lane: "interactive", hold: true})
		if err != nil {
			t.Fatal(err)
		}
		if _, err := c.queueLedger(map[string]any{"kind": "fixture_block"}, nil); err != nil {
			t.Fatal(err)
		}
		<-entered

		released := make(chan struct{})
		go func() {
			c.Release(permit)
			close(released)
		}()
		select {
		case <-released:
		case <-time.After(500 * time.Millisecond):
			t.Fatal("Release blocked behind stalled ledger fsync")
		}
	})
}

func TestSharedContractLedgerKindsAndExecuteResponseFields(t *testing.T) {
	contract := loadSharedContract(t)
	ledgerPath := filepath.Join(t.TempDir(), "repair-ledger", "ls-request-ledger.jsonl")

	var server *httptest.Server
	server = httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if r.URL.Path == "/oauth2/token" {
			_, _ = w.Write([]byte(`{"access_token":"fixture-tok","expires_in":3600}`))
			return
		}
		_, _ = w.Write([]byte(`{"rsp_cd":"00000","t8451OutBlock":{}}`))
	}))
	defer server.Close()

	t.Setenv("LS_COORDINATOR_AUTH_REQUIRED", "false")
	t.Setenv("LS_PROD_URL", server.URL)
	t.Setenv("LS_COORDINATOR_CREDENTIALS_DIR", "")

	// Use custom rates: t8451 with 10s interval so restart restores it and a second Acquire queues for shutdown_reject.
	c1 := NewCoordinator(ledgerPath, map[string]time.Duration{
		"oauth2-token": time.Millisecond,
		"t8451":        10 * time.Second,
	})
	e1, err := NewCandleEgress(c1, t.TempDir())
	if err != nil {
		t.Fatal(err)
	}
	e1.appKey, e1.appSecret = "shared-contract-app", "shared-contract-sec"
	e1.pool = newCredentialPool(e1.appKey, e1.appSecret, nil)
	c1.setPool(e1.pool)

	resp, err := e1.Execute(context.Background(), chartRequest("shared-schema-1"))
	if err != nil {
		t.Fatalf("execute failed: %v", err)
	}

	// Verify ExecuteResponse JSON contains every execute_response_shared_fields entry.
	respRaw, err := json.Marshal(resp)
	if err != nil {
		t.Fatal(err)
	}
	var respMap map[string]any
	if err := json.Unmarshal(respRaw, &respMap); err != nil {
		t.Fatal(err)
	}
	for _, field := range contract.WireProtocol.ExecuteResponseSharedFields {
		if _, ok := respMap[field]; !ok {
			t.Errorf("ExecuteResponse JSON missing shared field %q: %s", field, string(respRaw))
		}
	}

	// Trigger key_health record.
	keyID := keyFingerprint(e1.appKey)
	c1.quarantine(keyID)
	c1.recoverKey(keyID)

	// Queue a second Acquire on the 10s-spaced TR, then close coordinator to emit shutdown_reject.
	queuedErr := make(chan error, 1)
	go func() {
		_, err := c1.Acquire(context.Background(), AcquireRequest{
			Caller: "core-engine", TR: "t8451", Lane: "background", WorkUnit: "shutdown-unit",
		})
		queuedErr <- err
	}()
	waitDeadline := time.After(3 * time.Second)
	for {
		c1.mu.RLock()
		q := c1.queued
		c1.mu.RUnlock()
		if q >= 1 {
			break
		}
		select {
		case <-waitDeadline:
			t.Fatal("second Acquire did not queue before shutdown")
		case <-time.After(time.Millisecond):
		}
	}
	c1.Close()
	if err := <-queuedErr; err == nil {
		t.Fatal("queued Acquire succeeded across shutdown")
	}

	// Restart a second Coordinator on the same ledger to emit restart_restore.
	c2 := NewCoordinator(ledgerPath, map[string]time.Duration{
		"oauth2-token": time.Millisecond,
		"t8451":        10 * time.Second,
	})
	// Ensure scheduler loop has run restoreRateState before closing.
	if err := c2.stateOp(func(_ map[string]*trState) {}); err != nil {
		t.Fatal(err)
	}
	c2.Close()

	// Parse every record from ls-request-ledger.jsonl and verify all 9 shared kinds and required fields.
	data, err := os.ReadFile(ledgerPath)
	if err != nil {
		t.Fatal(err)
	}
	seenKinds := map[string]int{}
	for lineNo, line := range bytes.Split(bytes.TrimSpace(data), []byte("\n")) {
		if len(bytes.TrimSpace(line)) == 0 {
			continue
		}
		var rec map[string]any
		if err := json.Unmarshal(line, &rec); err != nil {
			t.Fatalf("ledger line %d invalid JSON: %v", lineNo+1, err)
		}
		kind, _ := rec["kind"].(string)
		seenKinds[kind]++
		if required, ok := contract.Ledger.RequiredFieldsByKind[kind]; ok {
			for _, field := range required {
				if _, exists := rec[field]; !exists {
					t.Errorf("ledger kind %q (line %d) missing required field %q: %s", kind, lineNo+1, field, string(line))
				}
			}
		}
	}
	for _, kind := range contract.Ledger.SharedKinds {
		if seenKinds[kind] == 0 {
			t.Errorf("shared ledger kind %q was never emitted during contract exercise (seen=%v)", kind, seenKinds)
		}
	}
}
