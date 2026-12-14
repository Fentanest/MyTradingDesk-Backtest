package handlers

import (
	"net/http"
	"net/http/httptest"
	"sync/atomic"
	"testing"
	"time"

	"github.com/gofiber/fiber/v2"
	"github.com/koreainvestment/open-trading-api/api-gateway-go/auth"
	"github.com/koreainvestment/open-trading-api/api-gateway-go/config"
	"github.com/koreainvestment/open-trading-api/api-gateway-go/kis"
)

func TestCAL0hDomesticKISPeriodsWithoutWeekendWindow(t *testing.T) {
	for _, venue := range []string{"J", "NX"} {
		for _, period := range []string{"W", "M", "Y"} {
			t.Run(venue+period, func(t *testing.T) {
				var calls atomic.Int32
				expires := time.Now().In(time.FixedZone("KST", 9*3600)).Add(2 * time.Hour).Format("2006-01-02 15:04:05")
				server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
					if r.URL.Path == "/oauth2/tokenP" {
						_, _ = w.Write([]byte(`{"access_token":"TOK","access_token_token_expired":"` + expires + `"}`))
						return
					}
					calls.Add(1)
					if r.URL.Path != domesticEquityChartPath || r.Header.Get("tr_id") != domesticEquityChartTR || r.URL.Query().Get("FID_COND_MRKT_DIV_CODE") != venue || r.URL.Query().Get("FID_PERIOD_DIV_CODE") != period {
						t.Errorf("unexpected tuple: %s %v", r.URL, r.Header)
					}
					_, _ = w.Write([]byte(`{"rt_cd":"0","output2":[]}`))
				}))
				defer server.Close()
				manager := auth.NewManager(&config.Config{MyApp: "app", MySec: "secret", ProdUrl: server.URL})
				app := fiber.New()
				RegisterCandleIngestion(app.Group("/internal/candle-ingestion"), &Deps{KIS: kis.NewClient(manager)})
				response, err := app.Test(httptest.NewRequest(http.MethodGet, "/internal/candle-ingestion/domestic-equity/005930?venue="+venue+"&period="+period+"&from=20260901&to=20260930", nil), -1)
				if err != nil {
					t.Fatal(err)
				}
				defer response.Body.Close()
				if response.StatusCode != http.StatusOK || calls.Load() != 1 {
					t.Fatalf("status=%d business sends=%d", response.StatusCode, calls.Load())
				}
			})
		}
	}
}

// CAL-0i revises only the former US guard assertion; domestic regressions above remain.
func TestCAL0iUSKISPeriodsWithoutWeekendWindow(t *testing.T) {
	var calls atomic.Int32
	expires := time.Now().In(time.FixedZone("KST", 9*3600)).Add(2 * time.Hour).Format("2006-01-02 15:04:05")
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if r.URL.Path == "/oauth2/tokenP" {
			_, _ = w.Write([]byte(`{"access_token":"TOK","access_token_token_expired":"` + expires + `"}`))
			return
		}
		calls.Add(1)
		if r.Header.Get("tr_id") != "HHDFS76240000" || r.URL.Query().Get("MODP") != "1" {
			t.Errorf("wrong tuple")
		}
		_, _ = w.Write([]byte(`{"rt_cd":"0","output2":[]}`))
	}))
	defer server.Close()
	manager := auth.NewManager(&config.Config{MyApp: "app", MySec: "secret", ProdUrl: server.URL})
	app := fiber.New()
	RegisterCandleIngestion(app.Group("/internal/candle-ingestion"), &Deps{KIS: kis.NewClient(manager)})
	for _, period := range []string{"W", "M", "Y"} {
		before := calls.Load()
		response, err := app.Test(httptest.NewRequest(http.MethodGet, "/internal/candle-ingestion/us-equity/AAPL?exchange=NAS&period="+period+"&target=20260930", nil), -1)
		if err != nil {
			t.Fatal(err)
		}
		response.Body.Close()
		status, sent := http.StatusGone, int32(0)
		if response.StatusCode != status || calls.Load()-before != sent {
			t.Fatalf("%s status=%d sends=%d", period, response.StatusCode, calls.Load()-before)
		}
	}
}
