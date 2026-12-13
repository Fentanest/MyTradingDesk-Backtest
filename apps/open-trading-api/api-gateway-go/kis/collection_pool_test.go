package kis

import (
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"net/http"
	"net/http/httptest"
	"sync"
	"testing"
	"time"

	"github.com/koreainvestment/open-trading-api/api-gateway-go/auth"
	"github.com/koreainvestment/open-trading-api/api-gateway-go/config"
)

const mk4KR = "/uapi/domestic-stock/v1/quotations/inquire-daily-itemchartprice"
const u18Flow = "/uapi/domestic-stock/v1/quotations/investor-trade-by-stock-daily"

func TestP5DThirdCollectionKey(t *testing.T) {
	for _, tc := range []struct {
		name, app, sec string
		wantKeys       int
	}{
		{"paired", "third", "sec-third", 3},
		{"unpaired", "third", "", 2},
		{"same_as_first", "prod", "sec-alias", 2},
	} {
		t.Run(tc.name, func(t *testing.T) {
			t.Setenv("KIS_COLLECTION_RPS", "10")
			t.Setenv("KIS_PROD_COLLECTION_PERCENT", "50")
			tokens := map[string]int{}
			var sends []string
			server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
				if r.URL.Path == "/oauth2/tokenP" {
					var body map[string]string
					_ = json.NewDecoder(r.Body).Decode(&body)
					key := body["appkey"]
					if body["appsecret"] != "sec-"+key {
						t.Error("token credential mismatch")
					}
					tokens[key]++
					fmt.Fprintf(w, `{"access_token":%q,"access_token_token_expired":%q}`, "token-"+key, time.Now().In(time.FixedZone("KST", 9*3600)).Add(2*time.Hour).Format("2006-01-02 15:04:05"))
					return
				}
				key := r.Header.Get("appkey")
				if r.Header.Get("appsecret") != "sec-"+key || r.Header.Get("authorization") != "Bearer token-"+key {
					t.Error("business credential mismatch")
				}
				sends = append(sends, key)
				_, _ = w.Write([]byte(`{"rt_cd":"0"}`))
			}))
			defer server.Close()
			manager := auth.NewManager(&config.Config{MyApp: "prod", MySec: "sec-prod", KISApp2: "extra", KISSec2: "sec-extra", KISApp3: tc.app, KISSec3: tc.sec, ProdUrl: server.URL})
			client := NewClient(manager)
			for i := 0; i < tc.wantKeys; i++ {
				_, _, err := client.CallWithHeadersLimitBeforeSend(auth.WithKISOrigin(context.Background(), "ingestion"), "default", "prod", "GET", mk4KR, "FHKST03010100", map[string]string{"FID_PERIOD_DIV_CODE": "D"}, nil, nil, 4, nil)
				if err != nil {
					t.Fatal(err)
				}
			}
			if len(client.pool.keys) != tc.wantKeys || client.pool.keys[0].owner != manager || client.pool.keys[0].interval != 200*time.Millisecond {
				t.Fatal("pool size, first owner or shared budget changed")
			}
			for _, key := range client.pool.keys[1:] {
				if key.interval != 100*time.Millisecond {
					t.Fatal("additional key budget changed")
				}
			}
			want := []string{"prod", "extra", "third"}[:tc.wantKeys]
			if len(sends) != len(want) || len(tokens) != len(want) {
				t.Fatal("unexpected physical sends or token owners")
			}
			for i, key := range want {
				if sends[i] != key || tokens[key] != 1 {
					t.Fatal("key selection or per-key token ownership mismatch")
				}
			}
			if tc.wantKeys == 3 && client.pool.keys[2].owner.CredentialLabel() != "kis:collection:3" {
				t.Fatal("third key label changed")
			}
		})
	}
}

