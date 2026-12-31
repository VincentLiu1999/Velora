//go:build velora_forward

package main

import (
	"bufio"
	"bytes"
	"context"
	"errors"
	"io"
	"net"
	"net/netip"
	"strings"
	"sync"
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
	done   chan struct{}
	cancel context.CancelFunc
}

func listenForward(parent context.Context, adapter C.ProxyAdapter) (*forwardListener, error) {
	if err := parent.Err(); err != nil {
		return nil, err
	}
	if adapter == nil {
		return nil, errors.New("missing outbound adapter")
	}
	var config net.ListenConfig
	ln, err := config.Listen(parent, "tcp4", "127.0.0.1:0")
	if err != nil {
		return nil, err
	}
	ctx, cancel := context.WithCancel(parent)
	f := &forwardListener{port: ln.Addr().(*net.TCPAddr).Port, done: make(chan struct{}), cancel: cancel}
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
				forwardConnect(ctx, client, adapter)
			})
		default:
			_ = client.Close()
		}
	}
}

func forwardConnect(ctx context.Context, client net.Conn, adapter C.ProxyAdapter) {
	defer closeOnForwardCancel(ctx, client)()
	deadline := time.Now().Add(forwardHandshake)
	if client.SetDeadline(deadline) != nil {
		return
	}
	r := bufio.NewReaderSize(client, forwardHeaderLimit)
	metadata := readForwardConnect(r)
	if metadata == nil {
		_, _ = io.WriteString(client, "HTTP/1.1 400 Bad Request\r\nConnection: close\r\nContent-Length: 0\r\n\r\n")
		return
	}
	dial, cancel := context.WithDeadline(ctx, deadline)
	upstream, err := adapter.DialContext(dial, metadata)
	cancel()
	if err != nil || upstream == nil {
		_, _ = io.WriteString(client, "HTTP/1.1 502 Bad Gateway\r\nConnection: close\r\nContent-Length: 0\r\n\r\n")
		return
	}
	defer closeOnForwardCancel(ctx, upstream)()
	if ctx.Err() != nil {
		return
	}
	if _, err := io.WriteString(client, "HTTP/1.1 200 Connection Established\r\n\r\n"); err != nil || client.SetDeadline(time.Time{}) != nil {
		return
	}
	// Preserve pipelined TLS bytes and let Mihomo propagate half-closes through
	// its connection wrappers. Never forward local proxy headers or dial direct.
	N.Relay(N.WarpConnWithBioReader(client, r), upstream)
}

// Parse a deliberately narrow, bodyless CONNECT request. Nothing from the
// incoming header block is reused by the outbound adapter.
func readForwardConnect(r *bufio.Reader) *C.Metadata {
	remaining := forwardHeaderLimit
	line := func() (string, bool) {
		raw, err := r.ReadSlice('\n')
		remaining -= len(raw)
		if err != nil || remaining < 0 || !bytes.HasSuffix(raw, []byte("\r\n")) {
			return "", false
		}
		for _, b := range raw[:len(raw)-2] {
			if b < ' ' && b != '\t' || b > '~' {
				return "", false
			}
		}
		return string(raw[:len(raw)-2]), true
	}
	request, ok := line()
	method, rest, _ := strings.Cut(request, " ")
	authority, version, _ := strings.Cut(rest, " ")
	if !ok || method != "CONNECT" || (version != "HTTP/1.1" && version != "HTTP/1.0") {
		return nil
	}
	meta := forwardTarget(authority)
	if meta == nil {
		return nil
	}
	host := false
	for {
		header, ok := line()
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
		if !found || name == "" || strings.ContainsAny(name, "()<>@,;\\\"/[]?={} \t") {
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

func forwardTarget(authority string) *C.Metadata {
	host, port, err := net.SplitHostPort(authority)
	if err != nil || port != "443" || len(host) > 253 {
		return nil
	}
	m := &C.Metadata{NetWork: C.TCP, Type: C.HTTPS, DstPort: 443}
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
