package api

import (
	"bufio"
	"encoding/binary"
	"encoding/json"
	"fmt"
	"io"
	"net"
	"net/http"
	"strconv"
	"strings"
	"time"

	"github.com/easytier/private-console/server/internal/store"
)

// 服务穿透对齐官方 /tenants/:tid/service-tunnels。
//
// 数据面分两类：
//   - tcp/udp：把 buildClientNetworkConfig 里的 port_forwards 下发到源节点，
//     由源节点在 overlay 内监听并转发到目标，与官方一致。
//   - http/ssh/rdp：由 Console 经 overlay 网关（本地 socks5）反向代理，
//     因此不需要在节点上开放任何端口。

// ---------- 列表 / 详情 ----------

func (a *API) handleListServiceTunnels(w http.ResponseWriter, r *http.Request) {
	tid := r.PathValue("tid")
	list, err := a.Store.ListServiceTunnels(tid)
	if err != nil {
		writeJSON(w, 500, map[string]any{"error": err.Error()})
		return
	}
	writeJSON(w, 200, a.decorateServiceTunnels(tid, list))
}

func (a *API) handleListNetworkServiceTunnels(w http.ResponseWriter, r *http.Request) {
	tid, nid := r.PathValue("tid"), r.PathValue("id")
	list, err := a.Store.ListServiceTunnelsByNetwork(tid, nid)
	if err != nil {
		writeJSON(w, 500, map[string]any{"error": err.Error()})
		return
	}
	writeJSON(w, 200, a.decorateServiceTunnels(tid, list))
}

func (a *API) handleGetServiceTunnel(w http.ResponseWriter, r *http.Request) {
	tid, id := r.PathValue("tid"), r.PathValue("id")
	t, err := a.Store.GetServiceTunnel(tid, id)
	if err != nil || t == nil {
		writeJSON(w, 404, map[string]any{"error": "service tunnel not found"})
		return
	}
	list := a.decorateServiceTunnels(tid, []store.ServiceTunnel{*t})
	writeJSON(w, 200, list[0])
}

// decorateServiceTunnels 补齐官方返回里的派生字段（节点快照、公开地址、可见性成员）。
func (a *API) decorateServiceTunnels(tid string, list []store.ServiceTunnel) []map[string]any {
	out := make([]map[string]any, 0, len(list))
	nodes := map[string]map[string]any{}
	nets := map[string]*store.Network{}
	if ns, err := a.Store.ListNetworks(tid); err == nil {
		for i := range ns {
			nets[ns[i].ID] = &ns[i]
			if nsNodes, err := a.Store.ListNodes(ns[i].ID); err == nil {
				for _, n := range nsNodes {
					nodes[n.ID] = map[string]any{"id": n.ID, "hostname": n.Hostname, "ipv4_addr": n.IPv4Addr}
				}
			}
		}
	}
	for i := range list {
		t := list[i]
		m := toMap(t)
		m["can_manage"] = true
		if n, ok := nodes[t.NetworkID+"/"+deref(t.SourceNodeID)]; ok {
			m["source_node"] = n
		}
		if n, ok := nodes[t.NetworkID+"/"+deref(t.NodeID)]; ok {
			m["node"] = n
		}
		if net := nets[t.NetworkID]; net != nil {
			m["network_name"] = net.Name
		}
		m["public_host"], m["public_url"] = a.servicePublicAddress(&t, nets[t.NetworkID])
		m["member_user_ids"] = visibilityMembers(t.Visibility)
		m["relay_node"] = map[string]any{"service_tunnel_enabled": true}
		out = append(out, m)
	}
	return out
}

func deref(p *string) string {
	if p == nil {
		return ""
	}
	return *p
}

func visibilityMembers(raw json.RawMessage) []string {
	var v struct {
		MemberIDs []string `json:"member_ids"`
	}
	_ = json.Unmarshal(raw, &v)
	if v.MemberIDs == nil {
		return []string{}
	}
	return v.MemberIDs
}