func TestMK4PhysicalCredentialsExactTuplesAndOneAttempt(t *testing.T) {
	t.Setenv("KIS_COLLECTION_RPS", "20")
	var mu sync.Mutex
	var keys []string
	tokens := map[string]int{}
	reply := `{"rt_cd":"0"}`
	redirect := false
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		mu.Lock()
		defer mu.Unlock()
		if r.URL.Path == "/oauth2/tokenP" {
			var b map[string]string
			_ = json.NewDecoder(r.Body).Decode(&b)
			if b["appsecret"] != "sec-"+b["appkey"] {
				t.Error("token credential mismatch")
			}
			tokens[b["appkey"]]++
			fmt.Fprintf(w, `{"access_token":%q,"access_token_token_expired":%q}`, "token-"+b["appkey"], time.Now().In(time.FixedZone("KST", 9*3600)).Add(2*time.Hour).Format("2006-01-02 15:04:05"))
			return
		}
		key := r.Header.Get("appkey")
		if r.Header.Get("appsecret") != "sec-"+key || r.Header.Get("authorization") != "Bearer token-"+key {
			t.Error("business header/token mismatch")
		}
		keys = append(keys, key)
		if redirect {
			w.Header().Set("Location", "/redirect-must-not-send")
			w.WriteHeader(307)
			return
		}
		_, _ = w.Write([]byte(reply))
	}))
	defer server.Close()
	cfg := &config.Config{MyApp: "prod", MySec: "sec-prod", KISApp2: "extra", KISSec2: "sec-extra", ProdUrl: server.URL}
	client := NewClient(auth.NewManager(cfg))
	call := func(origin, path, tr string, q map[string]string, headers map[string]string, hook func() error) error {
		_, _, err := client.CallWithHeadersLimitBeforeSend(auth.WithKISOrigin(context.Background(), origin), "default", "prod", "GET", path, tr, q, nil, headers, 4, hook)
		return err
	}
	kr := map[string]string{"FID_PERIOD_DIV_CODE": "D"}
	us := map[string]string{"FID_COND_MRKT_DIV_CODE": "J", "FID_ETC_CLS_CODE": "1"}
	if err := call("ingestion", mk4KR, "FHKST03010100", kr, nil, nil); err != nil {
		t.Fatal(err)
	}
	if err := call("ingestion", u18Flow, "FHPTJ04160001", us, nil, nil); err != nil {
		t.Fatal(err)
	}
	if len(keys) != 2 || keys[0] != "prod" || keys[1] != "extra" {
		t.Fatalf("selected keys=%v", keys)
	}
	for _, tc := range []struct{ origin, path, tr string }{
		{"manual", mk4KR, "FHKST03010100"},
		{"ingestion", "/uapi/domestic-bond/v1/quotations/inquire-daily-itemchartprice", "FHKBJ773701C0"},
		{"ingestion", "/uapi/overseas-price/v1/quotations/inquire-daily-chartprice", "FHKST03030100"},
	} {
		if err := call(tc.origin, tc.path, tc.tr, kr, nil, nil); err != nil {
			t.Fatal(err)
		}
		if keys[len(keys)-1] != "prod" {
			t.Fatalf("outside tuple used pool: %+v", tc)
		}
	}
	for _, code := range []string{"EGW00201", "EGW00123"} {
		reply = `{"rt_cd":"1","msg_cd":"` + code + `"}`
		before := len(keys)
		if err := call("ingestion", mk4KR, "FHKST03010100", kr, nil, nil); err == nil {
			t.Fatal("provider failure accepted")
		}
		if len(keys) != before+1 {
			t.Fatal("hidden retry/failover")
		}
	}
	reply = `{"rt_cd":"0"}`
	redirect = true
	before := len(keys)
	if err := call("ingestion", u18Flow, "FHPTJ04160001", us, nil, nil); err == nil {
		t.Fatal("redirect accepted")
	}
	if len(keys) != before+1 {
		t.Fatal("redirect caused extra physical send")
	}
	redirect = false
	before = len(keys)
	for _, q := range []map[string]string{{"GUBN": "3"}, {"GUBN": "Y"}, {"GUBN": "1m"}} {
		if err := call("ingestion", u18Flow, "FHPTJ04160001", q, nil, nil); err == nil {
			t.Fatal("US unsupported period accepted")
		}
	}
	if err := call("ingestion", mk4KR, "FHPTJ04160001", kr, nil, nil); err == nil {
		t.Fatal("cross tuple accepted")
	}
	if err := call("ingestion", mk4KR, "FHKST03010100", kr, map[string]string{"AppKey": "extra"}, nil); err == nil {
		t.Fatal("credential override accepted")
	}
	closed := errors.New("window closed")
	if err := call("ingestion", mk4KR, "FHKST03010100", kr, nil, func() error { return closed }); !errors.Is(err, closed) {
		t.Fatal("window hook lost")
	}
	if len(keys) != before {
		t.Fatal("rejected request physically sent")
	}
	if tokens["prod"] != 1 || tokens["extra"] != 1 {
		t.Fatalf("tokenP counts=%v", tokens)
	}
}

