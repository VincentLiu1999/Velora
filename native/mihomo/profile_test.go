package main

import (
	"bytes"
	"fmt"
	"strings"
	"testing"
	"unsafe"
)

const sampleProfile = `proxies:
  - {name: Alpha, type: http, server: example.invalid, port: 443}
`

const sampleNodes = `[{"name":"Alpha","kind":"http","params":{"port":{"scalar":["!!int","443"]},"server":{"scalar":["!!str","example.invalid"]}}}]`
const sampleCatalog = `{"nodes":` + sampleNodes + `,"issues":0}`

func TestProfileProjection(t *testing.T) {
	assertStopped(t)
	input := "\ufeff" + sampleProfile + `  - name: "  \u2603  "
    type: hysteria2
    server: "2001:db8::1"
    port: "65535"
    password: "00042" # ignored
    extra: &unused {field: [true, null, {}, []], name: nested, type: "<a&b>"}
proxy-providers:
  ignored: {type: file, path: nonexistent}
mixed-port: 1
`
	want := `{"nodes":` + strings.TrimSuffix(sampleNodes, "]") + `,{"name":"☃","kind":"hysteria2","params":{` +
		`"extra":{"map":{"field":{"list":[{"scalar":["!!bool","true"]},{"scalar":["!!null","null"]},{"map":{}},{"list":[]}]},` +
		`"name":{"scalar":["!!str","nested"]},"type":{"scalar":["!!str","<a&b>"]}}},` +
		`"password":{"scalar":["!!str","00042"]},"port":{"scalar":["!!str","65535"]},"server":{"scalar":["!!str","2001:db8::1"]}}}],"issues":8}`
	data, status := profileJSON([]byte(input))
	if status != ok || string(data) != want {
		t.Fatal("expected only ordered private nodes and compatibility warnings for provider-dependent input")
	}
	assertStopped(t)
}

func TestParameterIdentity(t *testing.T) {
	read := func(fields string) []byte {
		t.Helper()
		input := strings.Replace(sampleProfile, "443}", "443, "+fields+"}", 1)
		data, status := profileJSON([]byte(input))
		if status != ok {
			t.Fatalf("parameter fixture failed with status %d", status)
		}
		return data
	}
	base := read(`extra: {a: 0123, b: [one, two]}, option: true`)
	if !bytes.Equal(base, read(`option: true, extra: {b: ["one", two], a: 0123}`)) {
		t.Fatal("mapping order and string style must not affect identity")
	}
	for _, fields := range []string{
		`extra: {a: "0123", b: [one, two]}, option: true`,
		`extra: {a: 83, b: [one, two]}, option: true`,
		`extra: {a: 0123, b: [two, one]}, option: true`,
	} {
		if bytes.Equal(base, read(fields)) {
			t.Fatal("scalar tag, scalar text and list order must affect identity")
		}
	}
}

func TestProfileRejectsAmbiguityAndInvalidFields(t *testing.T) {
	change := func(old, new string) string { return strings.Replace(sampleProfile, old, new, 1) }
	for _, input := range []string{
		"", "\xff", "proxies: [", "proxies: {}", "proxies: [null]", "proxies: [1]",
		sampleProfile + "---\n", sampleProfile + "---\n" + sampleProfile,
		sampleProfile + "proxies: []", sampleProfile + "extra: {a: null, 'a': b}",
		sampleProfile + "extra: [&a foo, *a]", sampleProfile + "extra: {<<: {a: b}}",
		sampleProfile + "extra: &a [*a]", "%YAML 1.1\n---\n" + sampleProfile,
		sampleProfile + "  - {name: ' Alpha ', type: ssh, server: example.invalid, port: 22}",
		change("Alpha", "Alpha, name: Beta"), change("Alpha", "'   '"), change("Alpha", "[a]"),
		change("Alpha", `"A\u202eB"`), change("Alpha", `"\u2067B"`), change("Alpha", `"A\n"`),
		change("Alpha", `"A\u2028B"`), change("Alpha", `"A\u2029B"`), change("Alpha", `"A\0B"`),
		change("Alpha", strings.Repeat("☃", 129)), change("http", "null"), change("http", strings.Repeat("a", 33)),
		change("server:", "missing:"), change("example.invalid", "''"), change("example.invalid", "a b"),
		change("example.invalid", "a/b"), change("example.invalid", "bad..name"), change("example.invalid", "false"),
		change("port:", "missing:"), change("443", "null"), change("443", "1.0"), change("443", "[1]"),
		change("443", "0"), change("443", "-1"), change("443", "65536"), change("443", "0x50"),
	} {
		if data, status := profileJSON([]byte(input)); status != profileInvalid || data != nil {
			t.Fatalf("invalid fixture returned status %d", status)
		}
	}
	for _, input := range []string{
		"proxy-providers: {}", "proxies: []", "plain text", change("http", "direct"),
		change("http", "openvpn"), change("http", "unknown"),
	} {
		if data, status := profileJSON([]byte(input)); status != profileUnsupported || data != nil {
			t.Fatalf("unsupported fixture returned status %d", status)
		}
	}
}

func TestProfileLimits(t *testing.T) {
	var list strings.Builder
	list.WriteString("proxies:\n")
	for i := range maxProfileNodes {
		fmt.Fprintf(&list, "- {name: '%d%s', type: socks5, server: 192.0.2.1, port: 1}\n", i, strings.Repeat("&", 125))
	}
	exact := sampleProfile + "#" + strings.Repeat("a", maxProfileBytes-len(sampleProfile)-1)
	for _, input := range []string{list.String(), exact} {
		if data, status := profileJSON([]byte(input)); status != ok || len(data) == 0 || len(data) > maxCatalogBytes {
			t.Fatal("boundary fixture did not fit the output budget")
		}
	}
	// Stay below the syntax and input caps while expanding beyond the JSON cap.
	expanded := strings.Replace(sampleProfile, "443}", `443, values: [`+strings.Repeat("a,", 65000)+`"`+strings.Repeat(`\e`, 457000)+`"]}`, 1)
	if len(expanded) > maxProfileBytes {
		t.Fatal("expanded fixture exceeded input budget")
	}
	for _, input := range []string{
		exact + "a", list.String() + "- {}", expanded,
		sampleProfile + "extra: " + strings.Repeat("[", 33) + strings.Repeat("]", 33),
		sampleProfile + "extra: [" + strings.Repeat("a,", 65536) + "]",
	} {
		if data, status := profileJSON([]byte(input)); status != profileLimit || data != nil {
			t.Fatalf("oversized fixture returned status %d", status)
		}
	}
}

func TestProfileABI(t *testing.T) {
	input := []byte(sampleProfile)
	const size = len(sampleCatalog)
	out := bytes.Repeat([]byte{'!'}, size+1)
	src, dst := unsafe.Pointer(&input[0]), unsafe.Pointer(&out[0])
	if VeloraProfile(nil, 0, dst, 64) != profileInvalid || VeloraProfile(src, -1, dst, 64) != profileInvalid ||
		profileBuffer(src, len(sampleProfile), nil, 0) != profileInvalid ||
		VeloraProfile(src, maxProfileBytes+1, dst, 64) != profileLimit ||
		profileBuffer(src, len(sampleProfile), dst, size-1) != profileLimit ||
		!bytes.Equal(out, bytes.Repeat([]byte{'!'}, size+1)) {
		t.Fatal("bad buffers must not receive partial results")
	}
	if profileBuffer(src, len(sampleProfile), dst, size) != size ||
		string(out[:size]) != sampleCatalog || out[size] != '!' {
		t.Fatal("expected exact byte count with no terminator")
	}
}
