package kis

import (
	"context"
	"fmt"
	"net/http"
	"net/http/httptest"
	"sync/atomic"
	"testing"
	"time"

	"github.com/koreainvestment/open-trading-api/api-gateway-go/auth"
	"github.com/koreainvestment/open-trading-api/api-gateway-go/config"
)

func TestHALT1StatusUsesProdSharedBudgetAndOnePhysicalSend(t *testing.T) {
	var tokens, sends atomic.Int32
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if r.URL.Path == "/oauth2/tokenP" {
			tokens.Add(1)
			fmt.Fprintf(w, `{"access_token":"fixture","access_token_token_expired":%q}`, time.Now().In(time.FixedZone("KST", 9*3600)).Add(2*time.Hour).Format("2006-01-02 15:04:05"))
			return
		}
		sends.Add(1)
		if r.URL.Path != haltStatusPath || r.Header.Get("tr_id") != haltStatusTR || r.Header.Get("appkey") != "prod" || r.URL.Query().Get("FID_COND_MRKT_DIV_CODE") != "J" {
			t.Error("status tuple/PROD boundary violated")
		}
		w.WriteHeader(503)
		fmt.Fprint(w, `{"rt_cd":"1","msg_cd":"EGW00123"}`)
	}))
	defer server.Close()
	c := NewClient(auth.NewManager(&config.Config{MyApp: "prod", MySec: "sec", KISApp2: "extra", KISSec2: "sec2", ProdUrl: server.URL}))
	if err := c.HaltStatusReady(context.Background()); err != nil {
		t.Fatal(err)
	}
	if tokens.Load() != 1 || sends.Load() != 0 {
		t.Fatal("readiness must be token-only")
	}
	c.poolOnce.Do(func() { c.pool = newCollectionPool(c.auth) })
	c.pool.keys[0].next = time.Now().Add(100 * time.Millisecond)
	started := time.Now()
	if _, err := c.HaltStatus(context.Background(), "005930"); err == nil {
		t.Fatal("503 must fail closed")
	}
	if time.Since(started) < 95*time.Millisecond {
		t.Fatal("status escaped shared PROD rate budget")
	}
	if sends.Load() != 1 {
		t.Fatalf("physical sends=%d", sends.Load())
	}
	if collectionTuple("ingestion", "GET", haltStatusPath, haltStatusTR) {
		t.Fatal("MK-4 pool selection expanded")
	}
	ctx := context.WithValue(auth.WithKISOrigin(context.Background(), "ingestion"), haltStatusContextKey{}, true)
	if _, _, err := c.CallWithHeadersLimitBeforeSend(ctx, "default", "prod", "POST", "/uapi/domestic-stock/v1/trading/order-cash", "TTTC0802U", nil, nil, nil, 1, nil); err == nil {
		t.Fatal("order escaped status gate")
	}
	if sends.Load() != 1 {
		t.Fatal("order sent")
	}
}
