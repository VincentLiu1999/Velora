//go:build velora_forward

package main

import (
	"bufio"
	"io"
	"net"
	"net/http"
	"net/http/httptest"
	"testing"
	"time"
	"unsafe"

	"github.com/metacubex/mihomo/adapter/outbound"
	"github.com/metacubex/mihomo/component/ca"
)

func TestForwardReservationAndCoreStop(t *testing.T) {
	if VeloraForwardReserve() != 0 || VeloraMihomoStart() != ok {
		t.Fatal("expected stopped then ready core")
	}
	old := VeloraForwardReserve()
	if old <= 0 || VeloraForwardReserve() != 0 {
		t.Fatal("expected exclusive slot")
	}
	bad := []byte(`{"kind":"direct"}`)
	if VeloraForwardOpen(old, unsafe.Pointer(&bad[0]), 17, 0) != -1 {
		t.Fatal("invalid selection accepted")
	}
	VeloraForwardCancel(old)
	VeloraForwardRelease(old)
	id := VeloraForwardReserve()
	f := reservation(id)
	VeloraForwardCancel(old)
	VeloraForwardRelease(old)
	if f == nil || f.ctx.Err() != nil {
		t.Fatal("stale request affected new slot")
	}
	stopped := make(chan bool, 1)
	go func() { stopped <- VeloraMihomoStop() == ok }()
	select {
	case <-f.ctx.Done():
	case <-time.After(3 * time.Second):
		t.Fatal("stop did not signal pending startup")
	}
	if VeloraForwardReserve() != 0 || VeloraForwardOpen(id, unsafe.Pointer(&bad[0]), 17, 0) != -3 {
		t.Fatal("pending work allowed after stop")
	}
	VeloraForwardRelease(id)
	select {
	case success := <-stopped:
		if !success {
			t.Fatal("core shutdown failed")
		}
	case <-time.After(3 * time.Second):
		t.Fatal("lease not drained")
	}
	assertStopped(t)
}

func TestForwardVerifiedTLSAndCoreShutdown(t *testing.T) {
	// The synthetic CA lives only in this Go test process. No certificate is
	// installed in Windows. Neither the node nor the destination needs DNS.
	upstream := httptest.NewTLSServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if r.Method != http.MethodConnect || r.Host != "site.invalid:443" || r.TLS == nil {
			w.WriteHeader(http.StatusForbidden)
			return
		}
		conn, buf, err := w.(http.Hijacker).Hijack()
		if err != nil {
			return
		}
		defer conn.Close()
		_ = conn.SetDeadline(time.Now().Add(5 * time.Second))
		_, _ = io.WriteString(conn, "HTTP/1.1 200 OK\r\n\r\n")
		_, _ = io.Copy(conn, buf.Reader)
	}))
	defer upstream.Close()
	if VeloraMihomoStart() != ok {
		t.Fatal("could not start test core")
	}
	defer func() {
		if session.active {
			VeloraMihomoStop()
		}
	}()
	if err := ca.AddCertificate(string(upstream.Certificate().Raw)); err != nil {
		t.Fatal("test certificate rejected")
	}
	defer ca.ResetCertificate()
	id := VeloraForwardReserve()
	f := reservation(id)
	if f == nil {
		t.Fatal("no forwarding slot")
	}
	defer VeloraForwardRelease(id)
	// Only this fixture can inject a loopback upstream; production rejects it.
	adapter, err := outbound.NewHttp(outbound.HttpOption{
		Name: "fixture", Server: "127.0.0.1", Port: upstream.Listener.Addr().(*net.TCPAddr).Port, TLS: true,
	})
	if err != nil {
		t.Fatal("could not construct TLS fixture")
	}
	f.adapter = adapter
	f.listener, err = listenForward(f.ctx, adapter, 0)
	if err != nil {
		t.Fatal("could not bind fixture")
	}
	client := testForwardClient(t, f.listener, syntheticConnect+"payload")
	reader := bufio.NewReader(client)
	response, err := http.ReadResponse(reader, nil)
	if err != nil || response.StatusCode != 200 {
		t.Fatal("verified TLS tunnel failed")
	}
	var data [7]byte
	if _, err := io.ReadFull(reader, data[:]); err != nil || string(data[:]) != "payload" {
		t.Fatal("TLS echo failed")
	}
	stopped := make(chan bool, 1)
	go func() { stopped <- VeloraMihomoStop() == ok }()
	select {
	case <-f.listener.done:
	case <-time.After(3 * time.Second):
		t.Fatal("core stop did not drain live tunnel")
	}
	if VeloraForwardWait(id) != 0 {
		t.Fatal("unexpected stop result")
	}
	VeloraForwardRelease(id)
	select {
	case success := <-stopped:
		if !success {
			t.Fatal("core stop failed")
		}
	case <-time.After(3 * time.Second):
		t.Fatal("core worker still waiting")
	}
	assertStopped(t)
}
