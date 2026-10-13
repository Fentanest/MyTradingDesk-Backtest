package config

import (
	"strings"
	"testing"
)

func TestConfiguredProvidersReflectsEnvCreds(t *testing.T) {
	// 4사 모두 실전 프로필만 노출된다 — 모의(paper)는 프로젝트에서 제거됐다.
	c := &Config{
		MyApp: "a", MySec: "b", MyAcctStock: "111-01",
		KiwoomProdApp: "x", KiwoomProdSec: "y", KiwoomProdAccount: "222-01",
		LSProdAccount:  "333-01",
		TossProdAppKey: "toss-app", TossProdSecretKey: "toss-sec",
	}
	got := c.ConfiguredProviders()
	if len(got) != 4 {
		t.Fatalf("expected 4 providers, got %d: %+v", len(got), got)
	}
	byName := map[string][]string{}
	for _, p := range got {
		byName[p.Provider] = p.Profiles
	}
	if len(byName["kis"]) != 1 || byName["kis"][0] != "prod" {
		t.Fatalf("kis should be prod-only: %+v", byName["kis"])
	}
	if len(byName["kiwoom"]) != 1 || byName["kiwoom"][0] != "prod" {
		t.Fatalf("kiwoom should be prod-only: %+v", byName["kiwoom"])
	}
	if len(byName["ls"]) != 1 || byName["ls"][0] != "prod" {
		t.Fatalf("ls should be prod-only: %+v", byName["ls"])
	}
	if len(byName["toss"]) != 1 || byName["toss"][0] != "prod" {
		t.Fatalf("toss should be prod-only: %+v", byName["toss"])
	}
}

func TestConfiguredProvidersOmitsUnconfigured(t *testing.T) {
	// Partial creds (missing account) must not list the profile.
	c := &Config{MyApp: "a", MySec: "b" /* no MyAcctStock */}
	if len(c.ConfiguredProviders()) != 0 {
		t.Fatalf("incomplete creds should yield no providers: %+v", c.ConfiguredProviders())
	}
}

func TestDefaultExecutionBrokerRecognizesAdditionalProviders(t *testing.T) {
	for _, tc := range []struct {
		raw  string
		want string
	}{
		{raw: "kiwoom", want: "kiwoom"},
		{raw: "ls", want: "ls"},
		{raw: "toss", want: "toss"},
		{raw: "tossinvest", want: "toss"},
		{raw: "", want: "kis"},
	} {
		t.Run(tc.raw, func(t *testing.T) {
			c := &Config{OrderBrokerDefault: tc.raw}
			if got := c.DefaultExecutionBroker(); got != tc.want {
				t.Fatalf("DefaultExecutionBroker()=%q want %q", got, tc.want)
			}
		})
	}
}

// 모의 프로필은 어떤 경로로도 목록에 오르지 않는다.
// 여기가 뚫리면 화면에 다시 "모의" 선택지가 생긴다.
func TestConfiguredProvidersNeverExposesPaper(t *testing.T) {
	c := &Config{
		MyApp: "a", MySec: "b", MyAcctStock: "111-01",
		KiwoomProdApp: "x", KiwoomProdSec: "y", KiwoomProdAccount: "222-01",
		LSProdAccount:  "333-01",
		TossProdAppKey: "toss-app", TossProdSecretKey: "toss-sec",
	}
	for _, p := range c.ConfiguredProviders() {
		for _, profile := range p.Profiles {
			if profile != "prod" {
				t.Fatalf("%s 에 실전 아닌 프로필이 노출됐다: %q", p.Provider, profile)
			}
		}
	}
}

// 비실전 입력을 prod로 변환하지 않는다. 호출부는 빈 값을 명시적으로 거부한다.
func TestNormalizeExecutionProfileIsFailClosed(t *testing.T) {
	if got := normalizeExecutionProfile(" PROD "); got != "prod" {
		t.Fatalf("normalizeExecutionProfile(prod) = %q", got)
	}
	for _, in := range []string{"paper", "vps", "PAPER", " Vps ", "모의", ""} {
		if got := normalizeExecutionProfile(in); got != "" {
			t.Fatalf("normalizeExecutionProfile(%q) = %q, want empty rejection", in, got)
		}
	}
}

func TestBrokerCredentialSelectorsRejectPaper(t *testing.T) {
	c := &Config{
		MyApp: "app", MySec: "sec",
		KiwoomProdApp: "app", KiwoomProdSec: "sec", KiwoomProdAccount: "12345678",
	}
	if _, _, err := c.CredsFor("vps"); err == nil {
		t.Fatal("KIS vps credentials must be rejected")
	}
	if _, _, err := c.KiwoomCredsFor("paper"); err == nil {
		t.Fatal("Kiwoom paper credentials must be rejected")
	}
	if _, _, err := c.KiwoomAccountFor("paper"); err == nil {
		t.Fatal("Kiwoom paper account must be rejected")
	}
	if got := c.KiwoomBaseURLFor("paper"); got != "" {
		t.Fatalf("Kiwoom paper URL = %q, want empty", got)
	}
}

func TestLoadConfigRejectsPaperDefaultProfile(t *testing.T) {
	t.Setenv("ORDER_ACCOUNT_PROFILE_DEFAULT", "paper")
	_, err := LoadConfig()
	if err == nil || !strings.Contains(err.Error(), "paper accounts were removed") {
		t.Fatalf("paper default profile error = %v", err)
	}
}
