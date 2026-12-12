package api

import (
	"context"
	"fmt"
	"net"
	"net/http"
	"strings"
	"time"

	"github.com/easytier/private-console/server/internal/store"
)

// 中继节点管理对齐官方 /admin/infra/relay-nodes。
// 私有化部署下不区分平台管理员与普通用户，登录用户即可运维自建中继。

func (a *API) handleListRelayNodes(w http.ResponseWriter, r *http.Request) {
	list, err := a.Store.ListRelayNodes()
	if err != nil {
		writeJSON(w, 500, map[string]any{"error": err.Error()})
		return
	}
	if list == nil {
		list = []store.RelayNode{}
	}
	writeJSON(w, 200, list)
}

type relayNodeReq struct {
	Name        string   `json:"name"`
	Region      string   `json:"region"`
	Host        string   `json:"host"`
	RelayPort   int      `json:"relay_port"`
	WSPort      int      `json:"ws_port"`
	Protocols   []string `json:"protocols"`
	Enabled     *bool    `json:"enabled"`
	NetworkName string   `json:"network_name"`
}

func (req relayNodeReq) toInput() store.RelayNodeInput {
	return store.RelayNodeInput{
		Name: req.Name, Region: req.Region, Host: req.Host,
		RelayPort: req.RelayPort, WSPort: req.WSPort, Protocols: req.Protocols,
		Enabled: req.Enabled, NetworkName: req.NetworkName,
	}
}

// 中继监听协议白名单：与官方网络设置里「中继协议」一致，同一中继一次只启用一种。
var relayListenProtocols = map[string]bool{"tcp": true, "udp": true, "ws": true, "wss": true, "quic": true}

func (req *relayNodeReq) validate() string {
	if strings.TrimSpace(req.Host) == "" {
		return "host required"
	}
	for _, p := range req.Protocols {
		if !relayListenProtocols[strings.ToLower(strings.TrimSpace(p))] {
			return "invalid protocol: " + p + " (tcp|udp|ws|wss|quic)"
		}
	}
	for _, p := range req.Protocols {
		if strings.EqualFold(p, "ws") || strings.EqualFold(p, "wss") {
			if req.WSPort <= 0 && req.RelayPort > 0 {
				req.WSPort = req.RelayPort
			}
		}
	}
	return ""
}

func (a *API) handleCreateRelayNode(w http.ResponseWriter, r *http.Request) {
	var req relayNodeReq
	if err := decodeJSON(r, &req); err != nil {
		writeJSON(w, 400, map[string]any{"error": "bad request"})
		return
	}
	if msg := req.validate(); msg != "" {
		writeJSON(w, 400, map[string]any{"error": msg})
		return
	}
	n, err := a.Store.CreateRelayNode(req.toInput())
	if err != nil {
		writeJSON(w, 500, map[string]any{"error": err.Error()})
		return
	}
	a.audit(r, "relay_node.create", "relay_node", n.ID, map[string]any{"host": n.Host, "port": n.RelayPort})
	writeJSON(w, 200, n)
}

func (a *API) handleUpdateRelayNode(w http.ResponseWriter, r *http.Request) {
	id := r.PathValue("id")
	var req relayNodeReq
	if err := decodeJSON(r, &req); err != nil {
		writeJSON(w, 400, map[string]any{"error": "bad request"})
		return
	}
	if msg := req.validate(); msg != "" {
		writeJSON(w, 400, map[string]any{"error": msg})
		return
	}
	n, err := a.Store.UpdateRelayNode(id, req.toInput())
	if err != nil {
		writeJSON(w, 500, map[string]any{"error": err.Error()})
		return
	}
	if n == nil {
		writeJSON(w, 404, map[string]any{"error": "relay node not found"})
		return
	}
	a.audit(r, "relay_node.update", "relay_node", id, map[string]any{"host": n.Host})
	writeJSON(w, 200, n)
}

func (a *API) handleDeleteRelayNode(w http.ResponseWriter, r *http.Request) {
	id := r.PathValue("id")
	if err := a.Store.DeleteRelayNode(id); err != nil {
		writeJSON(w, 500, map[string]any{"error": err.Error()})
		return
	}
	a.audit(r, "relay_node.delete", "relay_node", id, map[string]any{})
	writeJSON(w, 200, map[string]any{"ok": true})
}

