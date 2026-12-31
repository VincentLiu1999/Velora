//go:build velora_forward

package main

import (
	"bufio"
	"context"
	"crypto/rand"
	stdtls "crypto/tls"
	"io"
	"net"
	"net/http"
	"testing"
	"time"

	"github.com/metacubex/mihomo/adapter/outbound"
	"github.com/metacubex/mihomo/component/ca"
	"github.com/metacubex/sing-quic/hysteria2"
	"github.com/metacubex/sing/common/auth"
	"github.com/metacubex/sing/common/logger"
	M "github.com/metacubex/sing/common/metadata"
	N "github.com/metacubex/sing/common/network"
	"github.com/metacubex/tls"
)

// This peer terminates the stream itself. Never resolve or dial its destination.
type hyTestPeer struct{ target stdtls.Certificate }

func (hyTestPeer) NewPacketConnection(context.Context, N.PacketConn, M.Metadata) error {
	return net.ErrClosed
}

func (p hyTestPeer) NewConnection(ctx context.Context, conn net.Conn, m M.Metadata) error {
	user, ok := auth.UserFromContext[int](ctx)
	if !ok || user != 1 {
		return net.ErrClosed
	}
	_ = conn.SetDeadline(time.Now().Add(5 * time.Second))
	switch m.Destination.String() {
	case "probe.invalid:443":
		server := stdtls.Server(conn, &stdtls.Config{Certificates: []stdtls.Certificate{p.target}})
		req, err := http.ReadRequest(bufio.NewReader(server))
		if err != nil || req.Host != "probe.invalid" || req.Method != "GET" || req.RequestURI != "/generate_204" {
			return net.ErrClosed
		}
		_, err = io.WriteString(server, "HTTP/1.1 204 No Content\r\n\r\n")
		return err
	case "site.invalid:443":
	default:
		return net.ErrClosed
	}
	var data [4]byte
	if _, err := io.ReadFull(conn, data[:]); err != nil || string(data[:]) != "ping" {
		return net.ErrClosed
	}
	_, err := io.WriteString(conn, "pong")
	return err
}

func TestForwardHysteria2Loopback(t *testing.T) {
	// Trust an ephemeral certificate only in the embedded test process.
	const name = "node.invalid"
	node, _ := checkCertificate(t, name)
	target, roots := checkCertificate(t, "probe.invalid")
	if ca.AddCertificate(string(node.Certificate[0])) != nil {
		t.Fatal("could not trust test certificate")
	}
	defer ca.ResetCertificate()
	peer, err := hysteria2.NewService[int](hysteria2.ServiceOptions{
		Context: t.Context(), Logger: logger.NOP(), Handler: hyTestPeer{target}, UDPDisabled: true,
		TLSConfig: &tls.Config{Certificates: []tls.Certificate{{Certificate: node.Certificate, PrivateKey: node.PrivateKey}}},
	})
	if err != nil {
		t.Fatal("could not create test peer")
	}
	secret := rand.Text()
	peer.UpdateUsers([]int{1}, []string{secret})
	socket, err := net.ListenPacket("udp4", "127.0.0.1:0")
	if err != nil {
		t.Fatal("loopback UDP unavailable")
	}
	defer socket.Close()
	if peer.Start(socket) != nil {
		t.Fatal("could not start test peer")
	}
	defer peer.Close()

	for _, tc := range []struct {
		label, sni, password, reply string
	}{
		{"certificate mismatch", "other.invalid", secret, "HTTP/1.1 502 Bad Gateway\r\nConnection: close\r\nContent-Length: 0\r\n\r\n"},
		{"authentication refused", name, rand.Text(), "HTTP/1.1 502 Bad Gateway\r\nConnection: close\r\nContent-Length: 0\r\n\r\n"},
		{"authenticated stream", name, secret, "HTTP/1.1 200 Connection Established\r\n\r\npong"},
	} {
		t.Run(tc.label, func(t *testing.T) {
			// Only this fixture bypasses node address filtering to use loopback.
			adapter, err := outbound.NewHysteria2(outbound.Hysteria2Option{
				Name: "fixture", Server: "127.0.0.1", Port: socket.LocalAddr().(*net.UDPAddr).Port,
				SNI: tc.sni, Password: tc.password,
			})
			if err != nil {
				t.Fatal("could not create embedded Hysteria2 adapter")
			}
			defer adapter.Close()
			f, err := listenForward(t.Context(), adapter, 0)
			if err != nil {
				t.Fatal("could not start forwarding fixture")
			}
			defer f.stop()
			client := testForwardClient(t, f, syntheticConnect+"ping")
			got := make([]byte, len(tc.reply))
			if _, err := io.ReadFull(client, got); err != nil || string(got) != tc.reply {
				t.Fatal("unexpected Hysteria2 tunnel result")
			}
			if tc.sni == name && tc.password == secret {
				session := forwarding{adapter: adapter, listener: f}
				if got := session.runCheck(1, "probe.invalid", roots, 5*time.Second); got != checkPassed {
					t.Fatalf("Hysteria2 HTTPS check failed: %d", got)
				}
				checkThroughListener(t, f, "probe.invalid", roots)
			}
		})
	}
}
