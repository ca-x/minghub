package api

import (
	"net/http"

	"github.com/easytier/private-console/server/internal/netcfg"
	"github.com/easytier/private-console/server/internal/store"
)

// handleApplyNetworkConfig: POST /tenants/{tid}/networks/{id}/apply
//
// easytier 的配置服务器只在“实例尚未运行”时用最新配置拉起实例，
// 已运行的实例不会感知控制台侧的配置变更。这里通过 RPC 对运行中的实例
// 使用 overwrite=true 重新下发一次配置，实现准热更新。
func (a *API) handleApplyNetworkConfig(w http.ResponseWriter, r *http.Request) {
	tid, nid := r.PathValue("tid"), r.PathValue("id")
	n, err := a.Store.GetNetwork(nid)
	if err != nil || n == nil || n.TenantID != tid {
		writeJSON(w, 404, map[string]any{"error": "network not found"})
		return
	}
	if a.ConfigSRV == nil || !a.ConfigSRV.Enabled() {
		writeJSON(w, 400, map[string]any{"error": "internal api not configured"})
		return
	}
	nodes, err := a.Store.ListNodes(nid)
	if err != nil {
		writeJSON(w, 500, map[string]any{"error": err.Error()})
		return
	}
	sessions, err := a.ConfigSRV.ListSessions()
	if err != nil {
		writeJSON(w, 500, map[string]any{"error": err.Error()})
		return
	}
	sessionByMachine := map[string]int64{}
	for _, s := range sessions {
		sessionByMachine[s.MachineID] = s.UserID
	}

	cfg, err := a.Store.GetNetworkConfig(tid, nid)
	if err != nil || cfg == nil {
		writeJSON(w, 500, map[string]any{"error": "network config unavailable"})
		return
	}
	acl, _ := a.Store.GetNetworkACL(tid, nid)

	type result struct {
		NodeID   string `json:"node_id"`
		Hostname string `json:"hostname"`
		Applied  bool   `json:"applied"`
		Reason   string `json:"reason,omitempty"`
	}
	results := make([]result, 0, len(nodes))
	applied := 0
	for i := range nodes {
		nd := &nodes[i]
		res := result{NodeID: nd.ID, Hostname: nd.Hostname}
		userID, ok := sessionByMachine[nd.MachineID]
		if !ok {
			res.Reason = "device has no live session"
			results = append(results, res)
			continue
		}
		secret, err := a.Store.NetworkSecret(nid)
		if err != nil {
			res.Reason = err.Error()
			results = append(results, res)
			continue
		}
		payload := map[string]any{
			"inst_id":   uuidParts(nd.InstanceID),
			"config":    a.buildNodeNetworkConfig(tid, nd, n, secret, cfg, acl, nil),
			"overwrite": true,
			// ConfigSourceWebhook=2：保持与 webhook 下发同源的语义，
			// 这样配置服务器会继续把该实例视为受控配置。
			"source": 2,
		}
		if _, err := a.ConfigSRV.ProxyRPC(userID, nd.MachineID,
			"api.manage.WebClientService", "run_network_instance", payload); err != nil {
			res.Reason = err.Error()
			results = append(results, res)
			continue
		}
		res.Applied = true
		applied++
		results = append(results, res)
	}
	a.audit(r, "network.config.apply", "network", nid, map[string]any{"applied": applied})
	writeJSON(w, 200, map[string]any{"applied": applied, "total": len(nodes), "results": results})
}

// buildClientNetworkConfig 生成 run_network_instance 需要的 NetworkConfig 结构，
// 字段命名与 webhook 下发的 network_config 保持一致（snake_case）。
func buildClientNetworkConfig(nd *store.Node, n *store.Network, secret string,
	cfg *store.NetworkConfig, acl *store.NetworkACL) map[string]any {
	return buildClientNetworkConfigWithForwards(nd, n, secret, cfg, acl, nil)
}

// buildClientNetworkConfigWithForwards 在基础配置上追加服务穿透的端口转发。
// easytier 的 port_forwards 字段结构见 proto api_manage.NetworkConfig.port_forwards。
func buildClientNetworkConfigWithForwards(nd *store.Node, n *store.Network, secret string,
	cfg *store.NetworkConfig, acl *store.NetworkACL, forwards []store.ServiceTunnel) map[string]any {
	out := map[string]any{
		"instance_id":        nd.InstanceID,
		"instance_name":      n.Name,
		"hostname":           nd.Hostname,
		"network_name":       n.NetworkName,
		"network_secret":     secret,
		"networking_method":  1,
		"virtual_ipv4":       nd.IPv4Addr,
		"network_length":     cidrLenOf(n.IPv4CIDR),
		"peer_urls":          n.RelayURLs,
		"no_tun":             cfg.NoTun,
		"enable_exit_node":   n.EnableExitNode,
		"disable_encryption": false,
	}
	netcfg.Apply(out, cfg)
	if acl != nil {
		if a := netcfg.BuildACL(acl.PublishedRules); a != nil {
			out["acl"] = a
		}
	}
	if pf := netcfg.PortForwards(forwards); len(pf) > 0 {
		out["port_forwards"] = pf
	}
	return out
}

// uuidParts 把 UUID 字符串拆成 easytier proto 需要的四个 uint32 分量。
func uuidParts(s string) map[string]any {
	var parts [4]uint32
	var b [16]byte
	idx := 0
	hexVal := func(c byte) (byte, bool) {
		switch {
		case c >= '0' && c <= '9':
			return c - '0', true
		case c >= 'a' && c <= 'f':
			return c - 'a' + 10, true
		case c >= 'A' && c <= 'F':
			return c - 'A' + 10, true
		}
		return 0, false
	}
	for i := 0; i < len(s) && idx < 16; i++ {
		if s[i] == '-' {
			continue
		}
		hi, ok := hexVal(s[i])
		if !ok || i+1 >= len(s) {
			break
		}
		lo, ok := hexVal(s[i+1])
		if !ok {
			break
		}
		b[idx] = hi<<4 | lo
		idx++
		i++
	}
	if idx != 16 {
		return map[string]any{"part1": 0, "part2": 0, "part3": 0, "part4": 0}
	}
	for i := 0; i < 4; i++ {
		parts[i] = uint32(b[i*4])<<24 | uint32(b[i*4+1])<<16 | uint32(b[i*4+2])<<8 | uint32(b[i*4+3])
	}
	return map[string]any{"part1": parts[0], "part2": parts[1], "part3": parts[2], "part4": parts[3]}
}

func cidrLenOf(cidr string) int {
	for i := len(cidr) - 1; i >= 0; i-- {
		if cidr[i] == '/' {
			n := 0
			for _, c := range cidr[i+1:] {
				if c < '0' || c > '9' {
					return 24
				}
				n = n*10 + int(c-'0')
			}
			return n
		}
	}
	return 24
}
