package api

import (
	"encoding/json"
	"net/http"
	"time"

	"github.com/easytier/private-console/server/internal/store"
)

// decodeRawMap 把 RPC 返回的原始 JSON（可能是 json.RawMessage、字节或 map）统一解析成 map。
func decodeRawMap(v any) map[string]any {
	switch d := v.(type) {
	case map[string]any:
		return d
	case json.RawMessage:
		out := map[string]any{}
		if json.Unmarshal(d, &out) == nil {
			return out
		}
	case []byte:
		out := map[string]any{}
		if json.Unmarshal(d, &out) == nil {
			return out
		}
	}
	return map[string]any{}
}

// 节点运行时与终端状态：对齐官方 /tenants/:tid/nodes/:id/runtime/* 与 traffic-history。
// 数据源是 easytier-web 的 internal API（会话列表 + proxy-rpc），
// 配置服务器未启用 internal token 时接口返回 available=false，前端展示降级提示。

// handleRuntimeSession 汇总“终端状态”：哪些机器当前联着配置服务器。
func (a *API) handleRuntimeSession(w http.ResponseWriter, r *http.Request) {
	if a.ConfigSRV == nil || !a.ConfigSRV.Enabled() {
		writeJSON(w, 200, map[string]any{"available": false, "reason": "internal api not configured", "sessions": []any{}})
		return
	}
	sessions, err := a.ConfigSRV.ListSessions()
	if err != nil {
		writeJSON(w, 200, map[string]any{"available": false, "reason": err.Error(), "sessions": []any{}})
		return
	}
	tid, _ := r.Context().Value(valueKey{ctxTenant}).(string)
	devices, _ := a.Store.ListDevices(tid)
	byMachine := map[string]store.Device{}
	for i := range devices {
		byMachine[devices[i].MachineID] = devices[i]
	}
	out := make([]map[string]any, 0, len(sessions))
	for _, s := range sessions {
		d, ok := byMachine[s.MachineID]
		if !ok {
			// 会话属于其它工作区：多工作区部署下不应跨区展示
			continue
		}
		item := map[string]any{
			"machine_id": s.MachineID,
			"client_url": s.ClientURL,
			"online":     true,
			"device_id":  d.ID,
			"hostname":   d.Hostname,
			"public_ip":  d.PublicIP,
			"connectivity_state": d.ConnectivityState,
			"last_seen":  d.LastSeen,
		}
		out = append(out, item)
	}
	writeJSON(w, 200, map[string]any{"available": true, "sessions": out, "total_sessions": len(sessions)})
}

// runtimeRPCMethods 把前端语义化的视图映射到 easytier RPC 的服务与方法。
// 方法名必须用 proto 里的 CamelCase 名（如 ShowNodeInfo）：easytier 的
// json_call_method 同时接受 snake_case 与 proto 名，但驼峰名在各版本更稳定。
// TcpProxyRpc 只注册在 tcp/kcp/quic 三个 domain 上，easytier-web 的
// proxy-rpc 通道固定用空 domain，因此 Proxy 视图无法代理，由 ACL 的
// conn_track 与会话信息兜底。
var runtimeRPCMethods = map[string]struct{ Service, Method string }{
	"node":      {"api.instance.PeerManageRpcService", "ShowNodeInfo"},
	"peer":      {"api.instance.PeerManageRpcService", "ListPeer"},
	"route":     {"api.instance.PeerManageRpcService", "ListRoute"},
	"acl":       {"api.instance.AclManageRpcService", "GetAclStats"},
	"portfwd":   {"api.instance.PortForwardManageRpcService", "ListPortForward"},
	"connector": {"api.instance.ConnectorManageRpcService", "ListConnector"},
	"all":       {},
}

// handleNodeRuntimeAll 一次返回 5 个运行时视图，供设备「运行状态」弹窗一次拉全。
// 各视图独立降级：单个 RPC 失败不影响其它视图展示，返回 views[view]={available,data|reason}。
func (a *API) handleNodeRuntimeAll(w http.ResponseWriter, r *http.Request) {
	resp, status := a.collectNodeRuntimeAll(r)
	writeJSON(w, status, resp)
}

