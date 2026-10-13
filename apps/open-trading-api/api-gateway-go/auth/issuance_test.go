package auth

import (
	"context"
	"crypto/sha256"
	"encoding/json"
	"fmt"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"sync"
	"sync/atomic"
	"testing"
	"time"

	"github.com/koreainvestment/open-trading-api/api-gateway-go/config"
)

func TestMK4FingerprintAndReservationFailureRestart(t *testing.T) {
	if got := appKeyFingerprint("abc"); got != "ba7816bf8f01cfea414140de5dae2223" {
		t.Fatalf("fingerprint=%s", got)
	}
	var calls atomic.Int32
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) { calls.Add(1); w.WriteHeader(503) }))
	defer server.Close()
	dir := filepath.Join(t.TempDir(), "tokens")
	cfg := &config.Config{MyApp: "abc", MySec: "synthetic", ProdUrl: server.URL}
	ctx := WithKISOrigin(context.Background(), "execution")
	for i := 0; i < 3; i++ {
		m := NewManagerWithTokenCache(cfg, dir)
		if _, err := m.Token(ctx, "", "prod"); err == nil {
			t.Fatal("failure accepted")
		}
	}
	if calls.Load() != 1 {
		t.Fatalf("physical tokenP=%d want 1", calls.Load())
	}
	recordPath := filepath.Join(filepath.Dir(dir), "shared", "kis-token-issuance", appKeyFingerprint("abc")+".json")
	b, err := os.ReadFile(recordPath)
	if err != nil {
		t.Fatal(err)
	}
	var record issuanceRecord
	if json.Unmarshal(b, &record) != nil || record.Next-record.Last < 60000 {
		t.Fatal("missing durable minute")
	}
	// Boundary: expired reservation admits a new attempt, whose failure reserves anew.
	record.Last = time.Now().Add(-2 * time.Minute).UnixMilli()
	record.Next = record.Last + 60000
	if err := writeIssuance(recordPath, record); err != nil {
		t.Fatal(err)
	}
	if _, err := NewManagerWithTokenCache(cfg, dir).Token(ctx, "", "prod"); err == nil {
		t.Fatal("503 accepted")
	}
	if calls.Load() != 2 {
		t.Fatal("elapsed minute did not reopen")
	}
	if err := os.WriteFile(recordPath, []byte("broken"), 0600); err != nil {
		t.Fatal(err)
	}
	if _, err := NewManagerWithTokenCache(cfg, dir).Token(ctx, "", "prod"); err == nil || calls.Load() != 2 {
		t.Fatal("corrupt reservation failed open")
	}
}

func TestMK4KeySingleFlightAndDuplicateOwners(t *testing.T) {
	var calls atomic.Int32
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		calls.Add(1)
		time.Sleep(15 * time.Millisecond)
		fmt.Fprintf(w, `{"access_token":"synthetic-token","access_token_token_expired":%q}`, time.Now().In(kstZone).Add(2*time.Hour).Format("2006-01-02 15:04:05"))
	}))
	defer server.Close()
	cfg := &config.Config{MyApp: "prod", MySec: "sec", KISApp2: "prod", KISSec2: "alias", ProdUrl: server.URL}
	m := NewManagerWithTokenCache(cfg, filepath.Join(t.TempDir(), "tokens"))
	if len(m.CollectionManagers()) != 1 {
		t.Fatal("duplicate increases owners")
	}
	var wg sync.WaitGroup
	for i := 0; i < 20; i++ {
		wg.Add(1)
		go func() {
			defer wg.Done()
			if _, err := m.Token(WithKISOrigin(context.Background(), "ingestion"), "", "prod"); err != nil {
				t.Error(err)
			}
		}()
	}
	wg.Wait()
	if calls.Load() != 1 {
		t.Fatalf("single-flight sends=%d", calls.Load())
	}
	cfg.KISApp2 = "extra"
	cfg.KISSec2 = ""
	if len(m.CollectionManagers()) != 1 {
		t.Fatal("unpaired key admitted")
	}
	cfg.KISSec2 = "sec2"
	owners := m.CollectionManagers()
	if len(owners) != 2 {
		t.Fatal("missing owner")
	}
	if _, err := owners[1].Token(WithKISOrigin(context.Background(), "ingestion"), "", "prod"); err != nil {
		t.Fatal(err)
	}
	owners = m.CollectionManagers() // recreates the extra owner: restore fingerprint cache.
	if _, err := owners[1].Token(WithKISOrigin(context.Background(), "ingestion"), "", "prod"); err != nil {
		t.Fatal(err)
	}
	if calls.Load() != 2 {
		t.Fatal("additional key cache not restored")
	}
}

