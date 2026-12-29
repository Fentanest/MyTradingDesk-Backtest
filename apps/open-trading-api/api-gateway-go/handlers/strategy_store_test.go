package handlers

import (
	"bytes"
	"encoding/json"
	"io"
	"mime/multipart"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"strings"
	"sync"
	"testing"

	"github.com/gofiber/fiber/v2"
)

func storageFixture(t *testing.T) (*fiber.App, *Deps) {
	t.Helper()
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		w.Header().Set("Content-Type", "application/json")
		if r.URL.Path == "/api/strategy/build" {
			json.NewEncoder(w).Encode(map[string]any{"status": "success", "strategy_id": "saved", "yaml": storageYAML("saved", "generated")})
			return
		}
		if r.URL.Path != "/api/strategy/check" {
			t.Errorf("unexpected RPC %s", r.URL.Path)
		}
		var body map[string]any
		json.NewDecoder(r.Body).Decode(&body)
		if strings.Contains(body["yaml"].(string), "reject-document") {
			io.WriteString(w, `{"document":{"valid":false,"first_error":{"code":"DOCUMENT_SCHEMA_INVALID","path":"strategy","message":"invalid"}}}`)
			return
		}
		io.WriteString(w, `{"document":{"valid":true}}`)
	}))
	t.Cleanup(server.Close)
	d := &Deps{DataRoot: t.TempDir(), RustEngine: server.URL}
	app := fiber.New()
	RegisterStrategies(app.Group("/api/strategies"), d)
	RegisterFiles(app.Group("/api/files"), d)
	return app, d
}
func storageYAML(id, name string) string {
	return "version: '1.2'\nmetadata: {name: " + name + ", custom_note: preserved}\nstrategy: {id: " + id + ", entry: {logic: AND, conditions: []}}\nui: {canvas: {zoom: 2}}\n"
}
func storageRequest(t *testing.T, app *fiber.App, method, path string, body any) (int, map[string]any) {
	t.Helper()
	raw, _ := json.Marshal(body)
	req := httptest.NewRequest(method, path, bytes.NewReader(raw))
	req.Header.Set("Content-Type", "application/json")
	resp, err := app.Test(req)
	if err != nil {
		t.Fatal(err)
	}
	defer resp.Body.Close()
	var result map[string]any
	json.NewDecoder(resp.Body).Decode(&result)
	return resp.StatusCode, result
}
func TestStrategyStorageCreateReadCASAndConcurrentConflict(t *testing.T) {
	app, d := storageFixture(t)
	source := storageYAML("saved", "original")
	status, result := storageRequest(t, app, "PUT", "/api/strategies/saved/yaml", strategySaveRequest{YAMLContent: source})
	if status != 200 {
		t.Fatalf("%d %+v", status, result)
	}
	status, result = storageRequest(t, app, "GET", "/api/strategies/saved/yaml", nil)
	data := result["data"].(map[string]any)
	if status != 200 || data["yaml"] != source || data["source_sha256"] != strategySHA(source) || data["readonly"] != false {
		t.Fatalf("readback %+v", result)
	}
	status, _ = storageRequest(t, app, "PUT", "/api/strategies/saved/yaml", strategySaveRequest{YAMLContent: source})
	if status != 409 {
		t.Fatalf("create overwrite %d", status)
	}
	expected := strategySHA(source)
	var wg sync.WaitGroup
	statuses := make(chan int, 2)
	for _, name := range []string{"first", "second"} {
		wg.Add(1)
		go func(name string) {
			defer wg.Done()
			s, _ := storageRequest(t, app, "PUT", "/api/strategies/saved/yaml", strategySaveRequest{YAMLContent: storageYAML("saved", name), ExpectedSHA256: &expected})
			statuses <- s
		}(name)
	}
	wg.Wait()
	close(statuses)
	counts := map[int]int{}
	for s := range statuses {
		counts[s]++
	}
	if counts[200] != 1 || counts[409] != 1 {
		t.Fatalf("CAS race %+v", counts)
	}
	raw, err := os.ReadFile(filepath.Join(strategiesDir(d), "saved.kis.yaml"))
	if err != nil || (string(raw) != storageYAML("saved", "first") && string(raw) != storageYAML("saved", "second")) {
		t.Fatalf("artifact %s %v", raw, err)
	}
}
func TestStrategyStorageProtectsIDTemplateAndPhysicalPath(t *testing.T) {
	app, d := storageFixture(t)
	for _, id := range []string{"..", "bad:name", "/escape"} {
		_, err := saveStrategy(d, id, storageYAML(id, "name"), nil)
		if err == nil {
			t.Fatalf("unsafe id %q", id)
		}
	}
	status, _ := storageRequest(t, app, "PUT", "/api/strategies/other/yaml", strategySaveRequest{YAMLContent: storageYAML("saved", "name")})
	if status != 400 {
		t.Fatalf("id mismatch %d", status)
	}
	templates := filepath.Join(d.DataRoot, "backtester", "templates")
	os.MkdirAll(templates, 0755)
	original := storageYAML("reserved", "template")
	os.WriteFile(filepath.Join(templates, "fixture.kis.yaml"), []byte(original), 0644)
	status, result := storageRequest(t, app, "GET", "/api/strategies/reserved/yaml", nil)
	if status != 200 || result["data"].(map[string]any)["readonly"] != true {
		t.Fatalf("template read %+v", result)
	}
	status, _ = storageRequest(t, app, "PUT", "/api/strategies/reserved/yaml", strategySaveRequest{YAMLContent: original})
	if status != 403 {
		t.Fatalf("template shadow %d", status)
	}
	outside := t.TempDir()
	os.MkdirAll(filepath.Join(d.DataRoot, "shared"), 0755)
	if err := os.Remove(strategiesDir(d)); err != nil && !os.IsNotExist(err) {
		t.Fatal(err)
	}
	if err := os.Symlink(outside, strategiesDir(d)); err != nil {
		t.Fatal(err)
	}
	_, err := saveStrategy(d, "saved", storageYAML("saved", "name"), nil)
	if err == nil {
		t.Fatal("linked directory accepted")
	}
	entries, _ := os.ReadDir(outside)
	if len(entries) != 0 {
		t.Fatal("escaped DataRoot")
	}
}
func TestStrategyStorageRejectsInvalidAndPreservesOriginalOnIOFailure(t *testing.T) {
	_, d := storageFixture(t)
	source := storageYAML("saved", "original")
	saved, err := saveStrategy(d, "saved", source, nil)
	if err != nil {
		t.Fatal(err)
	}
	expected := saved.hash
	_, err = saveStrategy(d, "saved", storageYAML("saved", "reject-document"), &expected)
	if err == nil {
		t.Fatal("invalid document written")
	}
	dir := strategiesDir(d)
	if err = os.Chmod(dir, 0555); err != nil {
		t.Fatal(err)
	}
	defer os.Chmod(dir, 0755)
	_, err = saveStrategy(d, "saved", storageYAML("saved", "replacement"), &expected)
	if err == nil {
		t.Fatal("disk failure hidden")
	}
	raw, err := os.ReadFile(saved.path)
	if err != nil || string(raw) != source {
		t.Fatalf("original lost %q %v", raw, err)
	}
	entries, _ := os.ReadDir(dir)
	if len(entries) != 1 {
		t.Fatalf("temporary artifact leaked %+v", entries)
	}
	d.RustEngine = ""
	_, err = saveStrategy(d, "saved", source, &expected)
	if err == nil {
		t.Fatal("checker unavailable accepted")
	}
}
func TestStrategyStorageImportAndBuildCannotBypassConflict(t *testing.T) {
	app, d := storageFixture(t)
	source := storageYAML("saved", "original")
	saved, err := saveStrategy(d, "saved", source, nil)
	if err != nil {
		t.Fatal(err)
	}
	status, _ := storageRequest(t, app, "POST", "/api/strategies/build", map[string]any{"name": "generated"})
	if status != 409 {
		t.Fatalf("build replaced existing id: %d", status)
	}
	importRequest := func(replace bool, hash string) int {
		body := new(bytes.Buffer)
		form := multipart.NewWriter(body)
		file, _ := form.CreateFormFile("file", "../../saved.yaml")
		file.Write([]byte(storageYAML("saved", "imported")))
		if replace {
			form.WriteField("replace_existing", "true")
			form.WriteField("expected_sha256", hash)
		}
		form.Close()
		req := httptest.NewRequest("POST", "/api/files/import", body)
		req.Header.Set("Content-Type", form.FormDataContentType())
		resp, err := app.Test(req)
		if err != nil {
			t.Fatal(err)
		}
		resp.Body.Close()
		return resp.StatusCode
	}
	if status = importRequest(false, ""); status != 409 {
		t.Fatalf("import replaced existing id %d", status)
	}
	raw, _ := os.ReadFile(saved.path)
	if string(raw) != source {
		t.Fatal("conflict changed original")
	}
	if status = importRequest(true, saved.hash); status != 200 {
		t.Fatalf("explicit import %d", status)
	}
	current, _ := os.ReadFile(saved.path)
	status, _ = storageRequest(t, app, "POST", "/api/strategies/build", map[string]any{"replace_existing": true, "expected_sha256": strategySHA(string(current))})
	if status != 200 {
		t.Fatalf("explicit build %d", status)
	}
}

