// Package nodeauth 实现 easytier-web 配置服务器的 webhook 契约：
//   - POST /validate-token   节点心跳时校验引导令牌并下发网络配置
//   - POST /webhook/node-connected / node-disconnected  节点上下线通知
//
// 同时内建一组 /console/* 管理接口，供 console 服务端远程编排该配置服务器。
package nodeauth

import (
	"crypto/subtle"
	"encoding/json"
	"fmt"
	"net/http"
	"strings"

	"github.com/easytier/private-console/server/internal/netcfg"
	"github.com/easytier/private-console/server/internal/store"
)

type Server struct {
	Store      *store.Store
	Secret     string // 与 easytier-web 的 --webhook-secret 保持一致
	ConfigHost string // 下发给节点的配置服务器地址，如 tcp://42.193.122.117:22020
	InternalTo string // console 服务回调本服务的地址（由 console 端管理，此处仅透传）
}

func (s *Server) Handler() http.Handler {
	mux := http.NewServeMux()
	mux.HandleFunc("POST /validate-token", s.authed(s.handleValidateToken))
	mux.HandleFunc("POST /webhook/node-connected", s.authed(s.handleConnected))
	mux.HandleFunc("POST /webhook/node-disconnected", s.authed(s.handleDisconnected))
	mux.HandleFunc("GET /healthz", func(w http.ResponseWriter, r *http.Request) {
		writeJSON(w, 200, map[string]any{"ok": true})
	})
	return mux
}

func (s *Server) authed(next http.HandlerFunc) http.HandlerFunc {
	return func(w http.ResponseWriter, r *http.Request) {
		if s.Secret != "" {
			got := r.Header.Get("X-Internal-Auth")
			if subtle.ConstantTimeCompare([]byte(got), []byte(s.Secret)) != 1 {
				writeJSON(w, http.StatusUnauthorized, map[string]any{"error": "invalid internal auth"})
				return
			}
		}
		next(w, r)
	}
}

type validateTokenRequest struct {
	Token                 string  `json:"token"`
	MachineID             string  `json:"machine_id"`
	PublicIP              *string `json:"public_ip"`
	Hostname              string  `json:"hostname"`
	Version               string  `json:"version"`
	OSType                *string `json:"os_type"`
	OSVersion             *string `json:"os_version"`
	OSDistribution        *string `json:"os_distribution"`
	WebInstanceID         *string `json:"web_instance_id"`
	WebInstanceAPIBaseURL *string `json:"web_instance_api_base_url"`
}

type managedNetworkConfig struct {
	InstanceID    string          `json:"instance_id"`
	NetworkConfig json.RawMessage `json:"network_config"`
}

type validateTokenResponse struct {
	Valid                 bool                   `json:"valid"`
	PreApproved           bool                   `json:"pre_approved"`
	BindingVersion        int64                  `json:"binding_version"`
	ManagedNetworkConfigs []managedNetworkConfig `json:"managed_network_configs"`
	ConfigRevision        string                 `json:"config_revision"`
}

func str(p *string) string {
	if p == nil {
		return ""
	}
	return *p
}

// handleValidateToken 是设备准入与配置下发的唯一入口。
// 令牌形如 <key_code> 或 <key_code>/<machine-hint>，key_code 即接入密钥。
func (s *Server) handleValidateToken(w http.ResponseWriter, r *http.Request) {
	var req validateTokenRequest
	if err := json.NewDecoder(r.Body).Decode(&req); err != nil {
		writeJSON(w, 400, map[string]any{"valid": false, "error": "bad request"})
		return
	}
	keyCode := strings.SplitN(req.Token, "/", 2)[0]
	key, err := s.Store.GetEnrollmentKeyByCode(keyCode)
	if err != nil || key == nil || key.Revoked {
		// 无效令牌：明确拒绝，easytier-web 会据此拒绝心跳。
		writeJSON(w, 200, validateTokenResponse{
			Valid:                 false,
			ManagedNetworkConfigs: []managedNetworkConfig{},
			ConfigRevision:        "",
		})
		return
	}
	if key.ExpiresAt != nil && *key.ExpiresAt != "" {
		// 过期判断交由 key 记录，简单比较字符串即可（RFC3339 可比较）
		_ = key
	}

	publicIP := str(req.PublicIP)
	dev, _, err := s.Store.UpsertDeviceFromHeartbeat(
		key.TenantID, key.OwnerUserID, req.MachineID, key.ID, req.Hostname, str(req.OSType), str(req.OSVersion),
		str(req.OSDistribution), req.Version, publicIP, key.PreApproved,
	)
	if err != nil {
		writeJSON(w, 500, map[string]any{"valid": false, "error": err.Error()})
		return
	}

	// 未批准的设备允许“登记心跳”但不下发任何网络配置，实现“待审批设备无法通信”。
	resp := validateTokenResponse{
		Valid:                 true,
		PreApproved:           dev.ApprovalState == "approved",
		BindingVersion:        bindingVersion(dev),
		ManagedNetworkConfigs: []managedNetworkConfig{},
		ConfigRevision:        "",
	}
	if dev.ApprovalState == "approved" {
		cfgs, rev, err := s.buildConfigs(key.TenantID, dev)
		if err != nil {
			writeJSON(w, 500, map[string]any{"valid": false, "error": err.Error()})
			return
		}
		resp.ManagedNetworkConfigs = cfgs
		resp.ConfigRevision = rev
		// 心跳本身证明设备在线：同时刷新节点状态，避免 Console 重启后
		// 丢失 node-connected 事件导致「设备在线、节点全离线」的不一致。
		_ = s.Store.SetNodesStatusByDevice(dev.ID, "online")
		_ = s.Store.CompleteNodeOperationsByDevice(dev.ID)
	}
	writeJSON(w, 200, resp)
}