func TestMK4LegacyCacheMigration(t *testing.T) {
	dir := t.TempDir()
	key := "legacy-synthetic"
	token := TokenResponse{AccessToken: "legacy-token", AccessTokenTokenExpired: time.Now().In(kstZone).Add(2 * time.Hour).Format("2006-01-02 15:04:05")}
	b, _ := json.Marshal(diskTokenCache{Version: 1, AppKeyFingerprint: fmt.Sprintf("%x", sha256.Sum256([]byte(key))), Token: token})
	old := filepath.Join(dir, "api-gateway-prod.json")
	if err := os.WriteFile(old, b, 0600); err != nil {
		t.Fatal(err)
	}
	m := NewManagerWithTokenCache(&config.Config{MyApp: key, MySec: "synthetic"}, dir)
	if _, err := os.Stat(m.tokenCachePath("prod")); err != nil {
		t.Fatal(err)
	}
	if _, err := os.Stat(old); !os.IsNotExist(err) {
		t.Fatal("legacy cache can resurrect invalidated token")
	}
	m.Invalidate("", "prod")
	if _, err := os.Stat(m.tokenCachePath("prod")); !os.IsNotExist(err) {
		t.Fatal("invalidation failed")
	}
}

func TestMK4GatewayReservationRestart(t *testing.T) {
	for _, status := range []int{200, 503} {
		t.Run(fmt.Sprint(status), func(t *testing.T) {
			var calls atomic.Int32
			server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
				var body map[string]string
				if json.NewDecoder(r.Body).Decode(&body) != nil || body["appkey"] != "mk4-shared" || body["appsecret"] != "synthetic" || r.URL.Path != "/oauth2/tokenP" {
					t.Error("wrong physical credentials/endpoint")
				}
				calls.Add(1)
				time.Sleep(100 * time.Millisecond)
				w.WriteHeader(status)
				fmt.Fprintf(w, `{"access_token":"mock","expires_in":7200,"access_token_token_expired":%q}`, time.Now().In(kstZone).Add(2*time.Hour).Format("2006-01-02 15:04:05"))
			}))
			defer server.Close()
			root := t.TempDir()
			cfg := &config.Config{MyApp: "mk4-shared", MySec: "synthetic", ProdUrl: server.URL}
			m := NewManagerWithTokenCache(cfg, filepath.Join(root, "gateway-tokens"))
			_, _ = m.Token(WithKISOrigin(context.Background(), "execution"), "", "prod")
			if calls.Load() != 1 {
				t.Fatalf("gateway physical tokenP=%d want 1", calls.Load())
			}
			// A fresh gateway cannot bypass a failed reservation.
			_, _ = NewManagerWithTokenCache(cfg, filepath.Join(root, "gateway-restarted")).Token(WithKISOrigin(context.Background(), "execution"), "", "prod")
			if calls.Load() != 1 {
				t.Fatal("restart bypassed shared reservation")
			}
		})
	}
}

func TestThreeCollectionManagersKeepNumberedOwnersAndDeduplicateAliases(t *testing.T) {
	cfg := &config.Config{MyApp: "one", MySec: "s1", KISApp2: "two", KISSec2: "s2", KISApp3: "three", KISSec3: "s3"}
	m := newManager(cfg, t.TempDir())
	owners := m.CollectionManagers()
	if len(owners) != 3 || owners[2].cfg.MyApp != "three" || owners[2].credentialLabel != "kis:collection:3" {
		t.Fatal("third collection key not wired")
	}
	cfg.KISApp3 = "two"
	if len(m.CollectionManagers()) != 2 {
		t.Fatal("alias received a separate budget")
	}
}
