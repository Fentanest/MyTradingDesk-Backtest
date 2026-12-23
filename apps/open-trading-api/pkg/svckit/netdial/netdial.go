// Package netdial provides IPv4-only outbound dialing for containers whose
// deployed network has no IPv6 address, so AAAA lookups at an unreachable
// resolver do not stall every new broker connection. Explicit IPv6 literals
// keep their original network.
package netdial

import (
	"context"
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

// IPv4Transport clones http.DefaultTransport (or falls back to an empty
// transport) and installs the IPv4-only dialer.
func IPv4Transport() *http.Transport {
	base, ok := http.DefaultTransport.(*http.Transport)
	if !ok {
		base = &http.Transport{}
	}
	t := base.Clone()
	t.DialContext = WrapIPv4Dial(t.DialContext)
	return t
}
