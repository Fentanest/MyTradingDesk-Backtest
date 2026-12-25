// Package netdial provides IPv4-only outbound dialing for containers whose
// deployed network has no IPv6 address, so AAAA lookups at an unreachable
// resolver do not stall every new broker connection. Explicit IPv6 literals
// keep their original network.
package netdial

import (
	"context"
	"crypto/tls"
	"net"
	"net/http"
	"net/netip"
	"time"
)

// IPv4Network narrows "tcp" dials for hostnames and IPv4/IPv4-mapped literals
// to "tcp4". Explicit IPv6 literals and non-"tcp" networks are returned
// unchanged.
func IPv4Network(network, addr string) string {
	if network != "tcp" {
		return network
	}
	host, _, err := net.SplitHostPort(addr)
	if err != nil {
		return "tcp4"
	}
	ip, err := netip.ParseAddr(host)
	if err != nil {
		return "tcp4"
	}
	if ip.Unmap().Is4() {
		return "tcp4"
	}
	return network
}

// DialContext keeps the zero-value net.Dialer semantics and only narrows the
// network. Callers that need timeout/keep-alive/resolver settings should wrap
// their own dialer with WrapIPv4Dial instead.
func DialContext(ctx context.Context, network, addr string) (net.Conn, error) {
	return (&net.Dialer{}).DialContext(ctx, IPv4Network(network, addr), addr)
}

// WrapIPv4Dial wraps a dialer function so every "tcp" dial uses IPv4Network.
// A nil base uses a default net.Dialer with a 30s timeout and keep-alive.
func WrapIPv4Dial(base func(ctx context.Context, network, addr string) (net.Conn, error)) func(ctx context.Context, network, addr string) (net.Conn, error) {
	if base == nil {
		base = (&net.Dialer{Timeout: 30 * time.Second, KeepAlive: 30 * time.Second}).DialContext
	}
	return func(ctx context.Context, network, addr string) (net.Conn, error) {
		return base(ctx, IPv4Network(network, addr), addr)
	}
}

// Transport clones base (keeping every timeout, keep-alive and proxy setting)
// and wraps its existing dialer with IPv4 selection.
func Transport(base *http.Transport) *http.Transport {
	if base == nil {
		base = &http.Transport{}
	}
	clone := base.Clone()
	clone.DialContext = WrapIPv4Dial(clone.DialContext)
	return clone
}

// IPv4Transport clones http.DefaultTransport (or falls back to an empty
// transport) and installs the IPv4-only dialer.
func IPv4Transport() *http.Transport {
	base, ok := http.DefaultTransport.(*http.Transport)
	if !ok {
		base = &http.Transport{}
	}
	return Transport(base)
}

// SingleUseHTTPClient returns a copy of client whose real transport uses one
// fresh IPv4 connection per request: keep-alives, HTTP/2 and redirects are
// disabled so Go cannot silently retry a send on a reused connection. A
// non-*http.Transport (for example a test mock) is preserved as-is.
func SingleUseHTTPClient(client *http.Client) *http.Client {
	copy := *client
	transport := client.Transport
	if transport == nil {
		transport = http.DefaultTransport
	}
	if t, ok := transport.(*http.Transport); ok {
		t = t.Clone()
		t.DialContext = WrapIPv4Dial(t.DialContext)
		t.DisableKeepAlives = true
		t.ForceAttemptHTTP2 = false
		// A clone of an already-used default transport may retain its h2 map.
		// Explicitly disable it so HTTP/2 GOAWAY retries cannot add a send.
		t.TLSNextProto = map[string]func(string, *tls.Conn) http.RoundTripper{}
		copy.Transport = t
	}
	copy.CheckRedirect = func(*http.Request, []*http.Request) error { return http.ErrUseLastResponse }
	return &copy
}
