package api

import (
	"encoding/json"
	"net/http"
	"reflect"

	"github.com/easytier/private-console/server/internal/store"
)

// configDiff 返回两个配置快照之间真正变化的字段，形如 {"relay_protocol":{"from":"udp","to":"wss"}}。
// 只比较业务字段，忽略 updated_at 这类每次都变的元数据。
func configDiff(before, after map[string]any) map[string]any {
	out := map[string]any{}
	for k, av := range after {
		if k == "updated_at" {
			continue
		}
		bv, ok := before[k]
		if !ok || reflect.DeepEqual(bv, av) {
			continue
		}
		out[k] = map[string]any{"from": bv, "to": av}
	}
	return out
}

// handleGetNetworkConfig: GET /tenants/{tid}/networks/{id}/config
func (a *API) handleGetNetworkConfig(w http.ResponseWriter, r *http.Request) {
	tid, nid := r.PathValue("tid"), r.PathValue("id")
	cfg, err := a.Store.GetNetworkConfig(tid, nid)
	if err != nil {
		writeJSON(w, 500, map[string]any{"error": err.Error()})
		return
	}
	if cfg == nil {
		writeJSON(w, 404, map[string]any{"error": "network not found"})
		return
	}
	writeJSON(w, 200, cfg)
}

// handlePutNetworkConfig: PUT /tenants/{tid}/networks/{id}/config
// 语义与官方一致：整份配置覆盖，未提供的字段保留现值。
func (a *API) handlePutNetworkConfig(w http.ResponseWriter, r *http.Request) {
	tid, nid := r.PathValue("tid"), r.PathValue("id")
	cur, err := a.Store.GetNetworkConfig(tid, nid)
	if err != nil {
		writeJSON(w, 500, map[string]any{"error": err.Error()})
		return
	}
	if cur == nil {
		writeJSON(w, 404, map[string]any{"error": "network not found"})
		return
	}
	prev := *cur
	var req struct {
		AllowRelay             *bool    `json:"allow_relay"`
		KCPProxyEnabled        *bool    `json:"kcp_proxy_enabled"`
		KCPInputEnabled        *bool    `json:"kcp_input_enabled"`
		QUICProxyEnabled       *bool    `json:"quic_proxy_enabled"`
		QUICInputEnabled       *bool    `json:"quic_input_enabled"`
		NoTun                  *bool    `json:"no_tun"`
		HolePunchUDPEnabled    *bool    `json:"hole_punch_udp_enabled"`
		HolePunchTCPEnabled    *bool    `json:"hole_punch_tcp_enabled"`
		DisableSymHolePunching *bool    `json:"disable_sym_hole_punching"`
		P2PMode                *string  `json:"p2p_mode"`
		ProxyForwardBySystem   *bool    `json:"proxy_forward_by_system"`
		LazyP2P                *bool    `json:"lazy_p2p"`
		NeedP2P                *bool    `json:"need_p2p"`
		MagicDNSEnabled        *bool    `json:"magic_dns_enabled"`
		LatencyFirst           *bool    `json:"latency_first"`
		UserspaceStack         *bool    `json:"userspace_stack"`
		ListenerProtocols      []string `json:"listener_protocols"`
		RelayProtocol          *string  `json:"relay_protocol"`
		TTLSeconds             *int     `json:"ttl_seconds"`
		ExitNodes              []string `json:"exit_nodes"`
	}
	if err := json.NewDecoder(r.Body).Decode(&req); err != nil {
		writeJSON(w, 400, map[string]any{"error": "bad request"})
		return
	}
	setBool := func(dst *bool, v *bool) {
		if v != nil {
			*dst = *v
		}
	}
	setBool(&cur.AllowRelay, req.AllowRelay)
	setBool(&cur.KCPProxyEnabled, req.KCPProxyEnabled)
	setBool(&cur.KCPInputEnabled, req.KCPInputEnabled)
	setBool(&cur.QUICProxyEnabled, req.QUICProxyEnabled)
	setBool(&cur.QUICInputEnabled, req.QUICInputEnabled)
	setBool(&cur.NoTun, req.NoTun)
	setBool(&cur.HolePunchUDPEnabled, req.HolePunchUDPEnabled)
	setBool(&cur.HolePunchTCPEnabled, req.HolePunchTCPEnabled)
	setBool(&cur.DisableSymHolePunching, req.DisableSymHolePunching)
	setBool(&cur.ProxyForwardBySystem, req.ProxyForwardBySystem)
	setBool(&cur.LazyP2P, req.LazyP2P)
	setBool(&cur.NeedP2P, req.NeedP2P)
	setBool(&cur.MagicDNSEnabled, req.MagicDNSEnabled)
	setBool(&cur.LatencyFirst, req.LatencyFirst)
	setBool(&cur.UserspaceStack, req.UserspaceStack)
	if req.P2PMode != nil && *req.P2PMode != "" {
		switch *req.P2PMode {
		case "auto", "p2p", "relay":
			cur.P2PMode = *req.P2PMode
		default:
			writeJSON(w, 400, map[string]any{"error": "invalid p2p_mode"})
			return
		}
	}
	if req.ListenerProtocols != nil {
		allowed := map[string]bool{"tcp": true, "udp": true, "ws": true, "wss": true, "quic": true, "wg": true, "faketcp": true}
		for _, p := range req.ListenerProtocols {
			if !allowed[p] {
				writeJSON(w, 400, map[string]any{"error": "invalid listener protocol: " + p})
				return
			}
		}
		cur.ListenerProtocols = req.ListenerProtocols
	}
	if req.RelayProtocol != nil {
		switch *req.RelayProtocol {
		case "udp", "tcp", "wss", "quic":
			cur.RelayProtocol = *req.RelayProtocol
		default:
			writeJSON(w, 400, map[string]any{"error": "invalid relay_protocol (udp|tcp|wss|quic)"})
			return
		}
	}
	if req.TTLSeconds != nil {
		if *req.TTLSeconds < 0 {
			writeJSON(w, 400, map[string]any{"error": "ttl_seconds must be >= 0"})
			return
		}
		cur.TTLSeconds = *req.TTLSeconds
	}
	if req.ExitNodes != nil {
		cur.ExitNodes = req.ExitNodes
	}
	// 记录变更前的快照，用于生成字段级差异，便于回查“谁把中继协议改成了 wss”。
	before := toMap(prev)
	if err := a.Store.SaveNetworkConfig(tid, cur); err != nil {
		writeJSON(w, 500, map[string]any{"error": err.Error()})
		return
	}
	details := map[string]any{"network_id": nid}
	if diff := configDiff(before, toMap(cur)); len(diff) > 0 {
		details["changes"] = diff
	}
	a.audit(r, "network.config.update", "network", nid, details)
	saved, _ := a.Store.GetNetworkConfig(tid, nid)
	writeJSON(w, 200, saved)
}

