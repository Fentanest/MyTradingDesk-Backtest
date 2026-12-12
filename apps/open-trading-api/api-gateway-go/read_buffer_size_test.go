package main

import (
	"net"
	"net/http"
	"strings"
	"sync/atomic"
	"testing"

	"github.com/gofiber/fiber/v2"
)

// getOverRealTCP serves a /q route over a real TCP listener and requests it
// with a snapshot_id query of the given length. A rejected request may surface
// either as an HTTP status or as a connection reset, so both are reported.
func getOverRealTCP(t *testing.T, cfg fiber.Config, idLen int) (status int, reached bool, err error) {
	t.Helper()
	var hit atomic.Bool
	app := fiber.New(cfg)
	app.Get("/q", func(c *fiber.Ctx) error {
		hit.Store(true)
		return c.SendString("ok")
	})
	ln, lerr := net.Listen("tcp", "127.0.0.1:0")
	if lerr != nil {
		t.Fatal(lerr)
	}
	go func() { _ = app.Listener(ln) }()
	defer func() { _ = app.Shutdown() }()
	resp, err := http.Get("http://" + ln.Addr().String() + "/q?snapshot_id=" + strings.Repeat("a", idLen))
	if err != nil {
		return 0, hit.Load(), err
	}
	defer resp.Body.Close()
	return resp.StatusCode, hit.Load(), nil
}

func TestReadBufferDefaultRejects4096ByteQuery(t *testing.T) {
	status, reached, err := getOverRealTCP(t, fiber.Config{DisableStartupMessage: true}, 4096)
	if reached {
		t.Fatal("default config let a 4096B snapshot_id reach the handler")
	}
	if err == nil && status != http.StatusRequestHeaderFieldsTooLarge && status != http.StatusBadRequest {
		t.Fatalf("default config status=%d, want 431/400 or connection error", status)
	}
}

func TestReadBufferGatewayConfigAccepts4096ByteQuery(t *testing.T) {
	cfg := gatewayFiberConfig()
	cfg.DisableStartupMessage = true
	status, reached, err := getOverRealTCP(t, cfg, 4096)
	if err != nil || status != http.StatusOK || !reached {
		t.Fatalf("gateway config status=%d reached=%v err=%v, want 200 reaching handler", status, reached, err)
	}
}
