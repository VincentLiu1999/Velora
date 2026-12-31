//go:build velora_forward

package main

import "C"

import (
	"bufio"
	"context"
	"crypto/tls"
	"crypto/x509"
	"io"
	"sync"
	"time"

	Cst "github.com/metacubex/mihomo/constant"
)

const (
	checkHost       = "www.google.com"
	checkPassed     = 1
	checkTimeout    = -1
	checkConnection = -2
	checkTLS        = -3
	checkResponse   = -4
	checkFailed     = -5
	checkCancelled  = -6
)

// A cancellation can reach Go before the new Rust worker has even started.
// Retire its serial in that case. Never wait on the adapter from the UI thread.
type forwardCheck struct {
	sync.Mutex
	latest int32
	cancel context.CancelFunc
}

func (c *forwardCheck) abort(serial int32) {
	c.Lock()
	defer c.Unlock()
	if serial == c.latest && c.cancel != nil {
		c.cancel()
	} else if serial > c.latest && c.cancel == nil {
		c.latest = serial
	}
}

//export VeloraForwardAbortCheck
func VeloraForwardAbortCheck(id, serial C.int) {
	if f := reservation(id); f != nil {
		f.check.abort(int32(serial))
	}
}

//export VeloraForwardCheck
func VeloraForwardCheck(id, serial C.int) (result C.int) {
	defer func() {
		if recover() != nil {
			result = checkFailed
		}
	}()
	f := reservation(id)
	if f == nil {
		return checkFailed
	}
	return C.int(f.runCheck(int32(serial), checkHost, nil, forwardHandshake))
}

func (f *forwarding) runCheck(serial int32, host string, roots *x509.CertPool, budget time.Duration) int {
	// Release cancels first, then waits here before closing the shared adapter.
	// The listener independently cancels its children if Accept fails.
	f.worker.Lock()
	defer f.worker.Unlock()
	if f.listener == nil || f.adapter == nil || f.listener.ctx.Err() != nil || serial <= 0 {
		return checkFailed
	}
	c := &f.check
	c.Lock()
	if serial <= c.latest {
		c.Unlock()
		return checkCancelled
	}
	ctx, cancel := context.WithTimeout(f.listener.ctx, budget)
	c.latest, c.cancel = serial, cancel
	c.Unlock()
	defer func() {
		cancel()
		c.Lock()
		c.cancel = nil
		c.Unlock()
	}()
	result := checkHTTPS(ctx, f.adapter, host, roots)
	deadline, _ := ctx.Deadline()
	if ctx.Err() == context.Canceled {
		return checkCancelled
	}
	if ctx.Err() == context.DeadlineExceeded || !time.Now().Before(deadline) {
		return checkTimeout
	}
	return result
}

// Use the same pinned adapter, not the system proxy, a re-opened loopback port
// or a general HTTP client. Only test fixtures supply a private root pool.
func checkHTTPS(ctx context.Context, adapter Cst.ProxyAdapter, host string, roots *x509.CertPool) int {
	deadline, ok := ctx.Deadline()
	target := forwardDestination(host+":443", 443)
	if !ok || ctx.Err() != nil || target == nil || target.Host != host {
		return checkFailed
	}
	stream, err := adapter.DialContext(ctx, target)
	if err != nil || stream == nil {
		return checkConnection
	}
	defer closeOnForwardCancel(ctx, stream)()
	if stream.SetDeadline(deadline) != nil {
		return checkFailed
	}
	secure := tls.Client(stream, &tls.Config{
		ServerName: host, RootCAs: roots, MinVersion: tls.VersionTLS12,
		NextProtos: []string{"http/1.1"},
	})
	if secure.HandshakeContext(ctx) != nil {
		return checkTLS
	}
	if _, err := io.WriteString(secure, "GET /generate_204 HTTP/1.1\r\nHost: "+host+"\r\nConnection: close\r\n\r\n"); err != nil {
		return checkConnection
	}
	// A login page or other 2xx document is not a successful connectivity check.
	_, code, fields := readForwardHead(bufio.NewReaderSize(secure, forwardHeaderLimit))
	if fields == nil || code != 204 || fields["Transfer-Encoding"] != nil {
		return checkResponse
	}
	// Tolerate a redundant zero only on this private, never-reused socket.
	// Ordinary forwarded 204s still reject any framing header.
	if lengths := fields.Values("Content-Length"); lengths != nil && (len(lengths) != 1 || lengths[0] != "0") {
		return checkResponse
	}
	return checkPassed
}