// servicePublicAddress 计算公开访问地址。
// 基础域名来自 CONSOLE_SERVICE_TUNNEL_DOMAIN；未配置时回退到 Console 自身主机名。
func (a *API) servicePublicAddress(t *store.ServiceTunnel, net *store.Network) (string, string) {
	if t.Type == "tcp" || t.Type == "udp" {
		host := a.Cfg.ServiceTunnelGatewayHost
		if host == "" {
			host = hostOfPublicURL(a.Cfg.PublicURL)
		}
		return host, fmt.Sprintf("%s:%d", host, t.SourcePort)
	}
	scheme := "https"
	if t.Type == "ssh" {
		scheme = "ssh"
	} else if t.Type == "rdp" {
		scheme = "rdp"
	}
	if t.Type == "http" {
		scheme = "https"
	}
	base := a.Cfg.ServiceTunnelDomain
	if base != "" && t.Slug != "" {
		host := t.Slug + "." + strings.TrimPrefix(strings.TrimPrefix(base, "https://"), "http://")
		return host, scheme + "://" + host
	}
	// 私有化回退：/console/services/<id>/ 由 Console 自身代理。
	base = strings.TrimRight(a.Cfg.PublicURL, "/") + strings.TrimRight(a.Cfg.PathPrefix, "/")
	url := base + "/api/v1/tenants/" + t.TenantID + "/service-tunnels/" + t.ID + "/open/"
	if t.Type == "http" {
		return hostOfPublicURL(a.Cfg.PublicURL), url
	}
	return hostOfPublicURL(a.Cfg.PublicURL), url
}

func hostOfPublicURL(u string) string {
	u = strings.TrimPrefix(strings.TrimPrefix(u, "https://"), "http://")
	if i := strings.IndexAny(u, "/:"); i >= 0 {
		return u[:i]
	}
	return u
}

// ---------- 创建 / 更新 / 删除 ----------

type serviceTunnelReq struct {
	NetworkID         string          `json:"network_id"`
	Type              string          `json:"type"`
	Name              string          `json:"name"`
	Slug              string          `json:"slug"`
	SourceNodeID      string          `json:"source_node_id"`
	SourcePort        int             `json:"source_port"`
	TargetType        string          `json:"target_type"`
	NodeID            string          `json:"node_id"`
	SubnetRouteID     string          `json:"subnet_route_id"`
	TargetHost        string          `json:"target_host"`
	TargetScheme      string          `json:"target_scheme"`
	TargetPort        int             `json:"target_port"`
	AuthMode          string          `json:"auth_mode"`
	BasicAuthUsername string          `json:"basic_auth_username"`
	BasicAuthPassword string          `json:"basic_auth_password"`
	Visibility        json.RawMessage `json:"visibility"`
}

var serviceTunnelTypes = map[string]bool{"http": true, "ssh": true, "rdp": true, "tcp": true, "udp": true}

func (a *API) handleCreateServiceTunnel(w http.ResponseWriter, r *http.Request) {
	tid, nid := r.PathValue("tid"), r.PathValue("id")
	net, err := a.Store.GetNetwork(nid)
	if err != nil || net == nil || net.TenantID != tid {
		writeJSON(w, 404, map[string]any{"error": "network not found"})
		return
	}
	var req serviceTunnelReq
	if err := decodeJSON(r, &req); err != nil {
		writeJSON(w, 400, map[string]any{"error": "bad request"})
		return
	}
	t, msg := a.buildServiceTunnel(tid, net, &req, nil)
	if t == nil {
		writeJSON(w, 400, map[string]any{"code": "service_tunnel_invalid_request", "error": msg})
		return
	}
	if err := a.Store.SaveServiceTunnel(t); err != nil {
		writeJSON(w, 500, map[string]any{"error": err.Error()})
		return
	}
	a.audit(r, "service_tunnel.create", "service_tunnel", t.ID, map[string]any{"name": t.Name, "type": t.Type})
	a.syncServiceTunnel(r, t)
	rt, _ := a.Store.GetServiceTunnel(tid, t.ID)
	writeJSON(w, 201, a.decorateServiceTunnels(tid, []store.ServiceTunnel{*rt})[0])
}

