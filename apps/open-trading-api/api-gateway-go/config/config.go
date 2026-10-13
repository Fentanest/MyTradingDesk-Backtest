package config

import (
	"fmt"
	"os"
	"strings"
	"sync"

	"github.com/joho/godotenv"
)

// Config stores broker credentials and account settings loaded at startup.
type Config struct {
	KISApp3      string
	KISSec3      string
	KISApp2      string
	KISSec2      string
	MyApp        string
	MySec        string
	MyHtsId      string
	MyAcctStock  string
	MyAcctFuture string
	MyProd       string
	MyAgent      string
	MyToken      string
	ProdUrl      string
	ProdWsUrl    string

	KiwoomProdApp     string
	KiwoomProdSec     string
	KiwoomProdAccount string
	KiwoomProductCode string
	KiwoomProdURL     string
	KiwoomProdWsURL   string

	LSProdAccount         string
	LSProdAccountPassword string
	LSProdWsURL           string

	TossProdAppKey    string
	TossProdSecretKey string
	TossProdURL       string

	OrderBrokerDefault         string
	OrderAccountProfileDefault string
}

var dotenvOnce sync.Once

// LoadConfig reads KIS credentials from environment variables.
// If a local `.env` file is present, it is loaded once as a convenience for local development.
func LoadConfig() (*Config, error) {
	loadDotEnv()

	var cfg Config
	applyEnvOverrides(&cfg)
	if root := strings.TrimSpace(os.Getenv("API_GATEWAY_CREDENTIALS_DIR")); root != "" {
		required, err := parseRequiredCredentialFiles(os.Getenv("API_GATEWAY_REQUIRED_CREDENTIAL_FILES"))
		if err != nil {
			return nil, err
		}
		if err := loadCredentialFiles(&cfg, root, required); err != nil {
			return nil, err
		}
	}
	if profile := strings.ToLower(strings.TrimSpace(cfg.OrderAccountProfileDefault)); profile != "" && profile != "prod" {
		return nil, fmt.Errorf("ORDER_ACCOUNT_PROFILE_DEFAULT=%q is disabled; broker paper accounts were removed", profile)
	}
	// 모의 자격증명은 세지 않는다 — 모의 키만 있는 환경은 "설정 안 됨"이다.
	if cfg.MyApp == "" && cfg.MyAcctStock == "" &&
		cfg.KiwoomProdApp == "" &&
		cfg.LSProdAccount == "" && cfg.TossProdAppKey == "" {
		return nil, fmt.Errorf("no broker credentials/account configured via environment or owner secret files")
	}
	return &cfg, nil
}

// EndpointFor returns the (REST host, WS host).
//
// 이 프로젝트는 KIS 모의투자를 쓰지 않으므로 **항상 실전 도메인**이다.
// mode 인자는 호출부 시그니처 유지를 위해 남기되 무시한다 — 모의 도메인
// 주소(openapivts)를 여기서 지워야 잘못된 모드가 새어와도 그리로 못 간다.
func (c *Config) EndpointFor(string) (rest, ws string) {
	rest = c.ProdUrl
	ws = c.ProdWsUrl
	if rest == "" {
		rest = "https://openapi.koreainvestment.com:9443"
	}
	if ws == "" {
		ws = "ws://ops.koreainvestment.com:21000"
	}
	return
}

// CredsFor returns appkey/appsecret. 실전 자격증명만 쓴다.
func (c *Config) CredsFor(mode string) (appKey, appSec string, err error) {
	if !strings.EqualFold(strings.TrimSpace(mode), "prod") {
		return "", "", fmt.Errorf("KIS mode %q is disabled; only prod is accepted", mode)
	}
	appKey, appSec = c.MyApp, c.MySec
	if appKey == "" || appSec == "" || appKey == "앱키" {
		return "", "", fmt.Errorf("appkey/appsecret missing for mode=%s in environment variables", mode)
	}
	return
}

func (c *Config) KiwoomCredsFor(profile string) (appKey, appSec string, err error) {
	if normalizeExecutionProfile(profile) != "prod" {
		return "", "", fmt.Errorf("kiwoom profile %q is disabled; only prod is accepted", profile)
	}
	appKey, appSec = c.KiwoomProdApp, c.KiwoomProdSec
	if appKey == "" || appSec == "" {
		return "", "", fmt.Errorf("kiwoom app credentials missing for profile=%s", normalizeExecutionProfile(profile))
	}
	return
}

