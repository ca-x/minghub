package netcfg

import (
	"reflect"
	"testing"
)

func TestApplyNodeOverrides(t *testing.T) {
	cfg := map[string]any{"hostname": "before", "virtual_ipv4": "10.20.0.4", "disable_udp_hole_punching": false}
	peerRelay := false
	ApplyNodeOverrides(cfg, map[string]any{
		"hostname": "edge", "ipv4": "10.20.0.22", "p2p_mode": "relay_preferred",
		"hole_punch_udp_enabled": false, "listener_protocols": []any{"tcp", "quic"},
	}, &peerRelay)
	if cfg["hostname"] != "edge" || cfg["virtual_ipv4"] != "10.20.0.22" {
		t.Fatalf("identity override not applied: %#v", cfg)
	}
	if cfg["disable_p2p"] != true || cfg["disable_udp_hole_punching"] != true || cfg["disable_relay_data"] != true {
		t.Fatalf("boolean override mapping incorrect: %#v", cfg)
	}
	want := []string{"tcp://0.0.0.0:11010", "quic://0.0.0.0:11012"}
	if !reflect.DeepEqual(cfg["listener_urls"], want) {
		t.Fatalf("listener URLs = %#v, want %#v", cfg["listener_urls"], want)
	}
}
