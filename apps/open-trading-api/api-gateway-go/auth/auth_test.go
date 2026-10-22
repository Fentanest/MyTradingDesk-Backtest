package auth

import (
	"context"
	"net/http"
	"net/http/httptest"
	"os"
	"strings"
	"testing"
	"time"

	"github.com/koreainvestment/open-trading-api/api-gateway-go/config"
)

func TestKISOriginVocabularyIncludesAutomaticReadOrigins(t *testing.T) {
	t.Parallel()

	for input, want := range map[string]string{
		" INGESTION ": "ingestion",
		"market_data": "market_data",
		"calendar":    "calendar",
		"unknown":     "unclassified",
		// P1-F1: the WTS order/account origins no longer exist.
		"execution":      "unclassified",
		"portfolio_read": "unclassified",
	} {
		if got := KISOrigin(WithKISOrigin(context.Background(), input)); got != want {
			t.Fatalf("KISOrigin(%q) = %q, want %q", input, got, want)
		}
	}
}

func TestRuntimeTokenCacheSurvivesManagerRestart(t *testing.T) {
	expiresAt := time.Now().In(kstZone).Add(2 * time.Hour).Format("2006-01-02 15:04:05")
	tokenRequests := 0
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		tokenRequests++
		w.Header().Set("Content-Type", "application/json")
		_, _ = w.Write([]byte(`{"access_token":"TOK-PERSISTED","access_token_token_expired":"` + expiresAt + `"}`))
	}))
	defer server.Close()

	cfg := &config.Config{MyApp: "prod-app", MySec: "prod-secret", ProdUrl: server.URL}
	cacheDir := t.TempDir()
	first := NewManagerWithTokenCache(cfg, cacheDir)
	ctx := WithKISOrigin(context.Background(), "manual")
	if token, err := first.Token(ctx, "alice", "prod"); err != nil || token != "TOK-PERSISTED" {
		t.Fatalf("first token = %q, err=%v", token, err)
	}

	cachePath := first.tokenCachePath("prod")
	info, err := os.Stat(cachePath)
	if err != nil {
		t.Fatalf("stat token cache: %v", err)
	}
	if info.Mode().Perm() != 0o600 {
		t.Fatalf("token cache mode = %o", info.Mode().Perm())
	}
	raw, err := os.ReadFile(cachePath)
	if err != nil {
		t.Fatalf("read token cache: %v", err)
	}
	if strings.Contains(string(raw), "prod-secret") || strings.Contains(string(raw), "prod-app") {
		t.Fatal("runtime token cache must not persist KIS credentials")
	}

	second := NewManagerWithTokenCache(cfg, cacheDir)
	if token, err := second.Token(ctx, "bob", "prod"); err != nil || token != "TOK-PERSISTED" {
		t.Fatalf("restored token = %q, err=%v", token, err)
	}
	if tokenRequests != 1 {
		t.Fatalf("tokenP requests = %d, want 1", tokenRequests)
	}
	if ok, _ := second.Status("bob", "prod"); !ok {
		t.Fatal("explicit Token call with restored cache must authenticate the user session")
	}

	second.Invalidate("", "prod")
	if _, err := os.Stat(cachePath); !os.IsNotExist(err) {
		t.Fatalf("shared invalidation must remove disk cache, err=%v", err)
	}
}

func TestTokenMarksSessionAuthenticated(t *testing.T) {
	t.Parallel()

	// KIS 가 주는 형식 그대로 만든다 — **KST 벽시계, 오프셋 없음**(tokenStillFresh 주석).
	// 종전에는 `time.Now().Add(…).Format(…)` 이라 **머신 로컬 벽시계**로 찍혔고, 그래서
	// 컨테이너가 UTC 일 때만 프로덕션 파서와 우연히 일치했다. TZ=America/New_York 에서
	// 이 테스트가 깨진 것이 auth.go 의 진짜 결함을 드러냈다.
	expiresAt := time.Now().In(kstZone).Add(2 * time.Hour).Format("2006-01-02 15:04:05")
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if r.URL.Path != "/oauth2/tokenP" {
			t.Fatalf("unexpected path: %s", r.URL.Path)
		}
		w.Header().Set("Content-Type", "application/json")
		_, _ = w.Write([]byte(`{"access_token":"TOK","access_token_token_expired":"` + expiresAt + `"}`))
	}))
	defer server.Close()

	cfg := &config.Config{
		MyApp:   "prod-app",
		MySec:   "prod-sec",
		ProdUrl: server.URL,
	}
	manager := NewManager(cfg)

	token, err := manager.Token(WithKISOrigin(context.Background(), "manual"), "alice", "prod")
	if err != nil {
		t.Fatalf("Token returned error: %v", err)
	}
	if token != "TOK" {
		t.Fatalf("unexpected token: %s", token)
	}

	ok, gotExpiry := manager.Status("alice", "prod")
	if !ok {
		t.Fatal("expected Status to report authenticated session")
	}
	if gotExpiry != expiresAt {
		t.Fatalf("unexpected expiry: %s", gotExpiry)
	}
	if mode := manager.ActiveMode("alice", "prod"); mode != "prod" {
		t.Fatalf("expected active mode to be prod, got %s", mode)
	}
}