// handleRelayNodeEnrollment 返回中继接入所需的完整安装材料：
// 接入令牌、TOML 配置、systemd 单元与一键安装脚本。
func (a *API) handleRelayNodeEnrollment(w http.ResponseWriter, r *http.Request) {
	id := r.PathValue("id")
	n, err := a.Store.GetRelayNode(id)
	if err != nil || n == nil {
		writeJSON(w, 404, map[string]any{"error": "relay node not found"})
		return
	}
	token, _ := a.Store.RelayNodeJoinToken(id)
	secret, _ := a.Store.NetworkSecretByName(n.NetworkName)
	peers := []string{}
	if a.Cfg.ConfigServerURL != "" {
		peers = append(peers, a.Cfg.ConfigServerURL)
	}
	toml := store.RelayNodeConfigTOML(n, secret, peers)
	unit := relaySystemdUnit(n)
	script := relayInstallScript(a.Cfg.PublicURL, id, token, toml, unit)
	writeJSON(w, 200, map[string]any{
		"relay_node_id":   id,
		"join_token":      token,
		"network_name":    n.NetworkName,
		"toml":            toml,
		"systemd_unit":    unit,
		"install_script":  script,
		"config_server":   a.Cfg.ConfigServerURL,
		"public_relay_url": n.RelayURL,
	})
}

// handleRelayInstallScript 输出可直接 curl 执行的一键安装脚本，用 join token 做能力校验。
func (a *API) handleRelayInstallScript(w http.ResponseWriter, r *http.Request) {
	id := r.PathValue("id")
	n, err := a.Store.GetRelayNode(id)
	if err != nil || n == nil {
		http.Error(w, "relay node not found", 404)
		return
	}
	token, _ := a.Store.RelayNodeJoinToken(id)
	if token == "" || r.URL.Query().Get("token") != token {
		http.Error(w, "invalid token", 403)
		return
	}
	secret, _ := a.Store.NetworkSecretByName(n.NetworkName)
	peers := []string{}
	if a.Cfg.ConfigServerURL != "" {
		peers = append(peers, a.Cfg.ConfigServerURL)
	}
	toml := store.RelayNodeConfigTOML(n, secret, peers)
	w.Header().Set("Content-Type", "text/x-shellscript; charset=utf-8")
	_, _ = w.Write([]byte(relayInstallScript(a.Cfg.PublicURL, id, token, toml, relaySystemdUnit(n))))
}

func relaySystemdUnit(n *store.RelayNode) string {
	return fmt.Sprintf(`[Unit]
Description=EasyTier Relay Node (%s)
After=network-online.target
Wants=network-online.target

[Service]
Type=simple
ExecStart=/usr/local/bin/easytier-core -c /etc/easytier/relay.toml
Restart=always
RestartSec=3
LimitNOFILE=1048576

[Install]
WantedBy=multi-user.target
`, n.Name)
}

func relayInstallScript(publicURL, relayID, token, toml, unit string) string {
	// 目标机执行：安装 easytier-core、写入配置与 unit，随后启动。
	return fmt.Sprintf(`#!/usr/bin/env bash
set -euo pipefail
RELAY_ID=%q
JOIN_TOKEN=%q
CONSOLE=%q

if ! command -v easytier-core >/dev/null 2>&1; then
  arch=$(uname -m)
  case "$arch" in
    x86_64) pkg="x86_64-unknown-linux-musl" ;;
    aarch64) pkg="aarch64-unknown-linux-musl" ;;
    *) echo "unsupported arch: $arch" >&2; exit 1 ;;
  esac
  url=$(curl -fsSL https://api.github.com/repos/EasyTier/EasyTier/releases/latest \
    | grep -o "https://[^\"]*${pkg}.zip" | head -1)
  tmp=$(mktemp -d)
  curl -fsSL "$url" -o "$tmp/et.zip"
  (cd "$tmp" && unzip -oq et.zip && install -m755 easytier-core /usr/local/bin/easytier-core)
fi

install -d -m755 /etc/easytier
cat > /etc/easytier/relay.toml <<'ET_TOML'
%s
ET_TOML

cat > /etc/systemd/system/easytier-relay.service <<'ET_UNIT'
%s
ET_UNIT

systemctl daemon-reload
systemctl enable --now easytier-relay.service
echo "relay $RELAY_ID started; token=$JOIN_TOKEN console=$CONSOLE"
`, relayID, token, publicURL, toml, unit)
}

