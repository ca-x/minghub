// Package netcfg 把控制台的网络配置/ACL 结构转换为 easytier 客户端可识别的字段。
// webhook 下发与 RPC 重下发共用这套映射，避免两处实现漂移。
package netcfg

import (
	"encoding/json"
	"fmt"
	"strconv"
	"strings"

	"github.com/easytier/private-console/server/internal/store"
)

// Apply 把网络配置写入 network_config map（键名采用 easytier proto 的字段名）。
func Apply(cfg map[string]any, nc *store.NetworkConfig) {
	cfg["no_tun"] = nc.NoTun
	cfg["latency_first"] = nc.LatencyFirst
	cfg["use_smoltcp"] = nc.UserspaceStack
	cfg["enable_kcp_proxy"] = nc.KCPProxyEnabled
	cfg["disable_kcp_input"] = !nc.KCPInputEnabled
	cfg["enable_quic_proxy"] = nc.QUICProxyEnabled
	cfg["disable_quic_input"] = !nc.QUICInputEnabled
	cfg["disable_udp_hole_punching"] = !nc.HolePunchUDPEnabled
	cfg["disable_tcp_hole_punching"] = !nc.HolePunchTCPEnabled
	cfg["disable_sym_hole_punching"] = nc.DisableSymHolePunching
	cfg["enable_magic_dns"] = nc.MagicDNSEnabled
	cfg["proxy_forward_by_system"] = nc.ProxyForwardBySystem
	cfg["lazy_p2p"] = nc.LazyP2P
	cfg["need_p2p"] = nc.NeedP2P
	cfg["disable_p2p"] = nc.P2PMode == "relay"
	cfg["p2p_only"] = nc.P2PMode == "p2p"

	if !nc.AllowRelay {
		cfg["disable_relay_data"] = true
	}
	if len(nc.ExitNodes) > 0 {
		cfg["exit_nodes"] = nc.ExitNodes
	}
	if len(nc.ListenerProtocols) > 0 {
		if urls := ListenerURLs(nc.ListenerProtocols); len(urls) > 0 {
			cfg["listener_urls"] = urls
		}
	}
	if nc.RelayProtocol != "" {
		if peers, ok := cfg["peer_urls"].([]string); ok {
			cfg["peer_urls"] = PeerURLs(peers, nc.RelayProtocol)
		}
	}
}

func ApplyNodeOverrides(cfg map[string]any, overrides map[string]any, peerRelay *bool) {
	for key, coreKey := range map[string]string{
		"kcp_proxy_enabled": "enable_kcp_proxy", "quic_proxy_enabled": "enable_quic_proxy",
		"proxy_forward_by_system": "proxy_forward_by_system", "lazy_p2p": "lazy_p2p",
		"need_p2p": "need_p2p", "magic_dns_enabled": "enable_magic_dns",
		"latency_first": "latency_first", "userspace_stack": "use_smoltcp", "no_tun": "no_tun",
		"socks5_enabled": "enable_socks5",
	} {
		if v, ok := overrides[key].(bool); ok {
			cfg[coreKey] = v
		}
	}
	for key, coreKey := range map[string]string{
		"kcp_input_enabled": "disable_kcp_input", "quic_input_enabled": "disable_quic_input",
		"hole_punch_udp_enabled": "disable_udp_hole_punching", "hole_punch_tcp_enabled": "disable_tcp_hole_punching",
	} {
		if v, ok := overrides[key].(bool); ok {
			cfg[coreKey] = !v
		}
	}
	if v, ok := overrides["disable_sym_hole_punching"].(bool); ok {
		cfg["disable_sym_hole_punching"] = v
	}
	if mode, ok := overrides["p2p_mode"].(string); ok {
		cfg["disable_p2p"] = mode == "relay_preferred"
		cfg["p2p_only"] = mode == "p2p_only"
	}
	if protocols, ok := overrides["listener_protocols"].([]any); ok {
		values := make([]string, 0, len(protocols))
		for _, protocol := range protocols {
			if p, ok := protocol.(string); ok {
				values = append(values, p)
			}
		}
		settings, _ := overrides["listener_settings"].(map[string]any)
		if len(settings) == 0 {
			cfg["listener_urls"] = ListenerURLs(values)
		} else {
			listeners := make([]string, 0, len(values))
			mapped := make([]string, 0, len(values))
			for _, protocol := range values {
				setting, _ := settings[protocol].(map[string]any)
				port, _ := setting["port"].(float64)
				if port == 0 {
					listeners = append(listeners, ListenerURLs([]string{protocol})...)
				} else {
					listeners = append(listeners, listenerURL(protocol, int(port)))
				}
				if address, ok := setting["mapped_address"].(string); ok && address != "" {
					mapped = append(mapped, address)
				}
			}
			cfg["listener_urls"] = listeners
			cfg["mapped_listeners"] = mapped
		}
	}
	if hostname, ok := overrides["hostname"].(string); ok && hostname != "" {
		cfg["hostname"] = hostname
	}
	if port, ok := overrides["socks5_port"].(float64); ok {
		cfg["socks5_port"] = int32(port)
	}
	if ipv4, ok := overrides["ipv4"].(string); ok && ipv4 != "" {
		cfg["virtual_ipv4"] = ipv4
	}
	if peerRelay != nil {
		cfg["disable_relay_data"] = !*peerRelay
	}
}

