package api

import (
	"encoding/json"
	"net/http"
	"time"

	"github.com/easytier/private-console/server/internal/store"
)

// ---------- 设备 ----------

func (a *API) handleListDevices(w http.ResponseWriter, r *http.Request) {
	tid := r.PathValue("tid")
	list, err := a.Store.ListDevices(tid)
	if err != nil {
		writeJSON(w, 500, map[string]any{"error": err.Error()})
		return
	}
	if list == nil {
		list = []store.Device{}
	}
	// 附带 owner 的展示信息，避免前端展示裸 UUID。
	out := make([]map[string]any, 0, len(list))
	ownerCache := map[string]*store.User{}
	for i := range list {
		m := toMap(list[i])
		if u, ok := ownerCache[list[i].OwnerUserID]; ok {
			m["owner_display_name"] = u.DisplayName
			m["owner_email"] = u.Email
		} else if u, _ := a.Store.GetUserByID(list[i].OwnerUserID); u != nil {
			ownerCache[list[i].OwnerUserID] = u
			m["owner_display_name"] = u.DisplayName
			m["owner_email"] = u.Email
		}
		out = append(out, m)
	}
	writeJSON(w, 200, out)
}

func (a *API) handleUpdateDevice(w http.ResponseWriter, r *http.Request) {
	id := r.PathValue("id")
	d, err := a.Store.GetDevice(id)
	if err != nil || d == nil || d.TenantID != r.PathValue("tid") {
		writeJSON(w, 404, map[string]any{"error": "device not found"})
		return
	}
	var req struct {
		DisplayName *string  `json:"display_name"`
		Tags        []string `json:"tags"`
	}
	if err := json.NewDecoder(r.Body).Decode(&req); err != nil {
		writeJSON(w, 400, map[string]any{"error": "bad request"})
		return
	}
	if req.DisplayName == nil && req.Tags == nil {
		writeJSON(w, 400, map[string]any{"error": "nothing to update"})
		return
	}
	if err := a.Store.UpdateDeviceMeta(id, req.DisplayName, req.Tags); err != nil {
		writeJSON(w, 500, map[string]any{"error": err.Error()})
		return
	}
	a.audit(r, "device.update", "managed_device", id, map[string]any{})
	nd, _ := a.Store.GetDevice(id)
	writeJSON(w, 200, nd)
}

func (a *API) handleDeleteDevice(w http.ResponseWriter, r *http.Request) {
	id := r.PathValue("id")
	d, err := a.Store.GetDevice(id)
	if err != nil || d == nil || d.TenantID != r.PathValue("tid") {
		writeJSON(w, 404, map[string]any{"error": "device not found"})
		return
	}
	// 删除设备会撤销其绑定令牌；下一次心跳将被拒绝。
	if err := a.Store.DeleteDevice(id); err != nil {
		writeJSON(w, 500, map[string]any{"error": err.Error()})
		return
	}
	a.audit(r, "device.remove", "managed_device", id, map[string]any{"hostname": d.Hostname})
	writeJSON(w, 200, map[string]any{"ok": true})
}

