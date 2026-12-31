// Package main exposes a fixed offline session and a separate catalog reader.
package main

import "C"

import (
	"sync"

	"github.com/metacubex/mihomo/config"
	Cst "github.com/metacubex/mihomo/constant"
	"github.com/metacubex/mihomo/hub/executor"
	"github.com/metacubex/mihomo/listener/inner"
	"github.com/metacubex/mihomo/log"
	"github.com/metacubex/mihomo/tunnel"
)

const validationConfig = `
mode: rule
rules: ["MATCH,REJECT"]
log-level: silent
ipv6: false
find-process-mode: off
geo-auto-update: false
external-ui-url: ""
profile: {store-selected: false, store-fake-ip: false}
experimental: {quic-go-disable-ecn: false}
dns: {enable: false, use-system-hosts: false, fallback-filter: {geoip: false}}
tun: {enable: false, auto-route: false, auto-detect-interface: false}
`

// Keep these values in sync with the Rust boundary. Never export Go pointers,
// raw errors or arbitrary configuration across the ABI.
const (
	ok = iota
	invalidConfig
	internal
	unexpectedExit
)

var session struct {
	sync.Mutex
	active bool
	// Only the separate forwarding build installs a drain hook.
	beforeShutdown func()
}

func offline(cfg *config.Config) bool {
	g, c := cfg.General, cfg.Controller
	return g.Mode == tunnel.Rule && !g.AllowLan && g.Port == 0 && g.SocksPort == 0 &&
		g.RedirPort == 0 && g.TProxyPort == 0 && g.MixedPort == 0 &&
		g.ShadowSocksConfig == "" && g.VmessConfig == "" && !g.TuicServer.Enable &&
		!g.Tun.Enable && !g.GeoAutoUpdate && !cfg.DNS.Enable && !cfg.NTP.Enable &&
		!cfg.Profile.StoreSelected && !cfg.Profile.StoreFakeIP &&
		c.ExternalController == "" && c.ExternalControllerTLS == "" &&
		c.ExternalControllerUnix == "" && c.ExternalControllerPipe == "" && c.ExternalUI == "" &&
		len(cfg.Listeners) == 0 && len(cfg.Tunnels) == 0 && len(cfg.RuleProviders) == 0 &&
		len(cfg.Rules) == 1 && cfg.Rules[0].RuleType() == Cst.MATCH && cfg.Rules[0].Adapter() == "REJECT"
}

func ready() bool {
	rules := tunnel.Rules()
	if tunnel.Status() != tunnel.Running || tunnel.Mode() != tunnel.Rule || len(rules) != 1 {
		return false
	}
	matched, name := rules[0].Match(&Cst.Metadata{}, Cst.RuleMatchHelper{})
	proxy := tunnel.Proxies()[name]
	return matched && proxy != nil && proxy.Type() == Cst.Reject && len(tunnel.Listeners()) == 0
}

// Shutdown alone does not suspend the tunnel or release the active rule graph.
func shutdown() (result int) {
	defer func() {
		if recover() != nil {
			result = internal
		}
	}()
	if session.beforeShutdown != nil {
		session.beforeShutdown()
	}
	tunnel.OnSuspend()
	executor.Shutdown()
	inner.New(nil)
	tunnel.UpdateRules(nil, nil, nil)
	tunnel.UpdateProxies(nil, nil)
	tunnel.UpdateSniffer(nil)
	session.active = false
	return ok
}

func start(profile string) (result int) {
	session.Lock()
	defer session.Unlock()
	if session.active {
		return internal
	}
	defer func() {
		if recover() != nil {
			result = internal
		}
		if result != ok && session.active {
			shutdown()
		}
	}()
	log.SetLevel(log.SILENT)
	cfg, err := executor.ParseWithBytes([]byte(profile))
	if err != nil || !offline(cfg) {
		return invalidConfig
	}
	// Do not install the implicit selector, health checks or DIRECT fallback.
	cfg.Providers = nil
	cfg.Proxies = map[string]Cst.Proxy{"REJECT": cfg.Proxies["REJECT"]}
	session.active = true
	executor.ApplyConfig(cfg, false)
	if !ready() {
		return internal
	}
	return ok
}

//export VeloraMihomoStart
func VeloraMihomoStart() C.int {
	return C.int(start(validationConfig))
}

//export VeloraMihomoStop
func VeloraMihomoStop() (result C.int) {
	session.Lock()
	defer session.Unlock()
	if !session.active {
		return unexpectedExit
	}
	defer func() {
		panicked := recover() != nil
		if shutdown() != ok || panicked {
			result = internal
		}
	}()
	if !ready() {
		return unexpectedExit
	}
	return ok
}

func main() {}
