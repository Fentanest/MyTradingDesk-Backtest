package kis

import (
	"context"
	"crypto/sha256"
	"encoding/json"
	"fmt"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"strings"
	"sync"
	"testing"
	"time"

	"github.com/koreainvestment/open-trading-api/api-gateway-go/auth"
	"github.com/koreainvestment/open-trading-api/api-gateway-go/config"
)

func mk4bID(key string) string { sum := sha256.Sum256([]byte(key)); return fmt.Sprintf("%x", sum[:16]) }
func mk4bSeed(t *testing.T, dir, key string) {
	t.Helper()
	if err := os.MkdirAll(dir, 0700); err != nil {
		t.Fatal(err)
	}
	b, _ := json.Marshal(map[string]any{"version": 1, "app_key_fingerprint": mk4bID(key), "token": auth.TokenResponse{AccessToken: "old-" + key, AccessTokenTokenExpired: time.Now().In(time.FixedZone("KST", 9*3600)).Add(2 * time.Hour).Format("2006-01-02 15:04:05")}})
	if err := os.WriteFile(filepath.Join(dir, "api-gateway-"+mk4bID(key)+".json"), b, 0600); err != nil {
		t.Fatal(err)
	}
}
func mk4bCall(c *Client) error {
	_, _, err := c.CallWithHeaders(auth.WithKISOrigin(context.Background(), "ingestion"), "user", "prod", "GET", mk4KR, "FHKST03010100", map[string]string{"FID_PERIOD_DIV_CODE": "D"}, nil, nil)
	return err
}

func TestMK4bInvalidTokenRecovery(t *testing.T) {
	dir := filepath.Join(t.TempDir(), "tokens")
	for _, key := range []string{"prod", "extra"} {
		mk4bSeed(t, dir, key)
	}
	var mu sync.Mutex
	issues, sends := 0, 0
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		mu.Lock()
		defer mu.Unlock()
		if r.URL.Path == "/oauth2/tokenP" {
			issues++
			fmt.Fprintf(w, `{"access_token":"new-extra","access_token_token_expired":%q}`, time.Now().In(time.FixedZone("KST", 9*3600)).Add(2*time.Hour).Format("2006-01-02 15:04:05"))
			return
		}
		sends++
		if r.Header.Get("authorization") == "Bearer old-extra" {
			fmt.Fprint(w, `{"rt_cd":"1","msg_cd":"EGW00123"}`)
			return
		}
		fmt.Fprint(w, `{"rt_cd":"0"}`)
	}))
	defer server.Close()
	c := NewClient(auth.NewManagerWithTokenCache(&config.Config{MyApp: "prod", MySec: "sec", KISApp2: "extra", KISSec2: "sec", ProdUrl: server.URL}, dir))
	c.poolOnce.Do(func() { c.pool = newCollectionPool(c.auth) })
	c.pool.keys[0].next = time.Now().Add(time.Hour)
	if mk4bCall(c) == nil {
		t.Fatal("invalid token accepted")
	}
	if _, err := os.Stat(filepath.Join(dir, "api-gateway-"+mk4bID("extra")+".json")); !os.IsNotExist(err) {
		t.Fatal("invalid extra token remains on disk")
	}
	if _, err := os.Stat(filepath.Join(dir, "api-gateway-"+mk4bID("prod")+".json")); err != nil {
		t.Fatal("PROD cache changed")
	}
	if sends != 1 || issues != 0 {
		t.Fatal("hidden business retry or eager token issuance")
	}
	// Next token preparation renews once, shared with all concurrent users.
	var wg sync.WaitGroup
	for i := 0; i < 8; i++ {
		wg.Add(1)
		go func() {
			defer wg.Done()
			if _, err := c.pool.keys[1].owner.Token(auth.WithKISOrigin(context.Background(), "ingestion"), "user", "prod"); err != nil {
				t.Error(err)
			}
		}()
	}
	wg.Wait()
	if err := mk4bCall(c); err != nil {
		t.Fatal(err)
	}
	if issues != 1 || sends != 2 {
		t.Fatalf("issues=%d sends=%d", issues, sends)
	}
}

