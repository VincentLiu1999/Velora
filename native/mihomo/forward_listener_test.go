//go:build velora_forward

package main

import (
	"bufio"
	"context"
	"errors"
	"io"
	"net"
	"net/http"
	"strconv"
	"strings"
	"sync/atomic"
	"testing"
	"time"

	"github.com/metacubex/mihomo/adapter/outbound"
	C "github.com/metacubex/mihomo/constant"
)

const syntheticConnect = "CONNECT site.invalid:443 HTTP/1.1\r\nHost: site.invalid:443\r\nX-Local-Only: discarded\r\n\r\n"

func testForwardClient(t *testing.T, f *forwardListener, request string) *net.TCPConn {
	t.Helper()
	conn, err := net.DialTimeout("tcp4", net.JoinHostPort("127.0.0.1", strconv.Itoa(f.port)), 3*time.Second)
	if err != nil {
		t.Fatal("loopback client connection failed")
	}
	t.Cleanup(func() { _ = conn.Close() })
	_ = conn.SetDeadline(time.Now().Add(5 * time.Second))
	if _, err := io.WriteString(conn, request); err != nil {
		t.Fatal("loopback request failed")
	}
	return conn.(*net.TCPConn)
}

func testForwardProxy(t *testing.T, ctx context.Context) (*forwardListener, *net.TCPListener) {
	t.Helper()
	mock, err := net.ListenTCP("tcp4", &net.TCPAddr{IP: net.IPv4(127, 0, 0, 1)})
	if err != nil {
		t.Fatal("mock proxy unavailable")
	}
	t.Cleanup(func() { _ = mock.Close() })
	adapter, err := outbound.NewHttp(outbound.HttpOption{
		Name: "fixture", Server: "127.0.0.1", Port: mock.Addr().(*net.TCPAddr).Port,
	})
	if err != nil {
		t.Fatal("could not create embedded HTTP adapter")
	}
	t.Cleanup(func() { _ = adapter.Close() })
	f, err := listenForward(ctx, adapter, 0)
	if err != nil || f.port <= 0 {
		t.Fatal("forwarding fixture did not start")
	}
	t.Cleanup(f.stop)
	return f, mock
}

func acceptForwardProxy(t *testing.T, mock *net.TCPListener) (*net.TCPConn, *bufio.Reader) {
	t.Helper()
	_ = mock.SetDeadline(time.Now().Add(5 * time.Second))
	remote, err := mock.AcceptTCP()
	if err != nil {
		t.Fatal("embedded adapter did not contact the mock proxy")
	}
	t.Cleanup(func() { _ = remote.Close() })
	_ = remote.SetDeadline(time.Now().Add(5 * time.Second))
	r := bufio.NewReader(remote)
	request, err := http.ReadRequest(r)
	if err != nil || request.Method != "CONNECT" || request.RequestURI != "site.invalid:443" || request.Host != request.RequestURI || request.Header.Get("X-Local-Only") != "" {
		t.Fatal("unexpected outbound handshake")
	}
	return remote, r
}

func TestForwardListenerEmbeddedConnect(t *testing.T) {
	f, mock := testForwardProxy(t, t.Context())
	client := testForwardClient(t, f, syntheticConnect+"early client bytes")
	remote, reader := acceptForwardProxy(t, mock)
	_, _ = io.WriteString(remote, "HTTP/1.1 200 OK\r\n\r\nearly server bytes")
	const want = "HTTP/1.1 200 Connection Established\r\n\r\nearly server bytes"
	got := make([]byte, len(want))
	if _, err := io.ReadFull(client, got); err != nil || string(got) != want {
		t.Fatal("server bytes lost at the CONNECT boundary")
	}
	_, _ = io.WriteString(client, " and more")
	if client.CloseWrite() != nil {
		t.Fatal("client half-close failed")
	}
	if data, err := io.ReadAll(reader); err != nil || string(data) != "early client bytes and more" {
		t.Fatal("missing bytes or half-close at the upstream proxy")
	}
	_, _ = io.WriteString(remote, "final reply")
	_ = remote.CloseWrite()
	if data, err := io.ReadAll(client); err != nil || string(data) != "final reply" {
		t.Fatal("downstream half closed before the final reply")
	}

	client = testForwardClient(t, f, syntheticConnect)
	remote, _ = acceptForwardProxy(t, mock)
	_, _ = io.WriteString(remote, "HTTP/1.1 403 Refused\r\nX-Private: synthetic\r\n\r\n")
	if data, err := io.ReadAll(client); err != nil || string(data) != "HTTP/1.1 502 Bad Gateway\r\nConnection: close\r\nContent-Length: 0\r\n\r\n" {
		t.Fatal("upstream refusal was not reduced to a generic error")
	}
}

type rejectForwardDials struct {
	C.ProxyAdapter
	count atomic.Int32
}

func (a *rejectForwardDials) DialContext(context.Context, *C.Metadata) (C.Conn, error) {
	a.count.Add(1)
	return nil, errors.New("unexpected dial")
}

