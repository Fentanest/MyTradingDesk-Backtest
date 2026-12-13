package handlers

import (
	"fmt"
	"os"
	"path/filepath"
	"sync"
	"testing"
)

func historySave(t *testing.T, app interface{}, d *Deps, id, name string, expected *string) string {
	t.Helper()
	saved, err := saveStrategy(d, id, storageYAML(id, name), expected)
	if err != nil {
		t.Fatalf("save %s: %v", name, err)
	}
	return saved.hash
}

func TestStrategyHistorySnapshotListGetRestoreCAS(t *testing.T) {
	app, d := storageFixture(t)
	h1 := historySave(t, app, d, "hist", "v1", nil)
	h2 := historySave(t, app, d, "hist", "v2", &h1)
	h3 := historySave(t, app, d, "hist", "v3", &h2)
	// identical re-save creates no snapshot
	historySave(t, app, d, "hist", "v3", &h3)

	status, result := storageRequest(t, app, "GET", "/api/strategies/hist/versions", nil)
	versions := result["data"].(map[string]any)["versions"].([]any)
	if status != 200 || len(versions) != 2 {
		t.Fatalf("list %d %+v", status, result)
	}
	// newest first: v2 snapshot, then v1
	newest := versions[0].(map[string]any)
	if newest["sha256"] != h2[:12] && newest["sha256"] != strategySHA(storageYAML("hist", "v2")) {
		t.Fatalf("newest %+v", newest)
	}
	var v1ID string
	for _, v := range versions {
		m := v.(map[string]any)
		_, yaml, err := getStrategyVersion(d, "hist", m["version_id"].(string))
		if err != nil {
			t.Fatal(err)
		}
		if yaml == storageYAML("hist", "v1") {
			v1ID = m["version_id"].(string)
		}
	}
	if v1ID == "" {
		t.Fatal("v1 snapshot missing")
	}
	status, result = storageRequest(t, app, "GET", "/api/strategies/hist/versions/"+v1ID, nil)
	if status != 200 || result["data"].(map[string]any)["yaml"] != storageYAML("hist", "v1") {
		t.Fatalf("get %d %+v", status, result)
	}

	// CAS mismatch -> 409, live unchanged
	bad := h1
	status, _ = storageRequest(t, app, "POST", "/api/strategies/hist/versions/"+v1ID+"/restore", map[string]any{"expected_sha256": bad})
	if status != 409 {
		t.Fatalf("stale CAS %d", status)
	}
	status, _ = storageRequest(t, app, "POST", "/api/strategies/hist/versions/"+v1ID+"/restore", map[string]any{})
	if status != 400 {
		t.Fatalf("missing CAS %d", status)
	}
	status, result = storageRequest(t, app, "POST", "/api/strategies/hist/versions/"+v1ID+"/restore", map[string]any{"expected_sha256": h3})
	data := result["data"].(map[string]any)
	if status != 200 || data["yaml"] != storageYAML("hist", "v1") || data["source_sha256"] != strategySHA(storageYAML("hist", "v1")) {
		t.Fatalf("restore %d %+v", status, result)
	}
	raw, _ := os.ReadFile(filepath.Join(strategiesDir(d), "hist.kis.yaml"))
	if string(raw) != storageYAML("hist", "v1") {
		t.Fatal("live not restored")
	}
	versions2, _ := listStrategyVersions(d, "hist")
	foundV3 := false
	for _, v := range versions2 {
		_, y, _ := getStrategyVersion(d, "hist", v.VersionID)
		if y == storageYAML("hist", "v3") {
			foundV3 = true
		}
	}
	if !foundV3 {
		t.Fatal("pre-restore live not backed up")
	}
}

