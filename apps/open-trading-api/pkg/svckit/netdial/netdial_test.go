package netdial

import (
	"context"
	"crypto/tls"
	"encoding/binary"
	"errors"
	"net"
	"net/http"
	"reflect"
	"strconv"
	"sync/atomic"
	"testing"
	"time"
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

func TestDialContextConnectsIPv4(t *testing.T) {
	listener, err := net.Listen("tcp4", "127.0.0.1:0")
	if err != nil {
		t.Fatal(err)
	}
	defer listener.Close()
	accepted := make(chan struct{}, 1)
	go func() {
		conn, err := listener.Accept()
		if err == nil {
			accepted <- struct{}{}
			_ = conn.Close()
		}
	}()
	ctx, cancel := context.WithTimeout(context.Background(), 2*time.Second)
	defer cancel()
	conn, err := DialContext(ctx, "tcp", listener.Addr().String())
	if err != nil {
		t.Fatalf("DialContext: %v", err)
	}
	_ = conn.Close()
	select {
	case <-accepted:
	case <-time.After(2 * time.Second):
		t.Fatal("listener did not accept the dialed connection")
	}
}

func TestTransportClonesAndPreservesConfig(t *testing.T) {
	var gotNetwork, gotAddr string
	wantErr := errors.New("stub dial")
	base := &http.Transport{
		MaxIdleConns:      7,
		IdleConnTimeout:   42 * time.Second,
		DisableKeepAlives: true,
		ForceAttemptHTTP2: false,
		DialContext: func(_ context.Context, network, addr string) (net.Conn, error) {
			gotNetwork, gotAddr = network, addr
			return nil, wantErr
		},
	}
	clone := Transport(base)
	if clone == base {
		t.Fatal("Transport returned the base pointer")
	}
	if clone.MaxIdleConns != 7 || clone.IdleConnTimeout != 42*time.Second ||
		!clone.DisableKeepAlives || clone.ForceAttemptHTTP2 {
		t.Fatalf("clone did not preserve base config: %#v", clone)
	}
	if clone.DialContext == nil {
		t.Fatal("clone DialContext is nil")
	}
	_, err := clone.DialContext(context.Background(), "tcp", "api.example.invalid:9443")
	if !errors.Is(err, wantErr) {
		t.Fatalf("clone dial err = %v, want %v", err, wantErr)
	}
	if gotNetwork != "tcp4" || gotAddr != "api.example.invalid:9443" {
		t.Fatalf("clone dial = (%q, %q), want (tcp4, api.example.invalid:9443)", gotNetwork, gotAddr)
	}
	if _, err := base.DialContext(context.Background(), "tcp", "api.example.invalid:9443"); !errors.Is(err, wantErr) || gotNetwork != "tcp" {
		t.Fatalf("base transport dial was mutated: network=%q err=%v", gotNetwork, err)
	}
	if nilTransport := Transport(nil); nilTransport == nil || nilTransport.DialContext == nil {
		t.Fatal("Transport(nil) must return a usable transport")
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
	if !reflect.DeepEqual(transport.TLSClientConfig, http.DefaultTransport.(*http.Transport).TLSClientConfig) {
		t.Fatal("IPv4Transport did not clone DefaultTransport")
	}
}

func TestSingleUseHTTPClient(t *testing.T) {
	base := &http.Transport{MaxIdleConns: 5, DisableKeepAlives: false, ForceAttemptHTTP2: true}
	base.TLSNextProto = map[string]func(string, *tls.Conn) http.RoundTripper{"h2": nil}
	client := &http.Client{Transport: base, Timeout: 3 * time.Second}
	got := SingleUseHTTPClient(client)
	if got == client {
		t.Fatal("SingleUseHTTPClient returned the input pointer")
	}
	if got.Timeout != 3*time.Second {
		t.Fatalf("timeout not preserved: %v", got.Timeout)
	}
	tr, ok := got.Transport.(*http.Transport)
	if !ok {
		t.Fatalf("transport type = %T", got.Transport)
	}
	if tr == base || !tr.DisableKeepAlives || tr.ForceAttemptHTTP2 || tr.DialContext == nil || len(tr.TLSNextProto) != 0 || tr.TLSNextProto == nil {
		t.Fatalf("hardened transport invalid: %#v", tr)
	}
	if tr.MaxIdleConns != 5 {
		t.Fatalf("clone config lost: MaxIdleConns=%d", tr.MaxIdleConns)
	}
	if base.DisableKeepAlives || !base.ForceAttemptHTTP2 || len(base.TLSNextProto) != 1 {
		t.Fatal("base transport was mutated")
	}
	req, _ := http.NewRequest(http.MethodGet, "http://example.invalid", nil)
	if err := got.CheckRedirect(req, nil); !errors.Is(err, http.ErrUseLastResponse) {
		t.Fatalf("CheckRedirect err = %v, want ErrUseLastResponse", err)
	}
	mock := roundTripFunc(func(*http.Request) (*http.Response, error) { return nil, nil })
	withMock := SingleUseHTTPClient(&http.Client{Transport: mock})
	if _, ok := withMock.Transport.(roundTripFunc); !ok {
		t.Fatalf("mock transport replaced: %T", withMock.Transport)
	}
	if nilClient := SingleUseHTTPClient(&http.Client{}); nilClient.Transport == nil {
		t.Fatal("nil transport not hardened")
	} else if tr, ok := nilClient.Transport.(*http.Transport); !ok || !tr.DisableKeepAlives || tr.ForceAttemptHTTP2 {
		t.Fatalf("default transport not hardened: %#v", nilClient.Transport)
	}
}

type roundTripFunc func(*http.Request) (*http.Response, error)

func (f roundTripFunc) RoundTrip(r *http.Request) (*http.Response, error) { return f(r) }

// The deployed containers reach DNS through a path that never answers AAAA.
// This reproduces the stall with a loopback UDP resolver: A is answered at
// once and AAAA is dropped. The IPv4 dial must finish without any AAAA query;
// the untouched "tcp" network must emit one and fail within the deadline.
func TestIPv4DialDropsAAAAOnUnansweredResolver(t *testing.T) {
	tcpListener, err := net.Listen("tcp4", "127.0.0.1:0")
	if err != nil {
		t.Fatal(err)
	}
	defer tcpListener.Close()
	go func() {
		for {
			conn, err := tcpListener.Accept()
			if err != nil {
				return
			}
			_ = conn.Close()
		}
	}()
	port := strconv.Itoa(tcpListener.Addr().(*net.TCPAddr).Port)
	addr := "fixture.invalid:" + port

	dnsConn, err := net.ListenUDP("udp4", &net.UDPAddr{IP: net.IPv4(127, 0, 0, 1)})
	if err != nil {
		t.Fatal(err)
	}
	var queriesA, queriesAAAA atomic.Int32
	stopped := make(chan struct{})
	go func() {
		defer close(stopped)
		serveMockDNS(dnsConn, &queriesA, &queriesAAAA)
	}()
	defer func() {
		_ = dnsConn.Close()
		<-stopped
	}()

	resolver := &net.Resolver{
		PreferGo: true,
		Dial: func(ctx context.Context, _, _ string) (net.Conn, error) {
			return (&net.Dialer{}).DialContext(ctx, "udp4", dnsConn.LocalAddr().String())
		},
	}
	base := &net.Dialer{Timeout: 2 * time.Second, Resolver: resolver}
	ipv4Dial := WrapIPv4Dial(base.DialContext)

	ctx, cancel := context.WithTimeout(context.Background(), 2*time.Second)
	defer cancel()
	started := time.Now()
	conn, err := ipv4Dial(ctx, "tcp", addr)
	elapsed := time.Since(started)
	if err != nil {
		t.Fatalf("IPv4 dial failed: %v (A=%d AAAA=%d)", err, queriesA.Load(), queriesAAAA.Load())
	}
	_ = conn.Close()
	if elapsed >= 200*time.Millisecond {
		t.Fatalf("IPv4 dial took %v; the A answer alone must complete immediately", elapsed)
	}
	if queriesA.Load() == 0 {
		t.Fatal("mock resolver saw no A query")
	}
	if got := queriesAAAA.Load(); got != 0 {
		t.Fatalf("IPv4 dial emitted %d AAAA queries", got)
	}

	// Control: the original "tcp" network asks AAAA, gets nothing, and stalls.
	queriesA.Store(0)
	queriesAAAA.Store(0)
	short, cancelShort := context.WithTimeout(context.Background(), 300*time.Millisecond)
	defer cancelShort()
	if conn, err := base.DialContext(short, "tcp", addr); err == nil {
		_ = conn.Close()
		t.Fatal("unmodified tcp dial unexpectedly succeeded while AAAA was dropped")
	}
	if queriesAAAA.Load() == 0 {
		t.Fatal("control tcp dial did not emit an AAAA query")
	}
}

func serveMockDNS(conn *net.UDPConn, queriesA, queriesAAAA *atomic.Int32) {
	buf := make([]byte, 512)
	for {
		n, from, err := conn.ReadFromUDP(buf)
		if err != nil {
			return
		}
		if n < 12 {
			continue
		}
		query := append([]byte(nil), buf[:n]...)
		offset := 12
		for offset < len(query) && query[offset] != 0 {
			offset += int(query[offset]) + 1
		}
		if offset+5 > len(query) {
			continue
		}
		qtype := binary.BigEndian.Uint16(query[offset+1 : offset+3])
		switch qtype {
		case 1: // A
			queriesA.Add(1)
			response := append([]byte(nil), query[:offset+5]...)
			response[2], response[3] = 0x81, 0x80          // response, recursion available, no error
			binary.BigEndian.PutUint16(response[6:8], 1)   // ANCOUNT
			binary.BigEndian.PutUint16(response[8:10], 0)  // NSCOUNT
			binary.BigEndian.PutUint16(response[10:12], 0) // ARCOUNT
			// Compressed name pointer, A/IN, TTL 60, RDLENGTH 4, 127.0.0.1.
			response = append(response, 0xC0, 0x0C, 0, 1, 0, 1, 0, 0, 0, 60, 0, 4, 127, 0, 0, 1)
			_, _ = conn.WriteToUDP(response, from)
		case 28: // AAAA: drop, like the deployed resolver path
			queriesAAAA.Add(1)
		}
	}
}
