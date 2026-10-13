package ls

import (
	"context"
	"encoding/json"
	"errors"
	"io"
	"net/http"
	"net/http/httptest"
	"strings"
	"sync/atomic"
	"testing"

	"github.com/koreainvestment/open-trading-api/api-gateway-go/config"
)

func v2TestClient(t *testing.T, handler http.HandlerFunc) *Client {
	t.Helper()
	server := httptest.NewServer(handler)
	t.Cleanup(server.Close)
	client := &Client{
		cfg: &config.Config{LSProdAccount: "account"}, coordinatorURL: server.URL,
		coordinatorHTTP: server.Client(), coordinatorSecret: []byte(strings.Repeat("s", 32)),
	}
	return client
}

func TestOrderCoordinatorTransportLossIsNotRetried(t *testing.T) {
	var calls atomic.Int32
	client := v2TestClient(t, func(w http.ResponseWriter, r *http.Request) {
		calls.Add(1)
		hijacker := w.(http.Hijacker)
		conn, _, _ := hijacker.Hijack()
		_ = conn.Close()
	})
	_, _, err := client.Call(context.Background(), "prod", "/stock/order", "CSPAT00601", map[string]any{"CSPAT00601InBlock1": map[string]any{"OrdQty": 1}})
	var unknown *ResultIndeterminateError
	if !errors.As(err, &unknown) || unknown.Result != "coordinator_transport_error" {
		t.Fatalf("unexpected error: %v", err)
	}
	if calls.Load() != 1 {
		t.Fatalf("order coordinator calls=%d", calls.Load())
	}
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

func TestDocumentedLSOrderCompletionCodesAreAccepted(t *testing.T) {
	for _, code := range []string{"00040", "00156"} {
		if !lsResponseCodeOK(code) {
			t.Fatalf("documented LS order completion code %s was rejected", code)
		}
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

func TestAccountIdentityRedactsEverythingButFourCharacterSuffix(t *testing.T) {
	client := &Client{cfg: &config.Config{LSProdAccount: "12345678901"}}
	identity := client.AccountIdentity("prod")
	encoded, err := json.Marshal(identity)
	if err != nil {
		t.Fatal(err)
	}
	if strings.Contains(string(encoded), "12345678901") {
		t.Fatalf("raw account leaked: %s", encoded)
	}
	if !identity.Present || identity.Length != 11 || identity.Suffix4 != "8901" || identity.RedactedCharacters != 7 {
		t.Fatalf("unexpected identity: %#v", identity)
	}

	short := (&Client{cfg: &config.Config{LSProdAccount: "1234"}}).AccountIdentity("prod")
	if short.Suffix4 != "" || short.RedactedCharacters != 4 {
		t.Fatalf("short account must be fully redacted: %#v", short)
	}
}
