package auth

import (
	"context"
	"fmt"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"strings"
	"sync"
	"sync/atomic"
	"syscall"
	"testing"
	"time"

	"github.com/koreainvestment/open-trading-api/api-gateway-go/config"
)

func TestMK4bGenerationRecoveryAndReservation(t *testing.T) {
	var calls atomic.Int32
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		n := calls.Add(1)
		fmt.Fprintf(w, `{"access_token":"token-%d","access_token_token_expired":%q}`, n, time.Now().In(kstZone).Add(2*time.Hour).Format("2006-01-02 15:04:05"))
	}))
	defer server.Close()
	dir := filepath.Join(t.TempDir(), "tokens")
	cfg := &config.Config{MyApp: "synthetic", MySec: "sec", ProdUrl: server.URL}
	m := NewManagerWithTokenCache(cfg, dir)
	ctx := WithKISOrigin(context.Background(), "ingestion")
	_, old, err := m.TokenWithGeneration(ctx, "one", "prod")
	if err != nil {
		t.Fatal(err)
	}
	if _, err := m.Token(ctx, "two", "prod"); err != nil {
		t.Fatal(err)
	}
	if err := m.CollectionTokenReady(); err != nil {
		t.Fatal("fresh token excluded during cooldown:", err)
	}
	if !m.InvalidateTokenGeneration("prod", old) || m.InvalidateTokenGeneration("prod", old) {
		t.Fatal("not one invalidation per generation")
	}
	if len(m.cache) != 0 || m.generation["prod"] <= old {
		t.Fatal("user aliases/generation not invalidated")
	}
	for _, owner := range []*Manager{m, NewManagerWithTokenCache(cfg, dir)} {
		if _, err := owner.Token(ctx, "two", "prod"); err == nil || !strings.Contains(err.Error(), "cooldown") {
			t.Fatal("reservation bypassed", err)
		}
		if err := owner.CollectionTokenReady(); err == nil || !strings.Contains(err.Error(), "cooldown") {
			t.Fatal("restart cooldown not excluded", err)
		}
	}
	if calls.Load() != 1 {
		t.Fatal("extra issuance during cooldown")
	}
	// Advance only the synthetic reservation, never wall clock or production state.
	path := filepath.Join(filepath.Dir(dir), "shared", "kis-token-issuance", appKeyFingerprint(cfg.MyApp)+".json")
	last := time.Now().Add(-2 * time.Minute).UnixMilli()
	if err := writeIssuance(path, issuanceRecord{Version: 1, Last: last, Next: last + 60000}); err != nil {
		t.Fatal(err)
	}
	if err := m.CollectionTokenReady(); err != nil {
		t.Fatal(err)
	}
	var wg sync.WaitGroup
	for i := 0; i < 12; i++ {
		wg.Add(1)
		go func(i int) {
			defer wg.Done()
			if _, _, err := m.TokenWithGeneration(ctx, fmt.Sprint(i), "prod"); err != nil {
				t.Error(err)
			}
		}(i)
	}
	wg.Wait()
	if calls.Load() != 2 {
		t.Fatal("renewal not single-flight")
	}
	if m.InvalidateTokenGeneration("prod", old) {
		t.Fatal("late invalid response evicted new generation")
	}
	if _, err := os.Stat(m.tokenCachePath("prod")); err != nil {
		t.Fatal("new disk cache evicted")
	}
	if _, err := m.Token(ctx, "one", "prod"); err != nil || calls.Load() != 2 {
		t.Fatal("new cache unavailable")
	}
}

func TestMK4bIssuanceBusyAndCorruptAdmission(t *testing.T) {
	entered, release := make(chan struct{}), make(chan struct{})
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) { close(entered); <-release; w.WriteHeader(503) }))
	defer server.Close()
	dir := filepath.Join(t.TempDir(), "tokens")
	cfg := &config.Config{MyApp: "synthetic", MySec: "sec", ProdUrl: server.URL}
	m := NewManagerWithTokenCache(cfg, dir)
	done := make(chan struct{})
	go func() {
		defer close(done)
		_, _ = m.Token(WithKISOrigin(context.Background(), "ingestion"), "", "prod")
	}()
	<-entered
	if err := m.CollectionTokenReady(); err == nil || !strings.Contains(err.Error(), "busy") {
		t.Error("local pending issuance admitted", err)
	}
	if err := NewManagerWithTokenCache(cfg, dir).CollectionTokenReady(); err == nil || !strings.Contains(err.Error(), "cooldown") {
		t.Error("shared reservation cooldown admitted", err)
	}
	close(release)
	<-done
	path := filepath.Join(filepath.Dir(dir), "shared", "kis-token-issuance", appKeyFingerprint(cfg.MyApp)+".json")
	if err := os.WriteFile(path, []byte("broken"), 0600); err != nil {
		t.Fatal(err)
	}
	if err := m.CollectionTokenReady(); err == nil || !strings.Contains(err.Error(), "invalid") {
		t.Fatal("corrupt reservation admitted", err)
	}
}

