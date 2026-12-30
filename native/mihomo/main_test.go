package main

import (
	"testing"

	"github.com/metacubex/mihomo/hub/executor"
	"github.com/metacubex/mihomo/listener/inner"
	"github.com/metacubex/mihomo/tunnel"
)

func assertStopped(t *testing.T) {
	t.Helper()
	if session.active || tunnel.Status() != tunnel.Suspend || inner.GetTunnel() != nil ||
		len(tunnel.Rules()) != 0 || len(tunnel.Proxies()) != 0 || len(tunnel.Listeners()) != 0 {
		t.Fatal("the previous session was not released")
	}
}

func TestValidationLifecycle(t *testing.T) {
	assertStopped(t)
	for _, invalid := range []string{"rules: [", validationConfig + "mixed-port: 1\n", "rules: [MATCH]"} {
		if start(invalid) != invalidConfig {
			t.Fatal("unsafe or malformed configuration accepted")
		}
		assertStopped(t)
	}
	for range 10 {
		if VeloraMihomoStart() != ok || VeloraMihomoStart() != internal {
			t.Fatal("expected exactly one owner")
		}
		g := executor.GetGeneral()
		if tunnel.Status() != tunnel.Running || inner.GetTunnel() == nil ||
			len(tunnel.Proxies()) != 1 || tunnel.Proxies()["REJECT"] == nil ||
			len(tunnel.Providers()) != 0 || len(tunnel.Listeners()) != 0 ||
			g.Port != 0 || g.MixedPort != 0 || g.SocksPort != 0 || g.Tun.Enable || g.AllowLan {
			t.Fatal("unexpected active core state")
		}
		if VeloraMihomoStop() != ok {
			t.Fatal("stop failed")
		}
		assertStopped(t)
	}
	if VeloraMihomoStart() != ok {
		t.Fatal("restart failed")
	}
	tunnel.OnSuspend()
	if VeloraMihomoStop() != unexpectedExit {
		t.Fatal("unexpected suspension was not reported")
	}
	assertStopped(t)
}