// handleGetDevice 返回设备详情：基础信息 + 该设备在各网络中的实例 + 实时会话。
// 对齐官方设备详情抽屉，前端点设备行即可查看。
func (a *API) handleGetDevice(w http.ResponseWriter, r *http.Request) {
	tid, id := r.PathValue("tid"), r.PathValue("id")
	d, err := a.Store.GetDevice(id)
	if err != nil || d == nil || d.TenantID != tid {
		writeJSON(w, 404, map[string]any{"error": "device not found"})
		return
	}
	nodes, err := a.Store.ListNodesByDevice(tid, id)
	if err != nil {
		writeJSON(w, 500, map[string]any{"error": err.Error()})
		return
	}
	if nodes == nil {
		nodes = []store.Node{}
	}
	// 用网络名/网段补全实例，前端不必再逐条查询。
	networks, _ := a.Store.ListNetworks(tid)
	nameByID := make(map[string]store.Network, len(networks))
	for _, n := range networks {
		nameByID[n.ID] = n
	}
	instances := make([]map[string]any, 0, len(nodes))
	for _, n := range nodes {
		net := nameByID[n.NetworkID]
		item := toMap(n)
		item["network_name"] = net.Name
		item["ipv4_cidr"] = net.IPv4CIDR
		instances = append(instances, item)
	}

	online := false
	if a.ConfigSRV != nil && a.ConfigSRV.Enabled() {
		if sessions, err := a.ConfigSRV.ListSessions(); err == nil {
			for _, s := range sessions {
				if s.MachineID == d.MachineID {
					online = true
					break
				}
			}
		}
	}
	writeJSON(w, 200, map[string]any{
		"device":             withDeviceOwner(a, d),
		"instances":          instances,
		"session_online":     online,
		"connectivity_state": map[bool]string{true: "online", false: d.ConnectivityState}[online],
	})
}

// withDeviceOwner 把设备转成 map 并补上归属成员、接入密钥名等展示字段，前端详情抽屉直接用。
func withDeviceOwner(a *API, d *store.Device) map[string]any {
	m := toMap(d)
	if u, _ := a.Store.GetUserByID(d.OwnerUserID); u != nil {
		m["owner_display_name"] = u.DisplayName
		m["owner_email"] = u.Email
	}
	if d.EnrollmentKeyID != nil {
		if k, _ := a.Store.GetEnrollmentKey(*d.EnrollmentKeyID); k != nil {
			m["enrollment_key_name"] = k.DisplayName
		}
	}
	_ = a.Store.DB.QueryRow(`SELECT COALESCE(SUM(tx_bytes+rx_bytes),0) FROM traffic_samples WHERE node_id IN (SELECT id FROM nodes WHERE device_id=?) AND ts>?`,
		d.ID, time.Now().Add(-24*time.Hour).Unix()).Scan(&d.Usage24hBytes)
	m["usage_24h_bytes"] = d.Usage24hBytes
	return m
}

func (a *API) handleApproveDevice(approve bool) http.HandlerFunc {
	return func(w http.ResponseWriter, r *http.Request) {
		id := r.PathValue("id")
		d, err := a.Store.GetDevice(id)
		if err != nil || d == nil || d.TenantID != r.PathValue("tid") {
			writeJSON(w, 404, map[string]any{"error": "device not found"})
			return
		}
		state := "rejected"
		action := "device.reject"
		if approve {
			state = "approved"
			action = "device.approve"
		}
		if err := a.Store.SetDeviceApproval(id, state); err != nil {
			writeJSON(w, 500, map[string]any{"error": err.Error()})
			return
		}
		a.audit(r, action, "managed_device", id, map[string]any{"hostname": d.Hostname})
		nd, _ := a.Store.GetDevice(id)
		writeJSON(w, 200, nd)
	}
}

// ---------- 接入密钥 ----------

func (a *API) handleListKeys(w http.ResponseWriter, r *http.Request) {
	list, err := a.Store.ListEnrollmentKeys(r.PathValue("tid"))
	if err != nil {
		writeJSON(w, 500, map[string]any{"error": err.Error()})
		return
	}
	if list == nil {
		list = []store.EnrollmentKey{}
	}
	writeJSON(w, 200, list)
}

