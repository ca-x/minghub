package api

import (
	"context"
	"crypto/tls"
	"fmt"
	"net"
	"net/http"
	"strings"
	"time"

	"github.com/easytier/private-console/server/internal/store"
)

// handleRelayPreflight 在切换网络「中继协议」前做一致性校验：
// 登记的中继是否按同一协议监听、客户端要连的端口是否可达、wss 是否有可用的 TLS 反代。
// 返回 error 级问题时前端会要求二次确认，避免“选了 wss 却没人配 TLS”这类静默失败。
//
// POST /api/v1/tenants/{tid}/networks/{id}/relay-preflight  {"relay_protocol":"udp"}
func (a *API) handleRelayPreflight(w http.ResponseWriter, r *http.Request) {
	tid, nid := r.PathValue("tid"), r.PathValue("id")
	n, err := a.Store.GetNetwork(nid)
	if err != nil || n == nil || n.TenantID != tid {
		writeJSON(w, 404, map[string]any{"error": "network not found"})
		return
	}
	var req struct {
		RelayProtocol string `json:"relay_protocol"`
		// Record 为 true 时写审计日志。前端只在用户手动切换协议时置 true，
		// 避免每次打开配置弹窗都产生一条审计。
		Record bool `json:"record"`
	}
	_ = decodeJSON(r, &req)
	proto := strings.ToLower(strings.TrimSpace(req.RelayProtocol))
	if proto == "" {
		if cfg, err := a.Store.GetNetworkConfig(tid, nid); err == nil && cfg != nil {
			proto = cfg.RelayProtocol
		}
	}
	if _, ok := relayProtocolPort(proto); !ok {
		writeJSON(w, 400, map[string]any{"error": "invalid relay_protocol (udp|tcp|ws|wss|quic)"})
		return
	}

	ctx, cancel := context.WithTimeout(r.Context(), 8*time.Second)
	defer cancel()

	relays := a.relaysForNetwork(n)
	checks := make([]map[string]any, 0, len(relays)*2+1)
	errors, warnings := 0, 0
	add := func(level, relay, message, hint string) {
		switch level {
		case "error":
			errors++
		case "warning":
			warnings++
		}
		checks = append(checks, map[string]any{
			"level": level, "relay": relay, "message": message, "hint": hint,
		})
	}

	if len(relays) == 0 {
		add("warning", "-", "没有登记与该网络关联的中继节点", "在「自建中继」页登记中继并关联本网络，否则无法校验数据面")
	} else if len(relays) > 1 {
		add("warning", "-", fmt.Sprintf("%d 个中继关联本网络，但官方同一网络一次只启用一种协议", len(relays)),
			"多余的中继会因协议不一致而无法参与转发，建议只保留一个")
	}

	for _, rn := range relays {
		name := rn.Name
		if name == "" {
			name = rn.Host
		}
		relayProto, ok := primaryProtocol(rn)
		if !ok {
			add("error", name, "中继未选择监听协议", "在「自建中继 → 编辑」里为该中继指定协议")
		} else if relayProto != proto {
			add("error", name, fmt.Sprintf("中继按 %s 监听，但网络选择了 %s", strings.ToUpper(relayProto), strings.ToUpper(proto)),
				fmt.Sprintf("把中继改成 %s 监听，或把网络的中继协议改回 %s", strings.ToUpper(proto), strings.ToUpper(relayProto)))
		}

		port := relayListenPort(rn, proto)
		if (proto == "ws" || proto == "wss") && rn.WSPort <= 0 {
			add("error", name, "WS/WSS 协议缺少 WS 端口", "在「自建中继 → 编辑」中填写 WS 端口")
			// 没有 WS 端口就没有可探测的目标，避免再去探中继端口产生误导性结论。
			continue
		}
		if !rn.Enabled {
			add("warning", name, "中继已停用", "启用后节点才能经它转发")
		}

		switch proto {
		case "udp", "quic":
			state, ms, msg := udpProbe(ctx, rn.Host, port)
			if state == "healthy" {
				add("info", name, fmt.Sprintf("%s %d 可达（%dms）", strings.ToUpper(proto), port, ms), "")
			} else if localHost(rn.Host) && portListening(port) {
				add("info", name, fmt.Sprintf("%s %d 本机在监听", strings.ToUpper(proto), port), "公网地址未做 hairpin 测试")
			} else if state == "unknown" {
				add("info", name, fmt.Sprintf("%s %d 无法主动确认（无握手）", strings.ToUpper(proto), port),
					"以节点实际连通为准；若节点连不上，先查安全组/防火墙是否放行该 UDP 端口")
			} else {
				add("error", name, fmt.Sprintf("%s %d 不可达", strings.ToUpper(proto), port), msg)
			}
		case "tcp":
			state, ms, msg := dialProbe(ctx, rn.Host, port)
			if state == "healthy" {
				add("info", name, fmt.Sprintf("TCP %d 可达（%dms）", port, ms), "")
			} else {
				add("error", name, fmt.Sprintf("TCP %d 不可达", port), msg)
			}
		case "wss", "ws":
			if proto == "wss" {
				checkWebSocketTLS(ctx, rn.Host, port, name, add)
			} else {
				state, ms, msg := dialProbe(ctx, rn.Host, port)
				if state == "healthy" {
					add("info", name, fmt.Sprintf("WS %d 可达（%dms）", port, ms), "明文 WS 不适合跨公网使用")
				} else {
					add("error", name, fmt.Sprintf("WS %d 不可达", port), msg)
				}
			}
		}
	}

	// 网络记录里的 peer_urls 必须与所选协议一致，否则节点会连错端口。
	for _, u := range n.RelayURLs {
		if scheme, _, ok := splitURL(u); ok && scheme != proto {
			add("warning", "-", fmt.Sprintf("网络的中继地址仍是 %s，与所选 %s 不一致", u, strings.ToUpper(proto)),
				"保存后会按所选协议改写下发地址；若中继端口是自定义映射请手动核对")
		}
	}

	resp := map[string]any{
		"ok":       errors == 0,
		"protocol": proto,
		"errors":   errors,
		"warnings": warnings,
		"checks":   checks,
	}
	if req.Record {
		failed := make([]string, 0, errors)
		for _, c := range checks {
			if c["level"] == "error" {
				failed = append(failed, fmt.Sprint(c["message"]))
			}
		}
		a.audit(r, "network.relay_protocol.check", "network", nid, map[string]any{
			"relay_protocol": proto,
			"passed":         errors == 0,
			"errors":         errors,
			"warnings":       warnings,
			"blocking":       failed,
		})
	}
	writeJSON(w, 200, resp)
}

