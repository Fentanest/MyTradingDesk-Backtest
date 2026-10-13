package handlers

import (
	"encoding/json"
	"net/http"
	"net/http/httptest"
	"strings"
	"sync"
	"testing"

	"github.com/gofiber/fiber/v2"
	"github.com/koreainvestment/open-trading-api/api-gateway-go/config"
	lsbroker "github.com/koreainvestment/open-trading-api/api-gateway-go/ls"
)

func TestLSMicrostructureRoutesProxyOnlyToCoreLSPaths(t *testing.T) {
	var mu sync.Mutex
	seen := []string{}
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		mu.Lock()
		seen = append(seen, r.URL.RequestURI())
		mu.Unlock()
		_ = json.NewEncoder(w).Encode(map[string]any{"source": "ls", "status": "ok"})
	}))
	defer server.Close()

	deps := &Deps{RustEngine: server.URL}
	app := fiber.New()
	app.Get("/short/:code", marketShortLoanLS(deps))
	app.Get("/domestic", marketDomesticFutureSummaryLS(deps))
	app.Get("/overseas/:product", marketOverseasFutureProxyLS(deps))

	requests := []string{
		"/short/A005930?from=20260801&to=20260826",
		"/domestic?contract=101V6000",
		"/overseas/nq",
	}
	for _, target := range requests {
		response, err := app.Test(httptest.NewRequest(http.MethodGet, target, nil))
		if err != nil {
			t.Fatal(err)
		}
		_ = response.Body.Close()
		if response.StatusCode != fiber.StatusOK {
			t.Fatalf("%s status=%d", target, response.StatusCode)
		}
	}

	want := []string{
		"/api/ls/short-loan/005930?from=20260801&to=20260826",
		"/api/ls/domestic-future/summary?contract=101V6000",
		"/api/ls/overseas-future-proxy/NQ",
	}
	mu.Lock()
	defer mu.Unlock()
	if len(seen) != len(want) {
		t.Fatalf("seen=%v, want=%v", seen, want)
	}
	for index := range want {
		if seen[index] != want[index] {
			t.Fatalf("seen[%d]=%q, want %q", index, seen[index], want[index])
		}
	}
}

func TestLSOverseasFutureProxyRejectsUnknownProductBeforeUpstream(t *testing.T) {
	app := fiber.New()
	app.Get("/:product", marketOverseasFutureProxyLS(&Deps{RustEngine: "http://unreachable.invalid"}))
	response, err := app.Test(httptest.NewRequest(http.MethodGet, "/YM", nil))
	if err != nil {
		t.Fatal(err)
	}
	defer response.Body.Close()
	if response.StatusCode != fiber.StatusBadRequest {
		t.Fatalf("status=%d, want %d", response.StatusCode, fiber.StatusBadRequest)
	}
}

func TestLSOverseasFutureProxyAddsRedactedAccountIdentityOnSuccessAndFailure(t *testing.T) {
	for _, upstreamStatus := range []int{http.StatusOK, http.StatusServiceUnavailable} {
		t.Run(http.StatusText(upstreamStatus), func(t *testing.T) {
			server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, _ *http.Request) {
				w.WriteHeader(upstreamStatus)
				if upstreamStatus == http.StatusOK {
					_, _ = w.Write([]byte(`{"source":"ls"}`))
				} else {
					_, _ = w.Write([]byte(`{"error":"upstream unavailable"}`))
				}
			}))
			defer server.Close()
			deps := &Deps{
				RustEngine: server.URL,
				LS:         lsbroker.NewClient(&config.Config{LSProdAccount: "12345678901"}),
			}
			app := fiber.New()
			app.Get("/:product", marketOverseasFutureProxyLS(deps))
			response, err := app.Test(httptest.NewRequest(http.MethodGet, "/NQ", nil))
			if err != nil {
				t.Fatal(err)
			}
			defer response.Body.Close()
			var payload map[string]any
			if err := json.NewDecoder(response.Body).Decode(&payload); err != nil {
				t.Fatal(err)
			}
			encoded, _ := json.Marshal(payload)
			if strings.Contains(string(encoded), "12345678901") || !strings.Contains(string(encoded), "8901") {
				t.Fatalf("account identity is not safely bounded: %s", encoded)
			}
		})
	}
}
