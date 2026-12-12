package main

import (
	"net"
	"net/url"
	"strings"

	"github.com/gofiber/fiber/v2"
)

// isLoopbackOrigin allows browser cross-origin calls only from pages served on
// the local machine (loopback host, bare origin with no path/query/userinfo).
func isLoopbackOrigin(origin string) bool {
	u, err := url.Parse(origin)
	if err != nil || (u.Scheme != "http" && u.Scheme != "https") {
		return false
	}
	if u.Path != "" || u.RawQuery != "" || u.Fragment != "" || u.User != nil {
		return false
	}
	switch u.Hostname() {
	case "localhost", "127.0.0.1", "::1":
		return true
	}
	return false
}

// requireInternalIngestionBoundary keeps /internal/candle-ingestion/* reachable
// only from service-private callers (core-engine over the Docker network):
// no browser/proxy headers, an internal Host, and a loopback/private peer.
func requireInternalIngestionBoundary(c *fiber.Ctx) error {
	for _, h := range []string{"Origin", "Referer", "Sec-Fetch-Site", "Sec-Fetch-Mode", "X-Forwarded-For"} {
		if c.Get(h) != "" {
			return internalBoundaryDenied(c)
		}
	}
	host := strings.ToLower(c.Hostname())
	if h, _, err := net.SplitHostPort(host); err == nil {
		host = h
	}
	host = strings.Trim(host, "[]")
	switch host {
	case "api-gateway", "localhost", "127.0.0.1", "::1":
	default:
		return internalBoundaryDenied(c)
	}
	// Unspecified (0.0.0.0) is only the in-memory test transport peer.
	if ip := net.ParseIP(c.IP()); ip == nil || (!ip.IsUnspecified() && !ip.IsLoopback() && !ip.IsPrivate()) {
		return internalBoundaryDenied(c)
	}
	return c.Next()
}

func internalBoundaryDenied(c *fiber.Ctx) error {
	return c.Status(fiber.StatusForbidden).JSON(fiber.Map{"error": "internal endpoint"})
}
