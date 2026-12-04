package handlers

import (
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"strings"
	"testing"
)

func TestTemplateReadsPreferCurrentImageOnlyForUneditedDefaults(t *testing.T) {
	app, deps := storageFixture(t)
	image := t.TempDir()
	disk := filepath.Join(deps.DataRoot, "backtester", "templates")
	legacy := filepath.Join(image, "legacy.sha256")
	managed := filepath.Join(disk, ".default-templates-managed.sha256")
	pending := filepath.Join(disk, ".default-templates-pending.sha256")
	t.Setenv("DEFAULT_TEMPLATES_DIR", image)
	t.Setenv("DEFAULT_TEMPLATES_LEGACY_MANIFEST", legacy)
	if err := os.MkdirAll(disk, 0o755); err != nil {
		t.Fatal(err)
	}

	const name = "fixture.kis.yaml"
	old := storageYAML("old_id", "old_version")
	current := storageYAML("current_id", "new_version")
	edited := strings.Replace(old, "old_version", "old_versioN", 1)
	row := strategySHA(old) + "  " + name + "\n"
	diskPath := filepath.Join(disk, name)
	imagePath := filepath.Join(image, name)

	write := func(path, content string) {
		t.Helper()
		if err := os.WriteFile(path, []byte(content), 0o644); err != nil {
			t.Fatal(err)
		}
	}

	write(imagePath, current)
	write(diskPath, old)
	write(filepath.Join(disk, "xchk_custom.kis.yaml"), storageYAML("xchk_custom", "custom"))
	write(legacy, row)
	write(managed, "")

	get := func(route string) string {
		t.Helper()
		resp, err := app.Test(httptest.NewRequest(http.MethodGet, route, nil))
		if err != nil {
			t.Fatal(err)
		}
		defer resp.Body.Close()
		body := readBody(t, resp.Body)
		if resp.StatusCode != http.StatusOK {
			t.Fatalf("GET %s returned %d: %s", route, resp.StatusCode, body)
		}
		return body
	}

	assertReads := func(yaml, label, metadataID, hiddenLabel string) {
		t.Helper()
		for _, route := range []string{"/api/files/templates", "/api/strategies"} {
			body := get(route)
			if !strings.Contains(body, label) || !strings.Contains(body, "xchk_custom") ||
				strings.Contains(body, hiddenLabel) || strings.Contains(body, ".default-templates-") {
				t.Fatalf("GET %s returned unexpected listing: %s", route, body)
			}
		}
		for _, route := range []string{
			"/api/files/templates/fixture",
			"/api/strategies/fixture/yaml",
			"/api/strategies/" + metadataID + "/yaml",
		} {
			status, body := storageRequest(t, app, http.MethodGet, route, nil)
			data, _ := body["data"].(map[string]any)
			if status != http.StatusOK || data["yaml"] != yaml {
				t.Fatalf("GET %s returned %d: %+v", route, status, body)
			}
		}
		if body := get("/api/strategies/fixture"); !strings.Contains(body, label) || strings.Contains(body, hiddenLabel) {
			t.Fatalf("strategy detail returned unexpected metadata: %s", body)
		}
		if body := get("/api/files/templates/fixture/download"); body != yaml {
			t.Fatalf("download returned %q, want %q", body, yaml)
		}
	}

	assertReads(current, "new_version", "current_id", "old_version")
	write(legacy, "")
	write(managed, row)
	assertReads(current, "new_version", "current_id", "old_version")
	if data, err := os.ReadFile(diskPath); err != nil || string(data) != old {
		t.Fatalf("listing or lookup modified the volume template: %q, %v", data, err)
	}

	// Before the rename A is still managed. A hard-link backup can restore
	// both the bytes and the inode, so the intent must distinguish that case.
	stagedBase := ".default-templates-staged." + name + ".test"
	staged := filepath.Join(disk, stagedBase)
	identities := func(path string) (string, string) {
		t.Helper()
		info, err := os.Stat(path)
		if err != nil {
			t.Fatal(err)
		}
		return templateFileIdentities(info)
	}
	renameStaged := func() {
		t.Helper()
		if err := os.Rename(staged, diskPath); err != nil {
			t.Fatal(err)
		}
	}
	backup := filepath.Join(disk, ".hardlink")
	if err := os.Link(diskPath, backup); err != nil {
		t.Fatal(err)
	}
	_, oldID := identities(diskPath)
	write(staged, edited)
	newID, _ := identities(staged)
	prepare := strategySHA(edited) + " " + oldID + " " + newID + " " + stagedBase + "  " + name + "\n"
	installed := strategySHA(edited) + " INSTALLED " + newID + " NONE  " + name + "\n"
	write(pending, prepare)
	assertReads(current, "new_version", "current_id", "old_version")
	for _, suffix := range []string{"", "/download"} {
		status, _ := storageRequest(t, app, http.MethodGet, "/api/files/templates/"+stagedBase+suffix, nil)
		if status != http.StatusNotFound {
			t.Fatalf("staging witness was exposed, got %d", status)
		}
	}
	write(pending, strings.Replace(prepare, strategySHA(edited), strategySHA(old), 1))
	assertReads(old, "old_version", "old_id", "new_version")
	write(pending, prepare)

	renameStaged()
	assertReads(current, "new_version", "current_id", "old_versioN")
	if err := os.Rename(backup, diskPath); err != nil {
		t.Fatal(err)
	}
	// The rename consumed the witness, even though INSTALLED was not published.
	assertReads(old, "old_version", "old_id", "new_version")
	if err := os.Link(diskPath, backup); err != nil {
		t.Fatal(err)
	}
	if _, restoredID := identities(diskPath); restoredID != oldID {
		t.Fatalf("restored identity %q differs from %q", restoredID, oldID)
	}
	assertReads(old, "old_version", "old_id", "new_version")
	write(pending, installed)
	assertReads(old, "old_version", "old_id", "new_version")
	if err := os.Remove(backup); err != nil {
		t.Fatal(err)
	}
	assertReads(old, "old_version", "old_id", "new_version")
	afterInterruption := strings.Replace(edited, "old_versioN", "old_versioD", 1)
	write(diskPath, afterInterruption)
	assertReads(afterInterruption, "old_versioD", "old_id", "new_version")

	write(managed, "USER_MODIFIED  "+name+"\n")
	if err := os.Remove(diskPath); err != nil {
		t.Fatal(err)
	}
	reseeded := storageYAML("old_id", "reseeded_version")
	write(staged, reseeded)
	newID, _ = identities(staged)
	write(pending, strategySHA(reseeded)+" NONE "+newID+" "+stagedBase+"  "+name+"\n")
	renameStaged()
	assertReads(current, "new_version", "current_id", "reseeded_version")
	if err := os.Remove(imagePath); err != nil {
		t.Fatal(err)
	}
	assertReads(reseeded, "reseeded_version", "old_id", "new_version")
	write(managed, strategySHA(reseeded)+"  "+name+"\n")
	if err := os.Remove(pending); err != nil {
		t.Fatal(err)
	}
	write(imagePath, current)
	assertReads(current, "new_version", "current_id", "reseeded_version")

	write(managed, row)
	// B is a one-byte edit of A. It also appears as a later image before C.
	write(diskPath, edited)
	write(imagePath, edited)
	assertReads(edited, "old_versioN", "old_id", "old_version")
	write(managed, "USER_MODIFIED  "+name+"\n")
	write(legacy, strategySHA(edited)+"  "+name+"\n")
	write(imagePath, current)
	assertReads(edited, "old_versioN", "old_id", "new_version")

	// Restoring the exact bytes of a historic release must override C when
	// the filename already has a different recorded hash.
	write(managed, strategySHA(current)+"  "+name+"\n")
	write(legacy, row)
	write(diskPath, old)
	assertReads(old, "old_version", "old_id", "new_version")
	write(managed, "USER_MODIFIED  "+name+"\n")
	assertReads(old, "old_version", "old_id", "new_version")

	for _, manifest := range []string{filepath.Base(managed), filepath.Base(pending)} {
		write(filepath.Join(disk, manifest), "USER_MODIFIED  "+name+"\n")
		for _, suffix := range []string{"", "/download"} {
			status, _ := storageRequest(t, app, http.MethodGet, "/api/files/templates/"+manifest+suffix, nil)
			if status != http.StatusNotFound {
				t.Fatalf("%s was exposed, got %d", manifest, status)
			}
		}
	}
}

