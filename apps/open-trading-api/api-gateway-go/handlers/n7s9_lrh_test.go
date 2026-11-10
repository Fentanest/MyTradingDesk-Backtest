package handlers

import (
	"bytes"
	"context"
	"encoding/json"
	"fmt"
	"io"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"strings"
	"sync/atomic"
	"testing"
)

func TestN14DProtectedPostToRustFixture(t *testing.T) {
	rustURL := os.Getenv("MTD_N14D_RUST_FIXTURE_URL")
	if rustURL == "" {
		t.Skip("started by the Rust N14-D cross-language fixture")
	}
	control, _ := newTestOperatorControl(t)
	app := systemOpsTestApp(control, &Deps{RustEngine: rustURL})
	body := coordinateRetryBody{
		SchemaVersion:      1,
		Owner:              os.Getenv("MTD_N14D_OWNER"),
		OriginCampaignID:   os.Getenv("MTD_N14D_CAMPAIGN"),
		CoordinateID:       os.Getenv("MTD_N14D_COORDINATE"),
		CoordinateRevision: os.Getenv("MTD_N14D_REVISION"),
		SnapshotID:         os.Getenv("MTD_N14D_SNAPSHOT"),
		IdempotencyKey:     "n14-d-cross-language-next-window" + os.Getenv("MTD_N14D_IDEMPOTENCY_SUFFIX"),
	}
	coordinateRef := "retry1:" + coordinateRetryTupleHash("coordinate_retry", body.Owner, body.OriginCampaignID, body.CoordinateID, body.CoordinateRevision)
	binding := OperatorBinding{
		OperationClass: "ingestion_coordinate_retry",
		Scope:          OperatorScope{CoordinateRef: coordinateRef},
		IdempotencyKey: body.IdempotencyKey,
	}
	for attempt := 0; attempt < 2; attempt++ {
		body.ChallengeID = issueHTTPChallenge(t, app, binding, "")
		response, decoded := operatorJSONRequest(t, app, http.MethodPost, "/api/system/ops/candle-ingestion/coordinate-retries", body, "")
		want := http.StatusAccepted
		if attempt == 1 {
			want = http.StatusOK
		}
		state, _ := decoded["state"].(string)
		if response.StatusCode != want || (attempt == 0 && state != "queued") || state == "queued_for_next_window" {
			t.Fatalf("attempt %d immediate Rust admission failed: status=%d body=%#v", attempt, response.StatusCode, decoded)
		}
		if (attempt == 0 && decoded["not_before"] != nil) || decoded["retry_id"] == nil {
			t.Fatalf("immediate durable receipt is incomplete: %#v", decoded)
		}
		if attempt == 1 && decoded["deduplicated"] != true {
			t.Fatalf("replay lost durable idempotency: %#v", decoded)
		}
	}
}

func TestN14DCoordinateRetryReceiptFixtureRoundTrips(t *testing.T) {
	raw, err := os.ReadFile(filepath.Join("..", "..", "contracts", "fixtures", "n7s9-coordinate-retry-next-window.json"))
	if err != nil {
		t.Fatal(err)
	}
	var receipt struct {
		SchemaVersion      uint32            `json:"schema_version"`
		OperatorRequestID  string            `json:"operator_request_id"`
		RetryID            string            `json:"retry_id"`
		Owner              string            `json:"owner"`
		CoordinateID       string            `json:"coordinate_id"`
		CoordinateRevision string            `json:"coordinate_revision"`
		State              string            `json:"state"`
		Reason             *string           `json:"reason"`
		NotBefore          *string           `json:"not_before"`
		Attempts           map[string]uint64 `json:"attempts"`
		AttemptsScope      string            `json:"attempts_scope"`
		RequestBinding     map[string]any    `json:"request_binding"`
		Deduplicated       bool              `json:"deduplicated"`
	}
	if err := json.Unmarshal(raw, &receipt); err != nil {
		t.Fatal(err)
	}
	if receipt.SchemaVersion != 1 || receipt.State != "queued_for_next_window" {
		t.Fatalf("invalid fixture: %+v", receipt)
	}
	roundTrip, err := json.Marshal(receipt)
	if err != nil {
		t.Fatal(err)
	}
	if output := os.Getenv("MTD_N14D_RECEIPT_OUTPUT"); output != "" {
		if err := os.WriteFile(output, roundTrip, 0o600); err != nil {
			t.Fatal(err)
		}
	}
}