func (a *API) handleCreateKey(w http.ResponseWriter, r *http.Request) {
	tid := r.PathValue("tid")
	u := userFrom(r)
	var req struct {
		DisplayName string `json:"display_name"`
		Reusable    *bool  `json:"reusable"`
		PreApproved *bool  `json:"pre_approved"`
	}
	_ = json.NewDecoder(r.Body).Decode(&req)
	if req.DisplayName == "" {
		req.DisplayName = "接入密钥"
	}
	reusable, pre := true, true
	if req.Reusable != nil {
		reusable = *req.Reusable
	}
	if req.PreApproved != nil {
		pre = *req.PreApproved
	}
	k, err := a.Store.CreateEnrollmentKey(tid, u.ID, req.DisplayName, reusable, pre)
	if err != nil {
		writeJSON(w, 500, map[string]any{"error": err.Error()})
		return
	}
	a.audit(r, "device_enrollment_key.create", "enrollment_key", k.ID, map[string]any{"display_name": k.DisplayName})
	writeJSON(w, 200, k)
}

func (a *API) handleRevokeKey(w http.ResponseWriter, r *http.Request) {
	id := r.PathValue("id")
	k, err := a.Store.GetEnrollmentKey(id)
	if err != nil || k == nil || k.TenantID != r.PathValue("tid") {
		writeJSON(w, 404, map[string]any{"error": "key not found"})
		return
	}
	if err := a.Store.RevokeEnrollmentKey(id); err != nil {
		writeJSON(w, 500, map[string]any{"error": err.Error()})
		return
	}
	a.audit(r, "device_enrollment_key.revoke", "enrollment_key", id, map[string]any{"display_name": k.DisplayName})
	writeJSON(w, 200, map[string]any{"ok": true})
}

// ---------- 网络 ----------

func (a *API) handleListNetworks(w http.ResponseWriter, r *http.Request) {
	list, err := a.Store.ListNetworks(r.PathValue("tid"))
	if err != nil {
		writeJSON(w, 500, map[string]any{"error": err.Error()})
		return
	}
	if list == nil {
		list = []store.Network{}
	}
	writeJSON(w, 200, list)
}

func (a *API) handleCreateNetwork(w http.ResponseWriter, r *http.Request) {
	tid := r.PathValue("tid")
	var req struct {
		Name      string   `json:"name"`
		IPv4CIDR  string   `json:"ipv4_cidr"`
		RelayURLs []string `json:"relay_urls"`
		NoTun     bool     `json:"no_tun"`
		ExitNode  bool     `json:"enable_exit_node"`
	}
	if err := json.NewDecoder(r.Body).Decode(&req); err != nil || req.Name == "" {
		writeJSON(w, 400, map[string]any{"error": "name required"})
		return
	}
	if req.IPv4CIDR == "" {
		req.IPv4CIDR = "10.20.0.0/24"
	}
	relays := req.RelayURLs
	if len(relays) == 0 {
		relays = a.Cfg.DefaultRelayURLs
	}
	n, err := a.Store.CreateNetworkFull(tid, req.Name, req.IPv4CIDR, relays, req.NoTun, req.ExitNode)
	if err != nil {
		writeJSON(w, 500, map[string]any{"error": err.Error()})
		return
	}
	a.audit(r, "network.create", "network", n.ID, map[string]any{"name": n.Name, "ipv4_cidr": n.IPv4CIDR})
	writeJSON(w, 200, n)
}

func (a *API) handleGetNetwork(w http.ResponseWriter, r *http.Request) {
	n, err := a.Store.GetNetwork(r.PathValue("id"))
	if err != nil || n == nil || n.TenantID != r.PathValue("tid") {
		writeJSON(w, 404, map[string]any{"error": "network not found"})
		return
	}
	writeJSON(w, 200, n)
}

