package handlers

import (
	"crypto/sha256"
	"encoding/json"
	"fmt"
	"net/http"
	"net/http/httptest"
	"testing"
	"time"

	"github.com/gofiber/fiber/v2"
	"github.com/koreainvestment/open-trading-api/api-gateway-go/auth"
	"github.com/koreainvestment/open-trading-api/api-gateway-go/config"
	"github.com/koreainvestment/open-trading-api/api-gateway-go/kis"
)

func TestKH1MinutePageRawSingleSendAndValidation(t *testing.T) {
	calls := 0
	raw := `{ "rt_cd":"0", "output2":[{"stck_bsop_date":"20261002"}] }`
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if r.URL.Path == "/oauth2/tokenP" {
			fmt.Fprintf(w, `{"access_token":"fixture","access_token_token_expired":%q}`, time.Now().In(time.FixedZone("KST", 9*3600)).Add(2*time.Hour).Format("2006-01-02 15:04:05"))
			return
		}
		calls++
		if r.URL.Path != domesticMinuteChartPath || r.Header.Get("tr_id") != domesticMinuteChartTR || r.URL.Query().Get("FID_INPUT_HOUR_1") != "195900" || r.URL.Query().Get("FID_INPUT_ISCD") != "0000A1" {
			t.Error("wrong minute tuple")
		}
		_, _ = w.Write([]byte(raw))
	}))
	defer server.Close()
	app := fiber.New()
	RegisterCandleIngestion(app.Group("/internal/candle-ingestion"), &Deps{KIS: kis.NewClient(auth.NewManager(&config.Config{MyApp: "kh1", MySec: "fixture", ProdUrl: server.URL}))})
	prefix := "/internal/candle-ingestion/domestic-equity/0000A1?venue=J&period=1m&from=20261003&to=20261003&time="
	res, err := app.Test(httptest.NewRequest("GET", prefix+"195900", nil), -1)
	if err != nil {
		t.Fatal(err)
	}
	defer res.Body.Close()
	var envelope map[string]any
	if err := json.NewDecoder(res.Body).Decode(&envelope); err != nil {
		t.Fatal(err)
	}
	if res.StatusCode != 200 || calls != 1 || envelope["raw_response"] != raw || envelope["response_sha256"] != fmt.Sprintf("%x", sha256.Sum256([]byte(raw))) {
		t.Fatalf("envelope=%v calls=%d", envelope, calls)
	}
	// Old core fields and raw projection remain untouched; core filters holidays.
	for _, uri := range []string{prefix + "246000", "/internal/candle-ingestion/domestic-equity/000_A1?venue=J&period=D&from=20260101&to=20261003", "/internal/candle-ingestion/domestic-equity/005930?venue=UN&period=1m&from=20261003&to=20261003"} {
		r, e := app.Test(httptest.NewRequest("GET", uri, nil), -1)
		if e != nil {
			t.Fatal(e)
		}
		r.Body.Close()
		if r.StatusCode != 400 {
			t.Fatalf("status %d", r.StatusCode)
		}
	}
	if calls != 1 {
		t.Fatalf("invalid requests sent %d", calls)
	}
}
