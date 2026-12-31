//go:build velora_forward

package main

import (
	"bufio"
	"context"
	"crypto/ecdsa"
	"crypto/elliptic"
	"crypto/rand"
	"crypto/tls"
	"crypto/x509"
	"io"
	"math/big"
	"net"
	"net/http"
	"net/http/httptest"
	"strings"
	"sync/atomic"
	"testing"
	"time"

	"github.com/metacubex/mihomo/adapter/outbound"
	"github.com/metacubex/mihomo/component/ca"
)

func checkCertificate(t *testing.T, name string) (tls.Certificate, *x509.CertPool) {
	t.Helper()
	key, err := ecdsa.GenerateKey(elliptic.P256(), rand.Reader)
	if err != nil {
		t.Fatal("could not generate test key")
	}
	cert := &x509.Certificate{
		SerialNumber: big.NewInt(1), DNSNames: []string{name},
		NotBefore: time.Now().Add(-time.Hour), NotAfter: time.Now().Add(time.Hour),
		ExtKeyUsage: []x509.ExtKeyUsage{x509.ExtKeyUsageServerAuth},
	}
	der, err := x509.CreateCertificate(rand.Reader, cert, cert, &key.PublicKey, key)
	if err != nil {
		t.Fatal("could not issue test certificate")
	}
	leaf, err := x509.ParseCertificate(der)
	if err != nil {
		t.Fatal("could not parse test certificate")
	}
	pool := x509.NewCertPool()
	pool.AddCert(leaf)
	return tls.Certificate{Certificate: [][]byte{der}, PrivateKey: key}, pool
}

func TestForwardCheckThroughVerifiedNode(t *testing.T) {
	cert, roots := checkCertificate(t, "site.invalid")
	var calls atomic.Int32
	// Serve the synthetic destination *inside* the verified proxy tunnel.
	// Neither the test node nor the destination ever opens an outbound socket.
	responses := make(chan string, 1)
	proxy := httptest.NewTLSServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		calls.Add(1)
		if r.TLS == nil || r.Method != "CONNECT" || r.Host != "site.invalid:443" {
			w.WriteHeader(403)
			return
		}
		conn, _, err := w.(http.Hijacker).Hijack()
		if err != nil {
			return
		}
		defer conn.Close()
		_ = conn.SetDeadline(time.Now().Add(5 * time.Second))
		_, _ = io.WriteString(conn, "HTTP/1.1 200 OK\r\n\r\n")
		server := tls.Server(conn, &tls.Config{Certificates: []tls.Certificate{cert}})
		req, err := http.ReadRequest(bufio.NewReader(server))
		if err != nil {
			return // Untrusted destination or cancellation.
		}
		if server.ConnectionState().ServerName != "site.invalid" || req.Method != "HEAD" || req.Host != "site.invalid" || req.RequestURI != "/" || !req.Close || len(req.Header) != 1 || req.Header.Get("Connection") != "close" || req.Body != http.NoBody {
			t.Error("unexpected target, headers or payload")
			return
		}
		select {
		case reply := <-responses:
			_, _ = io.WriteString(server, reply)
		default:
			t.Error("unexpected request or retry")
		}
	}))
	defer proxy.Close()
	if ca.AddCertificate(string(proxy.Certificate().Raw)) != nil {
		t.Fatal("test node certificate rejected")
	}
	defer ca.ResetCertificate()
	adapter, err := outbound.NewHttp(outbound.HttpOption{
		Name: "fixture", Server: "127.0.0.1", Port: proxy.Listener.Addr().(*net.TCPAddr).Port, TLS: true,
	})
	if err != nil {
		t.Fatal("could not create node")
	}
	defer adapter.Close()
	listener, err := listenForward(t.Context(), adapter, 0)
	if err != nil {
		t.Fatal("could not listen")
	}
	defer listener.stop()
	f := forwarding{adapter: adapter, listener: listener}
	if calls.Load() != 0 || f.runCheck(1, "site.invalid", x509.NewCertPool(), time.Second*5) != checkTLS {
		t.Fatal("unsolicited check or untrusted destination accepted")
	}
	for i, tc := range []struct {
		reply string
		want  int
	}{
		{"HTTP/1.1 103 Early Hints\r\n\r\nHTTP/1.1 200 OK\r\nContent-Length: 999\r\n\r\n", checkPassed},
		{"HTTP/1.1 204 No Content\r\n\r\n", checkPassed},
		{"HTTP/1.1 302 Found\r\nLocation: https://other.invalid/\r\n\r\n", checkResponse},
		{"HTTP/1.1 403 Forbidden\r\n\r\n", checkResponse},
		{"HTTP/1.1 200 OK\r\nX: " + strings.Repeat("x", forwardHeaderLimit) + "\r\n\r\n", checkResponse},
		{"HTTP/1.1 200 OK\r\n", checkResponse},
	} {
		responses <- tc.reply
		got := f.runCheck(int32(i+2), "site.invalid", roots, 5*time.Second)
		if got != tc.want || calls.Load() != int32(i+2) || len(responses) != 0 {
			t.Fatalf("case %d: unexpected check outcome %d or dial count", i, got)
		}
	}
}

func TestForwardCheckCancellationAndTimeout(t *testing.T) {
	ctx, cancel := context.WithCancel(t.Context())
	defer cancel()
	listener, mock := testForwardProxy(t, ctx)
	adapter, err := outbound.NewHttp(outbound.HttpOption{
		Name: "fixture", Server: "127.0.0.1", Port: mock.Addr().(*net.TCPAddr).Port,
	})
	if err != nil {
		t.Fatal("could not create node")
	}
	defer adapter.Close()
	f := forwarding{adapter: adapter, listener: listener}
	f.check.abort(1)
	if f.runCheck(1, "site.invalid", nil, time.Second) != checkCancelled {
		t.Fatal("a cancelled worker started")
	}
	for serial := int32(2); serial <= 5; serial++ {
		done := make(chan int, 1)
		budget := 5 * time.Second
		if serial == 4 {
			budget = 500 * time.Millisecond
		}
		go func() { done <- f.runCheck(serial, "site.invalid", nil, budget) }()
		conn, _ := acceptForwardProxy(t, mock)
		f.check.abort(serial - 1)
		want := checkCancelled
		switch serial {
		case 2:
			f.check.abort(serial)
		case 3:
			_, _ = io.WriteString(conn, "HTTP/1.1 403 Forbidden\r\n\r\n")
			want = checkConnection
		case 4:
			want = checkTimeout
		case 5:
			_, _ = io.WriteString(conn, "HTTP/1.1 200 OK\r\n\r\n")
			if _, err := io.ReadFull(conn, make([]byte, 1)); err != nil {
				t.Fatal("destination handshake not started")
			}
			cancel()
		}
		select {
		case got := <-done:
			if got != want {
				t.Fatalf("check %d returned %d instead of %d", serial, got, want)
			}
		case <-time.After(3 * time.Second):
			t.Fatal("check did not drain")
		}
		_ = conn.Close()
	}
	if f.runCheck(6, "site.invalid", nil, time.Second) != checkFailed {
		t.Fatal("check started after shutdown")
	}
}
