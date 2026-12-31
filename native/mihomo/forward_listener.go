//go:build velora_forward

package main

import (
	"bufio"
	"bytes"
	"context"
	"errors"
	"io"
	"net"
	"net/http"
	"net/netip"
	"strconv"
	"strings"
	"sync"
	"syscall"
	"time"

	N "github.com/metacubex/mihomo/common/net"
	C "github.com/metacubex/mihomo/constant"
)

const (
	forwardLimit       = 32
	forwardHeaderLimit = 16 << 10
	forwardHandshake   = 15 * time.Second
)

type forwardListener struct {
	port   int
	ctx    context.Context
	done   chan struct{}
	cancel context.CancelFunc
}

func validForwardPort(port int) bool {
	return port == 0 || port >= 1024 && port <= 65535
}

// On Windows, prevent a second application from sharing our active endpoint
// with SO_REUSEADDR. Winsock defines SO_EXCLUSIVEADDRUSE as ~SO_REUSEADDR.
func exclusiveForwardSocket(_, _ string, raw syscall.RawConn) error {
	var optionErr error
	if err := raw.Control(func(fd uintptr) {
		optionErr = syscall.SetsockoptInt(syscall.Handle(fd), syscall.SOL_SOCKET, ^syscall.SO_REUSEADDR, 1)
	}); err != nil {
		return err
	}
	return optionErr
}

func listenForward(parent context.Context, adapter C.ProxyAdapter, port int) (*forwardListener, error) {
	if err := parent.Err(); err != nil {
		return nil, err
	}
	if adapter == nil {
		return nil, errors.New("missing outbound adapter")
	}
	if !validForwardPort(port) {
		return nil, errors.New("invalid local port")
	}
	config := net.ListenConfig{Control: exclusiveForwardSocket}
	ln, err := config.Listen(parent, "tcp4", "127.0.0.1:"+strconv.Itoa(port))
	if err != nil {
		return nil, err
	}
	ctx, cancel := context.WithCancel(parent)
	f := &forwardListener{port: ln.Addr().(*net.TCPAddr).Port, ctx: ctx, done: make(chan struct{}), cancel: cancel}
	go f.serve(ctx, ln, adapter)
	return f, nil
}

func (f *forwardListener) stop() {
	f.cancel()
	<-f.done
}

// Interrupt blocked reads and writes and join the cancellation callback before
// returning ownership to the caller. No per-connection watcher while idle.
func closeOnForwardCancel(ctx context.Context, c io.Closer) func() {
	done := make(chan struct{})
	stop := context.AfterFunc(ctx, func() {
		_ = c.Close()
		close(done)
	})
	return func() {
		if stop() {
			_ = c.Close()
		} else {
			<-done
		}
	}
}

func (f *forwardListener) serve(ctx context.Context, ln net.Listener, adapter C.ProxyAdapter) {
	var workers sync.WaitGroup
	slots := make(chan struct{}, forwardLimit)
	defer close(f.done)
	defer workers.Wait()
	defer closeOnForwardCancel(ctx, ln)()
	defer f.cancel() // A failed accept must also terminate every in-flight tunnel.
	for {
		client, err := ln.Accept()
		if err != nil {
			return
		}
		if ctx.Err() != nil {
			_ = client.Close()
			return
		}
		select {
		case slots <- struct{}{}:
			workers.Go(func() {
				defer func() { <-slots }()
				forwardClient(ctx, client, adapter)
			})
		default:
			_ = client.Close()
		}
	}
}