func TestN7S9LRHCoordinateRetryIsProtectedDurableAndIdempotent(t *testing.T) {
	control, _ := newTestOperatorControl(t)
	var posts atomic.Int32
	var lookups atomic.Int32
	var operatorRequestID string
	core := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, request *http.Request) {
		w.Header().Set("Content-Type", "application/json")
		if request.Method == http.MethodPost {
			posts.Add(1)
			var body internalCoordinateRetry
			if err := json.NewDecoder(request.Body).Decode(&body); err != nil {
				t.Errorf("decode internal retry: %v", err)
			}
			operatorRequestID = body.OperatorRequestID
			w.WriteHeader(http.StatusAccepted)
			_, _ = fmt.Fprintf(w, `{"schema_version":1,"operator_request_id":%q,"retry_id":"retry-1-a","owner":%q,"coordinate_id":%q,"coordinate_revision":%q,"state":"queued","reason":null,"not_before":null,"attempts":{"ls":1,"kis":0},"attempts_scope":"current_persisted_retry_cycle","request_binding":{"state":"none","request_ids":[],"reason":"native_campaign_has_no_ectl_request"},"deduplicated":false}`,
				body.OperatorRequestID, body.Owner, body.CoordinateID, body.CoordinateRevision)
			return
		}
		lookups.Add(1)
		if !strings.Contains(request.URL.Path, "/operation1:") {
			t.Errorf("idempotent replay did not use operation lookup: %s", request.URL.Path)
		}
		_, _ = fmt.Fprintf(w, `{"schema_version":1,"operator_request_id":%q,"retry_id":"retry-1-a","owner":"kr_incremental","coordinate_id":"coord1:%s","coordinate_revision":"rev1:%s","state":"queued","reason":null,"not_before":null,"attempts":{"ls":1,"kis":0},"attempts_scope":"current_persisted_retry_cycle","request_binding":{"state":"none","request_ids":[],"reason":"native_campaign_has_no_ectl_request"},"deduplicated":true}`,
			operatorRequestID, strings.Repeat("a", 64), strings.Repeat("b", 64))
	}))
	defer core.Close()
	app := systemOpsTestApp(control, &Deps{RustEngine: core.URL})
	body := coordinateRetryBody{
		SchemaVersion: 1, Owner: "kr_incremental", OriginCampaignID: "campaign-1",
		CoordinateID: "coord1:" + strings.Repeat("a", 64), CoordinateRevision: "rev1:" + strings.Repeat("b", 64),
		SnapshotID: "snapshot-1", IdempotencyKey: "retry-key-0001",
	}
	coordinateRef := "retry1:" + coordinateRetryTupleHash("coordinate_retry", body.Owner, body.OriginCampaignID, body.CoordinateID, body.CoordinateRevision)
	binding := OperatorBinding{OperationClass: "ingestion_coordinate_retry", Scope: OperatorScope{CoordinateRef: coordinateRef}, IdempotencyKey: body.IdempotencyKey}

	for attempt := 0; attempt < 2; attempt++ {
		body.ChallengeID = issueHTTPChallenge(t, app, binding, "")
		response, decoded := operatorJSONRequest(t, app, http.MethodPost, "/api/system/ops/candle-ingestion/coordinate-retries", body, "")
		want := http.StatusAccepted
		if attempt == 1 {
			want = http.StatusOK
		}
		if response.StatusCode != want {
			t.Fatalf("attempt %d status=%d body=%#v", attempt, response.StatusCode, decoded)
		}
		if decoded["operator_request_id"] != operatorRequestID {
			t.Fatalf("replay changed durable operator request id: %#v", decoded)
		}
	}
	if posts.Load() != 1 || lookups.Load() != 1 {
		t.Fatalf("unexpected upstream calls: posts=%d lookups=%d", posts.Load(), lookups.Load())
	}
}

