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
	// 모의 자격증명은 세지 않는다 — 모의 키만 있는 환경은 "설정 안 됨"이다.
	// P1: the gateway holds KIS credentials only; Kiwoom/Toss/LS account and
	// order-default settings were WTS order-path inputs and are no longer read.
	if cfg.MyApp == "" && cfg.MyAcctStock == "" {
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
}
