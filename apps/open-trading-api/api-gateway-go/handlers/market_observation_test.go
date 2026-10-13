package handlers

import (
	"encoding/json"
	"fmt"
	"net/http"
	"net/http/httptest"
	"strings"
	"sync"
	"sync/atomic"
	"testing"

	"github.com/gofiber/fiber/v2"
)

func observationTestApp(feed string) *fiber.App {
	app := fiber.New()
	RegisterMarketRedis(app.Group("/api/markets/realtime"), &Deps{
		LSMarketFeed:   feed,
		OrderAuthority: &OrderAuthority{},
	})
	return app
}

func TestObservationStatusBatchesSelectorsAndPreservesResponses(t *testing.T) {
	var mu sync.Mutex
	var sizes []int
	feed := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if r.URL.Path != "/health/live" || r.URL.Query().Get("observations") != "1" {
			t.Errorf("unexpected upstream request: %s", r.URL.String())
		}
		codes := strings.Split(r.URL.Query().Get("codes"), ",")
		mu.Lock()
		sizes = append(sizes, len(codes))
		mu.Unlock()
		w.Header().Set("Content-Type", "application/json")
		fmt.Fprintf(w, `{"observation_schema":1,"observation_status":"ok","matched":%d,"returned":%d,"truncated":false,"observations":[]}`, len(codes), len(codes))
	}))
	defer feed.Close()

	codes := make([]string, 21)
	for index := range codes {
		codes[index] = fmt.Sprintf("%06d", index)
	}
	request := httptest.NewRequest(
		http.MethodGet,
		"/api/markets/realtime/status?observations=1&market=kospi&codes="+strings.Join(codes, ","),
		nil,
	)
	response, err := observationTestApp(feed.URL).Test(request)
	if err != nil {
		t.Fatal(err)
	}
	defer response.Body.Close()
	var body map[string]any
	if err := json.NewDecoder(response.Body).Decode(&body); err != nil {
		t.Fatal(err)
	}
	if body["observation_status"] != "ok" {
		t.Fatalf("unexpected status: %#v", body)
	}
	if batches, ok := body["observation_batches"].([]any); !ok || len(batches) != 2 {
		t.Fatalf("batch provenance missing: %#v", body["observation_batches"])
	}
	mu.Lock()
	defer mu.Unlock()
	if fmt.Sprint(sizes) != "[20 1]" {
		t.Fatalf("unexpected upstream batches: %v", sizes)
	}
}

func TestObservationStatusRejectsInvalidSelectorWithoutUpstream(t *testing.T) {
	var calls atomic.Int64
	feed := httptest.NewServer(http.HandlerFunc(func(http.ResponseWriter, *http.Request) {
		calls.Add(1)
	}))
	defer feed.Close()
	request := httptest.NewRequest(
		http.MethodGet,
		"/api/markets/realtime/status?observations=1&market=index&codes=000001",
		nil,
	)
	response, err := observationTestApp(feed.URL).Test(request)
	if err != nil {
		t.Fatal(err)
	}
	defer response.Body.Close()
	var body map[string]any
	if err := json.NewDecoder(response.Body).Decode(&body); err != nil {
		t.Fatal(err)
	}
	if body["observation_status"] != "invalid_query" || calls.Load() != 0 {
		t.Fatalf("invalid selector reached upstream: calls=%d body=%#v", calls.Load(), body)
	}
}

func TestObservationStatusRejectsUnknownQueryFieldWithoutUpstream(t *testing.T) {
	var calls atomic.Int64
	feed := httptest.NewServer(http.HandlerFunc(func(http.ResponseWriter, *http.Request) {
		calls.Add(1)
	}))
	defer feed.Close()
	request := httptest.NewRequest(
		http.MethodGet,
		"/api/markets/realtime/status?observations=1&market=kospi&codes=000001&extra=1",
		nil,
	)
	response, err := observationTestApp(feed.URL).Test(request)
	if err != nil {
		t.Fatal(err)
	}
	defer response.Body.Close()
	var body map[string]any
	if err := json.NewDecoder(response.Body).Decode(&body); err != nil {
		t.Fatal(err)
	}
	if body["observation_status"] != "invalid_query" || calls.Load() != 0 {
		t.Fatalf("unknown query reached upstream: calls=%d body=%#v", calls.Load(), body)
	}
}

