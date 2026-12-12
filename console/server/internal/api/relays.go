package api

import (
	"encoding/json"
	"fmt"
	"net/http"
	"strings"

	"github.com/easytier/private-console/server/internal/store"
)

func (a *API) handleListRelays(w http.ResponseWriter, r *http.Request) {
	list, err := a.Store.ListRelays()
	if err != nil {
		writeJSON(w, 500, map[string]any{"error": err.Error()})
		return
	}
	if list == nil {
		list = []store.Relay{}
	}
	writeJSON(w, 200, list)
}

func (a *API) handleCreateRelay(w http.ResponseWriter, r *http.Request) {
	var req struct {
		Name     string `json:"name"`
		Address  string `json:"address"`
		Protocol string `json:"protocol"`
		Port     int    `json:"port"`
		Network  string `json:"network"`
		Region   string `json:"region"`
	}
	if err := json.NewDecoder(r.Body).Decode(&req); err != nil || req.Address == "" {
		writeJSON(w, 400, map[string]any{"error": "address required"})
		return
	}
	if req.Protocol == "" {
		req.Protocol = "tcp"
	}
	if req.Port == 0 {
		req.Port = 11010
	}
	if req.Name == "" {
		req.Name = "relay-" + req.Address
	}
	rl, err := a.Store.CreateRelay(req.Name, req.Address, req.Protocol, req.Port, req.Network, req.Region)
	if err != nil {
		writeJSON(w, 500, map[string]any{"error": err.Error()})
		return
	}
	writeJSON(w, 200, rl)
}

func (a *API) handleDeleteRelay(w http.ResponseWriter, r *http.Request) {
	if err := a.Store.DeleteRelay(r.PathValue("id")); err != nil {
		writeJSON(w, 500, map[string]any{"error": err.Error()})
		return
	}
	writeJSON(w, 200, map[string]any{"ok": true})
}

// handleRelayConfig 生成中继节点的 easytier-core 启动配置（TOML）。
func (a *API) handleRelayConfig(w http.ResponseWriter, r *http.Request) {
	rl, err := a.Store.GetRelay(r.PathValue("id"))
	if err != nil || rl == nil {
		writeJSON(w, 404, map[string]any{"error": "relay not found"})
		return
	}
	network := rl.Network
	if network == "" {
		network = "et-relay"
	}
	secret := "REPLACE_WITH_A_LONG_RANDOM_SECRET"
	toml := fmt.Sprintf(`listeners = ["%s://0.0.0.0:%d", "udp://0.0.0.0:%d"]

[network_identity]
network_name = %q
network_secret = %q

[flags]
no_tun = true
private_mode = true
enable_relay_network_whitelist = true
relay_network_whitelist = ["*"]
`, rl.Protocol, rl.Port, rl.Port, network, secret)
	w.Header().Set("Content-Type", "text/plain; charset=utf-8")
	w.WriteHeader(200)
	_, _ = w.Write([]byte("# 保存为 /etc/easytier/relay.toml 并以 root 运行 easytier-core -c 该文件\n" +
		strings.TrimSpace(toml) + "\n"))
}