func (c *Config) KiwoomAccountFor(profile string) (account, productCode string, err error) {
	if normalizeExecutionProfile(profile) != "prod" {
		return "", "", fmt.Errorf("kiwoom profile %q is disabled; only prod is accepted", profile)
	}
	account = c.KiwoomProdAccount
	if account == "" {
		return "", "", fmt.Errorf("kiwoom account missing for profile=%s", normalizeExecutionProfile(profile))
	}
	productCode = c.KiwoomProductCode
	if productCode == "" {
		productCode = "01"
	}
	return
}

func (c *Config) KiwoomBaseURLFor(profile string) string {
	if normalizeExecutionProfile(profile) != "prod" {
		return ""
	}
	if strings.TrimSpace(c.KiwoomProdURL) != "" {
		return strings.TrimSpace(c.KiwoomProdURL)
	}
	return "https://api.kiwoom.com"
}

func (c *Config) LSAccountFor(profile string) (account, password string, err error) {
	if normalizeExecutionProfile(profile) == "paper" {
		return "", "", fmt.Errorf("ls securities only supports prod profile in this gateway")
	}
	account = strings.TrimSpace(c.LSProdAccount)
	password = strings.TrimSpace(c.LSProdAccountPassword)
	if account == "" {
		return "", "", fmt.Errorf("ls account missing for profile=prod")
	}
	return
}

func (c *Config) TossCredsFor(profile string) (appKey, appSec string, err error) {
	if normalizeExecutionProfile(profile) == "paper" {
		return "", "", fmt.Errorf("toss securities only supports prod profile in this gateway")
	}
	appKey, appSec = c.TossProdAppKey, c.TossProdSecretKey
	if appKey == "" || appSec == "" {
		return "", "", fmt.Errorf("toss app credentials missing for profile=prod")
	}
	return
}

func (c *Config) TossBaseURLFor(profile string) string {
	if normalizeExecutionProfile(profile) == "paper" {
		return ""
	}
	if strings.TrimSpace(c.TossProdURL) != "" {
		return strings.TrimRight(strings.TrimSpace(c.TossProdURL), "/")
	}
	return "https://openapi.tossinvest.com"
}

func (c *Config) DefaultExecutionBroker() string {
	switch strings.ToLower(strings.TrimSpace(c.OrderBrokerDefault)) {
	case "kiwoom":
		return "kiwoom"
	case "ls":
		return "ls"
	case "toss", "tossinvest":
		return "toss"
	default:
		return "kis"
	}
}

func (c *Config) DefaultExecutionProfile() string {
	return "prod"
}

// ProviderProfiles describes one order broker and which account profiles
// (prod/paper) actually have credentials configured via env.
type ProviderProfiles struct {
	Provider string   `json:"provider"`
	Label    string   `json:"label"`
	Profiles []string `json:"profiles"`
	FillKind string   `json:"fill_kind"`
}

func have(parts ...string) bool {
	for _, p := range parts {
		if strings.TrimSpace(p) == "" {
			return false
		}
	}
	return true
}

// ConfiguredProviders reports which broker/profile combinations are usable based
// on the credentials/accounts present in the environment. The watch-bot job form
// uses this to offer per-strategy account selection (only configured options).
// ConfiguredProviders 는 UI 가 계좌 선택지를 그릴 때 읽는 목록이다.
// **모의(paper) 프로필은 내보내지 않는다** — 이 프로젝트는 모의를 쓰지 않는데
// 여기서 목록에 끼워 넣으면 화면에 다시 선택지가 생긴다.
func (c *Config) ConfiguredProviders() []ProviderProfiles {
	out := make([]ProviderProfiles, 0, 4)

	kis := ProviderProfiles{Provider: "kis", Label: "한국투자증권"}
	if have(c.MyApp, c.MySec, c.MyAcctStock) {
		kis.Profiles = append(kis.Profiles, "prod")
	}
	if len(kis.Profiles) > 0 {
		out = append(out, kis)
	}

	kiwoom := ProviderProfiles{Provider: "kiwoom", Label: "키움증권"}
	if have(c.KiwoomProdApp, c.KiwoomProdSec, c.KiwoomProdAccount) {
		kiwoom.Profiles = append(kiwoom.Profiles, "prod")
	}
	if len(kiwoom.Profiles) > 0 {
		out = append(out, kiwoom)
	}

	ls := ProviderProfiles{Provider: "ls", Label: "LS증권"}
	if have(c.LSProdAccount) {
		ls.Profiles = append(ls.Profiles, "prod")
	}
	if len(ls.Profiles) > 0 {
		out = append(out, ls)
	}

	toss := ProviderProfiles{Provider: "toss", Label: "토스증권"}
	if have(c.TossProdAppKey, c.TossProdSecretKey) {
		toss.Profiles = append(toss.Profiles, "prod")
	}
	if len(toss.Profiles) > 0 {
		out = append(out, toss)
	}

	return out
}