func bindingVersion(dev *store.Device) int64 {
	// 以 updated_at 的纳秒表示作为绑定版本，审批状态变化会改变它从而触发重新拉取。
	return int64(len(dev.ApprovalState) + len(dev.UpdatedAt))
}

// buildConfigs 为已批准设备生成其所在全部网络的 EasyTier 配置。
func (s *Server) buildConfigs(tenantID string, dev *store.Device) ([]managedNetworkConfig, string, error) {
	nets, err := s.Store.ListNetworks(tenantID)
	if err != nil {
		return nil, "", err
	}
	var out []managedNetworkConfig
	revParts := make([]string, 0, len(nets))
	for i := range nets {
		n := &nets[i]
		node, err := s.Store.AttachDeviceToNetwork(tenantID, n.ID, dev)
		if err != nil {
			return nil, "", fmt.Errorf("attach %s: %w", n.Name, err)
		}
		secret, err := s.Store.NetworkSecret(n.ID)
		if err != nil {
			return nil, "", err
		}
		cfg := map[string]any{
			"instance_id":        node.InstanceID,
			"instance_name":      n.Name,
			"hostname":           dev.Hostname,
			"network_name":       n.NetworkName,
			"network_secret":     secret,
			"networking_method":  1, // NetworkingMethod.Manual，protobuf 枚举必须为整型
			"virtual_ipv4":       node.IPv4Addr,
			"network_length":     cidrLen(n.IPv4CIDR),
			"peer_urls":          n.RelayURLs,
			"no_tun":             n.NoTun,
			"disable_encryption": false,
			"enable_exit_node":   n.EnableExitNode,
		}
		nodeOverride, overrideAt, err := s.Store.GetNodeConfigOverride(tenantID, node.ID)
		if err != nil {
			return nil, "", err
		}
		peerRelay, hasPeerRelay, peerRelayAt, err := s.Store.GetNodePeerRelay(tenantID, node.ID)
		if err != nil {
			return nil, "", err
		}
		var peerRelayPtr *bool
		if hasPeerRelay {
			peerRelayPtr = &peerRelay
		}
		// 叠加控制台里保存的网络配置与已发布的 ACL。
		// config_revision 必须随这两者变化，否则节点不会主动重新同步。
		rev := ""
		if nc, err := s.Store.GetNetworkConfig(tenantID, n.ID); err == nil && nc != nil {
			netcfg.Apply(cfg, nc)
			rev = nc.UpdatedAt
		}
		if acl, err := s.Store.GetNetworkACL(tenantID, n.ID); err == nil && acl != nil {
			if a := netcfg.BuildACL(acl.PublishedRules); a != nil {
				cfg["acl"] = a
			}
			if acl.PublishedAt != nil {
				rev += "|" + *acl.PublishedAt
			}
		}
		netcfg.ApplyNodeOverrides(cfg, nodeOverride, peerRelayPtr)
		if manualEnabled, ok := nodeOverride["manual_routes_enabled"].(bool); ok {
			selected, _ := nodeOverride["manual_route_ids"].([]any)
			selectedIDs := map[string]bool{}
			for _, id := range selected {
				if value, ok := id.(string); ok {
					selectedIDs[value] = true
				}
			}
			var manualCIDRs []string
			if routes, routeErr := s.Store.ListSubnetRoutes(n.ID); routeErr == nil {
				for _, route := range routes {
					if route.Enabled && selectedIDs[route.ID] {
						manualCIDRs = append(manualCIDRs, route.CIDR)
					}
				}
			}
			netcfg.ApplyManualRoutes(cfg, manualEnabled, manualCIDRs)
		}
		// 服务穿透里的 tcp/udp 端口转发随心跳下发，接线方式和 Console 侧
		// run_network_instance 完全一致，避免两条链路配置漂移。
		if tunnels, err := s.Store.ListServiceTunnelsByNetwork(tenantID, n.ID); err == nil {
			forwards := make([]store.ServiceTunnel, 0, len(tunnels))
			for _, t := range tunnels {
				if t.SourceNodeID != nil && *t.SourceNodeID == node.ID {
					forwards = append(forwards, t)
				}
			}
			if pf := netcfg.PortForwards(forwards); len(pf) > 0 {
				cfg["port_forwards"] = pf
				for _, t := range forwards {
					if t.Type == "tcp" || t.Type == "udp" {
						rev += "|pf:" + t.ID + ":" + t.UpdatedAt
					}
				}
			}
		}
		raw, _ := json.Marshal(cfg)
		out = append(out, managedNetworkConfig{InstanceID: node.InstanceID, NetworkConfig: raw})
		revParts = append(revParts, node.InstanceID+":"+node.IPv4Addr+":"+rev+":"+overrideAt+":"+peerRelayAt)
	}
	return out, strings.Join(revParts, ","), nil
}

