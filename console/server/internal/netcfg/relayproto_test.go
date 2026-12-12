package netcfg

import (
	"testing"

	"github.com/easytier/private-console/server/internal/store"
)

func TestApplyRewritesPeerURLsByRelayProtocol(t *testing.T) {
	base := map[string]any{"peer_urls": []string{"tcp://42.193.122.117:11010"}}
	cfg := &store.NetworkConfig{RelayProtocol: "tcp"}
	Apply(base, cfg)
	got := base["peer_urls"].([]string)
	if got[0] != "tcp://42.193.122.117:11010" {
		t.Fatalf("tcp: %v", got)
	}
	base2 := map[string]any{"peer_urls": []string{"tcp://42.193.122.117:11010"}}
	Apply(base2, &store.NetworkConfig{RelayProtocol: "wss"})
	if u := base2["peer_urls"].([]string)[0]; u != "wss://42.193.122.117:11013" {
		t.Fatalf("wss: %v", u)
	}
	// 没有 peer_urls 时不应产生空键
	base3 := map[string]any{}
	Apply(base3, &store.NetworkConfig{RelayProtocol: "udp"})
	if _, ok := base3["peer_urls"]; ok {
		t.Fatalf("unexpected peer_urls: %v", base3["peer_urls"])
	}
}