func TestTemplateDownloadReturnsCurrentBytesAfterInPlaceEdit(t *testing.T) {
	app, deps := storageFixture(t)
	disk := filepath.Join(deps.DataRoot, "backtester", "templates")
	if err := os.MkdirAll(disk, 0o755); err != nil {
		t.Fatal(err)
	}
	path := filepath.Join(disk, "fixture.kis.yaml")
	initial := storageYAML("old_id", "old_versio")
	updated := initial + "# more text\n"
	if len(initial) != 152 || len(updated) != 164 {
		t.Fatalf("unexpected fixture lengths %d and %d", len(initial), len(updated))
	}
	download := func(want string) {
		t.Helper()
		resp, err := app.Test(httptest.NewRequest(http.MethodGet, "/api/files/templates/fixture/download", nil))
		if err != nil {
			t.Fatal(err)
		}
		defer resp.Body.Close()
		data := readBody(t, resp.Body)
		if resp.StatusCode != http.StatusOK || data != want {
			t.Fatalf("download returned %d with %d bytes, want 200 with %d bytes", resp.StatusCode, len(data), len(want))
		}
		if value := resp.Header.Get("Content-Disposition"); value != `attachment; filename="fixture.kis.yaml"` {
			t.Fatalf("unexpected Content-Disposition %q", value)
		}
		if value := resp.Header.Get("Content-Type"); value != "application/x-yaml; charset=utf-8" {
			t.Fatalf("unexpected Content-Type %q", value)
		}
	}
	if err := os.WriteFile(path, []byte(initial), 0o644); err != nil {
		t.Fatal(err)
	}
	before, err := os.Stat(path)
	if err != nil {
		t.Fatal(err)
	}
	download(initial)
	if err := os.WriteFile(path, []byte(updated), 0o644); err != nil {
		t.Fatal(err)
	}
	after, err := os.Stat(path)
	if err != nil || !os.SameFile(before, after) {
		t.Fatalf("fixture was not edited in place: %v", err)
	}
	download(updated)
}
