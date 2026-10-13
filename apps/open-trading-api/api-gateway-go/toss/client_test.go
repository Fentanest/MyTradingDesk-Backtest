package toss

import (
	"context"
	"net/http"
	"net/http/httptest"
	"sync"
	"testing"
	"time"

	"github.com/koreainvestment/open-trading-api/api-gateway-go/config"
)

func testClient(serverURL string) *Client {
	return NewClient(&config.Config{
		TossProdAppKey:    "app",
		TossProdSecretKey: "secret",
		TossProdURL:       serverURL,
	})
}

func TestMarketIndicatorCandlesRejectsOutsideContractBeforeNetwork(t *testing.T) {
	requests := 0
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		requests++
		w.WriteHeader(http.StatusOK)
	}))
	defer server.Close()
	client := testClient(server.URL)
	if _, _, err := client.MarketIndicatorCandles(context.Background(), "prod", "KOSPI", 100, ""); err == nil {
		t.Fatal("equity/index symbol entered bond-yield ingestion")
	}
	if _, _, err := client.MarketIndicatorCandles(context.Background(), "prod", "KR_BOND_10Y", 201, ""); err == nil {
		t.Fatal("oversized page entered bond-yield ingestion")
	}
	if requests != 0 {
		t.Fatalf("rejected ingestion reached network: %d", requests)
	}
}

func TestMarketIndicatorCandlesUsesDedicatedSerializedPace(t *testing.T) {
	var mu sync.Mutex
	var candleStarts []time.Time
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		switch r.URL.Path {
		case "/oauth2/token":
			_, _ = w.Write([]byte(`{"access_token":"token","expires_in":3600}`))
		case "/api/v1/market-indicators/KR_BOND_2Y/candles":
			if r.URL.Query().Get("interval") != "1d" || r.URL.Query().Get("count") != "2" {
				t.Fatalf("unexpected query: %s", r.URL.RawQuery)
			}
			mu.Lock()
			candleStarts = append(candleStarts, time.Now())
			mu.Unlock()
			_, _ = w.Write([]byte(`{"result":{"candles":[],"nextBefore":null}}`))
		default:
			t.Fatalf("unexpected path: %s", r.URL.Path)
		}
	}))
	defer server.Close()
	client := testClient(server.URL)

	var wg sync.WaitGroup
	for range 2 {
		wg.Add(1)
		go func() {
			defer wg.Done()
			if _, _, err := client.MarketIndicatorCandles(context.Background(), "prod", "KR_BOND_2Y", 2, ""); err != nil {
				t.Errorf("MarketIndicatorCandles: %v", err)
			}
		}()
	}
	wg.Wait()
	mu.Lock()
	defer mu.Unlock()
	if len(candleStarts) != 2 {
		t.Fatalf("candle calls=%d", len(candleStarts))
	}
	if gap := candleStarts[1].Sub(candleStarts[0]); gap < 200*time.Millisecond {
		t.Fatalf("dedicated 5 TPS pace was bypassed: %s", gap)
	}
}

func TestPortfolioRateGroupsAndKSTOpeningPaceAreExact(t *testing.T) {
	if tossRateGroup(http.MethodGet, "/api/v1/accounts") != "ACCOUNT" ||
		tossRateGroup(http.MethodGet, "/api/v1/holdings") != "ASSET" ||
		tossRateGroup(http.MethodGet, "/api/v1/commissions") != "ORDER_INFO" ||
		tossRateGroup(http.MethodGet, "/api/v1/buying-power?currency=KRW") != "ORDER_INFO" ||
		tossRateGroup(http.MethodGet, "/api/v1/market-calendar/US?date=2026-09-04") != "MARKET_INFO" {
		t.Fatal("portfolio Toss path was assigned to the wrong rate group")
	}
	kst := time.FixedZone("KST", 9*60*60)
	if got := tossRateInterval("ORDER_INFO", time.Date(2026, 9, 4, 9, 0, 0, 0, kst)); got != time.Second/3 {
		t.Fatalf("09:00 ORDER_INFO interval=%s", got)
	}
	if got := tossRateInterval("ORDER_INFO", time.Date(2026, 9, 4, 9, 10, 0, 0, kst)); got != time.Second/6 {
		t.Fatalf("09:10 ORDER_INFO interval=%s", got)
	}
	if got := tossRateInterval("MARKET_INFO", time.Now()); got != time.Second/3 {
		t.Fatalf("MARKET_INFO interval=%s", got)
	}
}