func TestN14DManualConfirmedPeriodRetryReturnsTypedNextWindow202(t *testing.T) {
	control, _ := newTestOperatorControl(t)
	var posted internalCoordinateRetry
	core := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, request *http.Request) {
		if request.Method != http.MethodPost || request.URL.Path != "/internal/candles/ingestion/coordinate-retries" {
			t.Fatalf("unexpected Rust request: %s %s", request.Method, request.URL.Path)
		}
		if err := json.NewDecoder(request.Body).Decode(&posted); err != nil {
			t.Fatalf("decode internal retry: %v", err)
		}
		w.Header().Set("Content-Type", "application/json")
		w.WriteHeader(http.StatusAccepted)
		_, _ = fmt.Fprintf(w, `{"schema_version":1,"operator_request_id":%q,"retry_id":"retry-next-window","owner":"us_incremental","coordinate_id":%q,"coordinate_revision":%q,"state":"queued_for_next_window","reason":"queued_for_next_window","not_before":"2026-09-12T00:10:00Z","attempts":{"ls":2,"kis":0},"attempts_scope":"current_persisted_retry_cycle","request_binding":{"state":"none","request_ids":[],"reason":"native_campaign_has_no_ectl_request"},"deduplicated":false}`,
			posted.OperatorRequestID, posted.CoordinateID, posted.CoordinateRevision)
	}))
	defer core.Close()
	app := systemOpsTestApp(control, &Deps{RustEngine: core.URL})
	body := coordinateRetryBody{
		SchemaVersion: 1, Owner: "us_incremental", OriginCampaignID: "us-campaign",
		CoordinateID: "coord1:" + strings.Repeat("6", 64), CoordinateRevision: "rev1:" + strings.Repeat("7", 64),
		SnapshotID: "us-w-isolated-snapshot", IdempotencyKey: "retry-next-window-0001",
	}
	coordinateRef := "retry1:" + coordinateRetryTupleHash("coordinate_retry", body.Owner, body.OriginCampaignID, body.CoordinateID, body.CoordinateRevision)
	body.ChallengeID = issueHTTPChallenge(t, app, OperatorBinding{
		OperationClass: "ingestion_coordinate_retry",
		Scope:          OperatorScope{CoordinateRef: coordinateRef},
		IdempotencyKey: body.IdempotencyKey,
	}, "")
	response, decoded := operatorJSONRequest(t, app, http.MethodPost, "/api/system/ops/candle-ingestion/coordinate-retries", body, "")
	if response.StatusCode != http.StatusAccepted || decoded["state"] != "queued_for_next_window" || decoded["reason"] != "queued_for_next_window" {
		t.Fatalf("typed next-window response status=%d body=%#v", response.StatusCode, decoded)
	}
	if posted.Owner != "us_incremental" || posted.OriginCampaignID != body.OriginCampaignID || posted.PayloadDigest != coordinateRetryPayloadHash(body) {
		t.Fatalf("protected POST changed Rust preflight binding: %#v", posted)
	}
}

func TestN7S9LRHRetryBodyAndOperatorScopeAreExact(t *testing.T) {
	valid := coordinateRetryBody{
		SchemaVersion: 1, Owner: "us_incremental", OriginCampaignID: "campaign",
		CoordinateID: "coord1:" + strings.Repeat("c", 64), CoordinateRevision: "rev1:" + strings.Repeat("d", 64),
		SnapshotID: "snapshot", IdempotencyKey: "retry-key-0002", ChallengeID: "challenge",
	}
	if !validCoordinateRetryBody(valid) {
		t.Fatal("valid coordinate retry body rejected")
	}
	encoded, _ := json.Marshal(valid)
	encoded = bytes.TrimSuffix(encoded, []byte("}"))
	encoded = append(encoded, []byte(`,"all":true}`)...)
	if strictJSON(encoded, &coordinateRetryBody{}) == nil {
		t.Fatal("unknown retry selector was accepted")
	}
	ref := "retry1:" + strings.Repeat("e", 64)
	if _, err := (OperatorBinding{OperationClass: "ingestion_coordinate_retry", Scope: OperatorScope{CoordinateRef: ref}, IdempotencyKey: "retry-key-0003"}).normalized(); err != nil {
		t.Fatalf("coordinate binding rejected: %v", err)
	}
	if _, err := (OperatorBinding{OperationClass: "ingestion_restart", Scope: OperatorScope{CoordinateRef: ref}, IdempotencyKey: "retry-key-0003"}).normalized(); err == nil {
		t.Fatal("coordinate selector escaped retry operation")
	}
}

func TestN7S9LRHRetryResponseCapIsEnforced(t *testing.T) {
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, _ *http.Request) {
		_, _ = io.WriteString(w, `{"padding":"`+strings.Repeat("x", coordinateRetryResponseCap)+`"}`)
	}))
	defer server.Close()
	if _, _, err := callCoordinateRetryGet(context.Background(), server.URL, "retry-1"); err == nil {
		t.Fatal("oversized retry response was accepted")
	}
}