func TestStrategyHistoryDoesNotPolluteListing(t *testing.T) {
	app, d := storageFixture(t)
	h := historySave(t, app, d, "clean", "a", nil)
	historySave(t, app, d, "clean", "b", &h)
	if _, err := os.Stat(filepath.Join(d.DataRoot, "shared", "strategy-history", "clean")); err != nil {
		t.Fatal(err)
	}
	entries, _ := os.ReadDir(strategiesDir(d))
	if len(entries) != 1 || entries[0].Name() != "clean.kis.yaml" {
		t.Fatalf("strategies dir polluted: %v", entries)
	}
	status, result := storageRequest(t, app, "GET", "/api/strategies", nil)
	items, _ := result["strategies"].([]any)
	if status != 200 || len(items) != 1 {
		t.Fatalf("listing %d %+v", status, result)
	}
}

func TestStrategyHistoryCapsAtFifty(t *testing.T) {
	_, d := storageFixture(t)
	dir, err := strategyHistoryDir(d, "cap", true)
	if err != nil {
		t.Fatal(err)
	}
	for i := 0; i < 60; i++ {
		name := fmt.Sprintf("20260101T0000%02dZ-%012x%s", i, i, strategyHistorySuffix)
		if err := os.WriteFile(filepath.Join(dir, name), []byte("x"), 0644); err != nil {
			t.Fatal(err)
		}
	}
	strategyStoreMu.Lock()
	err = snapshotStrategyLocked(d, "cap", []byte("new"))
	strategyStoreMu.Unlock()
	if err != nil {
		t.Fatal(err)
	}
	versions, _ := listStrategyVersions(d, "cap")
	if len(versions) != maxStrategyHistoryVersions {
		t.Fatalf("kept %d", len(versions))
	}
	if _, err := os.Stat(filepath.Join(dir, "20260101T000000Z-000000000000"+strategyHistorySuffix)); !os.IsNotExist(err) {
		t.Fatal("oldest not pruned")
	}
}

func TestStrategyHistoryRejectsTraversalAndSymlinks(t *testing.T) {
	app, d := storageFixture(t)
	h := historySave(t, app, d, "safe", "a", nil)
	historySave(t, app, d, "safe", "b", &h)
	for _, v := range []string{"..", "..%2F..%2Fx", "20260101T000000Z-zzzzzzzzzzzz", "x"} {
		status, _ := storageRequest(t, app, "GET", "/api/strategies/safe/versions/"+v, nil)
		if status == 200 {
			t.Fatalf("accepted version %q", v)
		}
	}
	if _, _, err := getStrategyVersion(d, "../x", "20260101T000000Z-000000000000"); err == nil {
		t.Fatal("accepted unsafe id")
	}
	// symlinked version file
	dir, _ := strategyHistoryDir(d, "safe", false)
	secret := filepath.Join(t.TempDir(), "s.kis.yaml")
	os.WriteFile(secret, []byte("secret"), 0644)
	link := "20260101T000000Z-" + strategySHA("secret")[:12]
	if err := os.Symlink(secret, filepath.Join(dir, link+strategyHistorySuffix)); err != nil {
		t.Fatal(err)
	}
	if _, _, err := getStrategyVersion(d, "safe", link); err == nil {
		t.Fatal("symlinked version followed")
	}
	// symlinked history directory
	outside := t.TempDir()
	os.RemoveAll(filepath.Join(d.DataRoot, "shared", "strategy-history", "safe"))
	if err := os.Symlink(outside, filepath.Join(d.DataRoot, "shared", "strategy-history", "safe")); err != nil {
		t.Fatal(err)
	}
	if _, err := listStrategyVersions(d, "safe"); err == nil {
		t.Fatal("symlinked history dir accepted")
	}
}

func TestStrategyHistoryConcurrentSavesRace(t *testing.T) {
	app, d := storageFixture(t)
	h := historySave(t, app, d, "race", "base", nil)
	var wg sync.WaitGroup
	for i := 0; i < 6; i++ {
		wg.Add(1)
		go func(i int) {
			defer wg.Done()
			saveStrategy(d, "race", storageYAML("race", fmt.Sprintf("n%d", i)), &h)
			listStrategyVersions(d, "race")
		}(i)
	}
	wg.Wait()
	versions, err := listStrategyVersions(d, "race")
	if err != nil || len(versions) != 1 {
		t.Fatalf("versions %d %v", len(versions), err)
	}
}