// collectNodeRuntimeAll 计算出 5 个运行时视图，供汇总接口与单视图接口复用。
func (a *API) collectNodeRuntimeAll(r *http.Request) (map[string]any, int) {
	n, err := a.Store.GetNode(r.PathValue("id"))
	if err != nil || n == nil {
		return map[string]any{"error": "node not found"}, 404
	}
	if a.ConfigSRV == nil || !a.ConfigSRV.Enabled() {
		return map[string]any{"available": false, "reason": "internal api not configured", "views": map[string]any{}}, 200
	}
	userID, machineID, ok := a.resolveRuntimeTarget(r, n)
	if !ok {
		return map[string]any{"available": false, "reason": "device has no live session", "views": map[string]any{}}, 200
	}
	views := map[string]any{}
	for name, m := range runtimeRPCMethods {
		if name == "all" {
			continue
		}
		raw, err := a.ConfigSRV.ProxyRPC(userID, machineID, m.Service, m.Method, map[string]any{})
		if err != nil {
			views[name] = map[string]any{"available": false, "reason": err.Error()}
			continue
		}
		views[name] = map[string]any{"available": true, "data": raw}
	}
	// Proxy 视图复用同一次 GetAclStats：官方把它定位为“代理连接会话”，
	// 而 TcpProxyRpc 只注册在 tcp/kcp/quic domain，web 代理通道取不到，
	// 连接跟踪表是同一事实的等价来源。
	if aclView, ok := views["acl"].(map[string]any); ok && aclView["available"] == true {
		stats := decodeRawMap(aclView["data"])
		aclStats, _ := stats["acl_stats"].(map[string]any)
		if aclStats != nil {
			sessions := []any{}
			if list, ok := aclStats["conn_track"].([]any); ok {
				sessions = list
			}
			views["proxy"] = map[string]any{
				"available": true,
				"data": map[string]any{
					"sessions": sessions,
					"global":   aclStats["global"],
					"source":   "acl_conn_track",
					// 端口转发配置也属于代理面，一并透出便于前端展示"已配置"。
					"port_forwards": proxyPortForwards(views["portfwd"]),
					"connectors":    proxyConnectors(views["connector"]),
				},
			}
		}
	}
	if _, ok := views["proxy"]; !ok {
		reason := "proxy sessions unavailable"
		if v, ok := views["acl"].(map[string]any); ok && v["available"] == false {
			reason, _ = v["reason"].(string)
		}
		views["proxy"] = map[string]any{"available": false, "reason": reason}
	}
	return map[string]any{"available": true, "hostname": n.Hostname, "ipv4_addr": n.IPv4Addr, "views": views}, 200
}

// proxyPortForwards 取出端口转发配置，RPC 失败时返回空数组而不是中断 Proxy 视图。
func proxyPortForwards(view any) []any {
	v, ok := view.(map[string]any)
	if !ok || v["available"] != true {
		return []any{}
	}
	if cfgs, ok := decodeRawMap(v["data"])["cfgs"].([]any); ok {
		return cfgs
	}
	return []any{}
}

// proxyConnectors 取出连接器（入站代理）信息。
func proxyConnectors(view any) []any {
	v, ok := view.(map[string]any)
	if !ok || v["available"] != true {
		return []any{}
	}
	if list, ok := decodeRawMap(v["data"])["connectors"].([]any); ok {
		return list
	}
	return []any{}
}

// handleNodeRuntime 返回节点（设备）视角的运行时视图，如对端列表、路由、代理、ACL。
func (a *API) handleNodeRuntime(w http.ResponseWriter, r *http.Request) {
	view := r.PathValue("view")
	if _, ok := runtimeRPCMethods[view]; !ok {
		writeJSON(w, 400, map[string]any{"error": "unknown runtime view"})
		return
	}
	// 单视图与汇总接口共用同一份解析逻辑，返回结构保持一致。
	all, status := a.collectNodeRuntimeAll(r)
	if status != 200 {
		writeJSON(w, status, all)
		return
	}
	if view == "all" {
		writeJSON(w, 200, all)
		return
	}
	if views, ok := all["views"].(map[string]any); ok {
		if one, exists := views[view]; exists {
			writeJSON(w, 200, one)
			return
		}
	}
	writeJSON(w, 200, map[string]any{"available": false, "reason": "view not collected"})
}