func TestForwardExclusivePortAndRebind(t *testing.T) {
	a := &rejectForwardDials{}
	for _, port := range []int{-1, 1, 1023, 65536} {
		if f, err := listenForward(t.Context(), a, port); err == nil || f != nil {
			t.Fatal("invalid local port accepted")
		}
	}
	if !validForwardPort(1024) || !validForwardPort(65535) {
		t.Fatal("boundary port rejected")
	}
	first, err := listenForward(t.Context(), a, 0)
	if err != nil {
		t.Fatal("automatic port unavailable")
	}
	defer first.stop()
	if other, err := listenForward(t.Context(), a, first.port); err == nil || other != nil {
		t.Fatal("shared or silently replaced an occupied port")
	}
	first.stop()
	fixed, err := listenForward(t.Context(), a, first.port)
	if err != nil || fixed.port != first.port {
		t.Fatal("failed to bind the exact released port")
	}
	defer fixed.stop()
	client := testForwardClient(t, fixed, syntheticConnect)
	if data, err := io.ReadAll(client); err != nil || !strings.HasPrefix(string(data), "HTTP/1.1 502 ") || a.count.Load() != 1 {
		t.Fatal("fixed port did not use the selected adapter")
	}
}

func TestForwardListenerRestrictions(t *testing.T) {
	a := &rejectForwardDials{}
	f, err := listenForward(t.Context(), a, 0)
	if err != nil {
		t.Fatal("could not bind local proxy")
	}
	defer f.stop()
	for _, host := range []string{
		"localhost", "host.localhost", "host.local", "host.internal", "router.home.arpa", "single", "127.0.0.1", "127.1", "0177.0.0.1", "192.168.0.1", "198.18.0.1", "169.254.169.254",
		"[::1]", "[::ffff:127.0.0.1]", "[fe80::1%1]", "[host.invalid]", "-x.invalid", "x-.invalid", "x..invalid", "x.invalid.", "a.123", "u@x.invalid", "x.invalid/", "x%20.invalid", "x☃.invalid", strings.Repeat("a", 64) + ".invalid",
	} {
		if forwardDestination(host+":443", 443) != nil || forwardDestination(host+":80", 80) != nil {
			t.Fatal("unsafe target accepted")
		}
	}
	for _, request := range []string{
		strings.ReplaceAll(syntheticConnect, ":443", ":80"),
		strings.ReplaceAll(syntheticConnect, ":443", ":0443"),
		strings.ReplaceAll(syntheticConnect, "site.invalid", "127.0.0.1"),
		strings.Replace(syntheticConnect, "CONNECT", "GET", 1),
		strings.Replace(syntheticConnect, "Host: site", "Host: other", 1),
		strings.Replace(syntheticConnect, "X-Local-Only: discarded", "Host: site.invalid:443", 1),
		strings.Replace(syntheticConnect, "X-Local-Only: discarded", "Content-Length: 9", 1),
		strings.Replace(syntheticConnect, "X-Local-Only: discarded", "Transfer-Encoding: chunked", 1),
		strings.Replace(syntheticConnect, "discarded", "a\x00b", 1),
		strings.ReplaceAll(syntheticConnect, "\r\n", "\n"),
		"CONNECT site.invalid:443 HTTP/1.1\r\n\r\n",
	} {
		client := testForwardClient(t, f, request)
		if data, err := io.ReadAll(client); err != nil || !strings.HasPrefix(string(data), "HTTP/1.1 400 ") {
			t.Fatal("invalid handshake not refused")
		}
		_ = client.Close()
	}
	if a.count.Load() != 0 {
		t.Fatal("a rejected request triggered an outbound dial")
	}
	for _, value := range []string{strings.Repeat("x", forwardHeaderLimit), strings.Repeat("x\r\nX: ", forwardHeaderLimit/5)} {
		input := strings.Replace(syntheticConnect, "discarded", value, 1)
		if readForwardConnect(bufio.NewReaderSize(strings.NewReader(input), forwardHeaderLimit)) != nil {
			t.Fatal("oversized headers accepted")
		}
	}
}

func TestForwardListenerDrainsOnCancellation(t *testing.T) {
	ctx, cancel := context.WithCancel(t.Context())
	defer cancel()
	f, mock := testForwardProxy(t, ctx)
	active := testForwardClient(t, f, syntheticConnect)
	remote, _ := acceptForwardProxy(t, mock)
	_, _ = io.WriteString(remote, "HTTP/1.1 200 OK\r\n\r\n")
	if response, err := http.ReadResponse(bufio.NewReader(active), nil); err != nil || response.StatusCode != 200 {
		t.Fatal("expected active tunnel")
	}
	opening := testForwardClient(t, f, syntheticConnect)
	waiting, _ := acceptForwardProxy(t, mock) // Hold the outbound handshake open.
	partial := testForwardClient(t, f, "CONNECT ")
	cancel()
	select {
	case <-f.done:
	case <-time.After(3 * time.Second):
		t.Fatal("listener did not drain on cancellation")
	}
	f.stop()
	f.stop()
	for _, conn := range []net.Conn{active, remote, opening, waiting, partial} {
		_, err := io.Copy(io.Discard, conn)
		var timeout net.Error
		if errors.As(err, &timeout) && timeout.Timeout() {
			t.Fatal("connection survived cancellation")
		}
	}
	if next, err := listenForward(ctx, &rejectForwardDials{}, 0); next != nil || !errors.Is(err, context.Canceled) {
		t.Fatal("started a listener with an already canceled context")
	}
}