func (a *API) handleUpdateServiceTunnel(w http.ResponseWriter, r *http.Request) {
	tid, id := r.PathValue("tid"), r.PathValue("id")
	cur, err := a.Store.GetServiceTunnel(tid, id)
	if err != nil || cur == nil {
		writeJSON(w, 404, map[string]any{"error": "service tunnel not found"})
		return
	}
	var req serviceTunnelReq
	if err := decodeJSON(r, &req); err != nil {
		writeJSON(w, 400, map[string]any{"error": "bad request"})
		return
	}
	if req.NetworkID == "" {
		req.NetworkID = cur.NetworkID
	}
	net, err := a.Store.GetNetwork(req.NetworkID)
	if err != nil || net == nil || net.TenantID != tid {
		writeJSON(w, 404, map[string]any{"error": "network not found"})
		return
	}
	t, msg := a.buildServiceTunnel(tid, net, &req, cur)
	if t == nil {
		writeJSON(w, 400, map[string]any{"code": "service_tunnel_invalid_request", "error": msg})
		return
	}
	t.ID = cur.ID
	t.CreatedAt = cur.CreatedAt
	t.CreatedBy = cur.CreatedBy
	t.Status, t.ProbeStatus = cur.Status, cur.ProbeStatus
	if err := a.Store.SaveServiceTunnel(t); err != nil {
		writeJSON(w, 500, map[string]any{"error": err.Error()})
		return
	}
	a.audit(r, "service_tunnel.update", "service_tunnel", t.ID, map[string]any{"name": t.Name})
	a.syncServiceTunnel(r, t)
	rt, _ := a.Store.GetServiceTunnel(tid, t.ID)
	writeJSON(w, 200, a.decorateServiceTunnels(tid, []store.ServiceTunnel{*rt})[0])
}

func (a *API) handleDeleteServiceTunnel(w http.ResponseWriter, r *http.Request) {
	tid, id := r.PathValue("tid"), r.PathValue("id")
	cur, err := a.Store.GetServiceTunnel(tid, id)
	if err != nil || cur == nil {
		writeJSON(w, 404, map[string]any{"error": "service tunnel not found"})
		return
	}
	if err := a.Store.DeleteServiceTunnel(tid, id); err != nil {
		writeJSON(w, 500, map[string]any{"error": err.Error()})
		return
	}
	a.audit(r, "service_tunnel.delete", "service_tunnel", id, map[string]any{"name": cur.Name})
	a.syncServiceTunnel(r, nil)
	writeJSON(w, 200, map[string]any{"ok": true})
}