// resolveRuntimeTarget 找到节点所属设备在配置服务器上的 (user_id, machine_id)。
// 配置服务器的 user_id 是 easytier-web 本地库的自增 ID，需通过会话来匹配。
func (a *API) resolveRuntimeTarget(r *http.Request, n *store.Node) (int64, string, bool) {
	sessions, err := a.ConfigSRV.ListSessions()
	if err != nil {
		return 0, "", false
	}
	for _, s := range sessions {
		if s.MachineID == n.MachineID {
			return s.UserID, s.MachineID, true
		}
	}
	return 0, "", false
}

type trafficPointOut struct {
	BucketStart string `json:"bucket_start"`
	TxBytes     int64  `json:"tx_bytes"`
	RxBytes     int64  `json:"rx_bytes"`
	TotalBytes  int64  `json:"total_bytes"`
}

// handleNodeTrafficHistory 返回单节点的流量历史，按 range 聚合。
func (a *API) handleNodeTrafficHistory(w http.ResponseWriter, r *http.Request) {
	n, err := a.Store.GetNode(r.PathValue("id"))
	if err != nil || n == nil {
		writeJSON(w, 404, map[string]any{"error": "node not found"})
		return
	}
	since, bucket := parseRange(r)
	pts, err := a.Store.TrafficSeriesForNode(n.ID, since.Unix(), bucket)
	if err != nil {
		writeJSON(w, 500, map[string]any{"error": err.Error()})
		return
	}
	out := make([]trafficPointOut, 0, len(pts))
	for _, p := range pts {
		out = append(out, trafficPointOut{p.BucketStart, p.TxBytes, p.RxBytes, p.TotalBytes})
	}
	writeJSON(w, 200, map[string]any{"range": r.URL.Query().Get("range"), "points": out})
}

// handleDeviceTrafficHistory 返回单设备（跨网络节点）的流量历史。
func (a *API) handleDeviceTrafficHistory(w http.ResponseWriter, r *http.Request) {
	d, err := a.Store.GetDevice(r.PathValue("id"))
	if err != nil || d == nil {
		writeJSON(w, 404, map[string]any{"error": "device not found"})
		return
	}
	since, bucket := parseRange(r)
	pts, err := a.Store.TrafficSeriesForDevice(d.ID, since.Unix(), bucket)
	if err != nil {
		writeJSON(w, 500, map[string]any{"error": err.Error()})
		return
	}
	out := make([]trafficPointOut, 0, len(pts))
	for _, p := range pts {
		out = append(out, trafficPointOut{p.BucketStart, p.TxBytes, p.RxBytes, p.TotalBytes})
	}
	writeJSON(w, 200, map[string]any{"range": r.URL.Query().Get("range"), "points": out})
}

func parseRange(r *http.Request) (time.Time, int64) {
	switch r.URL.Query().Get("range") {
	case "1h":
		return time.Now().Add(-time.Hour), 60
	case "7d":
		return time.Now().Add(-7 * 24 * time.Hour), 3600
	case "30d":
		return time.Now().Add(-30 * 24 * time.Hour), 6 * 3600
	default: // 24h
		return time.Now().Add(-24 * time.Hour), 300
	}
}

// handleKickSession 断开某设备的配置通道（强制下线）。
func (a *API) handleKickSession(w http.ResponseWriter, r *http.Request) {
	d, err := a.Store.GetDevice(r.PathValue("id"))
	if err != nil || d == nil {
		writeJSON(w, 404, map[string]any{"error": "device not found"})
		return
	}
	if a.ConfigSRV == nil || !a.ConfigSRV.Enabled() {
		writeJSON(w, 400, map[string]any{"error": "internal api not configured"})
		return
	}
	sessions, err := a.ConfigSRV.ListSessions()
	if err != nil {
		writeJSON(w, 500, map[string]any{"error": err.Error()})
		return
	}
	for _, s := range sessions {
		if s.MachineID == d.MachineID {
			if err := a.ConfigSRV.DisconnectSession(s.UserID, s.MachineID); err != nil {
				writeJSON(w, 500, map[string]any{"error": err.Error()})
				return
			}
			a.audit(r, "device.kick", "device", d.ID, map[string]any{"machine_id": d.MachineID})
			writeJSON(w, 200, map[string]any{"ok": true})
			return
		}
	}
	writeJSON(w, 404, map[string]any{"error": "device has no live session"})
}

