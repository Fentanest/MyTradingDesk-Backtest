package handlers

import (
	"io"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"strings"
	"sync"
	"testing"

	"github.com/gofiber/fiber/v2"
)

const universeFixture = `{"schema_version":"1.0","id":"pit-kr-1","name":"KR PIT","market":"kr","kind":"static_pit","created_at":"2026-12-13T00:00:00Z","as_of":"2024-01-02","symbols":[{"code":"005930","name":"=cmd|' /C calc'!A0","exchange":"KOSPI"},{"code":"A,B","name":"Quote \"x\""}]}`

func universeApp(t *testing.T, core string) (*fiber.App, *Deps) {
	t.Helper()
	deps := &Deps{DataRoot: t.TempDir(), RustEngine: core}
	app := fiber.New()
	RegisterScreener(app.Group("/api"), deps)
	return app, deps
}

func universeDo(t *testing.T, app *fiber.App, method, path, body string) (int, string) {
	t.Helper()
	req := httptest.NewRequest(method, path, strings.NewReader(body))
	req.Header.Set("Content-Type", "application/json")
	resp, err := app.Test(req)
	if err != nil {
		t.Fatal(err)
	}
	defer resp.Body.Close()
	raw, _ := io.ReadAll(resp.Body)
	return resp.StatusCode, string(raw)
}

func TestUniverseSaveListExportDeleteRoundTrip(t *testing.T) {
	app, deps := universeApp(t, "")
	if code, _ := universeDo(t, app, http.MethodPost, "/api/universes", universeFixture); code != 200 {
		t.Fatalf("save status %d", code)
	}
	if _, err := os.Stat(filepath.Join(deps.DataRoot, "shared", "universes", "pit-kr-1.json")); err != nil {
		t.Fatal(err)
	}
	if code, body := universeDo(t, app, http.MethodGet, "/api/universes", ""); code != 200 || !strings.Contains(body, `"pit-kr-1"`) {
		t.Fatalf("list %d %s", code, body)
	}
	code, csvBody := universeDo(t, app, http.MethodGet, "/api/universes/pit-kr-1/export?format=csv", "")
	if code != 200 || !strings.HasPrefix(csvBody, "code,name,exchange\n") || !strings.Contains(csvBody, `'=cmd`) || !strings.Contains(csvBody, `"A,B","Quote ""x"""`) {
		t.Fatalf("csv %d %q", code, csvBody)
	}
	if code, body := universeDo(t, app, http.MethodGet, "/api/universes/pit-kr-1/export?format=json", ""); code != 200 || !strings.Contains(body, `"schema_version": "1.0"`) {
		t.Fatalf("json %d %s", code, body)
	}
	if code, _ := universeDo(t, app, http.MethodDelete, "/api/universes/pit-kr-1", ""); code != 200 {
		t.Fatalf("delete %d", code)
	}
	if code, _ := universeDo(t, app, http.MethodGet, "/api/universes/pit-kr-1", ""); code != 404 {
		t.Fatalf("after delete %d", code)
	}
}

func TestUniverseRejectsInvalidInputAndSymlinks(t *testing.T) {
	app, deps := universeApp(t, "")
	for name, body := range map[string]string{
		"version":      strings.Replace(universeFixture, `"1.0"`, `"2.0"`, 1),
		"market":       strings.Replace(universeFixture, `"market":"kr"`, `"market":"jp"`, 1),
		"emptysymbols": `{"schema_version":"1.0","id":"x","name":"n","market":"kr","kind":"static_pit","created_at":"t","symbols":[]}`,
		"badid":        strings.Replace(universeFixture, `"id":"pit-kr-1"`, `"id":"../evil"`, 1),
		"unknownfield": strings.Replace(universeFixture, `"name":"KR PIT"`, `"name":"KR PIT","extra":1`, 1),
	} {
		if code, _ := universeDo(t, app, http.MethodPost, "/api/universes", body); code != 400 {
			t.Errorf("%s: status %d", name, code)
		}
	}
	if code, _ := universeDo(t, app, http.MethodGet, "/api/universes/..%2Fx", ""); code == 200 {
		t.Error("traversal id accepted")
	}
	dir := filepath.Join(deps.DataRoot, "shared", "universes")
	_ = os.MkdirAll(dir, 0o755)
	outside := filepath.Join(t.TempDir(), "outside.json")
	_ = os.WriteFile(outside, []byte(universeFixture), 0o644)
	if err := os.Symlink(outside, filepath.Join(dir, "pit-kr-1.json")); err != nil {
		t.Fatal(err)
	}
	if code, _ := universeDo(t, app, http.MethodGet, "/api/universes/pit-kr-1", ""); code == 200 {
		t.Error("symlink read accepted")
	}
	if code, _ := universeDo(t, app, http.MethodPost, "/api/universes", universeFixture); code == 200 {
		t.Error("symlink overwrite accepted")
	}
	if raw, _ := os.ReadFile(outside); string(raw) != universeFixture {
		t.Error("symlink target modified")
	}
}

func TestScreenerRunProxiesToCore(t *testing.T) {
	var gotPath, gotBody string
	core := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		raw, _ := io.ReadAll(r.Body)
		gotPath, gotBody = r.URL.Path, string(raw)
		w.Header().Set("Content-Type", "application/json")
		w.WriteHeader(400)
		_, _ = io.WriteString(w, `{"status":"error","message":"PIT_UNSUPPORTED_FILTER"}`)
	}))
	defer core.Close()
	app, _ := universeApp(t, core.URL)
	code, body := universeDo(t, app, http.MethodPost, "/api/screener/run", `{"mode":"pit","market":"us","as_of":"2024-01-02","industry_code":"530"}`)
	if code != 400 || gotPath != "/api/screener/run" || !strings.Contains(gotBody, "industry_code") || !strings.Contains(body, "PIT_UNSUPPORTED_FILTER") {
		t.Fatalf("proxy %d %s path=%s", code, body, gotPath)
	}
}

func TestUniverseConcurrentSaveOfSameIDStaysValid(t *testing.T) {
	app, deps := universeApp(t, "")
	var wg sync.WaitGroup
	for i := 0; i < 12; i++ {
		wg.Add(1)
		go func() {
			defer wg.Done()
			if code, body := universeDo(t, app, http.MethodPost, "/api/universes", universeFixture); code != 200 {
				t.Errorf("save %d %s", code, body)
			}
		}()
	}
	wg.Wait()
	if code, body := universeDo(t, app, http.MethodGet, "/api/universes/pit-kr-1", ""); code != 200 || !strings.Contains(body, `"pit-kr-1"`) {
		t.Fatalf("read back %d %s", code, body)
	}
	entries, _ := os.ReadDir(filepath.Join(deps.DataRoot, "shared", "universes"))
	if len(entries) != 1 {
		t.Fatalf("leftover temp files: %v", entries)
	}
}