func TestMK4ProdShareAcrossTRsAndDelayedTokenWindow(t *testing.T) {
	t.Setenv("KIS_COLLECTION_RPS", "10")
	t.Setenv("KIS_PROD_COLLECTION_PERCENT", "50")
	var mu sync.Mutex
	var sends []time.Time
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if r.URL.Path == "/oauth2/tokenP" {
			fmt.Fprintf(w, `{"access_token":"t","access_token_token_expired":%q}`, time.Now().In(time.FixedZone("KST", 9*3600)).Add(2*time.Hour).Format("2006-01-02 15:04:05"))
			return
		}
		mu.Lock()
		sends = append(sends, time.Now())
		mu.Unlock()
		_, _ = w.Write([]byte(`{"rt_cd":"0"}`))
	}))
	defer server.Close()
	// Duplicate app aliases cannot create an additional budget.
	c := NewClient(auth.NewManager(&config.Config{MyApp: "prod", MySec: "sec", KISApp2: "prod", KISSec2: "sec", ProdUrl: server.URL}))
	var wg sync.WaitGroup
	for i := 0; i < 3; i++ {
		wg.Add(1)
		go func(i int) {
			defer wg.Done()
			path, tr, q := mk4KR, "FHKST03010100", map[string]string{"FID_PERIOD_DIV_CODE": "D"}
			if i%2 == 1 {
				path, tr, q = u18Flow, "FHPTJ04160001", map[string]string{"FID_COND_MRKT_DIV_CODE": "J", "FID_ETC_CLS_CODE": "1"}
			}
			if _, _, err := c.CallWithHeaders(auth.WithKISOrigin(context.Background(), "ingestion"), "", "prod", "GET", path, tr, q, nil, nil); err != nil {
				t.Error(err)
			}
		}(i)
	}
	wg.Wait()
	if len(sends) != 3 || len(c.pool.keys) != 1 {
		t.Fatal("duplicate budget/physical count")
	}
	for i := 1; i < len(sends); i++ {
		if sends[i].Sub(sends[i-1]) < 195*time.Millisecond {
			t.Fatalf("PROD share exceeded: %v", sends)
		}
	}
	// The window can expire while waiting for the shared TR budget.
	end := time.Now().Add(30 * time.Millisecond)
	_, _, err := c.CallWithHeadersLimitBeforeSend(auth.WithKISOrigin(context.Background(), "ingestion"), "", "prod", "GET", mk4KR, "FHKST03010100", map[string]string{"FID_PERIOD_DIV_CODE": "D"}, nil, nil, 1, func() error {
		if time.Now().After(end) {
			return errors.New("window closed")
		}
		return nil
	})
	if err == nil || len(sends) != 3 {
		t.Fatal("window was checked before budget wait")
	}
	ctx, cancel := context.WithCancel(auth.WithKISOrigin(context.Background(), "ingestion"))
	cancel()
	if _, _, err := c.CallWithHeaders(ctx, "", "prod", "GET", mk4KR, "FHKST03010100", map[string]string{"FID_PERIOD_DIV_CODE": "D"}, nil, nil); err == nil || len(sends) != 3 {
		t.Fatal("cancel sent")
	}
}

func TestMK4BudgetConfiguration(t *testing.T) {
	for _, invalid := range []string{"0", "-1", "NaN", "Inf", "101", "1e-300"} {
		t.Setenv("KIS_PROD_COLLECTION_PERCENT", invalid)
		p := newCollectionPool(auth.NewManager(&config.Config{}))
		if p.err == nil {
			t.Fatalf("invalid share %s accepted", invalid)
		}
	}
	t.Setenv("KIS_PROD_COLLECTION_PERCENT", "25")
	t.Setenv("KIS_COLLECTION_RPS", "10")
	p := newCollectionPool(auth.NewManager(&config.Config{MyApp: "prod", MySec: "sec", KISApp2: "extra", KISSec2: "sec"}))
	if p.err != nil || p.keys[0].interval != 400*time.Millisecond || p.keys[1].interval != 100*time.Millisecond {
		t.Fatal("budget not key-wide/configured")
	}
}

func TestP5BRetiredUSIngestionSendsNothing(t *testing.T) {
	calls := 0
	server := httptest.NewServer(http.HandlerFunc(func(http.ResponseWriter, *http.Request) { calls++ }))
	defer server.Close()
	c := NewClient(auth.NewManager(&config.Config{MyApp: "fixture", MySec: "fixture", ProdUrl: server.URL}))
	_, _, err := c.CallWithHeaders(auth.WithKISOrigin(context.Background(), "ingestion"), "", "prod", "GET", "/uapi/overseas-price/v1/quotations/dailyprice", "HHDFS76240000", map[string]string{"GUBN": "0"}, nil, nil)
	if err == nil || calls != 0 {
		t.Fatalf("err=%v sends=%d", err, calls)
	}
}

