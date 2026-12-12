package main

import (
	"net"
	"net/http"
	"strings"
	"testing"

	"github.com/gofiber/fiber/v2"
)

// getOverRealTCP serves a /q route over a real TCP listener and requests it
// with a snapshot_id query of the given length.
func getOverRealTCP(t *testing.T, cfg fiber.Config, idLen int) int {
	t.Helper()
	app := fiber.New(cfg)
	app.Get("/q", func(c *fiber.Ctx) error { return c.SendString(c.Query("snapshot_id")[:1]) })
	ln, err := net.Listen("tcp", "127.0.0.1:0")
	if err != nil {
		t.Fatal(err)
	}
	go func() { _ = app.Listener(ln) }()
	defer func() { _ = app.Shutdown() }()
	resp, err := http.Get("http://" + ln.Addr().String() + "/q?snapshot_id=" + strings.Repeat("a", idLen))
	if err != nil {
		t.Fatal(err)
	}
	defer resp.Body.Close()
	return resp.StatusCode
}

func TestReadBufferDefaultRejects4096ByteQuery(t *testing.T) {
	if got := getOverRealTCP(t, fiber.Config{DisableStartupMessage: true}, 4096); got == http.StatusOK {
		t.Fatalf("default config unexpectedly accepted 4096B snapshot_id (status %d)", got)
	}
}

func TestReadBufferGatewayConfigAccepts4096ByteQuery(t *testing.T) {
	cfg := gatewayFiberConfig()
	cfg.DisableStartupMessage = true
	if got := getOverRealTCP(t, cfg, 4096); got != http.StatusOK {
		t.Fatalf("gateway config status=%d, want 200", got)
	}
}
