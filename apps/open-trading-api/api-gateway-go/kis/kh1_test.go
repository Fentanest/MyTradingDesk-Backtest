package kis

import (
	"context"
	"encoding/json"
	"fmt"
	"github.com/koreainvestment/open-trading-api/api-gateway-go/auth"
	"github.com/koreainvestment/open-trading-api/api-gateway-go/config"
	"net/http"
	"net/http/httptest"
	"sync"
	"testing"
	"time"
)

func TestKH1MinuteExactTuple(t *testing.T) {
	const path = "/uapi/domestic-stock/v1/quotations/inquire-time-dailychartprice"
	const tr = "FHKST03010230"
	for _, tc := range []struct {
		origin, method, path, tr string
		want                     bool
	}{
		{"ingestion", "GET", path, tr, true}, {"manual", "GET", path, tr, false},
		{"execution", "GET", path, tr, false}, {"ingestion", "POST", path, tr, false},
		{"ingestion", "GET", mk4KR, tr, false}, {"ingestion", "GET", path, "FHKST03010200", false},
	} {
		if got := collectionTuple(tc.origin, tc.method, tc.path, tc.tr); got != tc.want {
			t.Fatalf("%+v got %v", tc, got)
		}
	}
	if !allowedIngestion(http.MethodGet, path, tr) || allowedIngestion(http.MethodPost, path, tr) {
		t.Fatal("origin gate")
	}
	for _, venue := range []string{"J", "NX", "UN", "B", ""} {
		q := map[string]string{"FID_COND_MRKT_DIV_CODE": venue, "FID_PW_DATA_INCU_YN": "N", "FID_FAKE_TICK_INCU_YN": "N"}
		if got := collectionPeriod(tr, q); got != (venue == "J" || venue == "NX") {
			t.Fatalf("venue %s", venue)
		}
		q["FID_FAKE_TICK_INCU_YN"] = "Y"
		if collectionPeriod(tr, q) {
			t.Fatal("fake tick admitted")
		}
	}
}

func TestKH1MinuteUsesBothCollectionKeysWithoutHiddenRetry(t *testing.T) {
	var mu sync.Mutex
	var keys []string
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if r.URL.Path == "/oauth2/tokenP" {
			var body map[string]string
			_ = json.NewDecoder(r.Body).Decode(&body)
			fmt.Fprintf(w, `{"access_token":%q,"access_token_token_expired":%q}`, "token-"+body["appkey"], time.Now().In(time.FixedZone("KST", 9*3600)).Add(2*time.Hour).Format("2006-01-02 15:04:05"))
			return
		}
		mu.Lock()
		keys = append(keys, r.Header.Get("appkey"))
		n := len(keys)
		mu.Unlock()
		if n == 3 {
			_, _ = w.Write([]byte(`{"rt_cd":"1","msg_cd":"EGW00201"}`))
			return
		}
		_, _ = w.Write([]byte(`{"rt_cd":"0","output2":[]}`))
	}))
	defer server.Close()
	client := NewClient(auth.NewManager(&config.Config{MyApp: "kh1-prod", MySec: "fixture", KISApp2: "kh1-extra", KISSec2: "fixture", ProdUrl: server.URL}))
	q := map[string]string{"FID_COND_MRKT_DIV_CODE": "NX", "FID_PW_DATA_INCU_YN": "N", "FID_FAKE_TICK_INCU_YN": "N"}
	for i := 0; i < 3; i++ {
		_, _, err := client.CallWithHeadersLimitBeforeSend(auth.WithKISOrigin(context.Background(), "ingestion"), "default", "prod", "GET", "/uapi/domestic-stock/v1/quotations/inquire-time-dailychartprice", "FHKST03010230", q, nil, nil, 4, nil)
		if (err != nil) != (i == 2) {
			t.Fatalf("page %d err=%v", i, err)
		}
	}
	mu.Lock()
	defer mu.Unlock()
	if len(keys) != 3 || keys[0] != "kh1-prod" || keys[1] != "kh1-extra" {
		t.Fatalf("sends/keys=%v", keys)
	}
}