func TestStrategyStorageDeleteSnapshotsAndProtectsTemplates(t *testing.T) {
	app, d := storageFixture(t)
	source := storageYAML("delme", "to-delete")
	saved, err := saveStrategy(d, "delme", source, nil)
	if err != nil {
		t.Fatal(err)
	}
	// Missing strategy -> 404
	if status, _ := storageRequest(t, app, "DELETE", "/api/strategies/missing/yaml", nil); status != 404 {
		t.Fatalf("missing delete %d", status)
	}
	// Mismatched hash -> 409 and file preserved
	wrong := strings.Repeat("0", 64)
	if status, _ := storageRequest(t, app, "DELETE", "/api/strategies/delme/yaml", map[string]any{"expected_sha256": wrong}); status != 409 {
		t.Fatalf("conflict delete %d", status)
	}
	if _, err := os.Stat(saved.path); err != nil {
		t.Fatalf("file removed on conflict: %v", err)
	}
	// Invalid hash format -> 400
	if status, _ := storageRequest(t, app, "DELETE", "/api/strategies/delme/yaml", map[string]any{"expected_sha256": "bad"}); status != 400 {
		t.Fatalf("invalid hash %d", status)
	}
	// Valid CAS delete -> 200, file removed, history snapshot saved, absent from list
	status, result := storageRequest(t, app, "DELETE", "/api/strategies/delme/yaml", map[string]any{"expected_sha256": saved.hash})
	if status != 200 || result["success"] != true {
		t.Fatalf("delete %d %+v", status, result)
	}
	if _, err := os.Stat(saved.path); !os.IsNotExist(err) {
		t.Fatalf("file still present: %v", err)
	}
	versions, err := listStrategyVersions(d, "delme")
	if err != nil || len(versions) != 1 {
		t.Fatalf("expected pre-delete snapshot, got %d %v", len(versions), err)
	}
	_, listResult := storageRequest(t, app, "GET", "/api/strategies", nil)
	if items, _ := listResult["strategies"].([]any); len(items) != 0 {
		t.Fatalf("deleted strategy still listed: %+v", items)
	}
	// Restore deleted strategy from pre-delete snapshot with expected_sha256: null
	if status, res := storageRequest(t, app, "POST", "/api/strategies/delme/versions/"+versions[0].VersionID+"/restore", map[string]any{"expected_sha256": nil}); status != 200 || res["success"] != true {
		t.Fatalf("restore deleted strategy %d %+v", status, res)
	}
	if raw, err := os.ReadFile(saved.path); err != nil || string(raw) != source {
		t.Fatalf("restored content mismatch: %v %q", err, string(raw))
	}
	// Protected template -> 403
	templates := filepath.Join(d.DataRoot, "backtester", "templates")
	os.MkdirAll(templates, 0755)
	os.WriteFile(filepath.Join(templates, "builtin_tpl.kis.yaml"), []byte(storageYAML("builtin_tpl", "template")), 0644)
	if status, result := storageRequest(t, app, "DELETE", "/api/strategies/builtin_tpl/yaml", nil); status != 403 || result["error_code"] != "STRATEGY_TEMPLATE_READONLY" {
		t.Fatalf("template delete %d %+v", status, result)
	}
	// Symlink target -> 400
	outside := t.TempDir()
	target := filepath.Join(outside, "victim.kis.yaml")
	os.WriteFile(target, []byte(storageYAML("linkstrat", "victim")), 0644)
	if err := os.Symlink(target, filepath.Join(strategiesDir(d), "linkstrat.kis.yaml")); err != nil {
		t.Fatal(err)
	}
	if status, result := storageRequest(t, app, "DELETE", "/api/strategies/linkstrat/yaml", nil); status != 400 || result["error_code"] != "STRATEGY_PATH_UNSAFE" {
		t.Fatalf("symlink delete %d %+v", status, result)
	}
	if _, err := os.Stat(target); err != nil {
		t.Fatalf("symlink target deleted: %v", err)
	}
}

func TestStrategyStorageInvalidHHMMReturnsKoreanFormatMessage(t *testing.T) {
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		w.Header().Set("Content-Type", "application/json")
		io.WriteString(w, `{"document":{"valid":false,"first_error":{"code":"DOCUMENT_SCHEMA_INVALID","path":"risk.time_stop.force_exit_at_hhmm","message":"does not match pattern"}}}`)
	}))
	t.Cleanup(server.Close)
	d := &Deps{DataRoot: t.TempDir(), RustEngine: server.URL}
	app := fiber.New()
	RegisterStrategies(app.Group("/api/strategies"), d)

	status, res := storageRequest(t, app, "PUT", "/api/strategies/bad_hhmm/yaml", strategySaveRequest{
		YAMLContent: storageYAML("bad_hhmm", "bad-hhmm"),
	})
	if status != 422 {
		t.Fatalf("expected 422, got %d %+v", status, res)
	}
	want := "시각 항목은 HH:MM(예: 15:15) 형식으로 입력하거나 비워 주세요."
	if res["message"] != want {
		t.Fatalf("expected Korean HH:MM message %q, got %+v", want, res)
	}
}