func TestBT116CollectionPoolDomesticIndexMinuteBounds(t *testing.T) {
	timeframes := []string{"60", "180", "300", "600", "900", "1800", "3600", "7200", "14400"}
	valid := func(code, seconds string) map[string]string {
		return map[string]string{
			"FID_COND_MRKT_DIV_CODE": "U",
			"FID_INPUT_ISCD":         code,
			"FID_INPUT_HOUR_1":       seconds,
			"FID_ETC_CLS_CODE":       "1",
			"FID_PW_DATA_INCU_YN":    "Y",
		}
	}
	for _, code := range []string{"0001", "1001", "2001"} {
		for _, seconds := range timeframes {
			if !collectionPeriod("FHKUP03500200", valid(code, seconds)) {
				t.Fatalf("%s/%s seconds rejected", code, seconds)
			}
		}
	}
	for _, tc := range []struct {
		name   string
		mutate func(map[string]string)
	}{
		{"below 60 seconds", func(q map[string]string) { q["FID_INPUT_HOUR_1"] = "30" }},
		{"non-minute multiple", func(q map[string]string) { q["FID_INPUT_HOUR_1"] = "90" }},
		{"above 240 minutes", func(q map[string]string) { q["FID_INPUT_HOUR_1"] = "14460" }},
		{"etc class zero", func(q map[string]string) { q["FID_ETC_CLS_CODE"] = "0" }},
		{"unmapped index code", func(q map[string]string) { q["FID_INPUT_ISCD"] = "9999" }},
		{"wrong market division", func(q map[string]string) { q["FID_COND_MRKT_DIV_CODE"] = "J" }},
	} {
		t.Run(tc.name, func(t *testing.T) {
			q := valid("0001", "60")
			tc.mutate(q)
			if collectionPeriod("FHKUP03500200", q) {
				t.Fatalf("boundary accepted: %v", q)
			}
		})
	}
}

func TestP5IIndexSharesNumberedPoolAndExactAllowlist(t *testing.T) {
	var keys []string
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if r.URL.Path == "/oauth2/tokenP" {
			var body map[string]string
			_ = json.NewDecoder(r.Body).Decode(&body)
			fmt.Fprintf(w, `{"access_token":%q,"access_token_token_expired":%q}`, "token-"+body["appkey"], time.Now().In(time.FixedZone("KST", 9*3600)).Add(time.Hour).Format("2006-01-02 15:04:05"))
			return
		}
		keys = append(keys, r.Header.Get("appkey"))
		fmt.Fprint(w, `{"rt_cd":"0"}`)
	}))
	defer server.Close()
	client := NewClient(auth.NewManager(&config.Config{MyApp: "one", MySec: "s1", KISApp2: "two", KISSec2: "s2", ProdUrl: server.URL}))
	for _, tuple := range []struct {
		path, tr string
		q        map[string]string
	}{
		{mk4KR, "FHKST03010100", map[string]string{"FID_PERIOD_DIV_CODE": "D"}},
		{"/uapi/domestic-stock/v1/quotations/inquire-daily-indexchartprice", "FHKUP03500100", map[string]string{"FID_COND_MRKT_DIV_CODE": "U", "FID_INPUT_ISCD": "0001", "FID_PERIOD_DIV_CODE": "D"}},
		{"/uapi/domestic-stock/v1/quotations/inquire-time-indexchartprice", "FHKUP03500200", map[string]string{"FID_COND_MRKT_DIV_CODE": "U", "FID_INPUT_ISCD": "1001", "FID_INPUT_HOUR_1": "60", "FID_PW_DATA_INCU_YN": "Y", "FID_ETC_CLS_CODE": "1"}},
	} {
		if !allowedIngestion("GET", tuple.path, tuple.tr) || !collectionTuple("ingestion", "GET", tuple.path, tuple.tr) || !collectionPeriod(tuple.tr, tuple.q) {
			t.Fatal("valid tuple rejected")
		}
		if allowedIngestion("POST", tuple.path, tuple.tr) || collectionTuple("manual", "GET", tuple.path, tuple.tr) || collectionTuple("ingestion", "GET", tuple.path, "FHPUP02110200") {
			t.Fatal("tuple too broad")
		}
		_, _, err := client.CallWithHeadersLimitBeforeSend(auth.WithKISOrigin(context.Background(), "ingestion"), "default", "prod", "GET", tuple.path, tuple.tr, tuple.q, nil, nil, 1, nil)
		if err != nil {
			t.Fatal(err)
		}
	}
	if len(keys) != 3 || keys[0] != "one" || keys[1] != "two" || (keys[2] != "one" && keys[2] != "two") {
		t.Fatalf("shared pool keys %v", keys)
	}
}