func TestMK4bCollectionReadDoesNotTakeIssuanceLock(t *testing.T) {
	dir := filepath.Join(t.TempDir(), "tokens")
	cfg := &config.Config{MyApp: "synthetic", MySec: "sec"}
	m := NewManagerWithTokenCache(cfg, dir)
	path := filepath.Join(filepath.Dir(dir), "shared", "kis-token-issuance", appKeyFingerprint(cfg.MyApp))
	last := time.Now().Add(-2 * time.Minute).UnixMilli()
	if err := os.MkdirAll(filepath.Dir(path), 0700); err != nil {
		t.Fatal(err)
	}
	if err := writeIssuance(path+".json", issuanceRecord{Version: 1, Last: last, Next: last + 60000}); err != nil {
		t.Fatal(err)
	}
	lock, err := os.OpenFile(path+".lock", os.O_CREATE|os.O_RDWR, 0600)
	if err != nil {
		t.Fatal(err)
	}
	defer lock.Close()
	if err := syscall.Flock(int(lock.Fd()), syscall.LOCK_EX|syscall.LOCK_NB); err != nil {
		t.Fatal(err)
	}
	// A core issuer may hold this lock after writing its atomic record.
	if err := m.CollectionTokenReady(); err != nil {
		t.Errorf("ready record rejected while issuer owns flock: %v", err)
	}
	if err := syscall.Flock(int(lock.Fd()), syscall.LOCK_UN); err != nil {
		t.Fatal(err)
	}

	// Admission readers must not make an actual issuer's reservation busy.
	start, stop := make(chan struct{}), make(chan struct{})
	var readers sync.WaitGroup
	for i := 0; i < 8; i++ {
		readers.Add(1)
		go func() {
			defer readers.Done()
			<-start
			for {
				select {
				case <-stop:
					return
				default:
				}
				if err := m.CollectionTokenReady(); err != nil && !strings.Contains(err.Error(), "cooldown") {
					t.Errorf("reader failed during reservation: %v", err)
					return
				}
			}
		}()
	}
	close(start)
	busy := 0
	for i := 0; i < 2000; i++ {
		if err := syscall.Flock(int(lock.Fd()), syscall.LOCK_EX|syscall.LOCK_NB); err != nil {
			busy++
			continue
		}
		if err := syscall.Flock(int(lock.Fd()), syscall.LOCK_UN); err != nil {
			t.Fatal(err)
		}
	}
	complete, err := reserveIssuance(filepath.Dir(path), appKeyFingerprint(cfg.MyApp))
	if err != nil {
		t.Errorf("issuer failed during admission reads: %v", err)
	} else if err := complete(); err != nil {
		t.Error(err)
	}
	close(stop)
	readers.Wait()
	if busy != 0 {
		t.Errorf("admission readers made the issuance lock busy %d times", busy)
	}
}

func TestMK4bLateInvalidationDuringRenewal(t *testing.T) {
	entered, release := make(chan struct{}), make(chan struct{})
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		close(entered)
		<-release
		fmt.Fprintf(w, `{"access_token":"new-token","access_token_token_expired":%q}`, time.Now().In(kstZone).Add(2*time.Hour).Format("2006-01-02 15:04:05"))
	}))
	defer server.Close()
	m := NewManagerWithTokenCache(&config.Config{MyApp: "synthetic", MySec: "sec", ProdUrl: server.URL}, filepath.Join(t.TempDir(), "tokens"))
	ctx := WithKISOrigin(context.Background(), "ingestion")
	m.cache[cacheKey{mode: "prod"}] = TokenResponse{AccessToken: "old-token", AccessTokenTokenExpired: time.Now().In(kstZone).Add(2 * time.Hour).Format("2006-01-02 15:04:05")}
	_, old, err := m.TokenWithGeneration(ctx, "old-user", "prod")
	if err != nil {
		t.Fatal(err)
	}
	// The old request is still in flight as its token crosses the refresh margin.
	m.mu.Lock()
	for key, token := range m.cache {
		token.AccessTokenTokenExpired = time.Now().In(kstZone).Add(9 * time.Minute).Format("2006-01-02 15:04:05")
		m.cache[key] = token
	}
	m.mu.Unlock()
	done := make(chan error, 1)
	go func() { _, _, err := m.TokenWithGeneration(ctx, "next-user", "prod"); done <- err }()
	<-entered
	if !m.InvalidateTokenGeneration("prod", old) {
		t.Error("old generation not evicted")
	}
	close(release)
	if err := <-done; err != nil {
		t.Fatal("in-flight replacement discarded by old error:", err)
	}
	if token, _, err := m.TokenWithGeneration(ctx, "old-user", "prod"); err != nil || token != "new-token" {
		t.Fatal("replacement unavailable", err)
	}
	if m.InvalidateTokenGeneration("prod", old) {
		t.Fatal("late error invalidated replacement")
	}
}
