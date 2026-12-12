package api

import "testing"

func TestConfigDiff(t *testing.T) {
	before := map[string]any{"relay_protocol": "udp", "no_tun": false, "updated_at": "x", "listener_protocols": []any{"tcp"}}
	after := map[string]any{"relay_protocol": "wss", "no_tun": false, "updated_at": "y", "listener_protocols": []any{"tcp"}}
	d := configDiff(before, after)
	if len(d) != 1 {
		t.Fatalf("want 1 change, got %d: %v", len(d), d)
	}
	c := d["relay_protocol"].(map[string]any)
	if c["from"] != "udp" || c["to"] != "wss" {
		t.Fatalf("bad diff: %v", c)
	}
	if _, ok := d["updated_at"]; ok {
		t.Fatal("updated_at should be ignored")
	}
}
