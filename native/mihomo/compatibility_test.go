package main

import (
	"bytes"
	"encoding/json"
	"strings"
	"testing"
)

// Exercise the actual import boundary: issues are advisory and must not
// replace the original success status or make a catalog unrecoverable.
func expectIssues(t *testing.T, input string, want int) {
	t.Helper()
	data, status := profileJSON([]byte(input))
	var result struct {
		Nodes  []profileNode `json:"nodes"`
		Issues *int          `json:"issues"`
	}
	if status != ok || json.Unmarshal(data, &result) != nil || len(result.Nodes) == 0 || result.Issues == nil {
		t.Fatalf("missing compatibility result, reader status %d", status)
	}
	if *result.Issues != want {
		t.Fatalf("expected issue mask %d, got %d", want, *result.Issues)
	}
	if bytes.Contains(data, []byte("private-section-marker")) {
		t.Fatal("an out-of-scope section leaked into the projection")
	}
}

func TestCompatibilityNodeOptions(t *testing.T) {
	assertStopped(t)
	for i, test := range []struct {
		fields string
		want   int
	}{
		{"socks5, udp: true", 0},
		{"http, tls: [true]", 1},
		{"http, smux: {enabled: [true]}", 1},
		{"ss, password: synthetic", 1},
		{"ss, password: synthetic, cipher: aes-128-gcm", 0},
		{"hysteria2", 1},
		{"hysteria2, password: synthetic, skip-cert-verify: false", 0},
		{"vless, uuid: null", 1},
		{"vmess, uuid: synthetic, cipher: auto", 1},
		{"vmess, uuid: synthetic, cipher: auto, alterId: 0", 0},
		{"trojan, password: ''", 1},
		{"tuic, token: synthetic", 0},
		{"http, dialer-proxy: Alpha", 2},
		{"http, extra: [" + strings.Repeat("a,", 1025) + "]", 8},
		{"http, extra: " + strings.Repeat("a", 16385), 8},
	} {
		t.Logf("node fixture %d", i)
		expectIssues(t, strings.Replace(sampleProfile, "http", test.fields, 1), test.want)
	}
	assertStopped(t)
}

func TestCompatibilityReferencesAndRules(t *testing.T) {
	assertStopped(t)
	const groups = `proxy-groups:
  - {name: Pick, type: select, proxies: [Auto, DIRECT, REJECT]}
  - {name: Auto, type: url-test, proxies: [Alpha]}
`
	for i, test := range []struct {
		section string
		want    int
	}{
		{groups + `rules: ["DOMAIN,example.invalid,Pick", "IP-CIDR,192.0.2.0/24,REJECT,no-resolve", "MATCH,GLOBAL"]`, 0},
		{strings.Replace(groups, "[Alpha]", "[Pick]", 1), 2},
		{strings.Replace(groups, "[Alpha]", "[Missing]", 1), 2},
		{strings.Replace(groups, "url-test", "relay", 1), 2},
		{strings.Replace(groups, "name: Auto", "name: Alpha", 1), 2},
		{`proxy-groups: [{name: B, type: select}]`, 2},
		{`proxy-groups: [{name: B, type: select, use: [Missing]}]`, 2},
		{`proxy-groups: [{name: B, type: select, use: [Provider]}]
proxy-providers: {Provider: {type: file, path: private-section-marker}}`, 8},
		{`rules: ["MATCH,Missing"]`, 2},
		{`rules: ["RULE-SET,Missing,DIRECT"]`, 2},
		{`rules: ["DOMAIN-REGEX,private-section-marker([,DIRECT"]`, 8},
		{`rules: ["IP-CIDR,invalid,DIRECT"]`, 4},
		{`rules: ["MATCH"]`, 4},
		{`rules: [{}]`, 4},
		{`mode: Rule
mixed-port: 0
allow-lan: false
log-level: info`, 0},
		{`mode: invalid`, 4},
		{`log-level: invalid`, 4},
		{`mixed-port: 65536`, 4},
		{`allow-lan: {}`, 4},
		{`tun: {enable: true}
dns: {enable: true}
listeners: [{type: http, name: private-section-marker}]`, 8},
	} {
		t.Logf("config fixture %d", i)
		expectIssues(t, sampleProfile+test.section, test.want)
	}
	expectIssues(t, strings.Replace(sampleProfile, "http", "ss", 1)+"mode: invalid\nrules: ['MATCH,Missing']\nsecret: private-section-marker", 15)
	assertStopped(t)
}