// buildServiceTunnel 校验并构造模型；prev 非空表示更新。
func (a *API) buildServiceTunnel(tid string, net *store.Network, req *serviceTunnelReq, prev *store.ServiceTunnel) (*store.ServiceTunnel, string) {
	typ := strings.ToLower(strings.TrimSpace(req.Type))
	if typ == "" && prev != nil {
		typ = prev.Type
	}
	if !serviceTunnelTypes[typ] {
		return nil, "unsupported service tunnel type"
	}
	name := strings.TrimSpace(req.Name)
	if name == "" {
		return nil, "name is required"
	}
	nodes, _ := a.Store.ListNodes(net.ID)
	nodeByID := map[string]*store.Node{}
	for i := range nodes {
		nodeByID[nodes[i].ID] = &nodes[i]
	}
	// 源节点：tcp/udp 必填；http/ssh/rdp 仅用于展示与目标选择。
	sourceID := strings.TrimSpace(req.SourceNodeID)
	var sourceNode *store.Node
	if sourceID != "" {
		sourceNode = nodeByID[sourceID]
		if sourceNode == nil {
			return nil, "source node not found in network"
		}
	}
	targetType := strings.TrimSpace(req.TargetType)
	if targetType == "" {
		targetType = "node"
	}
	var nodeID, subnetRouteID *string
	var targetHost string
	switch targetType {
	case "node":
		nid := strings.TrimSpace(req.NodeID)
		if nid == "" && sourceNode != nil {
			nid = sourceNode.ID
		}
		nd := nodeByID[nid]
		if nd == nil {
			return nil, "target node not found in network"
		}
		nodeID = &nd.ID
		targetHost = nd.IPv4Addr
	case "subnet_route":
		sid := strings.TrimSpace(req.SubnetRouteID)
		routes, _ := a.Store.ListSubnetRoutes(net.ID)
		var found *store.SubnetRoute
		for i := range routes {
			if routes[i].ID == sid {
				found = &routes[i]
			}
		}
		if found == nil {
			return nil, "subnet route not found"
		}
		subnetRouteID = &found.ID
		targetHost = strings.TrimSpace(req.TargetHost)
		if targetHost == "" {
			return nil, "target host is required"
		}
	case "ip":
		targetHost = strings.TrimSpace(req.TargetHost)
		if targetHost == "" {
			return nil, "target host is required"
		}
	default:
		return nil, "unsupported target type"
	}
	targetPort := req.TargetPort
	if targetPort <= 0 || targetPort > 65535 {
		return nil, "target port is invalid"
	}
	scheme := strings.ToLower(strings.TrimSpace(req.TargetScheme))
	if scheme == "" {
		switch typ {
		case "http":
			scheme = "http"
		case "ssh":
			scheme = "ssh"
		case "rdp":
			scheme = "rdp"
		default:
			scheme = typ
		}
	}
	sourcePort := req.SourcePort
	if typ == "tcp" || typ == "udp" {
		if sourceNode == nil {
			return nil, "source node is required for port forward"
		}
		if sourcePort <= 0 || sourcePort > 65535 {
			return nil, "source port is invalid"
		}
		if inUse, err := a.portForwardInUseByOther(tid, sourceNode.ID, typ, sourcePort, derefID(prev)); err == nil && inUse {
			return nil, "source port already used by another port forward"
		}
	}
	slug := slugifyTunnel(req.Slug)
	if slug == "" {
		slug = slugifyTunnel(name)
	}
	if typ == "http" {
		if len(slug) < 3 || len(slug) > 63 {
			return nil, "domain prefix must be 3-63 characters"
		}
	}
	visibility := req.Visibility
	if len(visibility) == 0 {
		if prev != nil && len(prev.Visibility) > 0 {
			visibility = prev.Visibility
		} else {
			visibility = json.RawMessage(`{"mode":"all","tags":[],"member_ids":[]}`)
		}
	}
	authMode := strings.TrimSpace(req.AuthMode)
	if authMode == "" {
		authMode = "console"
	}
	password := req.BasicAuthPassword
	if password == "" && prev != nil {
		password = prev.BasicAuthPassword
	}
	t := &store.ServiceTunnel{
		TenantID:          tid,
		NetworkID:         net.ID,
		SourceNodeID:      nodeIDPtr(sourceNode),
		NodeID:            nodeID,
		SubnetRouteID:     subnetRouteID,
		Type:              typ,
		Name:              name,
		Slug:              slug,
		TargetType:        targetType,
		TargetHost:        targetHost,
		TargetScheme:      scheme,
		TargetPort:        targetPort,
		SourcePort:        sourcePort,
		BindIP:            "0.0.0.0",
		AuthMode:          authMode,
		BasicAuthUsername: strings.TrimSpace(req.BasicAuthUsername),
		BasicAuthPassword: password,
		Visibility:        visibility,
		Status:            "active",
		ProbeStatus:       "unknown",
	}
	if prev != nil {
		t.ID = prev.ID
		t.CreatedAt = prev.CreatedAt
	}
	return t, ""
}

func nodeIDPtr(n *store.Node) *string {
	if n == nil {
		return nil
	}
	return &n.ID
}

func derefID(t *store.ServiceTunnel) string {
	if t == nil {
		return ""
	}
	return t.ID
}

// portForwardInUseByOther 检查同一源节点上是否已有相同协议的端口被占用。
func (a *API) portForwardInUseByOther(tid, nodeID, proto string, port int, exceptID string) (bool, error) {
	list, err := a.Store.ListServiceTunnels(tid)
	if err != nil {
		return false, err
	}
	for _, t := range list {
		if t.ID == exceptID || deref(t.SourceNodeID) != nodeID || t.Type != proto {
			continue
		}
		if t.SourcePort == port {
			return true, nil
		}
	}
	return false, nil
}