func (a *API) handleUpdateNetwork(w http.ResponseWriter, r *http.Request) {
	n, err := a.Store.GetNetwork(r.PathValue("id"))
	if err != nil || n == nil || n.TenantID != r.PathValue("tid") {
		writeJSON(w, 404, map[string]any{"error": "network not found"})
		return
	}
	var req struct {
		Name      *string  `json:"name"`
		IPv4CIDR  *string  `json:"ipv4_cidr"`
		RelayURLs []string `json:"relay_urls"`
	}
	if err := json.NewDecoder(r.Body).Decode(&req); err != nil {
		writeJSON(w, 400, map[string]any{"error": "bad request"})
		return
	}
	name, cidr, relays := n.Name, n.IPv4CIDR, n.RelayURLs
	if req.Name != nil && *req.Name != "" {
		name = *req.Name
	}
	if req.IPv4CIDR != nil && *req.IPv4CIDR != "" {
		cidr = *req.IPv4CIDR
	}
	if req.RelayURLs != nil {
		relays = req.RelayURLs
	}
	if err := a.Store.UpdateNetwork(n.ID, name, cidr, relays); err != nil {
		writeJSON(w, 500, map[string]any{"error": err.Error()})
		return
	}
	a.audit(r, "network.update", "network", n.ID, map[string]any{"name": name})
	nn, _ := a.Store.GetNetwork(n.ID)
	writeJSON(w, 200, nn)
}

func (a *API) handleDeleteNetwork(w http.ResponseWriter, r *http.Request) {
	n, err := a.Store.GetNetwork(r.PathValue("id"))
	if err != nil || n == nil || n.TenantID != r.PathValue("tid") {
		writeJSON(w, 404, map[string]any{"error": "network not found"})
		return
	}
	if err := a.Store.DeleteNetwork(n.ID); err != nil {
		writeJSON(w, 500, map[string]any{"error": err.Error()})
		return
	}
	a.audit(r, "network.delete", "network", n.ID, map[string]any{"name": n.Name})
	writeJSON(w, 200, map[string]any{"ok": true})
}

// ---------- 节点 ----------

func (a *API) handleListNodes(w http.ResponseWriter, r *http.Request) {
	n, err := a.Store.GetNetwork(r.PathValue("id"))
	if err != nil || n == nil || n.TenantID != r.PathValue("tid") {
		writeJSON(w, 404, map[string]any{"error": "network not found"})
		return
	}
	list, err := a.Store.ListNodes(n.ID)
	if err != nil {
		writeJSON(w, 500, map[string]any{"error": err.Error()})
		return
	}
	if list == nil {
		list = []store.Node{}
	}
	writeJSON(w, 200, list)
}

func (a *API) handleAttachNode(w http.ResponseWriter, r *http.Request) {
	tid := r.PathValue("tid")
	n, err := a.Store.GetNetwork(r.PathValue("id"))
	if err != nil || n == nil || n.TenantID != tid {
		writeJSON(w, 404, map[string]any{"error": "network not found"})
		return
	}
	var req struct {
		DeviceID string `json:"device_id"`
	}
	if err := json.NewDecoder(r.Body).Decode(&req); err != nil || req.DeviceID == "" {
		writeJSON(w, 400, map[string]any{"error": "device_id required"})
		return
	}
	dev, err := a.Store.GetDevice(req.DeviceID)
	if err != nil || dev == nil || dev.TenantID != tid {
		writeJSON(w, 404, map[string]any{"error": "device not found"})
		return
	}
	var existingNodeID string
	_ = a.Store.DB.QueryRow(`SELECT id FROM nodes WHERE network_id=? AND machine_id=? AND lifecycle_state='active'`, n.ID, dev.MachineID).Scan(&existingNodeID)
	node, err := a.Store.AttachDeviceToNetwork(tid, n.ID, dev)
	if err != nil {
		writeJSON(w, 500, map[string]any{"error": err.Error()})
		return
	}
	online := false
	if a.ConfigSRV != nil && a.ConfigSRV.Enabled() {
		if sessions, sessionErr := a.ConfigSRV.ListSessions(); sessionErr == nil {
			for _, session := range sessions {
				if session.MachineID == node.MachineID {
					online = true
					break
				}
			}
		}
	}
	var operation *store.NodeOperation
	if existingNodeID == "" {
		operation, err = a.Store.StartNodeAttachOperation(tid, node.ID, online)
		if err != nil {
			writeJSON(w, 500, map[string]any{"error": err.Error()})
			return
		}
	}
	if operation != nil {
		node.NodeOperation = operation
		node.CurrentOperationID = &operation.ID
	}
	a.audit(r, "node.create", "node", node.ID, map[string]any{"device_id": dev.ID, "network_id": n.ID})
	writeJSON(w, 200, node)
}