// handleProbeRelayNodes 并发探测全部中继节点的 TCP 可达性与握手延迟。
func (a *API) handleProbeRelayNodes(w http.ResponseWriter, r *http.Request) {
	list, err := a.Store.ListRelayNodes()
	if err != nil {
		writeJSON(w, 500, map[string]any{"error": err.Error()})
		return
	}
	ctx, cancel := context.WithTimeout(r.Context(), 6*time.Second)
	defer cancel()
	type result struct {
		ID     string `json:"id"`
		State  string `json:"health_state"`
		MS     int64  `json:"latency_ms"`
		Error  string `json:"error,omitempty"`
		Hint   string `json:"hint,omitempty"`
	}
	out := make([]result, 0, len(list))
	ch := make(chan result, len(list))
	localHosts := localAddresses()
	for _, n := range list {
		go func(n store.RelayNode) {
			state, ms, msg := probeRelay(ctx, n)
			hint := ""
			// 云主机常不支持 hairpin NAT（访问自身公网 EIP），
			// 公网探测失败但本机同端口在监听时，视为“本机中继”可用。
			port := relayProbePort(n)
			if state != "healthy" && !localHosts[n.Host] && portListening(port) {
				if s2, ms2, _ := dialProbe(ctx, "127.0.0.1", port); s2 == "healthy" {
					state, ms, msg = "healthy", ms2, ""
					hint = "本机回环可用（公网地址可能未放行安全组）"
				}
			}
			_ = a.Store.SetRelayNodeHealth(n.ID, state, ms, msg)
			ch <- result{ID: n.ID, State: state, MS: ms, Error: msg, Hint: hint}
		}(n)
	}
	for range list {
		out = append(out, <-ch)
	}
	writeJSON(w, 200, map[string]any{"results": out})
}

// relayProbePort 返回中继用于探测的端口：ws/wss 走 WS 端口，其余走中继端口。
func relayProbePort(n store.RelayNode) int {
	proto := "udp"
	if len(n.Protocols) > 0 {
		proto = strings.ToLower(n.Protocols[0])
	}
	if (proto == "ws" || proto == "wss") && n.WSPort > 0 {
		return n.WSPort
	}
	return n.RelayPort
}

// probeRelay 按中继实际协议探测可达性。
// UDP/QUIC 没有握手，这里写一个探测包并监听 ICMP 端口不可达；
// 因此返回值 "unknown" 表示“无法被动确认”，而不是不可用。
func probeRelay(ctx context.Context, n store.RelayNode) (string, int64, string) {
	proto := "udp"
	if len(n.Protocols) > 0 {
		proto = strings.ToLower(n.Protocols[0])
	}
	port := relayProbePort(n)
	switch proto {
	case "tcp", "ws", "wss":
		return dialProbe(ctx, n.Host, port)
	default:
		return udpProbe(ctx, n.Host, port)
	}
}

func udpProbe(ctx context.Context, host string, port int) (string, int64, string) {
	addr := net.JoinHostPort(host, fmt.Sprint(port))
	start := time.Now()
	conn, err := net.DialTimeout("udp", addr, 2*time.Second)
	if err != nil {
		return "unhealthy", time.Since(start).Milliseconds(), err.Error()
	}
	defer conn.Close()
	_ = conn.SetDeadline(time.Now().Add(1500 * time.Millisecond))
	// 只发送一个最小的探测包；收到 ECONNREFUSED 说明端口关闭。
	if _, err := conn.Write([]byte{0, 0, 0, 0}); err != nil {
		return "unhealthy", time.Since(start).Milliseconds(), err.Error()
	}
	buf := make([]byte, 64)
	if _, err := conn.Read(buf); err != nil {
		if ne, ok := err.(net.Error); ok && ne.Timeout() {
			return "unknown", time.Since(start).Milliseconds(), ""
		}
		return "unhealthy", time.Since(start).Milliseconds(), err.Error()
	}
	return "healthy", time.Since(start).Milliseconds(), ""
}

func dialProbe(ctx context.Context, host string, port int) (string, int64, string) {
	addr := net.JoinHostPort(host, fmt.Sprint(port))
	start := time.Now()
	d := net.Dialer{Timeout: 3 * time.Second}
	conn, err := d.DialContext(ctx, "tcp", addr)
	ms := time.Since(start).Milliseconds()
	if err != nil {
		return "unhealthy", ms, err.Error()
	}
	_ = conn.Close()
	return "healthy", ms, ""
}

// portListening 判断本机是否有进程在该端口监听。
func portListening(port int) bool {
	conn, err := net.DialTimeout("tcp", net.JoinHostPort("127.0.0.1", fmt.Sprint(port)), 500*time.Millisecond)
	if err != nil {
		return false
	}
	_ = conn.Close()
	return true
}

// localAddresses 返回本机全部 IPv4 地址集合，用于识别“中继就部署在本机”的场景。
func localAddresses() map[string]bool {
	out := map[string]bool{"127.0.0.1": true, "localhost": true}
	addrs, err := net.InterfaceAddrs()
	if err != nil {
		return out
	}
	for _, a := range addrs {
		if ipn, ok := a.(*net.IPNet); ok {
			if ip4 := ipn.IP.To4(); ip4 != nil {
				out[ip4.String()] = true
			}
		}
	}
	return out
}
