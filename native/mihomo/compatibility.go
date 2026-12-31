package main

import (
	"net/netip"
	"strings"

	"github.com/metacubex/mihomo/adapter/outbound"
	"github.com/metacubex/mihomo/adapter/outboundgroup"
	"github.com/metacubex/mihomo/common/structure"
	"github.com/metacubex/mihomo/config"
	rules "github.com/metacubex/mihomo/rules/common"
	"go.yaml.in/yaml/v3"
)

// Only these bits cross the ABI. Decoder errors can contain private values.
const (
	issueNode = 1 << iota
	issueReference
	issueConfig
	issuePartial
)

// Called after checkTree and inline node validation. This is a structural
// preflight only. Never call ParseRawConfig, ParseProxy, ParseProxyGroup or
// ParseRule: even constructing these objects can access the host or network.
func compatibility(root *yaml.Node) (issues int) {
	defer func() {
		if recover() != nil {
			// An unexpected decoder failure must not prevent catalog recovery.
			issues |= issuePartial
		}
	}()
	issues = generalIssues(root)
	refs := map[string][]string{"DIRECT": nil, "REJECT": nil, "REJECT-DROP": nil, "COMPATIBLE": nil, "PASS": nil, "PASS-RULE": nil}
	for _, proxy := range field(root, "proxies").Content {
		name := textField(proxy, "name")
		if _, exists := refs[name]; exists || name == "GLOBAL" {
			issues |= issueNode
		}
		refs[name] = nil
		if dialer := textField(proxy, "dialer-proxy"); dialer != "" {
			refs[name] = []string{dialer}
		}
		issues |= nodeIssues(proxy)
	}
	if groups := field(root, "proxy-groups"); groups != nil {
		if groups.Kind != yaml.SequenceNode {
			issues |= issueReference
		} else if len(groups.Content) > maxProfileNodes {
			// Do not report false dangling references for omitted groups.
			return issues | issuePartial
		} else {
			issues |= groupIssues(groups, refs, providerNames(root, "proxy-providers"))
		}
	}
	if !validReferences(refs) {
		issues |= issueReference
	}
	// The implicit GLOBAL is created only after all groups have been parsed.
	refs["GLOBAL"] = nil
	return issues | ruleIssues(root, refs)
}

// Decode only allowlisted scalar fields into the embedded version's types.
// No defaults, unmarshalling of whole configurations or custom path handlers.
func generalIssues(root *yaml.Node) int {
	var raw config.RawConfig
	scalars := map[string]any{
		"port": &raw.Port, "mixed-port": &raw.MixedPort, "socks-port": &raw.SocksPort,
		"redir-port": &raw.RedirPort, "tproxy-port": &raw.TProxyPort,
		"mode": &raw.Mode, "log-level": &raw.LogLevel, "allow-lan": &raw.AllowLan,
		"ipv6": &raw.IPv6, "unified-delay": &raw.UnifiedDelay, "tcp-concurrent": &raw.TCPConcurrent,
	}
	issues := 0
	for i := 0; i < len(root.Content); i += 2 {
		key, value := root.Content[i].Value, root.Content[i+1]
		switch key {
		case "proxies", "proxy-groups", "rules":
			continue
		case "proxy-providers", "rule-providers", "sub-rules", "dns", "tun", "hosts", "profile", "sniffer":
			if value.Kind != yaml.MappingNode {
				issues |= issueConfig
			}
			issues |= issuePartial
		default:
			dst, checked := scalars[key]
			if !checked || len(value.Value) > 1024 {
				issues |= issuePartial
			} else if value.Kind != yaml.ScalarNode || value.Tag == "!!null" || value.Decode(dst) != nil {
				issues |= issueConfig
			} else if port, ok := dst.(*int); ok && (*port < 0 || *port > 65535) {
				issues |= issueConfig
			}
		}
	}
	return issues
}

// yaml.Node.Decode checks duplicate keys quadratically. Bound every mapping
// before invoking it, as well as the amount of reflection per option set.
func boundedOptions(n *yaml.Node, remaining *int) bool {
	*remaining--
	if *remaining < 0 || len(n.Value) > 16<<10 || len(n.Content) > 1024 || n.Kind == yaml.MappingNode && len(n.Content) > 256 {
		return false
	}
	for _, child := range n.Content {
		if !boundedOptions(child, remaining) {
			return false
		}
	}
	return true
}

// Match the option types and decoder settings in Mihomo's adapter/parser.go.
// Unknown optional fields are ignored by the upstream decoder too.
func nodeOptions(kind string) any {
	switch kind {
	case "ss":
		return &outbound.ShadowSocksOption{}
	case "ssr":
		return &outbound.ShadowSocksROption{}
	case "socks5":
		return &outbound.Socks5Option{}
	case "http":
		return &outbound.HttpOption{}
	case "vmess":
		return &outbound.VmessOption{}
	case "vless":
		return &outbound.VlessOption{}
	case "snell":
		return &outbound.SnellOption{}
	case "trojan":
		return &outbound.TrojanOption{}
	case "hysteria":
		return &outbound.HysteriaOption{}
	case "hysteria2":
		return &outbound.Hysteria2Option{}
	case "wireguard":
		return &outbound.WireGuardOption{}
	case "tuic":
		return &outbound.TuicOption{}
	case "shadowquic":
		return &outbound.ShadowQuicOption{}
	case "gost-relay":
		return &outbound.GostRelayOption{}
	case "ssh":
		return &outbound.SshOption{}
	case "mieru":
		return &outbound.MieruOption{}
	case "anytls":
		return &outbound.AnyTLSOption{}
	case "sudoku":
		return &outbound.SudokuOption{}
	case "masque":
		return &outbound.MasqueOption{}
	case "trusttunnel":
		return &outbound.TrustTunnelOption{}
	}
	return nil
}