// handleGetAccessPolicy: GET /tenants/{tid}/networks/{id}/access-policy
func (a *API) handleGetAccessPolicy(w http.ResponseWriter, r *http.Request) {
	tid, nid := r.PathValue("tid"), r.PathValue("id")
	acl, err := a.Store.GetNetworkACL(tid, nid)
	if err != nil {
		writeJSON(w, 500, map[string]any{"error": err.Error()})
		return
	}
	if acl == nil {
		writeJSON(w, 404, map[string]any{"error": "network not found"})
		return
	}
	// 官方前端用 rules 直接渲染草稿；同时保留 draft_rules 供既有页面使用。
	writeJSON(w, 200, accessPolicyView(acl))
}

// accessPolicyView 是 access-policy 的统一响应体：
// rules 给官方风格页面用，其余字段保留给既有网络详情页。
func accessPolicyView(acl *store.NetworkACL) map[string]any {
	var draft any = []any{}
	_ = json.Unmarshal(acl.DraftRules, &draft)
	return map[string]any{
		"network_id":              acl.NetworkID,
		"rules":                   draft,
		"draft_rules":             acl.DraftRules,
		"published_rules":         acl.PublishedRules,
		"draft_revision":          acl.DraftRevision,
		"published_revision":      acl.PublishedRevision,
		"draft_updated_at":        acl.DraftUpdatedAt,
		"published_at":            acl.PublishedAt,
		"has_unpublished_changes": acl.HasUnpublished,
	}
}

// handlePutAccessPolicyDraft: PUT /tenants/{tid}/networks/{id}/access-policy/draft
func (a *API) handlePutAccessPolicyDraft(w http.ResponseWriter, r *http.Request) {
	tid, nid := r.PathValue("tid"), r.PathValue("id")
	var req struct {
		Rules json.RawMessage `json:"rules"`
	}
	if err := json.NewDecoder(r.Body).Decode(&req); err != nil {
		writeJSON(w, 400, map[string]any{"error": "bad request"})
		return
	}
	if len(req.Rules) == 0 {
		req.Rules = json.RawMessage("[]")
	}
	if !json.Valid(req.Rules) {
		writeJSON(w, 400, map[string]any{"error": "rules must be valid JSON"})
		return
	}
	acl, err := a.Store.SaveACLDraft(tid, nid, req.Rules)
	if err != nil {
		writeJSON(w, 500, map[string]any{"error": err.Error()})
		return
	}
	if acl == nil {
		writeJSON(w, 404, map[string]any{"error": "network not found"})
		return
	}
	a.audit(r, "network.acl.draft.save", "network", nid, map[string]any{"revision": acl.DraftRevision})
	writeJSON(w, 200, accessPolicyView(acl))
}

// handlePublishAccessPolicy: POST /tenants/{tid}/networks/{id}/access-policy/publish
func (a *API) handlePublishAccessPolicy(w http.ResponseWriter, r *http.Request) {
	tid, nid := r.PathValue("tid"), r.PathValue("id")
	acl, err := a.Store.PublishACL(tid, nid)
	if err != nil {
		writeJSON(w, 500, map[string]any{"error": err.Error()})
		return
	}
	if acl == nil {
		writeJSON(w, 404, map[string]any{"error": "network not found"})
		return
	}
	a.audit(r, "network.acl.publish", "network", nid, map[string]any{"revision": acl.PublishedRevision})
	writeJSON(w, 200, accessPolicyView(acl))
}