func listenerURL(protocol string, port int) string {
	if protocol == "ws" || protocol == "wss" {
		return fmt.Sprintf("%s://0.0.0.0:%d/", protocol, port)
	}
	return fmt.Sprintf("%s://0.0.0.0:%d", protocol, port)
}

func ApplyManualRoutes(cfg map[string]any, enabled bool, routes []string) {
	cfg["enable_manual_routes"] = enabled
	if enabled {
		cfg["routes"] = routes
	}
}

// relayProtocolPorts 是中继协议在客户端侧的默认端口，与 ListenerURLs 保持一致。
// tcp/udp 共用 11010，ws/wss/quic 各自独立端口。
var relayProtocolPorts = map[string]string{
	"tcp":  "11010",
	"udp":  "11010",
	"ws":   "11011",
	"wss":  "11013",
	"quic": "11012",
}

// PeerURLs 按网络选定的中继协议改写节点侧的 peer_urls。
// 官方同一网络的中继一次只启用一种协议，默认 udp；wss 需中继侧由反代提供 TLS。
// 只有当地址仍是中继默认端口时才替换端口，避免破坏运维自定义的端口映射。
func PeerURLs(urls []string, protocol string) []string {
	protocol = strings.ToLower(strings.TrimSpace(protocol))
	port, ok := relayProtocolPorts[protocol]
	if !ok {
		return urls
	}
	out := make([]string, 0, len(urls))
	for _, raw := range urls {
		out = append(out, rewritePeerURL(raw, protocol, port))
	}
	return out
}

func rewritePeerURL(raw, protocol, port string) string {
	sep := strings.Index(raw, "://")
	if sep <= 0 {
		return protocol + "://" + raw
	}
	rest := raw[sep+3:]
	rest = strings.TrimSuffix(rest, "/")
	host, curPort := rest, ""
	// 兼容 IPv6 字面量：[::1]:11010
	if strings.HasPrefix(rest, "[") {
		if i := strings.Index(rest, "]"); i > 0 {
			host = rest[:i+1]
			if strings.HasPrefix(rest[i+1:], ":") {
				curPort = rest[i+2:]
			}
		}
	} else if i := strings.LastIndex(rest, ":"); i > 0 {
		host, curPort = rest[:i], rest[i+1:]
	}
	if curPort == "" || curPort == "11010" {
		curPort = port
	}
	return protocol + "://" + host + ":" + curPort
}

// ListenerURLs 把协议名映射为 easytier 的监听 URL。
func ListenerURLs(protocols []string) []string {
	out := make([]string, 0, len(protocols))
	for _, p := range protocols {
		switch p {
		case "tcp":
			out = append(out, "tcp://0.0.0.0:11010")
		case "udp":
			out = append(out, "udp://0.0.0.0:11010")
		case "ws":
			out = append(out, "ws://0.0.0.0:11011/")
		case "wss":
			out = append(out, "wss://0.0.0.0:11013/")
		case "quic":
			out = append(out, "quic://0.0.0.0:11012")
		case "wg":
			out = append(out, "wg://0.0.0.0:11011")
		case "faketcp":
			out = append(out, "faketcp://0.0.0.0:11014")
		}
	}
	return out
}