// relaysForNetwork 找出与本网络关联的中继；未关联任何中继时回退到全部启用的中继。
func (a *API) relaysForNetwork(n *store.Network) []store.RelayNode {
	all, err := a.Store.ListRelayNodes()
	if err != nil {
		return nil
	}
	matched := make([]store.RelayNode, 0, len(all))
	for _, rn := range all {
		if rn.NetworkName != "" && rn.NetworkName == n.NetworkName {
			matched = append(matched, rn)
		}
	}
	if len(matched) > 0 {
		return matched
	}
	return all
}

func primaryProtocol(rn store.RelayNode) (string, bool) {
	if len(rn.Protocols) == 0 {
		return "", false
	}
	return strings.ToLower(strings.TrimSpace(rn.Protocols[0])), true
}

// relayListenPort 返回客户端在所选协议下实际会连的端口：
// 优先用中继登记的端口，缺失时回退到该协议的默认端口。
func relayListenPort(rn store.RelayNode, proto string) int {
	if proto == "ws" || proto == "wss" {
		if rn.WSPort > 0 {
			return rn.WSPort
		}
		if p, ok := relayProtocolPort(proto); ok {
			return p
		}
	}
	if rn.RelayPort > 0 {
		return rn.RelayPort
	}
	p, _ := relayProtocolPort(proto)
	return p
}