func TestObservationStatusDoesNotFollowRedirect(t *testing.T) {
	var redirected atomic.Int64
	destination := httptest.NewServer(http.HandlerFunc(func(http.ResponseWriter, *http.Request) {
		redirected.Add(1)
	}))
	defer destination.Close()
	feed := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		http.Redirect(w, r, destination.URL, http.StatusFound)
	}))
	defer feed.Close()
	request := httptest.NewRequest(
		http.MethodGet,
		"/api/markets/realtime/status?observations=1&market=kosdaq&codes=000001",
		nil,
	)
	response, err := observationTestApp(feed.URL).Test(request)
	if err != nil {
		t.Fatal(err)
	}
	defer response.Body.Close()
	var body map[string]any
	if err := json.NewDecoder(response.Body).Decode(&body); err != nil {
		t.Fatal(err)
	}
	if body["observation_status"] != "unavailable" || redirected.Load() != 0 {
		t.Fatalf("redirect was followed: redirected=%d body=%#v", redirected.Load(), body)
	}
}

func TestOrdinaryRealtimeStatusDoesNotContactObservationFeed(t *testing.T) {
	var calls atomic.Int64
	feed := httptest.NewServer(http.HandlerFunc(func(http.ResponseWriter, *http.Request) {
		calls.Add(1)
	}))
	defer feed.Close()
	response, err := observationTestApp(feed.URL).Test(
		httptest.NewRequest(http.MethodGet, "/api/markets/realtime/status", nil),
	)
	if err != nil {
		t.Fatal(err)
	}
	response.Body.Close()
	if calls.Load() != 0 {
		t.Fatalf("ordinary liveness made %d observation calls", calls.Load())
	}
}

func TestN16C1A_LegacyConsumerCannotSilentlyIgnoreIndexClassification(t *testing.T) {
	for name, upstream := range map[string]string{
		"legacy_schema": `{"observation_schema":1,"observation_classification":"index","observation_status":"ok","observations":[],"observation_gaps":[]}`,
		"wrong_class":   `{"observation_schema":2,"observation_classification":"trade","observation_status":"ok","observations":[],"observation_gaps":[]}`,
	} {
		t.Run(name, func(t *testing.T) {
			feed := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, _ *http.Request) {
				w.Header().Set("Content-Type", "application/json")
				fmt.Fprint(w, upstream)
			}))
			defer feed.Close()
			response, err := observationTestApp(feed.URL).Test(httptest.NewRequest(http.MethodGet, "/api/markets/realtime/status?observations=1&market=index&codes=001", nil))
			if err != nil {
				t.Fatal(err)
			}
			defer response.Body.Close()
			var body map[string]any
			if err := json.NewDecoder(response.Body).Decode(&body); err != nil {
				t.Fatal(err)
			}
			if body["observation_status"] != "incompatible_contract" {
				t.Fatalf("unknown index contract looked normal: %#v", body)
			}
		})
	}
}

func TestN16C1A_IndexWirePreservesTicksAndGaps(t *testing.T) {
	feed := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, _ *http.Request) {
		w.Header().Set("Content-Type", "application/json")
		fmt.Fprint(w, `{"observation_schema":2,"observation_classification":"index","observation_status":"ok","observations":[{"classification":"index","upcode":"001"}],"observation_gaps":[{"classification":"index","upcode":"001","reason":"gap_history_truncated","lost_records":7}]}`)
	}))
	defer feed.Close()
	response, err := observationTestApp(feed.URL).Test(httptest.NewRequest(http.MethodGet, "/api/markets/realtime/status?observations=1&market=index&codes=001", nil))
	if err != nil {
		t.Fatal(err)
	}
	defer response.Body.Close()
	var body map[string]any
	if err := json.NewDecoder(response.Body).Decode(&body); err != nil {
		t.Fatal(err)
	}
	batches, ok := body["observation_batches"].([]any)
	if body["observation_status"] != "ok" || !ok || len(batches) != 1 {
		t.Fatalf("index batch was not forwarded: %#v", body)
	}
	batch, ok := batches[0].(map[string]any)
	observations, observationsOK := batch["observations"].([]any)
	gaps, gapsOK := batch["observation_gaps"].([]any)
	if !ok || batch["observation_classification"] != "index" || !observationsOK || len(observations) != 1 || !gapsOK || len(gaps) != 1 {
		t.Fatalf("index tick/gap contract was altered: %#v", batches[0])
	}
	gap, gapOK := gaps[0].(map[string]any)
	if !gapOK || gap["reason"] != "gap_history_truncated" || gap["lost_records"] != float64(7) {
		t.Fatalf("durable loss summary was altered: %#v", gaps[0])
	}
}
