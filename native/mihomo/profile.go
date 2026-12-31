package main

import "C"

import (
	"bytes"
	"encoding/json"
	"io"
	"net/netip"
	"strconv"
	"strings"
	"unicode"
	"unicode/utf8"
	"unsafe"

	"go.yaml.in/yaml/v3"
)

const (
	profileInvalid     = -1
	profileLimit       = -2
	profileUnsupported = -3
	maxProfileBytes    = 1 << 20
	maxCatalogBytes    = 4 << 20
	maxProfileNodes    = 512
)

// Private storage data, not a display model. Never decode the document into
// an executable Mihomo config: it can have filesystem or network effects.
type profileResult struct {
	Nodes  []profileNode      `json:"nodes"`
	Issues int                `json:"issues"`
	Usage  *subscriptionUsage `json:"usage,omitempty"`
}

type profileNode struct {
	Name   string                  `json:"name"`
	Kind   string                  `json:"kind"`
	Params map[string]profileParam `json:"params"`
}

// Preserve scalar tags and text without coercing credentials to numbers.
// omitzero keeps empty but non-nil collections distinct from absent variants.
type profileParam struct {
	Scalar []string                `json:"scalar,omitzero"`
	List   []profileParam          `json:"list,omitzero"`
	Map    map[string]profileParam `json:"map,omitzero"`
}

// checkTree has already bounded the depth and rejected aliases, merges,
// duplicate keys and non-text keys. Never copy comments or anchor names.
func parameter(n *yaml.Node) profileParam {
	switch n.Kind {
	case yaml.MappingNode:
		fields := make(map[string]profileParam, len(n.Content)/2)
		for i := 0; i < len(n.Content); i += 2 {
			fields[n.Content[i].Value] = parameter(n.Content[i+1])
		}
		return profileParam{Map: fields}
	case yaml.SequenceNode:
		items := make([]profileParam, len(n.Content))
		for i, child := range n.Content {
			items[i] = parameter(child)
		}
		return profileParam{List: items}
	default:
		return profileParam{Scalar: []string{n.Tag, n.Value}}
	}
}

// Check the whole syntax tree, including sections we will discard. Decoding
// into yaml.Node preserves duplicate keys and does not expand aliases.
func checkTree(n *yaml.Node, depth int, remaining *int) int {
	if depth > 32 || *remaining == 0 || len(n.Content) >= *remaining {
		return profileLimit
	}
	*remaining--
	switch n.Kind {
	case yaml.MappingNode:
		if n.Tag != "!!map" {
			return profileInvalid
		}
		keys := make(map[string]bool, len(n.Content)/2)
		for i := 0; i < len(n.Content); i += 2 {
			k := n.Content[i]
			if k.Kind != yaml.ScalarNode || k.Tag != "!!str" || k.Value == "<<" || keys[k.Value] {
				return profileInvalid
			}
			keys[k.Value] = true
		}
	case yaml.SequenceNode:
		if n.Tag != "!!seq" {
			return profileInvalid
		}
	case yaml.ScalarNode:
		return ok
	default:
		return profileInvalid
	}
	for _, child := range n.Content {
		if status := checkTree(child, depth+1, remaining); status != ok {
			return status
		}
	}
	return ok
}

func field(mapping *yaml.Node, key string) *yaml.Node {
	for i := 0; i < len(mapping.Content); i += 2 {
		if mapping.Content[i].Value == key {
			return mapping.Content[i+1]
		}
	}
	return nil
}

func textField(mapping *yaml.Node, key string) string {
	n := field(mapping, key)
	if n == nil || n.Kind != yaml.ScalarNode || n.Tag != "!!str" {
		return ""
	}
	return n.Value
}

func validAddress(proxy *yaml.Node) bool {
	port := field(proxy, "port")
	if port == nil || port.Kind != yaml.ScalarNode || (port.Tag != "!!int" && port.Tag != "!!str") {
		return false
	}
	if value, err := strconv.ParseUint(port.Value, 10, 16); err != nil || value == 0 {
		return false
	}
	host := textField(proxy, "server")
	if len(host) == 0 || len(host) > 254 {
		return false
	}
	if addr, err := netip.ParseAddr(host); err == nil {
		return addr.Zone() == ""
	}
	for label := range strings.SplitSeq(strings.TrimSuffix(host, "."), ".") {
		if label == "" || len(label) > 63 || label[0] == '-' || label[len(label)-1] == '-' {
			return false
		}
		for _, ch := range label {
			if !unicode.IsLetter(ch) && !unicode.IsDigit(ch) && ch != '-' && ch != '_' {
				return false
			}
		}
	}
	return true
}