// relayProtocolPort 与 netcfg 的端口约定保持一致，避免前后端理解漂移。
func relayProtocolPort(proto string) (int, bool) {
	switch proto {
	case "tcp", "udp":
		return 11010, true
	case "ws":
		return 11011, true
	case "quic":
		return 11012, true
	case "wss":
		return 11013, true
	}
	return 0, false
}

// checkWebSocketTLS 校验 wss：先做 TLS 握手，再发一次 WebSocket Upgrade，期望 101。
func checkWebSocketTLS(ctx context.Context, host string, port int, name string,
	add func(level, relay, message, hint string)) {
	checkWebSocketTLSWithConfig(ctx, host, port, name, nil, add)
}

// checkWebSocketTLSWithConfig 允许测试注入 TLS 配置（例如信任自签名证书的 RootCAs）。
func checkWebSocketTLSWithConfig(ctx context.Context, host string, port int, name string,
	tlsConf *tls.Config, add func(level, relay, message, hint string)) {
	addr := net.JoinHostPort(host, fmt.Sprint(port))
	if tlsConf == nil {
		tlsConf = &tls.Config{MinVersion: tls.VersionTLS12}
	}
	tlsConf.ServerName = host
	dialer := &net.Dialer{Timeout: 3 * time.Second}
	conn, err := tls.DialWithDialer(dialer, "tcp", addr, tlsConf)
	if err != nil {
		if strings.Contains(strings.ToLower(err.Error()), "certificate") {
			// TLS 存在但证书不可信：wss 能通但节点侧可能校验失败。
			add("warning", name, fmt.Sprintf("WSS %d TLS 握手成功但证书校验失败", port),
				"确认反代证书链完整、域名与证书一致："+err.Error())
			return
		}
		add("error", name, fmt.Sprintf("WSS %d TLS 握手失败", port),
			"该端口没有可用的 TLS 反代；要么在中继前配置 HTTPS 反代，要么改用 UDP/TCP")
		return
	}
	defer conn.Close()
	_ = conn.SetDeadline(time.Now().Add(3 * time.Second))
	req := fmt.Sprintf("GET / HTTP/1.1\r\nHost: %s\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n"+
		"Sec-WebSocket-Key: ZWFzeXRpZXItcHJlZmxpZ2h0\r\nSec-WebSocket-Version: 13\r\n\r\n", host)
	if _, err := conn.Write([]byte(req)); err != nil {
		add("warning", name, fmt.Sprintf("WSS %d TLS 正常但 Upgrade 请求发送失败", port), err.Error())
		return
	}
	buf := make([]byte, 64)
	readCtx, cancel := context.WithTimeout(ctx, 3*time.Second)
	defer cancel()
	_ = conn.SetReadDeadline(time.Now().Add(3 * time.Second))
	nRead, err := conn.Read(buf)
	if err != nil || readCtx.Err() != nil {
		add("warning", name, fmt.Sprintf("WSS %d TLS 正常但未返回 HTTP 响应", port),
			"反代可能没有转发到中继的 WS 监听端口")
		return
	}
	line := string(buf[:nRead])
	switch {
	case strings.Contains(line, "101"):
		add("info", name, fmt.Sprintf("WSS %d TLS + WebSocket 握手成功", port), "")
	case strings.Contains(line, "400") || strings.Contains(line, "426") || strings.Contains(line, "403") || strings.Contains(line, "404"):
		add("warning", name, fmt.Sprintf("WSS %d 有 HTTP 响应但不是 101（%s）", port, firstLine(line)),
			"反代路径可能没指向 easytier 的 ws 监听，检查 location 与 Upgrade 头透传")
	default:
		add("warning", name, fmt.Sprintf("WSS %d 响应异常：%s", port, firstLine(line)), "")
	}
}

func firstLine(s string) string {
	if i := strings.IndexAny(s, "\r\n"); i > 0 {
		return s[:i]
	}
	return strings.TrimSpace(s)
}

func splitURL(raw string) (scheme, hostport string, ok bool) {
	i := strings.Index(raw, "://")
	if i <= 0 {
		return "", "", false
	}
	return strings.ToLower(raw[:i]), raw[i+3:], true
}

func localHost(host string) bool {
	return localAddresses()[host]
}