func nodeIssues(proxy *yaml.Node) int {
	budget := 4096
	options := nodeOptions(textField(proxy, "type"))
	if options == nil || !boundedOptions(proxy, &budget) {
		return issuePartial
	}
	var values map[string]any
	decoder := structure.NewDecoder(structure.Option{TagName: "proxy", WeaklyTypedInput: true, KeyReplacer: structure.DefaultKeyReplacer})
	if proxy.Decode(&values) != nil || decoder.Decode(values, options) != nil {
		return issueNode
	}
	if mux, exists := values["smux"]; exists {
		if m, ok := mux.(map[string]any); !ok || decoder.Decode(m, &outbound.SingMuxOption{}) != nil {
			return issueNode
		}
	}
	// Missing alternate or empty credentials can pass weak type decoding.
	switch o := options.(type) {
	case *outbound.Hysteria2Option:
		if o.Password == "" || o.Obfs != "" && o.ObfsPassword == "" {
			return issueNode
		}
	case *outbound.TuicOption:
		if o.Token == "" && (o.UUID == "" || o.Password == "") {
			return issueNode
		}
	case *outbound.VlessOption:
		if o.UUID == "" {
			return issueNode
		}
	case *outbound.VmessOption:
		if o.UUID == "" || o.Cipher == "" {
			return issueNode
		}
	case *outbound.TrojanOption:
		if o.Password == "" {
			return issueNode
		}
	case *outbound.ShadowSocksOption:
		if o.Password == "" || o.Cipher == "" {
			return issueNode
		}
	}
	return 0
}

func providerNames(root *yaml.Node, key string) map[string]bool {
	names := make(map[string]bool)
	if section := field(root, key); section != nil && section.Kind == yaml.MappingNode {
		for i := 0; i < len(section.Content); i += 2 {
			names[section.Content[i].Value] = true
		}
	}
	return names
}

func groupIssues(groups *yaml.Node, refs map[string][]string, providers map[string]bool) int {
	issues := 0
	decoder := structure.NewDecoder(structure.Option{TagName: "group", WeaklyTypedInput: true})
	for _, group := range groups.Content {
		budget := 4096
		if group.Kind != yaml.MappingNode || textField(group, "name") == "" {
			issues |= issueReference
			continue
		}
		name := textField(group, "name")
		if _, exists := refs[name]; exists {
			issues |= issueReference
			continue
		}
		refs[name] = nil
		if !boundedOptions(group, &budget) {
			issues |= issuePartial
			continue
		}
		var values map[string]any
		var opt outboundgroup.GroupCommonOption
		if group.Decode(&values) != nil || decoder.Decode(values, &opt) != nil {
			issues |= issueReference
			continue
		}
		switch opt.Type {
		case "select", "url-test", "fallback", "load-balance":
		default:
			issues |= issueReference
		}
		if len(opt.Proxies)+len(opt.Use) == 0 && !opt.IncludeAll && !opt.IncludeAllProxies && !(opt.IncludeAllProviders && len(providers) != 0) {
			issues |= issueReference
		}
		if opt.Filter != "" || opt.ExcludeFilter != "" || opt.IncludeAll || opt.IncludeAllProxies || opt.IncludeAllProviders {
			issues |= issuePartial
		}
		for _, provider := range opt.Use {
			if !providers[provider] {
				issues |= issueReference
			}
		}
		refs[name] = opt.Proxies
	}
	return issues
}

// At most 512 groups + 512 inline nodes + built-ins; visit each edge once.
func validReferences(refs map[string][]string) bool {
	seen := make(map[string]bool)
	var visit func(string) bool
	visit = func(name string) bool {
		if done, visited := seen[name]; visited {
			return done
		}
		children, exists := refs[name]
		if !exists {
			return false
		}
		seen[name] = false
		for _, child := range children {
			if !visit(child) {
				return false
			}
		}
		seen[name] = true
		return true
	}
	for name := range refs {
		if !visit(name) {
			return false
		}
	}
	return true
}

func ruleIssues(root *yaml.Node, refs map[string][]string) int {
	list := field(root, "rules")
	if list == nil {
		return 0
	}
	if list.Kind != yaml.SequenceNode {
		return issueConfig
	}
	providers := providerNames(root, "rule-providers")
	subRules := providerNames(root, "sub-rules")
	issues := 0
	for _, rule := range list.Content {
		if rule.Kind != yaml.ScalarNode || rule.Tag != "!!str" {
			issues |= issueConfig
			continue
		}
		if len(rule.Value) > 4096 || strings.Count(rule.Value, ",") > 128 {
			issues |= issuePartial
			continue
		}
		// Only split the line. Never instantiate rules or evaluate expressions.
		kind, payload, target, _ := rules.ParseRulePayload(rule.Value, true)
		if target == "" || kind != "MATCH" && payload == "" {
			issues |= issueConfig
			continue
		}
		_, found := refs[target]
		switch kind {
		case "MATCH", "DOMAIN", "DOMAIN-SUFFIX", "DOMAIN-KEYWORD":
		case "IP-CIDR", "IP-CIDR6", "SRC-IP-CIDR":
			if _, err := netip.ParsePrefix(payload); err != nil {
				issues |= issueConfig
			}
		case "RULE-SET":
			found = found && providers[payload]
		case "SUB-RULE":
			found = subRules[target]
		default:
			issues |= issuePartial
		}
		if !found {
			issues |= issueReference
		}
	}
	return issues
}