func readProfileNode(proxy *yaml.Node) (profileNode, int) {
	if proxy.Kind != yaml.MappingNode {
		return profileNode{}, profileInvalid
	}
	raw := textField(proxy, "name")
	for _, ch := range raw {
		if unicode.IsControl(ch) || unicode.In(ch, unicode.Bidi_Control, unicode.Zl, unicode.Zp) {
			return profileNode{}, profileInvalid
		}
	}
	name := strings.TrimSpace(raw)
	kind := textField(proxy, "type")
	if name == "" || utf8.RuneCountInString(name) > 128 || kind == "" || len(kind) > 32 {
		return profileNode{}, profileInvalid
	}
	// Only remote types in the reviewed build with a server and port. This
	// does not validate credentials or promise transport compatibility.
	switch kind {
	case "ss", "ssr", "socks5", "http", "vmess", "vless", "snell", "trojan",
		"hysteria", "hysteria2", "wireguard", "tuic", "shadowquic", "gost-relay",
		"ssh", "mieru", "anytls", "sudoku", "masque", "trusttunnel":
	default:
		return profileNode{}, profileUnsupported
	}
	if !validAddress(proxy) {
		return profileNode{}, profileInvalid
	}
	params := parameter(proxy).Map
	delete(params, "name")
	delete(params, "type")
	return profileNode{Name: name, Kind: kind, Params: params}, ok
}

func profileJSON(input []byte) ([]byte, int) {
	return profileWithUsage(input, nil)
}

func profileWithUsage(input []byte, usage *subscriptionUsage) ([]byte, int) {
	if len(input) > maxProfileBytes {
		return nil, profileLimit
	}
	input = bytes.TrimPrefix(input, []byte("\xef\xbb\xbf"))
	if !utf8.Valid(input) || bytes.IndexByte(input, 0) >= 0 {
		return nil, profileInvalid
	}
	// Reject directives before decoding: tag prefixes can multiply a long
	// document-wide value across many otherwise short nodes.
	for i, ch := range input {
		if ch == '%' {
			prev, _ := utf8.DecodeLastRune(input[:i])
			if i == 0 || strings.ContainsRune("\r\n\u0085\u2028\u2029\ufeff", prev) {
				return nil, profileInvalid
			}
		}
	}
	var doc yaml.Node
	d := yaml.NewDecoder(bytes.NewReader(input))
	if d.Decode(&doc) != nil || len(doc.Content) != 1 || d.Decode(&yaml.Node{}) != io.EOF {
		return nil, profileInvalid
	}
	root := doc.Content[0]
	remaining := 65536
	if status := checkTree(root, 0, &remaining); status != ok {
		return nil, status
	}
	if root.Kind != yaml.MappingNode {
		return nil, profileUnsupported
	}
	list := field(root, "proxies")
	if list == nil || (list.Kind == yaml.SequenceNode && len(list.Content) == 0) {
		return nil, profileUnsupported
	}
	if list.Kind != yaml.SequenceNode {
		return nil, profileInvalid
	}
	if len(list.Content) > maxProfileNodes {
		return nil, profileLimit
	}
	nodes := make([]profileNode, len(list.Content))
	seen := make(map[string]bool, len(nodes))
	for i, proxy := range list.Content {
		node, status := readProfileNode(proxy)
		if status != ok {
			return nil, status
		}
		if seen[node.Name] {
			return nil, profileInvalid
		}
		seen[node.Name] = true
		nodes[i] = node
	}
	var buf bytes.Buffer
	encoder := json.NewEncoder(&buf)
	encoder.SetEscapeHTML(false)
	result := profileResult{Nodes: nodes, Issues: compatibility(root), Usage: usage}
	if encoder.Encode(result) != nil {
		return nil, profileInvalid
	}
	data := bytes.TrimSuffix(buf.Bytes(), []byte{'\n'})
	if len(data) > maxCatalogBytes {
		clear(data)
		return nil, profileLimit
	}
	return data, ok
}

func profileBuffer(input unsafe.Pointer, length int, output unsafe.Pointer, capacity int) int {
	if input == nil || length <= 0 || output == nil || capacity < 0 {
		return profileInvalid
	}
	if length > maxProfileBytes {
		return profileLimit
	}
	data, status := profileJSON(unsafe.Slice((*byte)(input), length))
	if status != ok {
		return status
	}
	defer clear(data)
	if len(data) > capacity {
		return profileLimit
	}
	copy(unsafe.Slice((*byte)(output), len(data)), data)
	return len(data)
}

// The caller owns both buffers for this synchronous call. Never return a Go
// pointer, a partial result or parser diagnostics containing private values.
//
//export VeloraProfile
func VeloraProfile(input unsafe.Pointer, length C.int, output unsafe.Pointer, capacity C.int) (result C.int) {
	defer func() {
		if recover() != nil {
			result = profileInvalid
		}
	}()
	return C.int(profileBuffer(input, int(length), output, int(capacity)))
}