// normalizeExecutionProfile은 비실전 입력을 빈 값으로 남겨 호출부가 거부하게 한다.
// paper/vps를 prod로 바꾸면 모의 의도의 요청이 실계좌로 향하므로 금지한다.
func normalizeExecutionProfile(profile string) string {
	if strings.EqualFold(strings.TrimSpace(profile), "prod") {
		return "prod"
	}
	return ""
}

var (
	cachedCfg  *Config
	cachedErr  error
	cachedOnce sync.Once
)

// Shared returns a process-wide cached config (loaded once).
func Shared() (*Config, error) {
	cachedOnce.Do(func() {
		cachedCfg, cachedErr = LoadConfig()
	})
	return cachedCfg, cachedErr
}

func loadDotEnv() {
	dotenvOnce.Do(func() {
		for _, path := range []string{".env", "../.env", "../../.env"} {
			_ = godotenv.Load(path)
		}
	})
}

func applyEnvOverrides(cfg *Config) {
	override := func(dst *string, keys ...string) {
		for _, key := range keys {
			if v := strings.TrimSpace(os.Getenv(key)); v != "" {
				*dst = v
				return
			}
		}
	}

	override(&cfg.MyApp, "KIS_PROD_APP_1", "KIS_PROD_APP")
	override(&cfg.KISApp2, "KIS_PROD_APP_2", "KIS_WS_APP_2")
	override(&cfg.KISApp3, "KIS_PROD_APP_3")
	override(&cfg.KISSec2, "KIS_PROD_SEC_2", "KIS_WS_SEC_2")
	override(&cfg.KISSec3, "KIS_PROD_SEC_3")
	override(&cfg.MySec, "KIS_PROD_SEC_1", "KIS_PROD_SEC")
	override(&cfg.MyHtsId, "KIS_HTS_ID")
	override(&cfg.MyAcctStock, "KIS_PROD_ACCOUNT")
	override(&cfg.MyAcctFuture, "KIS_PROD_FUTURE_ACCOUNT")
	override(&cfg.MyProd, "KIS_PRODUCT_CODE")
	override(&cfg.MyAgent, "KIS_USER_AGENT")
	override(&cfg.MyToken, "KIS_TOKEN")
	override(&cfg.ProdUrl, "KIS_PROD_URL")
	override(&cfg.ProdWsUrl, "KIS_PROD_WS_URL")

	override(&cfg.KiwoomProdApp, "KIWOOM_PROD_APP_KEY")
	override(&cfg.KiwoomProdSec, "KIWOOM_PROD_SECRET_KEY", "KIWOOM_PROD_APP_SECRET")
	override(&cfg.KiwoomProdAccount, "KIWOOM_PROD_ACCOUNT")
	override(&cfg.KiwoomProductCode, "KIWOOM_PRODUCT_CODE")
	override(&cfg.KiwoomProdURL, "KIWOOM_PROD_URL")
	override(&cfg.KiwoomProdWsURL, "KIWOOM_PROD_WS_URL")

	override(&cfg.LSProdAccount, "LS_PROD_ACCOUNT")
	override(&cfg.LSProdAccountPassword, "LS_PROD_ACCOUNT_PASSWORD")
	override(&cfg.LSProdWsURL, "LS_PROD_WS_URL")

	override(&cfg.TossProdAppKey, "TOSSINVEST_PROD_APP_KEY", "TOSSINVEST_CLIENT_ID")
	override(&cfg.TossProdSecretKey, "TOSSINVEST_PROD_SECRET_KEY", "TOSSINVEST_CLIENT_SECRET")
	override(&cfg.TossProdURL, "TOSSINVEST_PROD_URL", "TOSSINVEST_API_BASE_URL")
	override(&cfg.OrderBrokerDefault, "ORDER_BROKER_PROVIDER_DEFAULT")
	override(&cfg.OrderAccountProfileDefault, "ORDER_ACCOUNT_PROFILE_DEFAULT")
}
