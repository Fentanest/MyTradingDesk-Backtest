package config

import (
	"os"
	"path/filepath"
	"strings"
	"testing"
)

func writeCredentialForTest(t *testing.T, root, name, value string, mode os.FileMode) string {
	t.Helper()
	path := filepath.Join(root, name)
	if err := os.WriteFile(path, []byte(value), mode); err != nil {
		t.Fatal(err)
	}
	return path
}

func TestCredentialFilesLoadOnlyExactOwnerFiles(t *testing.T) {
	root := t.TempDir()
	writeCredentialForTest(t, root, "kis-prod-app-1", "app\n", 0o600)
	writeCredentialForTest(t, root, "kis-prod-sec-1", "sec\n", 0o600)
	cfg := &Config{}
	if err := loadCredentialFiles(cfg, root, []string{"kis-prod-app-1", "kis-prod-sec-1"}); err != nil {
		t.Fatal(err)
	}
	if cfg.MyApp != "app" || cfg.MySec != "sec" {
		t.Fatalf("secret files not loaded into config: %+v", cfg)
	}
}

func TestCredentialFilesRejectSymlink(t *testing.T) {
	root := t.TempDir()
	target := filepath.Join(t.TempDir(), "target")
	writeCredentialForTest(t, filepath.Dir(target), filepath.Base(target), "secret", 0o600)
	if err := os.Symlink(target, filepath.Join(root, "kis-prod-app-1")); err != nil {
		t.Fatal(err)
	}
	if err := loadCredentialFiles(&Config{}, root, nil); err == nil || !strings.Contains(err.Error(), "safely") {
		t.Fatalf("symlink error = %v", err)
	}
}

func TestCredentialFilesRejectLoosePermissions(t *testing.T) {
	root := t.TempDir()
	writeCredentialForTest(t, root, "kis-prod-app-1", "secret", 0o644)
	if err := loadCredentialFiles(&Config{}, root, nil); err == nil || !strings.Contains(err.Error(), "0600") {
		t.Fatalf("permission error = %v", err)
	}
}

func TestCredentialFilesRejectMissingRequiredFile(t *testing.T) {
	root := t.TempDir()
	if err := loadCredentialFiles(&Config{}, root, []string{"kis-prod-app-1"}); err == nil || !strings.Contains(err.Error(), "missing") {
		t.Fatalf("missing-file error = %v", err)
	}
}

func TestCredentialFilesRejectUnknownFilename(t *testing.T) {
	root := t.TempDir()
	writeCredentialForTest(t, root, "surprise", "secret", 0o600)
	if err := loadCredentialFiles(&Config{}, root, nil); err == nil || !strings.Contains(err.Error(), "unallowlisted") {
		t.Fatalf("allowlist error = %v", err)
	}
}

func TestMK4AdditionalKISOwnerFiles(t *testing.T) {
	dir := t.TempDir()
	for name, value := range map[string]string{"kis-prod-app-1": "prod", "kis-prod-sec-1": "sec", "kis-prod-app-2": "extra", "kis-prod-sec-2": "extra-sec", "kis-prod-app-3": "third", "kis-prod-sec-3": "third-sec"} {
		if err := os.WriteFile(filepath.Join(dir, name), []byte(value), 0600); err != nil {
			t.Fatal(err)
		}
	}
	var cfg Config
	if err := loadCredentialFiles(&cfg, dir, nil); err != nil {
		t.Fatal(err)
	}
	if cfg.KISApp2 != "extra" || cfg.KISSec2 != "extra-sec" || cfg.KISApp3 != "third" || cfg.KISSec3 != "third-sec" {
		t.Fatal("additional owner pair not injected")
	}
	key, sec, err := cfg.CredsFor("prod")
	if err != nil || key != "prod" || sec != "sec" {
		t.Fatal("additional key changed execution credentials")
	}
}

func TestLoadConfigRejectsAccountOnlyEnvironment(t *testing.T) {
	for _, key := range []string{"KIS_PROD_APP_1", "KIS_PROD_APP", "API_GATEWAY_CREDENTIALS_DIR"} {
		t.Setenv(key, "")
	}
	t.Setenv("KIS_PROD_ACCOUNT", "00000000")
	if _, err := LoadConfig(); err == nil {
		t.Fatal("LoadConfig must fail when only KIS_PROD_ACCOUNT is set")
	}
}
