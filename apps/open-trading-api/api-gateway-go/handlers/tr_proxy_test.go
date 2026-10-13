package handlers

import (
	"github.com/gofiber/fiber/v2"
	authpkg "github.com/koreainvestment/open-trading-api/api-gateway-go/auth"
	"github.com/koreainvestment/open-trading-api/api-gateway-go/config"
	"github.com/koreainvestment/open-trading-api/api-gateway-go/kis"
	"io"
	"net/http"
	"net/http/httptest"
	"strings"
	"sync/atomic"
	"testing"
	"time"
)

func TestN18A1FCompInterestPreflightAndGeneratedQuery(t *testing.T) {
	var tokenCalls atomic.Int32
	var businessCalls atomic.Int32
	var capturedQuery = make(chan map[string]string, 1)
	var capturedTR = make(chan string, 1)
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		switch r.URL.Path {
		case "/oauth2/tokenP":
			tokenCalls.Add(1)
			w.Header().Set("Content-Type", "application/json")
			_, _ = io.WriteString(w, `{"access_token":"fixture-token","access_token_token_expired":"`+time.Now().In(kstZone).Add(2*time.Hour).Format("2006-01-02 15:04:05")+`"}`)
		case "/uapi/domestic-stock/v1/quotations/comp-interest":
			businessCalls.Add(1)
			query := make(map[string]string, len(r.URL.Query()))
			for key := range r.URL.Query() {
				query[key] = r.URL.Query().Get(key)
			}
			capturedQuery <- query
			capturedTR <- r.Header.Get("tr_id")
			w.Header().Set("Content-Type", "application/json")
			_, _ = io.WriteString(w, `{"rt_cd":"0","msg_cd":"MCA00000","output":[],"output1":[],"output2":[]}`)
		default:
			t.Fatalf("unexpected outbound path: %s", r.URL.Path)
		}
	}))
	defer server.Close()

	manager := authpkg.NewManager(&config.Config{MyApp: "fixture-app", MySec: "fixture-secret", ProdUrl: server.URL})
	client := kis.NewClient(manager)
	manager.SetOutboundObserver(func(observation authpkg.OutboundObservation) { client.ObserveAuthOutbound(observation) })
	app := fiber.New()
	RegisterDomesticStockQuoteGenerated(app.Group("/quote"), &Deps{Auth: manager, KIS: client})
	common := "FID_COND_MRKT_DIV_CODE=B&FID_COND_SCR_DIV_CODE=20403&FID_DIV_CLS_CODE=1&FID_DIV_CLS_CODE1=0"

	for _, testCase := range []struct {
		name  string
		query string
		want  string
	}{
		{name: "missing", query: common, want: "DATA_GB is required"},
		{name: "blank", query: common + "&DATA_GB=%20", want: "DATA_GB is required"},
		{name: "invalid", query: common + "&DATA_GB=4", want: "DATA_GB must be one of"},
		{name: "paper", query: common + "&DATA_GB=2&mode=vps", want: "unavailable in paper mode"},
	} {
		t.Run(testCase.name, func(t *testing.T) {
			response, err := app.Test(httptest.NewRequest(http.MethodGet, "/quote/comp-interest?"+testCase.query, nil))
			if err != nil {
				t.Fatal(err)
			}
			body, _ := io.ReadAll(response.Body)
			_ = response.Body.Close()
			if response.StatusCode != http.StatusBadRequest || !strings.Contains(string(body), testCase.want) {
				t.Fatalf("status=%d body=%s", response.StatusCode, body)
			}
			if got := businessCalls.Load(); got != 0 {
				t.Fatalf("business calls=%d before valid request", got)
			}
			if got := tokenCalls.Load(); got != 0 {
				t.Fatalf("token calls=%d before valid request", got)
			}
		})
	}

	response, err := app.Test(httptest.NewRequest(http.MethodGet,
		"/quote/comp-interest?"+common+"&data_gb=2", nil))
	if err != nil {
		t.Fatal(err)
	}
	body, _ := io.ReadAll(response.Body)
	_ = response.Body.Close()
	if response.StatusCode != http.StatusOK {
		t.Fatalf("status=%d body=%s", response.StatusCode, body)
	}
	query := <-capturedQuery
	if query["DATA_GB"] != "2" || query["FID_COND_MRKT_DIV_CODE"] != "B" ||
		query["FID_COND_SCR_DIV_CODE"] != "20403" || query["FID_DIV_CLS_CODE"] != "1" ||
		query["FID_DIV_CLS_CODE1"] != "0" || len(query) != 5 {
		t.Fatalf("captured query=%v", query)
	}
	if tr := <-capturedTR; tr != "HHPST070200C0" {
		t.Fatalf("tr_id=%q", tr)
	}
	if businessCalls.Load() != 1 || tokenCalls.Load() != 1 {
		t.Fatalf("business=%d token=%d", businessCalls.Load(), tokenCalls.Load())
	}
}
