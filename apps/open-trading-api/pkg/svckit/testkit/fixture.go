package testkit

import (
	"fmt"
	"net"
	"net/url"
	"os"
	"strconv"
	"strings"
	"testing"
)

// RedisURL validates the isolated loopback DB 15 Redis URL used by F2 fixtures.
func RedisURL(t testing.TB) string {
	t.Helper()
	raw := os.Getenv("REDIS_TEST_URL")
	if raw == "" {
		t.Skip("REDIS_TEST_URL required for F2 fixture")
	}
	addr, db, err := parseRedisFixtureURL(raw)
	if err != nil {
		t.Fatal(err)
	}
	host, port, err := net.SplitHostPort(addr)
	if err != nil || db != 15 || (host != "localhost" && (net.ParseIP(host) == nil || !net.ParseIP(host).IsLoopback())) || port == "6379" {
		t.Fatalf("F2 fixture requires an isolated non-default loopback Redis port and DB 15: %q", addr)
	}
	return raw
}

func parseRedisFixtureURL(raw string) (string, int, error) {
	u, err := url.Parse(raw)
	if err != nil {
		return "", 0, err
	}
	if u.Scheme != "redis" && u.Scheme != "rediss" {
		return "", 0, fmt.Errorf("unsupported redis url scheme %q", u.Scheme)
	}
	host := u.Hostname()
	if host == "" {
		return "", 0, fmt.Errorf("redis url missing host: %q", raw)
	}
	port := u.Port()
	if port == "" {
		port = "6379"
	}
	db := 0
	if path := strings.TrimPrefix(u.Path, "/"); path != "" {
		db, err = strconv.Atoi(path)
		if err != nil {
			return "", 0, fmt.Errorf("invalid redis db %q: %w", path, err)
		}
	}
	return net.JoinHostPort(host, port), db, nil
}

// FixtureExecutionWindow is the stdlib-only fixture window shared by broker
// client tests; callers adapt the two bounds to the caller's execution window type.
func FixtureExecutionWindow() (startUTC, endUTC int64) {
	return 1767225600, 1798761600
}