func TestMK4bCooldownSelection(t *testing.T) {
	for _, blocked := range []int{0, 1} {
		t.Run(fmt.Sprint(blocked), func(t *testing.T) {
			server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) { w.WriteHeader(503) }))
			defer server.Close()
			p := newCollectionPool(auth.NewManager(&config.Config{MyApp: "prod", MySec: "sec", KISApp2: "extra", KISSec2: "sec", ProdUrl: server.URL}))
			_, err := p.keys[blocked].owner.Token(auth.WithKISOrigin(context.Background(), "ingestion"), "", "prod")
			if err == nil {
				t.Fatal("fixture issuance succeeded")
			}
			p.keys[1-blocked].next = time.Now().Add(time.Millisecond)
			ctx, cancel := context.WithTimeout(context.Background(), time.Second)
			defer cancel()
			chosen, err := p.acquire(ctx)
			if err != nil {
				t.Fatal(err)
			}
			if chosen != p.keys[1-blocked] {
				t.Fatal("selected cooling-down key")
			}
			p.release(chosen)
		})
	}
}

func TestMK4bActualCredentialLabels(t *testing.T) {
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if r.URL.Path == "/oauth2/tokenP" {
			fmt.Fprintf(w, `{"access_token":"token","access_token_token_expired":%q}`, time.Now().In(time.FixedZone("KST", 9*3600)).Add(2*time.Hour).Format("2006-01-02 15:04:05"))
			return
		}
		if r.Header.Get("appkey") == "extra" {
			fmt.Fprint(w, `{"rt_cd":"1","msg_cd":"ERROR"}`)
			return
		}
		fmt.Fprint(w, `{"rt_cd":"0"}`)
	}))
	defer server.Close()
	am := auth.NewManager(&config.Config{MyApp: "prod", MySec: "sec", KISApp2: "extra", KISSec2: "sec", ProdUrl: server.URL})
	c := NewClient(am)
	am.SetOutboundObserver(c.ObserveAuthOutbound)
	var got []string
	c.SetCredentialObserver(func(id, op, result string) { got = append(got, id+"/"+op+"/"+result) })
	if err := mk4bCall(c); err != nil {
		t.Fatal(err)
	}
	if mk4bCall(c) == nil {
		t.Fatal("fixture failure missing")
	}
	want := "kis:prod/token/success,kis:prod/business/success,kis:collection:2/token/success,kis:collection:2/business/broker_failure"
	if strings.Join(got, ",") != want {
		t.Fatalf("observations=%v", got)
	}
	if !strings.Contains(c.Metrics(), `logical_credential="kis:collection:2",operation_class="business",result_class="broker_failure"} 1`) {
		t.Fatal("per-key metric missing")
	}
}

func TestMK4bAllUnavailableAndLeasedWait(t *testing.T) {
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) { w.WriteHeader(503) }))
	defer server.Close()
	p := newCollectionPool(auth.NewManager(&config.Config{MyApp: "prod", MySec: "sec", KISApp2: "extra", KISSec2: "sec", ProdUrl: server.URL}))
	for _, key := range p.keys {
		_, _ = key.owner.Token(auth.WithKISOrigin(context.Background(), "ingestion"), "", "prod")
	}
	if _, err := p.acquire(context.Background()); err == nil || !strings.Contains(err.Error(), "cooldown") {
		t.Fatal("all-unavailable grade changed", err)
	}
	// A leased key may still finish successfully; preserve cancellable waiting.
	p.keys[0].busy = true
	ctx, cancel := context.WithTimeout(context.Background(), 20*time.Millisecond)
	defer cancel()
	if _, err := p.acquire(ctx); err != context.DeadlineExceeded {
		t.Fatal("lease wait/cancellation lost", err)
	}
}
