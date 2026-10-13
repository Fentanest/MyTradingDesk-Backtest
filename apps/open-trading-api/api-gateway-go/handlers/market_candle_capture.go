package handlers

// Optional, read-only request-shape capture for the N14 batch gate. Records
// contain no headers, raw body, query string, account, or credential material.
// Every write is best-effort and is outside the request's success path.

import (
	"crypto/rand"
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"os"
	"path/filepath"
	"strings"
	"sync"
	"time"

	"github.com/gofiber/fiber/v2"
)

const (
	candleCaptureEnabledEnv = "MARKET_CANDLE_CAPTURE_ENABLED"
	candleCaptureDirEnv     = "MARKET_CANDLE_CAPTURE_DIR"
	candleCaptureFile       = "requests.jsonl"
	candleCaptureMaxBytes   = 5 * 1024 * 1024
	candleCaptureArchives   = 3
)

type candleRequestCapture struct {
	dir  string
	salt [32]byte
	mu   sync.Mutex
}

type candleCaptureRange struct {
	Timeframe   string `json:"timeframe"`
	MaxBars     int    `json:"max_bars,omitempty"`
	TradingDate string `json:"trading_date,omitempty"`
	AsOf        string `json:"as_of,omitempty"`
}

type candleCaptureRow struct {
	SchemaVersion    int                `json:"schema_version"`
	RequestedAt      string             `json:"requested_at"`
	Route            string             `json:"route"`
	Codes            []string           `json:"codes"`
	CodeCount        int                `json:"code_count"`
	CodesTruncated   bool               `json:"codes_truncated"`
	MarketSession    string             `json:"market_session,omitempty"`
	Venue            string             `json:"venue,omitempty"`
	Range            candleCaptureRange `json:"range"`
	RequesterKeyHash string             `json:"requester_key_hash"`
	Status           int                `json:"status"`
	ResponseBytes    int                `json:"response_bytes"`
	LatencyMillis    float64            `json:"latency_ms"`
}

func newCandleRequestCaptureFromEnv() *candleRequestCapture {
	if os.Getenv(candleCaptureEnabledEnv) != "true" {
		return nil
	}
	dir := strings.TrimSpace(os.Getenv(candleCaptureDirEnv))
	if dir == "" || !filepath.IsAbs(dir) {
		return nil
	}
	capture := &candleRequestCapture{dir: dir}
	if _, err := rand.Read(capture.salt[:]); err != nil {
		return nil
	}
	return capture
}

func (capture *candleRequestCapture) wrap(route string, next fiber.Handler) fiber.Handler {
	if capture == nil {
		return next
	}
	return func(c *fiber.Ctx) error {
		start := time.Now()
		row := capture.describe(c, route, start)
		err := next(c)
		row.Status = c.Response().StatusCode()
		row.ResponseBytes = len(c.Response().Body())
		row.LatencyMillis = float64(time.Since(start).Microseconds()) / 1000
		capture.append(row) // diagnostic failure never changes the HTTP result
		return err
	}
}

func (capture *candleRequestCapture) describe(c *fiber.Ctx, route string, now time.Time) candleCaptureRow {
	key := strings.TrimSpace(c.Get("X-User-Id"))
	if key == "" {
		key = "peer:" + c.IP() + "|agent:" + c.Get("User-Agent")
	}
	digest := sha256.New()
	digest.Write(capture.salt[:])
	digest.Write([]byte(key))
	row := candleCaptureRow{
		SchemaVersion: 1, RequestedAt: now.UTC().Format(time.RFC3339Nano), Route: route,
		Codes: []string{}, Range: candleCaptureRange{Timeframe: "1m"},
		RequesterKeyHash: hex.EncodeToString(digest.Sum(nil)),
	}
	if route == "batch" && len(c.Body()) <= candleBatchHardBody {
		var request candleBatchRequest
		if json.Unmarshal(c.Body(), &request) == nil {
			row.Codes, row.CodeCount, row.CodesTruncated = captureCodes(request.Codes)
			row.MarketSession = captureAxis(request.MarketSession)
			row.Venue = captureAxis(request.Venue)
			row.Range.MaxBars = request.MaxBars
			row.Range.TradingDate = captureDate(request.TradingDate)
			row.Range.AsOf = captureTime(request.AsOf)
		}
	} else if route == "get" {
		row.Codes, row.CodeCount, row.CodesTruncated = captureCodes(parseRealtimeCodes(c.Query("codes")))
		row.Venue = captureAxis(c.Query("market"))
	}
	return row
}

func captureCodes(values []string) ([]string, int, bool) {
	result := make([]string, 0, min(len(values), maxUniverseMemberCap))
	for _, value := range values {
		if len(result) == maxUniverseMemberCap {
			break
		}
		if len(value) == 0 || len(value) > 10 {
			continue
		}
		valid := true
		numeric := true
		for _, r := range value {
			if !((r >= 'A' && r <= 'Z') || (r >= '0' && r <= '9') || r == '.' || r == '-' || r == '_') {
				valid = false
				break
			}
			if r < '0' || r > '9' {
				numeric = false
			}
		}
		if valid && (!numeric || len(value) == 6) {
			result = append(result, value)
		}
	}
	return result, len(values), len(values) > len(result)
}

func captureAxis(value string) string {
	value = strings.ToLower(strings.TrimSpace(value))
	if len(value) > 24 {
		return ""
	}
	for _, r := range value {
		if !((r >= 'a' && r <= 'z') || r == '_') {
			return ""
		}
	}
	return value
}

func captureDate(value string) string {
	if parsed, err := time.Parse("2006-01-02", value); err == nil && parsed.Format("2006-01-02") == value {
		return value
	}
	return ""
}

func captureTime(value string) string {
	if parsed, err := time.Parse(time.RFC3339, value); err == nil {
		return parsed.UTC().Format(time.RFC3339)
	}
	return ""
}

func (capture *candleRequestCapture) append(row candleCaptureRow) {
	data, err := json.Marshal(row)
	if err != nil || len(data)+1 > candleCaptureMaxBytes {
		return
	}
	capture.mu.Lock()
	defer capture.mu.Unlock()
	if err := os.MkdirAll(capture.dir, 0o700); err != nil {
		return
	}
	if info, err := os.Lstat(capture.dir); err != nil || !info.IsDir() || info.Mode()&os.ModeSymlink != 0 || info.Mode().Perm()&0o077 != 0 {
		return
	}
	path := filepath.Join(capture.dir, candleCaptureFile)
	if info, err := os.Lstat(path); err == nil {
		if !info.Mode().IsRegular() || info.Mode().Perm()&0o077 != 0 {
			return
		}
		if info.Size()+int64(len(data)+1) > candleCaptureMaxBytes {
			if !capture.rotate(path) {
				return
			}
		}
	} else if !os.IsNotExist(err) {
		return
	}
	file, err := os.OpenFile(path, os.O_WRONLY|os.O_CREATE|os.O_APPEND, 0o600)
	if err != nil {
		return
	}
	defer file.Close()
	_, _ = file.Write(append(data, '\n'))
}

func (capture *candleRequestCapture) rotate(path string) bool {
	_ = os.Remove(path + ".3")
	for i := candleCaptureArchives - 1; i >= 1; i-- {
		_ = os.Rename(path+"."+string(rune('0'+i)), path+"."+string(rune('1'+i)))
	}
	return os.Rename(path, path+".1") == nil
}