func (a *API) handleRemoveNode(w http.ResponseWriter, r *http.Request) {
	node, err := a.Store.GetNode(r.PathValue("nid"))
	if err != nil || node == nil || node.TenantID != r.PathValue("tid") || node.NetworkID != r.PathValue("id") {
		writeJSON(w, 404, map[string]any{"error": "node not found"})
		return
	}
	if err := a.Store.RemoveNode(node.ID); err != nil {
		writeJSON(w, 500, map[string]any{"error": err.Error()})
		return
	}
	a.audit(r, "node.remove", "node", node.ID, map[string]any{"hostname": node.Hostname})
	writeJSON(w, 200, map[string]any{"ok": true})
}

// ---------- 成员 ----------

func (a *API) handleListMembers(w http.ResponseWriter, r *http.Request) {
	list, err := a.Store.ListMembers(r.PathValue("tid"))
	if err != nil {
		writeJSON(w, 500, map[string]any{"error": err.Error()})
		return
	}
	if list == nil {
		list = []store.Member{}
	}
	writeJSON(w, 200, list)
}

func (a *API) handleUpdateMember(w http.ResponseWriter, r *http.Request) {
	tid, uid := r.PathValue("tid"), r.PathValue("uid")
	var req struct {
		Role string `json:"role"`
	}
	if err := json.NewDecoder(r.Body).Decode(&req); err != nil || req.Role == "" {
		writeJSON(w, 400, map[string]any{"error": "role required"})
		return
	}
	m, _ := a.Store.GetMember(tid, uid)
	if m == nil {
		writeJSON(w, 404, map[string]any{"error": "member not found"})
		return
	}
	if m.Role == "owner" {
		writeJSON(w, 400, map[string]any{"error": "cannot change owner role"})
		return
	}
	if err := a.Store.SetMemberRole(tid, uid, req.Role); err != nil {
		writeJSON(w, 500, map[string]any{"error": err.Error()})
		return
	}
	a.audit(r, "member.update", "member", uid, map[string]any{"role": req.Role})
	nm, _ := a.Store.GetMember(tid, uid)
	writeJSON(w, 200, nm)
}

func (a *API) handleRemoveMember(w http.ResponseWriter, r *http.Request) {
	tid, uid := r.PathValue("tid"), r.PathValue("uid")
	m, _ := a.Store.GetMember(tid, uid)
	if m == nil {
		writeJSON(w, 404, map[string]any{"error": "member not found"})
		return
	}
	if m.Role == "owner" {
		writeJSON(w, 400, map[string]any{"error": "cannot remove owner"})
		return
	}
	if err := a.Store.RemoveMember(tid, uid); err != nil {
		writeJSON(w, 500, map[string]any{"error": err.Error()})
		return
	}
	a.audit(r, "member.remove", "member", uid, map[string]any{})
	writeJSON(w, 200, map[string]any{"ok": true})
}

// ---------- 审计 ----------

func (a *API) handleAudit(w http.ResponseWriter, r *http.Request) {
	limit := queryInt(r, "limit", 50)
	if limit <= 0 || limit > 500 {
		limit = 50
	}
	offset := queryInt(r, "offset", 0)
	logs, total, err := a.Store.ListAudit(r.PathValue("tid"), limit, offset)
	if err != nil {
		writeJSON(w, 500, map[string]any{"error": err.Error()})
		return
	}
	if logs == nil {
		logs = []store.AuditLog{}
	}
	writeJSON(w, 200, map[string]any{"logs": logs, "total": total, "limit": limit, "offset": offset})
}

// 监控相关接口见 observability.go。