func slugifyTunnel(s string) string {
	s = strings.ToLower(strings.TrimSpace(s))
	var b strings.Builder
	lastDash := false
	for _, r := range s {
		switch {
		case r >= 'a' && r <= 'z', r >= '0' && r <= '9':
			b.WriteRune(r)
			lastDash = false
		case r == '-' || r == '_' || r == ' ' || r == '.':
			if !lastDash && b.Len() > 0 {
				b.WriteByte('-')
				lastDash = true
			}
		}
	}
	return strings.Trim(b.String(), "-")
}

// syncServiceTunnel 把 tcp/udp 端口转发重新下发到受影响的节点。
// 失败只记录 last_error，不影响控制台侧记录（配置会在下一次心跳时重试）。
func (a *API) syncServiceTunnel(r *http.Request, changed *store.ServiceTunnel) {
	tid, _ := r.Context().Value(valueKey{ctxTenant}).(string)
	nets, err := a.Store.ListNetworks(tid)
	if err != nil {
		return
	}
	for i := range nets {
		a.reapplyPortForwards(r, &nets[i])
	}
	if changed != nil {
		a.probeServiceTunnel(changed)
	}
}

func (a *API) reapplyPortForwards(r *http.Request, net *store.Network) {
	tid := net.TenantID
	list, err := a.Store.ListServiceTunnelsByNetwork(tid, net.ID)
	if err != nil {
		return
	}
	forwardsByNode := map[string][]store.ServiceTunnel{}
	for _, t := range list {
		if (t.Type == "tcp" || t.Type == "udp") && t.SourceNodeID != nil {
			forwardsByNode[*t.SourceNodeID] = append(forwardsByNode[*t.SourceNodeID], t)
		}
	}
	nodes, err := a.Store.ListNodes(net.ID)
	if err != nil {
		return
	}
	sessions := map[string]int64{}
	if a.ConfigSRV != nil && a.ConfigSRV.Enabled() {
		if ss, err := a.ConfigSRV.ListSessions(); err == nil {
			for _, s := range ss {
				sessions[s.MachineID] = s.UserID
			}
		}
	}
	cfg, _ := a.Store.GetNetworkConfig(tid, net.ID)
	acl, _ := a.Store.GetNetworkACL(tid, net.ID)
	secret, _ := a.Store.NetworkSecret(net.ID)
	for i := range nodes {
		nd := &nodes[i]
		if _, ok := forwardsByNode[nd.ID]; !ok {
			continue
		}
		userID, ok := sessions[nd.MachineID]
		if !ok || a.ConfigSRV == nil || !a.ConfigSRV.Enabled() {
			continue
		}
		payload := map[string]any{
			"inst_id":   uuidParts(nd.InstanceID),
			"config":    buildClientNetworkConfigWithForwards(nd, net, secret, cfg, acl, forwardsByNode[nd.ID]),
			"overwrite": true,
			"source":    2,
		}
		_, _ = a.ConfigSRV.ProxyRPC(userID, nd.MachineID,
			"api.manage.WebClientService", "run_network_instance", payload)
	}
}

// ---------- 探测 ----------

// probeServiceTunnel 检查目标是否可连通：http 发 HEAD/GET，ssh/rdp/tcp 做 TCP 握手。
func (a *API) probeServiceTunnel(t *store.ServiceTunnel) {
	status, reason, httpStatus := "failed", "", 0
	conn, err := a.dialOverlay(t.NetworkID, t.TargetHost, t.TargetPort, 5*time.Second)
	if err != nil {
		reason = "timeout"
		if !isTimeout(err) {
			reason = "unreachable"
		}
	} else {
		status = "responding"
		if t.Type == "http" {
			_ = conn.SetDeadline(time.Now().Add(5 * time.Second))
			scheme := t.TargetScheme
			if scheme != "https" {
				scheme = "http"
			}
			req := fmt.Sprintf("GET / HTTP/1.1\r\nHost: %s\r\nUser-Agent: EasyTier-Console-Probe\r\nConnection: close\r\n\r\n", t.TargetHost)
			_, _ = io.WriteString(conn, req)
			head, _ := io.ReadAll(io.LimitReader(conn, 256))
			if line := strings.SplitN(string(head), "\r\n", 2)[0]; strings.HasPrefix(line, "HTTP/") {
				parts := strings.Fields(line)
				if len(parts) >= 2 {
					httpStatus, _ = strconv.Atoi(parts[1])
				}
			}
			_ = scheme
		} else if t.Type == "ssh" {
			_ = conn.SetDeadline(time.Now().Add(5 * time.Second))
			buf := make([]byte, 64)
			if n, _ := conn.Read(buf); n > 0 && strings.HasPrefix(string(buf[:n]), "SSH-") {
				reason = "ssh_handshake"
			}
		}
		_ = conn.Close()
	}
	if status != "responding" && isTimeout(err) {
		reason = "timeout"
	} else if status != "responding" && reason == "" {
		reason = "unreachable"
	}
	_ = a.Store.SetServiceTunnelProbe(t.ID, status, reason, httpStatus)
}

