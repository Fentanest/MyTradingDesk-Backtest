package netdial

import (
	"context"
	"errors"
	"net"
	"net/http"
	"testing"
)

func TestIPv4NetworkSelection(t *testing.T) {
	for _, tc := range []struct {
		name    string
		network string
		addr    string
		want    string
	}{
		{"hostname", "tcp", "api.example.invalid:8080", "tcp4"},
		{"ipv4 literal", "tcp", "210.107.75.32:8080", "tcp4"},
		{"ipv6 literal", "tcp", "[::1]:8080", "tcp"},
		{"ipv4 mapped ipv6", "tcp", "[::ffff:210.107.75.32]:8080", "tcp4"},
		{"missing port", "tcp", "api.example.invalid", "tcp4"},
		{"tcp4 kept", "tcp4", "[::1]:8080", "tcp4"},
		{"udp kept", "udp", "210.107.75.32:53", "udp"},
		{"unix kept", "unix", "/tmp/socket", "unix"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			if got := IPv4Network(tc.network, tc.addr); got != tc.want {
				t.Fatalf("IPv4Network(%q, %q) = %q, want %q", tc.network, tc.addr, got, tc.want)
			}
		})
	}
}

func TestWrapIPv4DialNarrowsOnlyHostnames(t *testing.T) {
	var gotNetwork, gotAddr string
	wrapped := WrapIPv4Dial(func(_ context.Context, network, addr string) (net.Conn, error) {
		gotNetwork, gotAddr = network, addr
		return nil, nil
	})
	if _, err := wrapped(context.Background(), "tcp", "api.example.invalid:8080"); err != nil {
		t.Fatal(err)
	}
	if gotNetwork != "tcp4" || gotAddr != "api.example.invalid:8080" {
		t.Fatalf("hostname dial = (%q, %q), want (tcp4, api.example.invalid:8080)", gotNetwork, gotAddr)
	}
	if _, err := wrapped(context.Background(), "tcp", "[::1]:8080"); err != nil {
		t.Fatal(err)
	}
	if gotNetwork != "tcp" {
		t.Fatalf("IPv6 literal dial network = %q, want tcp", gotNetwork)
	}
	if _, err := wrapped(context.Background(), "udp", "[::1]:53"); err != nil {
		t.Fatal(err)
	}
	if gotNetwork != "udp" {
		t.Fatalf("udp dial network = %q, want udp", gotNetwork)
	}
}

func TestWrapIPv4DialPropagatesErrors(t *testing.T) {
	want := errors.New("dial failed")
	wrapped := WrapIPv4Dial(func(context.Context, string, string) (net.Conn, error) {
		return nil, want
	})
	if _, err := wrapped(context.Background(), "tcp", "210.107.75.32:8080"); !errors.Is(err, want) {
		t.Fatalf("err = %v, want %v", err, want)
	}
}

func TestWrapIPv4DialNilBase(t *testing.T) {
	if wrap := WrapIPv4Dial(nil); wrap == nil {
		t.Fatal("WrapIPv4Dial(nil) returned nil")
	}
}

func TestIPv4TransportHasDialContext(t *testing.T) {
	transport := IPv4Transport()
	if transport == nil {
		t.Fatal("IPv4Transport returned nil")
	}
	if transport.DialContext == nil {
		t.Fatal("IPv4Transport DialContext is nil")
	}
	if http.DefaultTransport == transport {
		t.Fatal("IPv4Transport shared the DefaultTransport pointer")
	}
}
