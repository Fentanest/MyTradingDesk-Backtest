package ls

import (
	"context"
	"encoding/json"
	"io"
	"net/http"
	"net/http/httptest"
	"strings"
	"testing"

	"github.com/koreainvestment/open-trading-api/api-gateway-go/config"
)

func v2TestClient(t *testing.T, handler http.HandlerFunc) *Client {
	t.Helper()
	server := httptest.NewServer(handler)
	t.Cleanup(server.Close)
	client := &Client{
		cfg: &config.Config{}, coordinatorURL: server.URL,
		coordinatorHTTP: server.Client(), coordinatorSecret: []byte(strings.Repeat("s", 32)),
	}
	return client
}

func TestV2ResultAndContinuationAreDecoded(t *testing.T) {
	client := v2TestClient(t, func(w http.ResponseWriter, r *http.Request) {
		body, _ := io.ReadAll(r.Body)
		var request executeV2Request
		if json.Unmarshal(body, &request) != nil || request.TR != "t1102" {
			t.Fatalf("bad request: %s", body)
		}
		_ = json.NewEncoder(w).Encode(executeV2Response{RequestID: request.RequestID, TR: request.TR, Status: 200, Result: "success", Payload: json.RawMessage(`{"rsp_cd":"00000","t1102OutBlock":{"value":1}}`), Headers: map[string]string{"tr_cont": "Y", "tr_cont_key": "next"}, QueueWaitMS: 12, BrokerWaitMS: 34, Attempts: 2})
	})
	payload, parsed, err := client.CallWithContinuation(context.Background(), "prod", "/ignored", "t1102", map[string]any{"t1102InBlock": map[string]any{"shcode": "005930"}}, "cursor")
	if err != nil {
		t.Fatal(err)
	}
	out, ok := parsed["t1102OutBlock"].(map[string]any)
	if len(payload) == 0 || !ok || out["value"].(float64) != 1 {
		t.Fatalf("bad decoded payload: %s %#v", payload, parsed)
	}
	transport, ok := parsed["_ls_transport"].(map[string]any)
	if !ok || transport["queue_wait_ms"] != int64(12) || transport["broker_wait_ms"] != int64(34) || transport["attempts"] != 2 {
		t.Fatalf("transport timing was not exposed: %#v", parsed)
	}
	if transport["tr_cont"] != "Y" || transport["tr_cont_key"] != "next" {
		t.Fatalf("continuation proof was not exposed: %#v", transport)
	}
}

func TestLSBusinessResponseRequiresProviderCodeAndTRSpecificOutBlock(t *testing.T) {
	for name, payload := range map[string]map[string]any{
		"missing code":     {"t1102OutBlock": map[string]any{}},
		"provider error":   {"rsp_cd": "IGW99999", "t1102OutBlock": map[string]any{}},
		"foreign outblock": {"rsp_cd": "00000", "t9999OutBlock": map[string]any{}},
	} {
		t.Run(name, func(t *testing.T) {
			if err := validateLSBusinessResponse(payload, "t1102"); err == nil {
				t.Fatalf("payload unexpectedly accepted: %#v", payload)
			}
		})
	}
	if err := validateLSBusinessResponse(map[string]any{
		"rsp_cd": "00000", "t1102OutBlock": map[string]any{},
	}, "t1102"); err != nil {
		t.Fatalf("valid payload rejected: %v", err)
	}
	if err := validateLSBusinessResponse(map[string]any{
		"rsp_cd": "IGW40011", "rsp_msg": "조회할 자료가 없습니다.",
	}, "g3204"); err != nil {
		t.Fatalf("typed provider no-data rejected: %v", err)
	}
}

func TestBT102OversizedCoordinatorResponseIsExplicitError(t *testing.T) {
	client := v2TestClient(t, func(w http.ResponseWriter, r *http.Request) {
		_, _ = w.Write(make([]byte, maxResponseBytes+1))
	})
	_, _, err := client.CallWithContinuation(context.Background(), "prod", "/ignored", "t1102", map[string]any{"t1102InBlock": map[string]any{"shcode": "005930"}}, "")
	if err == nil || !strings.Contains(err.Error(), "exceeds") {
		t.Fatalf("want explicit size error, got %v", err)
	}
}