func TestTossRateHeadersAreObservedAndRetryAfterHasPriority(t *testing.T) {
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		switch r.URL.Path {
		case "/oauth2/token":
			_, _ = w.Write([]byte(`{"access_token":"token","expires_in":3600}`))
		case "/api/v1/exchange-rate":
			w.Header().Set("X-RateLimit-Limit", "3")
			w.Header().Set("X-RateLimit-Remaining", "2")
			w.Header().Set("X-RateLimit-Reset", "sentinel-reset")
			_, _ = w.Write([]byte(`{"result":{}}`))
		default:
			t.Fatalf("unexpected path: %s", r.URL.Path)
		}
	}))
	defer server.Close()
	client := testClient(server.URL)
	if _, _, err := client.Call(context.Background(), "prod", http.MethodGet, "/api/v1/exchange-rate", nil, false); err != nil {
		t.Fatal(err)
	}
	observed, ok := client.RateLimit("market_info")
	if !ok || observed.Limit != "3" || observed.Remaining != "2" || observed.Reset != "sentinel-reset" {
		t.Fatalf("observed=%#v ok=%v", observed, ok)
	}
	header := http.Header{"Retry-After": []string{"2"}, "X-RateLimit-Reset": []string{"9999999999"}}
	if got := retryAfter(header, time.Now()); got != 2*time.Second {
		t.Fatalf("Retry-After priority=%s", got)
	}
}

func TestTossMarketInfoThreePerSecondPacing(t *testing.T) {
	var mu sync.Mutex
	starts := []time.Time{}
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		switch r.URL.Path {
		case "/oauth2/token":
			_, _ = w.Write([]byte(`{"access_token":"token","expires_in":3600}`))
		case "/api/v1/market-calendar/KR", "/api/v1/market-calendar/US":
			mu.Lock()
			starts = append(starts, time.Now())
			mu.Unlock()
			_, _ = w.Write([]byte(`{"result":{}}`))
		default:
			t.Fatalf("unexpected path: %s", r.URL.Path)
		}
	}))
	defer server.Close()
	client := testClient(server.URL)
	var wg sync.WaitGroup
	for _, market := range []string{"KR", "US"} {
		market := market
		wg.Add(1)
		go func() {
			defer wg.Done()
			_, _, err := client.Call(context.Background(), "prod", http.MethodGet, "/api/v1/market-calendar/"+market, nil, false)
			if err != nil {
				t.Errorf("Call: %v", err)
			}
		}()
	}
	wg.Wait()
	mu.Lock()
	defer mu.Unlock()
	if len(starts) != 2 || starts[1].Sub(starts[0]) < 300*time.Millisecond {
		t.Fatalf("MARKET_INFO starts=%v", starts)
	}
}

func TestTossSuccessRequiresExactlyOneProviderEnvelope(t *testing.T) {
	for name, response := range map[string]string{
		"empty object": `{}`,
		"both":         `{"result":{},"error":{"code":"E"}}`,
		"null result":  `{"result":null}`,
		"bad error":    `{"error":"E"}`,
	} {
		t.Run(name, func(t *testing.T) {
			server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
				switch r.URL.Path {
				case "/oauth2/token":
					_, _ = w.Write([]byte(`{"access_token":"token","expires_in":3600}`))
				case "/api/v1/exchange-rate":
					_, _ = w.Write([]byte(response))
				default:
					http.NotFound(w, r)
				}
			}))
			defer server.Close()
			client := testClient(server.URL)
			if _, _, err := client.Call(context.Background(), "prod", http.MethodGet, "/api/v1/exchange-rate", nil, false); err == nil {
				t.Fatalf("provider envelope unexpectedly accepted: %s", response)
			}
		})
	}
}
