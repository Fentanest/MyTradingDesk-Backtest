package handlers

import (
	"bytes"
	"io"
	"mime/multipart"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"strings"
	"testing"
	"time"

	"github.com/gofiber/fiber/v2"
)

func TestBT102BUpstreamClientsUseTimeoutAndBodyLimit(t *testing.T) {
	old := httpClientFactory
	defer func() { httpClientFactory = old }()
	var timeouts []time.Duration
	httpClientFactory = func(v time.Duration) *http.Client { timeouts = append(timeouts, v); return &http.Client{Timeout: v} }
	huge := strings.Repeat("x", maxValidationResponseBytes+16)
	upstream := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		io.WriteString(w, huge)
	}))
	defer upstream.Close()
	d := &Deps{RustEngine: upstream.URL}
	if _, err := validateYAMLWithRust(d, "a: 1"); err == nil || !strings.Contains(err.Error(), "size limit") {
		t.Fatalf("oversize validate response accepted: %v", err)
	}
	app := fiber.New()
	app.Post("/build", buildStrategyHandler(d))
	huge = strings.Repeat("x", maxStrategyBuildResponseBytes+16)
	resp, err := app.Test(httptest.NewRequest("POST", "/build", strings.NewReader("{}")))
	if err != nil {
		t.Fatal(err)
	}
	resp.Body.Close()
	if resp.StatusCode != 502 {
		t.Fatalf("oversize build response status %d", resp.StatusCode)
	}
	if len(timeouts) != 2 || timeouts[0] != 15*time.Second || timeouts[1] != 30*time.Second {
		t.Fatalf("timeout clients not used: %v", timeouts)
	}
}

func TestBT102BUploadedYAMLOverLimitRejected(t *testing.T) {
	app := fiber.New()
	var gotErr error
	app.Post("/up", func(c *fiber.Ctx) error {
		_, _, gotErr = readUploadedStrategyFile(c)
		return c.SendStatus(200)
	})
	post := func(size int) {
		var buf bytes.Buffer
		mw := multipart.NewWriter(&buf)
		fw, _ := mw.CreateFormFile("file", "s.yaml")
		fw.Write(bytes.Repeat([]byte("a"), size))
		mw.Close()
		req := httptest.NewRequest("POST", "/up", &buf)
		req.Header.Set("Content-Type", mw.FormDataContentType())
		resp, err := app.Test(req, -1)
		if err != nil {
			t.Fatal(err)
		}
		resp.Body.Close()
	}
	post(maxStrategyFileBytes + 1)
	if gotErr == nil {
		t.Fatal("oversize upload accepted")
	}
	post(maxStrategyFileBytes)
	if gotErr != nil {
		t.Fatalf("limit-size upload rejected: %v", gotErr)
	}
}

func TestBT102BSlotContractCacheTracksFileChange(t *testing.T) {
	src := slotContractDir()
	dir := t.TempDir()
	entries, err := os.ReadDir(src)
	if err != nil {
		t.Fatal(err)
	}
	for _, e := range entries {
		if e.IsDir() {
			continue
		}
		raw, _ := os.ReadFile(filepath.Join(src, e.Name()))
		os.WriteFile(filepath.Join(dir, e.Name()), raw, 0o644)
	}
	first, err := readSlotContract(dir)
	if err != nil {
		t.Fatal(err)
	}
	first.Windows["krx"][0].Code = "mutated"
	again, err := readSlotContract(dir)
	if err != nil || again.hash != first.hash || again.Windows["krx"][0].Code == "mutated" {
		t.Fatalf("cache hit not isolated/stable: %v", err)
	}
	path := filepath.Join(dir, "candle-slot-contract.json")
	raw, _ := os.ReadFile(path)
	os.WriteFile(path, append(raw, ' ', ' '), 0o644)
	changed, err := readSlotContract(dir)
	if err != nil || changed.hash == first.hash {
		t.Fatalf("file change not reflected: %v", err)
	}
}

func TestBT102BSnapshotIDCapAlignedWithCore(t *testing.T) {
	upstream := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		io.WriteString(w, `{}`)
	}))
	defer upstream.Close()
	app := fiber.New(fiber.Config{ReadBufferSize: 16384})
	RegisterCandleIngestionPublic(app.Group("/api/candles/ingestion"), &Deps{RustEngine: upstream.URL})
	status := func(n int) int {
		resp, err := app.Test(httptest.NewRequest("GET", "/api/candles/ingestion/coordinates?owner=us_incremental&snapshot_id="+strings.Repeat("a", n), nil))
		if err != nil {
			t.Fatal(err)
		}
		resp.Body.Close()
		return resp.StatusCode
	}
	if s := status(4097); s != 400 {
		t.Fatalf("4097B snapshot_id status %d", s)
	}
	if s := status(200); s == 400 {
		t.Fatalf("200B snapshot_id rejected")
	}
	if s := status(4096); s == 400 {
		t.Fatalf("4096B snapshot_id rejected")
	}
}
