package handlers

import (
	"context"
	"github.com/koreainvestment/open-trading-api/api-gateway-go/config"
	"github.com/koreainvestment/open-trading-api/api-gateway-go/toss"
	"net/http"
	"net/http/httptest"
	"testing"
)

func TestTossHoldingsOfficialKRWCashAndFailurePartial(t *testing.T) {
	for _, tc := range []struct {
		name       string
		cashStatus int
		cashBody   string
		wantCash   bool
		wantAmount int
	}{
		{name: "cash", cashStatus: http.StatusOK, cashBody: `{"result":{"currency":"KRW","cashBuyingPower":"250000"}}`, wantCash: true, wantAmount: 250000},
		{name: "real zero", cashStatus: http.StatusOK, cashBody: `{"result":{"currency":"KRW","cashBuyingPower":"0"}}`, wantCash: true},
		{name: "lookup failure", cashStatus: http.StatusServiceUnavailable, cashBody: `{"message":"upstream unavailable"}`},
		{name: "missing amount", cashStatus: http.StatusOK, cashBody: `{"result":{"currency":"KRW"}}`},
	} {
		t.Run(tc.name, func(t *testing.T) {
			upstream := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
				w.Header().Set("Content-Type", "application/json")
				switch r.URL.Path {
				case "/oauth2/token":
					_, _ = w.Write([]byte(`{"access_token":"test-only","expires_in":3600}`))
				case "/api/v1/accounts":
					_, _ = w.Write([]byte(`{"result":[{"accountNo":"fixture-private-account","accountSeq":1,"accountType":"BROKERAGE"}]}`))
				case "/api/v1/holdings":
					_, _ = w.Write([]byte(`{"result":{"items":[{"symbol":"005930","marketCountry":"KR","name":"fixture stock","quantity":"2","averagePurchasePrice":"100","lastPrice":"120","marketValue":{"amount":"240"},"profitLoss":{"amount":"40"}}],"totalPurchaseAmount":"200","marketValue":{"amount":"240"},"profitLoss":{"amount":"40"}}}`))
				case "/api/v1/buying-power":
					if r.URL.Query().Get("currency") != "KRW" {
						t.Errorf("buying-power currency = %q", r.URL.RawQuery)
					}
					w.WriteHeader(tc.cashStatus)
					_, _ = w.Write([]byte(tc.cashBody))
				default:
					t.Errorf("unexpected upstream path %q", r.URL.Path)
					http.NotFound(w, r)
				}
			}))
			t.Cleanup(upstream.Close)
			client := toss.NewClient(&config.Config{TossProdAppKey: "test-only", TossProdSecretKey: "test-only", TossProdURL: upstream.URL})
			amount, err := tossKRWBuyingPower(context.Background(), client, "prod")
			if tc.wantCash {
				if err != nil || amount != tc.wantAmount {
					t.Fatalf("amount=%v err=%v", amount, err)
				}
			} else if err == nil {
				t.Fatal("missing or failed cash response accepted")
			}
		})
	}
}