// 실전 토큰은 논리 사용자 사이에 공유되지만 비실전 mode 입력은 별도로 거부한다.
func TestStatusUsesSharedModeTokenForDifferentLogicalUser(t *testing.T) {
	t.Parallel()

	manager := NewManager(&config.Config{})
	shared := TokenResponse{
		AccessToken:             "shared-token",
		AccessTokenTokenExpired: time.Now().In(kstZone).Add(30 * time.Minute).Format("2006-01-02 15:04:05"),
	}
	manager.cache[cacheKey{user: "", mode: "prod"}] = shared
	manager.SetActiveMode("alice", "prod")

	ok, gotExpiry := manager.Status("alice", "prod")
	if !ok {
		t.Fatal("expected shared token to authenticate alice")
	}
	if gotExpiry != shared.AccessTokenTokenExpired {
		t.Fatalf("unexpected expiry: got %s want %s", gotExpiry, shared.AccessTokenTokenExpired)
	}

	token, err := manager.Token(WithKISOrigin(context.Background(), "manual"), "alice", "prod")
	if err != nil {
		t.Fatalf("Token returned error: %v", err)
	}
	if token != shared.AccessToken {
		t.Fatalf("unexpected token: got %s want %s", token, shared.AccessToken)
	}
}

// 모의 입력은 실전으로 변환하지 않고 거부한다.
func TestNormalizeModeIsFailClosed(t *testing.T) {
	t.Parallel()
	if got, ok := normalizeMode(" PROD "); !ok || got != "prod" {
		t.Fatalf("normalizeMode(prod) = (%q, %v)", got, ok)
	}
	for _, in := range []string{"vps", "paper", "VPS", " vps ", "모의", ""} {
		if got, ok := normalizeMode(in); ok || got != "" {
			t.Fatalf("normalizeMode(%q) = (%q, %v), want rejection", in, got, ok)
		}
	}
}

func TestTokenRejectsPaperBeforeNetwork(t *testing.T) {
	t.Parallel()
	requests := 0
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, _ *http.Request) {
		requests++
		w.WriteHeader(http.StatusInternalServerError)
	}))
	defer server.Close()
	manager := NewManager(&config.Config{MyApp: "app", MySec: "sec", ProdUrl: server.URL})
	_, err := manager.Token(WithKISOrigin(context.Background(), "manual"), "alice", "vps")
	if err == nil || !strings.Contains(err.Error(), "only prod") {
		t.Fatalf("paper token error = %v", err)
	}
	if requests != 0 {
		t.Fatalf("paper request reached network: %d", requests)
	}
}

func TestTokenPOutboundObserverReceivesCallerOrigin(t *testing.T) {
	t.Parallel()
	expiresAt := time.Now().In(kstZone).Add(2 * time.Hour).Format("2006-01-02 15:04:05")
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, _ *http.Request) {
		w.Header().Set("Content-Type", "application/json")
		_, _ = w.Write([]byte(`{"access_token":"TOK","access_token_token_expired":"` + expiresAt + `"}`))
	}))
	defer server.Close()

	manager := NewManager(&config.Config{MyApp: "app", MySec: "secret", ProdUrl: server.URL})
	observed := make(chan OutboundObservation, 1)
	manager.SetOutboundObserver(func(observation OutboundObservation) { observed <- observation })
	ctx := WithKISOrigin(context.Background(), "manual")
	if _, err := manager.Token(ctx, "alice", "prod"); err != nil {
		t.Fatal(err)
	}
	observation := <-observed
	if observation.Origin != "manual" || observation.Path != "/oauth2/tokenP" || observation.StatusCode != http.StatusOK {
		t.Fatalf("unexpected tokenP observation: %+v", observation)
	}
}

func TestTokenRejectsUnclassifiedOriginBeforeCacheOrNetwork(t *testing.T) {
	t.Parallel()
	requests := 0
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, _ *http.Request) {
		requests++
		w.WriteHeader(http.StatusInternalServerError)
	}))
	defer server.Close()

	manager := NewManager(&config.Config{MyApp: "app", MySec: "secret", ProdUrl: server.URL})
	manager.cache[cacheKey{user: "", mode: "prod"}] = TokenResponse{
		AccessToken:             "must-not-escape",
		AccessTokenTokenExpired: time.Now().In(kstZone).Add(time.Hour).Format("2006-01-02 15:04:05"),
	}
	if _, err := manager.Token(context.Background(), "alice", "prod"); err == nil || !strings.Contains(err.Error(), "origin \"unclassified\" is denied") {
		t.Fatalf("unclassified Token error = %v", err)
	}
	if requests != 0 {
		t.Fatalf("unclassified Token made %d network requests", requests)
	}
}

func TestTokenAllowsClientValidatedMarketDataOrigin(t *testing.T) {
	t.Parallel()
	expiresAt := time.Now().In(kstZone).Add(2 * time.Hour).Format("2006-01-02 15:04:05")
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, _ *http.Request) {
		w.Header().Set("Content-Type", "application/json")
		_, _ = w.Write([]byte(`{"access_token":"TOK-MARKET","access_token_token_expired":"` + expiresAt + `"}`))
	}))
	defer server.Close()

	manager := NewManager(&config.Config{MyApp: "app", MySec: "secret", ProdUrl: server.URL})
	token, err := manager.Token(WithKISOrigin(context.Background(), "market_data"), "default", "prod")
	if err != nil || token != "TOK-MARKET" {
		t.Fatalf("market_data token = %q, err = %v", token, err)
	}
}