func isTimeout(err error) bool {
	if err == nil {
		return false
	}
	if ne, ok := err.(net.Error); ok && ne.Timeout() {
		return true
	}
	return strings.Contains(strings.ToLower(err.Error()), "timeout")
}

func (a *API) handleProbeServiceTunnel(w http.ResponseWriter, r *http.Request) {
	tid, id := r.PathValue("tid"), r.PathValue("id")
	t, err := a.Store.GetServiceTunnel(tid, id)
	if err != nil || t == nil {
		writeJSON(w, 404, map[string]any{"error": "service tunnel not found"})
		return
	}
	a.probeServiceTunnel(t)
	rt, _ := a.Store.GetServiceTunnel(tid, id)
	writeJSON(w, 200, a.decorateServiceTunnels(tid, []store.ServiceTunnel{*rt})[0])
}

// ---------- SSH 访问密钥 ----------

func (a *API) handleGetServiceTunnelSSHKey(w http.ResponseWriter, r *http.Request) {
	k, err := a.Store.GetServiceTunnelSSHKey(r.PathValue("tid"))
	if err != nil {
		writeJSON(w, 500, map[string]any{"error": err.Error()})
		return
	}
	writeJSON(w, 200, k)
}

func (a *API) handleCreateServiceTunnelSSHKey(w http.ResponseWriter, r *http.Request) {
	tid := r.PathValue("tid")
	k, err := a.Store.RegenerateServiceTunnelSSHKey(tid)
	if err != nil {
		writeJSON(w, 500, map[string]any{"error": err.Error()})
		return
	}
	a.audit(r, "service_tunnel.ssh_key.rotate", "tenant", tid, map[string]any{})
	writeJSON(w, 200, k)
}

func (a *API) handleDeleteServiceTunnelSSHKey(w http.ResponseWriter, r *http.Request) {
	tid := r.PathValue("tid")
	if err := a.Store.DeleteServiceTunnelSSHKey(tid); err != nil {
		writeJSON(w, 500, map[string]any{"error": err.Error()})
		return
	}
	a.audit(r, "service_tunnel.ssh_key.delete", "tenant", tid, map[string]any{})
	writeJSON(w, 200, map[string]any{"ok": true})
}

// ---------- overlay 网关 ----------

// dialOverlay 通过本地 socks5 网关（easytier-core --socks5）连入 overlay。
// 网关地址由 CONSOLE_OVERLAY_SOCKS5 指定，如 127.0.0.1:11080。
func (a *API) dialOverlay(networkID, host string, port int, timeout time.Duration) (net.Conn, error) {
	addr := net.JoinHostPort(host, strconv.Itoa(port))
	gw := a.Cfg.OverlaySocks5
	if gw == "" {
		return net.DialTimeout("tcp", addr, timeout)
	}
	d := &net.Dialer{Timeout: timeout}
	conn, err := d.Dial("tcp", gw)
	if err != nil {
		return nil, err
	}
	_ = conn.SetDeadline(time.Now().Add(timeout))
	if err := socks5Handshake(conn, host, port); err != nil {
		_ = conn.Close()
		return nil, err
	}
	_ = conn.SetDeadline(time.Time{})
	return conn, nil
}