type aclRule struct {
	Action          string `json:"action"`
	Direction       string `json:"direction"`
	Protocol        string `json:"protocol"`
	SourceCIDR      string `json:"source_cidr"`
	DestinationCIDR string `json:"destination_cidr"`
	Ports           string `json:"ports"`
	Description     string `json:"description"`
	Priority        int    `json:"priority"`
}

// BuildACL 把控制台的扁平规则转换为 easytier 的 Acl{acl_v1:{chains:[...]}} 结构。
// 返回 nil 表示没有规则需要下发。
func BuildACL(raw json.RawMessage) map[string]any {
	var rules []aclRule
	if err := json.Unmarshal(raw, &rules); err != nil || len(rules) == 0 {
		return nil
	}
	chains := map[string][]map[string]any{
		"inbound":  {},
		"outbound": {},
		"forward":  {},
	}
	for _, r := range rules {
		dir := r.Direction
		if _, ok := chains[dir]; !ok {
			dir = "inbound"
		}
		rule := map[string]any{
			"name":        r.Description,
			"description": r.Description,
			"priority":    uint32(r.Priority),
			"enabled":     true,
			"protocol":    protocolEnum(r.Protocol),
			"action":      actionEnum(r.Action),
		}
		if ports := splitPorts(r.Ports); len(ports) > 0 {
			rule["ports"] = ports
		}
		if src := cidrList(r.SourceCIDR); len(src) > 0 {
			rule["source_ips"] = src
		}
		if dst := cidrList(r.DestinationCIDR); len(dst) > 0 {
			rule["destination_ips"] = dst
		}
		chains[dir] = append(chains[dir], rule)
	}
	chainList := []map[string]any{}
	for _, dir := range []string{"inbound", "outbound", "forward"} {
		if len(chains[dir]) == 0 {
			continue
		}
		chainList = append(chainList, map[string]any{
			"name":           dir,
			"chain_type":     chainTypeEnum(dir),
			"enabled":        true,
			"rules":          chains[dir],
			"default_action": actionEnum("allow"),
		})
	}
	if len(chainList) == 0 {
		return nil
	}
	return map[string]any{"acl_v1": map[string]any{"chains": chainList}}
}

func protocolEnum(p string) int {
	switch strings.ToLower(p) {
	case "tcp":
		return 1
	case "udp":
		return 2
	case "icmp":
		return 3
	case "icmpv6":
		return 4
	default:
		return 5
	}
}

func actionEnum(a string) int {
	if strings.EqualFold(a, "deny") || strings.EqualFold(a, "drop") {
		return 2
	}
	return 1
}

func chainTypeEnum(dir string) int {
	switch dir {
	case "outbound":
		return 2
	case "forward":
		return 3
	default:
		return 1
	}
}

func splitPorts(s string) []string {
	out := []string{}
	for _, part := range strings.Split(s, ",") {
		p := strings.TrimSpace(part)
		if p == "" {
			continue
		}
		if _, err := strconv.Atoi(p); err == nil {
			out = append(out, p)
			continue
		}
		if i := strings.Index(p, "-"); i > 0 {
			lo, e1 := strconv.Atoi(strings.TrimSpace(p[:i]))
			hi, e2 := strconv.Atoi(strings.TrimSpace(p[i+1:]))
			if e1 == nil && e2 == nil && lo > 0 && hi >= lo {
				out = append(out, p)
			}
		}
	}
	return out
}

func cidrList(s string) []string {
	s = strings.TrimSpace(s)
	if s == "" || s == "*" || s == "any" {
		return nil
	}
	out := []string{}
	for _, part := range strings.Split(s, ",") {
		p := strings.TrimSpace(part)
		if p != "" && p != "*" {
			out = append(out, p)
		}
	}
	return out
}