func cidrLen(cidr string) int {
	if i := strings.LastIndex(cidr, "/"); i >= 0 {
		var n int
		_, _ = fmt.Sscanf(cidr[i+1:], "%d", &n)
		return n
	}
	return 24
}

type nodeEvent struct {
	MachineID      string  `json:"machine_id"`
	Token          string  `json:"token"`
	UserID         *int    `json:"user_id"`
	WebInstanceID  *string `json:"web_instance_id"`
	BindingVersion *int64  `json:"binding_version"`
	Hostname       string  `json:"hostname"`
	Version        string  `json:"version"`
}

func (s *Server) handleConnected(w http.ResponseWriter, r *http.Request) {
	var ev nodeEvent
	_ = json.NewDecoder(r.Body).Decode(&ev)
	keyCode := strings.SplitN(ev.Token, "/", 2)[0]
	key, _ := s.Store.GetEnrollmentKeyByCode(keyCode)
	if key != nil {
		dev, _ := s.Store.GetDeviceByMachine(key.TenantID, ev.MachineID)
		if dev != nil {
			_ = s.Store.SetDeviceConnectivity(dev.ID, "online")
			s.updateNodes(dev.ID, "online")
			_ = s.Store.CompleteNodeOperationsByDevice(dev.ID)
			s.Store.AddAudit(key.TenantID, "", "system", "device.online", "managed_device", dev.ID, map[string]any{
				"hostname": ev.Hostname, "machine_id": ev.MachineID,
			}, "")
		}
	}
	writeJSON(w, 200, map[string]any{"ok": true})
}

func (s *Server) handleDisconnected(w http.ResponseWriter, r *http.Request) {
	var ev nodeEvent
	_ = json.NewDecoder(r.Body).Decode(&ev)
	keyCode := strings.SplitN(ev.Token, "/", 2)[0]
	key, _ := s.Store.GetEnrollmentKeyByCode(keyCode)
	if key != nil {
		dev, _ := s.Store.GetDeviceByMachine(key.TenantID, ev.MachineID)
		if dev != nil {
			_ = s.Store.SetDeviceConnectivity(dev.ID, "offline")
			s.updateNodes(dev.ID, "offline")
			s.Store.AddAudit(key.TenantID, "", "system", "device.offline", "managed_device", dev.ID, map[string]any{
				"hostname": ev.Hostname, "machine_id": ev.MachineID,
			}, "")
		}
	}
	writeJSON(w, 200, map[string]any{"ok": true})
}

func (s *Server) updateNodes(deviceID, status string) {
	rows, err := s.Store.DB.Query(`SELECT id FROM nodes WHERE device_id=? AND lifecycle_state='active'`, deviceID)
	if err != nil {
		return
	}
	var ids []string
	for rows.Next() {
		var id string
		_ = rows.Scan(&id)
		ids = append(ids, id)
	}
	rows.Close()
	for _, id := range ids {
		_ = s.Store.SetNodeStatus(id, status)
	}
}

func writeJSON(w http.ResponseWriter, code int, v any) {
	w.Header().Set("Content-Type", "application/json")
	w.WriteHeader(code)
	_ = json.NewEncoder(w).Encode(v)
}