// socks5Handshake 走 SOCKS5 CONNECT（远程解析域名）。
func socks5Handshake(conn net.Conn, host string, port int) error {
	if _, err := conn.Write([]byte{0x05, 0x01, 0x00}); err != nil {
		return err
	}
	resp := make([]byte, 2)
	if _, err := io.ReadFull(conn, resp); err != nil {
		return err
	}
	if resp[0] != 0x05 || resp[1] != 0x00 {
		return fmt.Errorf("socks5 auth rejected")
	}
	req := []byte{0x05, 0x01, 0x00}
	if ip := net.ParseIP(host); ip != nil && ip.To4() != nil {
		req = append(req, 0x01)
		req = append(req, ip.To4()...)
	} else {
		req = append(req, 0x03, byte(len(host)))
		req = append(req, []byte(host)...)
	}
	p := make([]byte, 2)
	binary.BigEndian.PutUint16(p, uint16(port))
	req = append(req, p...)
	if _, err := conn.Write(req); err != nil {
		return err
	}
	head := make([]byte, 4)
	if _, err := io.ReadFull(conn, head); err != nil {
		return err
	}
	if head[1] != 0x00 {
		return fmt.Errorf("socks5 connect failed: %d", head[1])
	}
	var skip int
	switch head[3] {
	case 0x01:
		skip = 4
	case 0x04:
		skip = 16
	case 0x03:
		l := make([]byte, 1)
		if _, err := io.ReadFull(conn, l); err != nil {
			return err
		}
		skip = int(l[0])
	default:
		return fmt.Errorf("socks5 bad address type")
	}
	_, err := io.ReadFull(conn, make([]byte, skip+2))
	return err
}

// serviceGateway 是 /service-tunnels/{id}/open/ 的反向代理入口。
// 支持 http（整站代理）与 tcp/udp（裸转发）。
func (a *API) handleServiceTunnelOpen(w http.ResponseWriter, r *http.Request) {
	tid, id := r.PathValue("tid"), r.PathValue("id")
	t, err := a.Store.GetServiceTunnel(tid, id)
	if err != nil || t == nil {
		writeJSON(w, 404, map[string]any{"error": "service tunnel not found"})
		return
	}
	if t.Type != "http" {
		writeJSON(w, 400, map[string]any{"error": "only http tunnels can be proxied in browser"})
		return
	}
	if t.AuthMode == "basic" && t.BasicAuthConfigured {
		u, p, ok := r.BasicAuth()
		if !ok || u != t.BasicAuthUsername || p != t.BasicAuthPassword {
			w.Header().Set("WWW-Authenticate", `Basic realm="EasyTier Service"`)
			writeJSON(w, 401, map[string]any{"error": "authentication required"})
			return
		}
	}
	conn, err := a.dialOverlay(t.NetworkID, t.TargetHost, t.TargetPort, 10*time.Second)
	if err != nil {
		writeJSON(w, 502, map[string]any{"error": "upstream unreachable: " + err.Error()})
		return
	}
	defer conn.Close()
	// 子路径从 .../open/ 之后开始，保留查询串，保证站点内相对资源可用。
	path := "/"
	if i := strings.Index(r.URL.Path, "/open/"); i >= 0 {
		path = r.URL.Path[i+len("/open"):]
		if path == "" {
			path = "/"
		}
	}
	if r.URL.RawQuery != "" {
		path += "?" + r.URL.RawQuery
	}
	req, err := http.NewRequestWithContext(r.Context(), r.Method, "http://"+t.TargetHost+":"+strconv.Itoa(t.TargetPort)+path, r.Body)
	if err != nil {
		writeJSON(w, 502, map[string]any{"error": err.Error()})
		return
	}
	req.Header = r.Header.Clone()
	req.Host = t.TargetHost
	_ = req.Write(conn)
	resp, err := http.ReadResponse(bufio.NewReader(conn), req)
	if err != nil {
		writeJSON(w, 502, map[string]any{"error": err.Error()})
		return
	}
	defer resp.Body.Close()
	for k, vs := range resp.Header {
		for _, v := range vs {
			w.Header().Add(k, v)
		}
	}
	w.WriteHeader(resp.StatusCode)
	_, _ = io.Copy(w, resp.Body)
}
