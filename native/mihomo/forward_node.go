//go:build velora_forward

package main

import (
	"bytes"
	"context"
	"encoding/json"
	"io"
	"net"
	"net/netip"
	"strconv"
	"strings"
	"unicode"
	"unicode/utf8"

	"github.com/metacubex/mihomo/adapter/outbound"
	C "github.com/metacubex/mihomo/constant"
)

// Only the selected node's tagged parameters enter this boundary. Never pass
// untrusted option maps to the executor or a generic adapter constructor.
type forwardNode struct {
	kind, server, sni, user, password string
	port                              int
	useTLS, h3                        bool
}

// Read an exact object shape. encoding/json's normal struct decoding accepts
// duplicate keys and case-insensitive aliases, which are not catalog fields.
func forwardObject(d *json.Decoder, read func(string) bool) bool {
	if !forwardToken(d, json.Delim('{')) {
		return false
	}
	seen := make(map[string]bool)
	for d.More() {
		token, err := d.Token()
		key, ok := token.(string)
		if err != nil || !ok || seen[key] || !read(key) {
			return false
		}
		seen[key] = true
	}
	return forwardToken(d, json.Delim('}'))
}

func forwardToken(d *json.Decoder, want any) bool {
	got, err := d.Token()
	return err == nil && got == want
}

func (n *forwardNode) readField(d *json.Decoder, key string) bool {
	// The only permitted list is the explicit Hysteria2 default, [h3].
	if key == "alpn" {
		for _, want := range []any{json.Delim('{'), "list", json.Delim('['), json.Delim('{'), "scalar", json.Delim('['), "!!str", "h3", json.Delim(']'), json.Delim('}'), json.Delim(']'), json.Delim('}')} {
			if !forwardToken(d, want) {
				return false
			}
		}
		n.h3 = true
		return true
	}
	if !forwardToken(d, json.Delim('{')) || !forwardToken(d, "scalar") || !forwardToken(d, json.Delim('[')) {
		return false
	}
	var tag, value string
	if d.Decode(&tag) != nil || d.Decode(&value) != nil || !forwardToken(d, json.Delim(']')) || !forwardToken(d, json.Delim('}')) {
		return false
	}
	if value == "" || len(value) > 4096 || strings.ContainsRune(value, utf8.RuneError) || strings.IndexFunc(value, unicode.IsControl) >= 0 {
		return false
	}
	switch key {
	case "server":
		n.server = value
	case "sni":
		n.sni = value
	case "username":
		n.user = value
	case "password":
		n.password = value
	case "port":
		port, err := strconv.ParseUint(value, 10, 16)
		n.port = int(port)
		return (tag == "!!str" || tag == "!!int") && err == nil && port != 0 && strconv.Itoa(n.port) == value
	case "tls", "udp", "skip-cert-verify":
		if tag != "!!bool" || (value != "true" && value != "false") {
			return false
		}
		if key == "tls" {
			n.useTLS = true
			return value == "true"
		}
		// UDP is a catalog capability, not a request to open a listener.
		return key == "udp" || value == "false"
	default:
		return false
	}
	return tag == "!!str"
}

func forwardHost(host string) bool {
	if ip, err := netip.ParseAddr(host); err == nil {
		return ip.Zone() == "" && !ip.Is4In6()
	}
	if len(host) > 253 || !strings.Contains(host, ".") {
		return false
	}
	for part := range strings.SplitSeq(host, ".") {
		if len(part) == 0 || len(part) > 63 || part[0] == '-' || part[len(part)-1] == '-' {
			return false
		}
		for _, c := range part {
			if !(c >= 'a' && c <= 'z' || c >= 'A' && c <= 'Z' || c >= '0' && c <= '9' || c == '-') {
				return false
			}
		}
	}
	// Exclude shortened numeric addresses, legacy numeric notations and local names.
	host = strings.ToLower(host)
	if strings.HasSuffix(host, ".home.arpa") || host == "home.arpa" {
		return false
	}
	last := host[strings.LastIndexByte(host, '.')+1:]
	return len(last) >= 2 && last[0] >= 'a' && last[0] <= 'z' && last != "local" && last != "localhost" && last != "internal" && last != "lan"
}

func parseForwardNode(data []byte) (forwardNode, bool) {
	var n forwardNode
	if len(data) > 64<<10 || !utf8.Valid(data) {
		return n, false
	}
	d := json.NewDecoder(bytes.NewReader(data))
	if !forwardObject(d, func(key string) bool {
		switch key {
		case "kind":
			return d.Decode(&n.kind) == nil
		case "params":
			return forwardObject(d, func(key string) bool { return n.readField(d, key) })
		}
		return false
	}) {
		return n, false
	}
	if _, err := d.Token(); err != io.EOF || n.port == 0 || !forwardHost(n.server) {
		return n, false
	}
	if n.sni == "" {
		n.sni = n.server
	} else if !forwardHost(n.sni) {
		return n, false
	}
	switch n.kind {
	case "hysteria2":
		return n, n.user == "" && n.password != "" && !n.useTLS
	case "http":
		return n, n.useTLS && !n.h3 && (n.user == "") == (n.password == "") && !strings.Contains(n.user, ":")
	}
	return n, false
}

type forwardLookup func(context.Context, string, string) ([]netip.Addr, error)

func makeForwardNode(ctx context.Context, data []byte) (C.ProxyAdapter, int) {
	var resolver net.Resolver
	return buildForwardNode(ctx, data, resolver.LookupNetIP)
}

func buildForwardNode(ctx context.Context, data []byte, lookup forwardLookup) (C.ProxyAdapter, int) {
	n, valid := parseForwardNode(data)
	if !valid {
		return nil, -1
	}
	if ctx.Err() != nil {
		return nil, -2
	}
	ip, err := netip.ParseAddr(n.server)
	if err != nil {
		ips, err := lookup(ctx, "ip", n.server)
		if err != nil || len(ips) == 0 || ctx.Err() != nil {
			return nil, -2
		}
		ip = ips[0].Unmap()
		for _, candidate := range ips {
			if !publicIP(candidate) {
				return nil, -2
			}
			if ip.Is6() && candidate.Unmap().Is4() {
				ip = candidate.Unmap()
			}
		}
	}
	if !publicIP(ip) {
		return nil, -2
	}
	// Pin the validated literal; the original DNS name is used only for TLS.
	const name = "Velora"
	var node C.ProxyAdapter
	switch n.kind {
	case "hysteria2":
		node, err = outbound.NewHysteria2(outbound.Hysteria2Option{
			Name: name, Server: ip.String(), Port: n.port, SNI: n.sni, Password: n.password,
		})
	case "http":
		node, err = outbound.NewHttp(outbound.HttpOption{
			Name: name, Server: ip.String(), Port: n.port, SNI: n.sni, TLS: true,
			UserName: n.user, Password: n.password,
		})
	}
	if err != nil || node == nil {
		return nil, -1
	}
	return node, ok
}
