package handlers

import (
	"encoding/json"
	"net/http"
	"net/http/httptest"
	"net/url"
	"os"
	"path/filepath"
	"strings"
	"sync"
	"testing"
	"time"

	"github.com/gofiber/fiber/v2"
)

func TestOverseasSearchRejectsInvalidNatcodeWithoutSideEffects(t *testing.T) {
	client := &fakeLSOverseasSymbolClient{}
	store := &lsOverseasSymbolStore{root: t.TempDir(), client: client}
	app := fiber.New()
	app.Get("/api/symbols/overseas/search", lsOverseasSymbolSearchHandler(store))
	for _, bad := range []string{"../etc", "US/../../x", "ZZ", `a\b`} {
		req := httptest.NewRequest(http.MethodGet, "/api/symbols/overseas/search?q=TSLA&natcode="+url.QueryEscape(bad), nil)
		resp, err := app.Test(req, -1)
		if err != nil {
			t.Fatal(err)
		}
		resp.Body.Close()
		if resp.StatusCode != http.StatusBadRequest {
			t.Fatalf("natcode %q status=%d, want 400", bad, resp.StatusCode)
		}
	}
	time.Sleep(50 * time.Millisecond)
	if len(store.refresh) != 0 || client.masterCalls != 0 || client.tickerCalls != 0 {
		t.Fatalf("side effects: refresh=%d master=%d ticker=%d", len(store.refresh), client.masterCalls, client.tickerCalls)
	}
	if entries, _ := os.ReadDir(store.root); len(entries) != 0 {
		t.Fatalf("files written: %v", entries)
	}
}

func TestSanitizeTrendPathSegmentCannotEscape(t *testing.T) {
	for _, in := range []string{".", "..", " .. ", "a/../b", `a\..\b`, "...", "x\x00y"} {
		got := sanitizeTrendPathSegment(in)
		if got == "" || got == "." || got == ".." || strings.ContainsAny(got, "/\\\x00") || strings.Contains(got, "..") {
			t.Fatalf("sanitize(%q)=%q is unsafe", in, got)
		}
	}
	if sanitizeTrendPathSegment("..") != "default" || sanitizeTrendPathSegment(".") != "default" {
		t.Fatal("dot segments must map to default")
	}
}

func TestAtomicWritesConcurrentAndUTC(t *testing.T) {
	dir := t.TempDir()
	path := filepath.Join(dir, "sub", "state.json")
	var wg sync.WaitGroup
	for i := 0; i < 16; i++ {
		wg.Add(1)
		go func(i int) {
			defer wg.Done()
			if err := writeJSONAtomically(path, map[string]int{"n": i}); err != nil {
				t.Errorf("write: %v", err)
			}
		}(i)
	}
	wg.Wait()
	raw, err := os.ReadFile(path)
	var out map[string]int
	if err != nil || json.Unmarshal(raw, &out) != nil {
		t.Fatalf("corrupt: %v %q", err, raw)
	}
	if entries, _ := os.ReadDir(filepath.Dir(path)); len(entries) != 1 {
		t.Fatalf("leftover temp files: %v", entries)
	}

	store := &lsOverseasSymbolStore{root: dir}
	at := time.Date(2026, 1, 2, 3, 4, 5, 0, time.FixedZone("KST", 9*3600))
	for i := 0; i < 8; i++ {
		wg.Add(1)
		go func() {
			defer wg.Done()
			if err := store.storeDisk("US", "1", nil, at); err != nil {
				t.Errorf("storeDisk: %v", err)
			}
		}()
	}
	wg.Wait()
	items, fetched, ok := store.loadDisk("US", "1")
	if !ok || items != nil && len(items) != 0 || !fetched.Equal(at) {
		t.Fatalf("loadDisk ok=%v fetched=%v", ok, fetched)
	}
	raw, _ = os.ReadFile(store.cachePath("US", "1"))
	if !strings.Contains(string(raw), `"2026-01-01T18:04:05Z"`) {
		t.Fatalf("fetched_at not UTC: %s", raw)
	}
	if store.storeDisk("../x", "1", nil, at) == nil {
		t.Fatal("storeDisk accepted bad natcode")
	}
}
