package handlers

import (
	"encoding/json"
	"io"
	"net/http/httptest"
	"os"
	"path/filepath"
	"strings"
	"testing"

	"github.com/gofiber/fiber/v2"
)

func captureTestApp(t *testing.T) *fiber.App {
	t.Helper()
	app := fiber.New()
	RegisterMarketRedis(app.Group("/api/markets/realtime"), &Deps{})
	return app
}

func TestN14R1bCandleCaptureOnOffAndRedaction(t *testing.T) {
	dir := filepath.Join(t.TempDir(), "capture")
	t.Setenv(candleCaptureDirEnv, dir)
	t.Setenv(candleCaptureEnabledEnv, "false")
	request := httptest.NewRequest("GET", "/api/markets/realtime/candles?codes=005930&market=krx", nil)
	response, err := captureTestApp(t).Test(request)
	if err != nil || response.StatusCode != fiber.StatusServiceUnavailable {
		t.Fatalf("off response: %v, %v", response, err)
	}
	response.Body.Close()
	if _, err := os.Stat(filepath.Join(dir, candleCaptureFile)); !os.IsNotExist(err) {
		t.Fatalf("off wrote capture: %v", err)
	}

	t.Setenv(candleCaptureEnabledEnv, "true")
	app := captureTestApp(t)
	request = httptest.NewRequest("POST", "/api/markets/realtime/candles/batch", strings.NewReader(`{"codes":["005930"],"market_session":"j","venue":"krx","trading_date":"2026-09-28","as_of":"2026-09-28T03:00:00Z","max_bars":120}`))
	request.Header.Set("Content-Type", "application/json")
	request.Header.Set("X-User-Id", "private-caller-key")
	request.Header.Set("Authorization", "Bearer private-token")
	response, err = app.Test(request)
	if err != nil || response.StatusCode != fiber.StatusServiceUnavailable {
		t.Fatalf("on response: %v, %v", response, err)
	}
	body, _ := io.ReadAll(response.Body)
	response.Body.Close()
	data, err := os.ReadFile(filepath.Join(dir, candleCaptureFile))
	if err != nil {
		t.Fatal(err)
	}
	for _, secret := range []string{"private-caller-key", "private-token", "Authorization", "X-User-Id"} {
		if strings.Contains(string(data), secret) {
			t.Fatalf("capture leaked %q", secret)
		}
	}
	var row candleCaptureRow
	if err := json.Unmarshal(data, &row); err != nil {
		t.Fatal(err)
	}
	if row.Route != "batch" || row.CodeCount != 1 || row.Codes[0] != "005930" || row.Range.MaxBars != 120 ||
		row.RequesterKeyHash == "" || row.Status != 503 || row.ResponseBytes != len(body) || row.LatencyMillis < 0 {
		t.Fatalf("incomplete capture: %+v", row)
	}
	response, err = app.Test(httptest.NewRequest("GET", "/api/markets/realtime/candles?codes=005930&market=krx", nil))
	if err != nil || response.StatusCode != fiber.StatusServiceUnavailable {
		t.Fatalf("GET response: %v, %v", response, err)
	}
	response.Body.Close()
	data, _ = os.ReadFile(filepath.Join(dir, candleCaptureFile))
	rows := strings.Split(strings.TrimSpace(string(data)), "\n")
	if len(rows) != 2 || json.Unmarshal([]byte(rows[1]), &row) != nil || row.Route != "get" || row.Codes[0] != "005930" {
		t.Fatalf("GET capture missing: %q", data)
	}
}

func TestN14R1bCandleCaptureFailureDoesNotChangeResponse(t *testing.T) {
	root := t.TempDir()
	path := filepath.Join(root, "not-a-directory")
	if err := os.WriteFile(path, []byte("occupied"), 0o600); err != nil {
		t.Fatal(err)
	}
	t.Setenv(candleCaptureEnabledEnv, "true")
	t.Setenv(candleCaptureDirEnv, path)
	response, err := captureTestApp(t).Test(httptest.NewRequest("GET", "/api/markets/realtime/candles?codes=005930", nil))
	if err != nil || response.StatusCode != fiber.StatusServiceUnavailable {
		t.Fatalf("capture failure changed response: %v, %v", response, err)
	}
	response.Body.Close()
	if data, _ := os.ReadFile(path); string(data) != "occupied" {
		t.Fatalf("capture failure modified existing file")
	}
}

func TestN14R1bCandleCaptureRotatesAtBound(t *testing.T) {
	dir := filepath.Join(t.TempDir(), "capture")
	if err := os.Mkdir(dir, 0o700); err != nil {
		t.Fatal(err)
	}
	path := filepath.Join(dir, candleCaptureFile)
	if err := os.WriteFile(path, []byte(strings.Repeat("x", candleCaptureMaxBytes-4)), 0o600); err != nil {
		t.Fatal(err)
	}
	capture := &candleRequestCapture{dir: dir}
	capture.append(candleCaptureRow{SchemaVersion: 1, Codes: []string{}})
	current, err := os.Stat(path)
	if err != nil || current.Size() >= candleCaptureMaxBytes {
		t.Fatalf("current capture exceeded bound: %v, %v", current, err)
	}
	archived, err := os.Stat(path + ".1")
	if err != nil || archived.Size() != candleCaptureMaxBytes-4 {
		t.Fatalf("rotation did not preserve old append-only file: %v, %v", archived, err)
	}
}