func forwardClient(ctx context.Context, client net.Conn, adapter C.ProxyAdapter) {
	defer closeOnForwardCancel(ctx, client)()
	deadline := time.Now().Add(forwardHandshake)
	if client.SetDeadline(deadline) != nil {
		return
	}
	r := bufio.NewReaderSize(client, forwardHeaderLimit)
	first, err := r.Peek(1)
	if err != nil {
		return
	}
	var request *http.Request
	var metadata *C.Metadata
	if first[0] == 'C' {
		metadata = readForwardConnect(r)
	} else {
		request, metadata = readForwardHTTP(r)
	}
	if metadata == nil {
		_, _ = io.WriteString(client, "HTTP/1.1 400 Bad Request\r\nConnection: close\r\nContent-Length: 0\r\n\r\n")
		return
	}
	dial, cancel := context.WithDeadline(ctx, deadline)
	upstream, err := adapter.DialContext(dial, metadata)
	cancel()
	if err != nil || upstream == nil {
		forwardBadGateway(client)
		return
	}
	defer closeOnForwardCancel(ctx, upstream)()
	if ctx.Err() != nil {
		return
	}
	if request != nil {
		forwardHTTP(client, upstream, request, deadline)
		return
	}
	if _, err := io.WriteString(client, "HTTP/1.1 200 Connection Established\r\n\r\n"); err != nil || client.SetDeadline(time.Time{}) != nil {
		return
	}
	// Preserve pipelined TLS bytes and let Mihomo propagate half-closes through
	// its connection wrappers. Never forward local proxy headers or dial direct.
	N.Relay(N.WarpConnWithBioReader(client, r), upstream)
}

func forwardBadGateway(client net.Conn) {
	_, _ = io.WriteString(client, "HTTP/1.1 502 Bad Gateway\r\nConnection: close\r\nContent-Length: 0\r\n\r\n")
}

func forwardLine(r *bufio.Reader, remaining *int) (string, bool) {
	raw, err := r.ReadSlice('\n')
	*remaining -= len(raw)
	if err != nil || *remaining < 0 || !bytes.HasSuffix(raw, []byte("\r\n")) {
		return "", false
	}
	for _, b := range raw[:len(raw)-2] {
		if b < ' ' && b != '\t' || b > '~' {
			return "", false
		}
	}
	return string(raw[:len(raw)-2]), true
}

// Parse a deliberately narrow, bodyless CONNECT request. Nothing from the
// incoming header block is reused by the outbound adapter.
func readForwardConnect(r *bufio.Reader) *C.Metadata {
	remaining := forwardHeaderLimit
	request, ok := forwardLine(r, &remaining)
	method, rest, _ := strings.Cut(request, " ")
	authority, version, _ := strings.Cut(rest, " ")
	if !ok || method != "CONNECT" || (version != "HTTP/1.1" && version != "HTTP/1.0") {
		return nil
	}
	meta := forwardDestination(authority, 443)
	if meta == nil {
		return nil
	}
	host := false
	for {
		header, ok := forwardLine(r, &remaining)
		if !ok {
			return nil
		}
		if header == "" {
			if !host && version == "HTTP/1.1" {
				return nil
			}
			return meta
		}
		name, value, found := strings.Cut(header, ":")
		if !found || !forwardFieldName(name) {
			return nil
		}
		switch strings.ToLower(name) {
		case "host":
			if host || !strings.EqualFold(strings.TrimSpace(value), authority) {
				return nil
			}
			host = true
		case "content-length", "transfer-encoding", "upgrade", "expect", "trailer":
			return nil
		}
	}
}

func forwardDestination(authority string, expected uint16) *C.Metadata {
	host, port, err := net.SplitHostPort(authority)
	if err != nil || port != strconv.Itoa(int(expected)) || len(host) > 253 {
		return nil
	}
	m := &C.Metadata{NetWork: C.TCP, Type: C.HTTPS, DstPort: expected}
	if expected == 80 {
		m.Type = C.HTTP
	} else if expected != 443 {
		return nil
	}
	if ip, err := netip.ParseAddr(host); err == nil {
		if ip.Zone() != "" || !publicIP(ip) || ip.Is6() != strings.HasPrefix(authority, "[") {
			return nil
		}
		m.DstIP = ip.Unmap()
		return m
	}
	// Send DNS names as names, without asking the local resolver. Require a
	// nonnumeric suffix to exclude ambiguous legacy IP spellings.
	if strings.HasPrefix(authority, "[") || !forwardHost(host) {
		return nil
	}
	m.Host = strings.ToLower(host)
	return m
}
