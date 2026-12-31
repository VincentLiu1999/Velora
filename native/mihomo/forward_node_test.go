//go:build velora_forward

package main

import (
	"context"
	"errors"
	"net/netip"
	"strings"
	"testing"

	C "github.com/metacubex/mihomo/constant"
)

const forwardHTTPFixture = `{"kind":"http","params":{"server":{"scalar":["!!str","node.invalid"]},"port":{"scalar":["!!int","443"]},"tls":{"scalar":["!!bool","true"]}}}`
const forwardHYFixture = `{"kind":"hysteria2","params":{"server":{"scalar":["!!str","node.invalid"]},"port":{"scalar":["!!str","443"]},"password":{"scalar":["!!str","synthetic"]}}}`

func TestForwardNodePinnedConstruction(t *testing.T) {
	for _, tc := range []struct {
		data string
		kind C.AdapterType
		sni  string
	}{
		{forwardHTTPFixture, C.Http, "node.invalid"},
		{forwardHYFixture, C.Hysteria2, "node.invalid"},
		{forwardHTTPFixture[:len(forwardHTTPFixture)-2] + `,"username":{"scalar":["!!str","sample"]},"password":{"scalar":["!!str","synthetic"]},"sni":{"scalar":["!!str","cert.invalid"]}}}`, C.Http, "cert.invalid"},
		{forwardHYFixture[:len(forwardHYFixture)-2] + `,"udp":{"scalar":["!!bool","true"]},"alpn":{"list":[{"scalar":["!!str","h3"]}]},"skip-cert-verify":{"scalar":["!!bool","false"]}}}`, C.Hysteria2, "node.invalid"},
	} {
		n, valid := parseForwardNode([]byte(tc.data))
		if !valid || n.sni != tc.sni {
			t.Fatal("missing TLS identity")
		}
		calls := 0
		node, status := buildForwardNode(t.Context(), []byte(tc.data), func(ctx context.Context, network, host string) ([]netip.Addr, error) {
			calls++
			if ctx != t.Context() || network != "ip" || host != "node.invalid" {
				t.Fatal("unexpected lookup")
			}
			// No dial: these literals exist only in the synthetic resolver's return value.
			return []netip.Addr{netip.MustParseAddr("2001:4860::1"), netip.MustParseAddr("1.2.3.4")}, nil
		})
		if status != 0 || node == nil {
			t.Fatal("failed to construct permitted adapter")
		}
		if err := node.Close(); err != nil {
			t.Fatal("failed to close adapter")
		}
		if calls != 1 || node.Type() != tc.kind || node.Name() != "Velora" || node.Addr() != "1.2.3.4:443" {
			t.Fatal("adapter must use the pinned address")
		}
	}
}

func TestForwardNodeRejectBeforeLookup(t *testing.T) {
	never := func(context.Context, string, string) ([]netip.Addr, error) {
		t.Fatal("invalid input performed name resolution")
		return nil, nil
	}
	bad := []string{"", `{}`, forwardHTTPFixture + `{}`, strings.Repeat(" ", 64<<10) + forwardHTTPFixture,
		strings.Replace(forwardHTTPFixture, `"kind"`, `"kind":"http","kind"`, 1),
		strings.Replace(forwardHTTPFixture, `"server"`, `"Server"`, 1),
		strings.Replace(forwardHTTPFixture, `"http"`, `"direct"`, 1),
		strings.Replace(forwardHTTPFixture, `"true"`, `"false"`, 1),
		strings.Replace(forwardHTTPFixture, `"!!bool"`, `"!!str"`, 1),
		strings.Replace(forwardHTTPFixture, `"tls"`, `"udp"`, 1),
		strings.Replace(forwardHYFixture, `"synthetic"`, `""`, 1),
		strings.Replace(forwardHYFixture, `"synthetic"`, `"x\ny"`, 1),
		strings.Replace(forwardHYFixture, `"password"`, `"username"`, 1),
	}
	for _, host := range []string{"localhost", "a.local", "a..invalid", "not_a.host", "a.invalid.", "a.invalid:443", "a.invalid@b.invalid", "127.1", "0177.0.0.1", "fe80::1%lo", "[::1]"} {
		bad = append(bad, strings.Replace(forwardHTTPFixture, "node.invalid", host, 1))
	}
	for _, port := range []string{"0", "-1", "65536", "0443", "3.5"} {
		bad = append(bad, strings.Replace(forwardHTTPFixture, "443", port, 1))
	}
	for _, extra := range []string{
		`"skip-cert-verify":{"scalar":["!!bool","true"]}`, `"password":{"scalar":["!!str","alone"]}`,
		`"udp":{"scalar":["!!bool","yes"]}`, `"sni":{"scalar":["!!str","not a name"]}`,
		`"certificate":{"scalar":["!!str","file"]}`, `"private-key":{"scalar":["!!str","file"]}`,
		`"dialer-proxy":{"scalar":["!!str","DIRECT"]}`, `"realm-opts":{"map":{}}`, `"headers":{"map":{}}`,
		`"server":{"scalar":["!!str","other.invalid"]}`, `"alpn":{"list":[{"scalar":["!!str","h3"]}]}`,
	} {
		bad = append(bad, forwardHTTPFixture[:len(forwardHTTPFixture)-2]+","+extra+"}}")
	}
	for i, data := range bad {
		if node, code := buildForwardNode(t.Context(), []byte(data), never); node != nil || code != -1 {
			t.Fatalf("invalid case %d accepted", i)
		}
	}
}

func TestForwardNodeRejectNonPublicOrFailedLookup(t *testing.T) {
	for _, host := range []string{"127.0.0.1", "10.0.0.1", "198.18.0.1", "::1", "fc00::1"} {
		data := []byte(strings.Replace(forwardHYFixture, "node.invalid", host, 1))
		if node, code := makeForwardNode(t.Context(), data); node != nil || code != -2 {
			t.Fatal("non-public literal accepted")
		}
	}
	for _, addresses := range [][]netip.Addr{nil, {}, {netip.MustParseAddr("1.2.3.4"), netip.MustParseAddr("::ffff:127.0.0.1")}} {
		lookup := func(context.Context, string, string) ([]netip.Addr, error) {
			if addresses == nil {
				return nil, errors.New("synthetic lookup failure")
			}
			return addresses, nil
		}
		if node, code := buildForwardNode(t.Context(), []byte(forwardHTTPFixture), lookup); node != nil || code != -2 {
			t.Fatal("unsafe lookup accepted")
		}
	}
	ctx, cancel := context.WithCancel(t.Context())
	cancel()
	if node, code := buildForwardNode(ctx, []byte(forwardHYFixture), nil); node != nil || code != -2 {
		t.Fatal("cancellation ignored")
	}
}
