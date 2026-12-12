package api

import (
	"encoding/json"
	"net"
	"net/http"
	"net/url"
	"strconv"

	"github.com/easytier/private-console/server/internal/netcfg"
	"github.com/easytier/private-console/server/internal/store"
)

var nodeConfigKeys = map[string]bool{
	"ipv4": true, "hostname": true, "kcp_proxy_enabled": true, "kcp_input_enabled": true,
	"quic_proxy_enabled": true, "quic_input_enabled": true, "no_tun": true,
	"hole_punch_udp_enabled": true, "hole_punch_tcp_enabled": true, "disable_sym_hole_punching": true,
	"p2p_mode": true, "proxy_forward_by_system": true, "lazy_p2p": true, "need_p2p": true,
	"magic_dns_enabled": true, "latency_first": true, "userspace_stack": true, "listener_protocols": true,
	"socks5_enabled": true, "socks5_port": true,
	"manual_routes_enabled": true, "manual_route_ids": true,
	"listener_settings": true,
}

func nodeConfigSettings(c *store.NetworkConfig) map[string]any {
	p2pMode := map[string]string{"auto": "auto", "p2p": "p2p_only", "relay": "relay_preferred"}[c.P2PMode]
	return map[string]any{
		"ipv4": nil, "hostname": nil,
		"kcp_proxy_enabled": c.KCPProxyEnabled, "kcp_input_enabled": c.KCPInputEnabled,
		"quic_proxy_enabled": c.QUICProxyEnabled, "quic_input_enabled": c.QUICInputEnabled,
		"no_tun": c.NoTun, "hole_punch_udp_enabled": c.HolePunchUDPEnabled,
		"hole_punch_tcp_enabled": c.HolePunchTCPEnabled, "disable_sym_hole_punching": c.DisableSymHolePunching,
		"p2p_mode": p2pMode, "proxy_forward_by_system": c.ProxyForwardBySystem,
		"lazy_p2p": c.LazyP2P, "need_p2p": c.NeedP2P, "magic_dns_enabled": c.MagicDNSEnabled,
		"latency_first": c.LatencyFirst, "userspace_stack": c.UserspaceStack,
		"listener_protocols": c.ListenerProtocols, "socks5_enabled": false, "socks5_port": 1080,
		"manual_routes_enabled": false, "manual_route_ids": []string{},
		"listener_settings": map[string]any{},
	}
}

func (a *API) nodeConfigView(tid string, n *store.Node) (map[string]any, error) {
	network, err := a.Store.GetNetwork(n.NetworkID)
	if err != nil || network == nil || network.TenantID != tid {
		return nil, err
	}
	defaults, err := a.Store.GetNetworkConfig(tid, n.NetworkID)
	if err != nil {
		return nil, err
	}
	routes, err := a.Store.ListSubnetRoutes(n.NetworkID)
	if err != nil {
		return nil, err
	}
	assigned := make([]map[string]any, 0)
	available := make([]map[string]any, 0)
	for _, route := range routes {
		if route.Enabled {
			available = append(available, map[string]any{"id": route.ID, "cidr": route.CIDR, "mapped_cidr": nil})
		}
		if route.Enabled && route.ViaNodeID != nil && *route.ViaNodeID == n.ID {
			assigned = append(assigned, map[string]any{"id": route.ID, "cidr": route.CIDR, "mapped_cidr": nil})
		}
	}
	override, _, err := a.Store.GetNodeConfigOverride(tid, n.ID)
	if err != nil {
		return nil, err
	}
	peerRelay, hasPeerRelay, _, err := a.Store.GetNodePeerRelay(tid, n.ID)
	if err != nil {
		return nil, err
	}
	if !hasPeerRelay {
		peerRelay = defaults.AllowRelay
	}
	effective := nodeConfigSettings(defaults)
	for key, value := range override {
		effective[key] = value
	}
	manualRouteIDs, _ := override["manual_route_ids"].([]any)
	manualByID := make(map[string]bool, len(manualRouteIDs))
	for _, id := range manualRouteIDs {
		if value, ok := id.(string); ok {
			manualByID[value] = true
		}
	}
	manual := make([]map[string]any, 0)
	for _, route := range available {
		if manualByID[route["id"].(string)] {
			manual = append(manual, route)
		}
	}
	return map[string]any{
		"node_id": n.ID, "defaults": nodeConfigSettings(defaults), "override": override, "effective": effective,
		"config_scope":       map[bool]string{true: "customized", false: "inherited"}[len(override) > 0],
		"apply_status":       map[bool]string{true: "pending", false: "applied"}[n.Status != "online"],
		"peer_relay_enabled": peerRelay, "peer_relay_customized": hasPeerRelay,
		"drift_status": "unknown", "assigned_subnet_routes": assigned, "available_subnet_routes": available,
		"manual_subnet_routes": manual, "manual_routes_enabled": effective["manual_routes_enabled"],
	}, nil
}

func (a *API) handleGetNodeConfig(w http.ResponseWriter, r *http.Request) {
	tid, id := r.PathValue("tid"), r.PathValue("id")
	n, err := a.Store.GetNode(id)
	if err != nil || n == nil || n.TenantID != tid {
		writeJSON(w, 404, map[string]any{"error": "node not found"})
		return
	}
	view, err := a.nodeConfigView(tid, n)
	if err != nil {
		writeJSON(w, 500, map[string]any{"error": err.Error()})
		return
	}
	writeJSON(w, 200, view)
}

func (a *API) handlePutNodeConfig(w http.ResponseWriter, r *http.Request) {
	tid, id := r.PathValue("tid"), r.PathValue("id")
	n, err := a.Store.GetNode(id)
	if err != nil || n == nil || n.TenantID != tid {
		writeJSON(w, 404, map[string]any{"error": "node not found"})
		return
	}
	var req map[string]any
	if err := json.NewDecoder(r.Body).Decode(&req); err != nil || req == nil {
		writeJSON(w, 400, map[string]any{"error": "invalid override"})
		return
	}
	clean := make(map[string]any, len(req))
	for key, value := range req {
		if !nodeConfigKeys[key] {
			writeJSON(w, 400, map[string]any{"error": "unsupported node config field: " + key})
			return
		}
		if value == nil || value == "" {
			continue
		}
		if err := validateNodeConfigValue(key, value); err != nil {
			writeJSON(w, 400, map[string]any{"error": err.Error()})
			return
		}
		clean[key] = value
	}
	if ids, ok := clean["manual_route_ids"].([]any); ok {
		routes, routeErr := a.Store.ListSubnetRoutes(n.NetworkID)
		if routeErr != nil {
			writeJSON(w, 500, map[string]any{"error": routeErr.Error()})
			return
		}
		allowed := map[string]bool{}
		for _, route := range routes {
			if route.Enabled {
				allowed[route.ID] = true
			}
		}
		for _, rawID := range ids {
			id, ok := rawID.(string)
			if !ok || !allowed[id] {
				writeJSON(w, 400, map[string]any{"error": "manual route must reference an enabled route in this network"})
				return
			}
		}
	}
	if ipv4, ok := clean["ipv4"].(string); ok {
		if ip := net.ParseIP(ipv4); ip == nil || ip.To4() == nil {
			writeJSON(w, 400, map[string]any{"error": "ipv4 must be a valid IPv4 address"})
			return
		} else {
			network, networkErr := a.Store.GetNetwork(n.NetworkID)
			if networkErr != nil || network == nil {
				writeJSON(w, 400, map[string]any{"error": "ipv4 must belong to the network subnet"})
				return
			}
			_, subnet, cidrErr := net.ParseCIDR(network.IPv4CIDR)
			if cidrErr != nil || !subnet.Contains(ip) {
				writeJSON(w, 400, map[string]any{"error": "ipv4 must belong to the network subnet"})
				return
			}
			nodes, listErr := a.Store.ListNodes(n.NetworkID)
			if listErr != nil {
				writeJSON(w, 500, map[string]any{"error": listErr.Error()})
				return
			}
			for _, other := range nodes {
				if other.ID != n.ID && other.IPv4Addr == ipv4 {
					writeJSON(w, 409, map[string]any{"error": "ipv4 is already assigned to another node"})
					return
				}
			}
		}
	}
	if err := a.Store.SaveNodeConfigOverride(tid, id, clean); err != nil {
		writeJSON(w, 500, map[string]any{"error": err.Error()})
		return
	}
	applied := a.applyNodeConfig(tid, n)
	view, err := a.nodeConfigView(tid, n)
	if err != nil {
		writeJSON(w, 500, map[string]any{"error": err.Error()})
		return
	}
	view["apply_status"] = map[bool]string{true: "applied", false: "pending"}[applied]
	if actor := userFrom(r); actor != nil {
		a.audit(r, "node.config.update", "node", id, map[string]any{"fields": req, "applied": applied})
	}
	writeJSON(w, 200, view)
}

func validateNodeConfigValue(key string, value any) error {
	switch key {
	case "ipv4", "hostname":
		if _, ok := value.(string); !ok {
			return &nodeConfigValueError{key}
		}
		if hostname, ok := value.(string); ok && key == "hostname" && len([]rune(hostname)) > 32 {
			return &nodeConfigValueError{key}
		}
	case "p2p_mode":
		mode, ok := value.(string)
		if !ok || (mode != "auto" && mode != "p2p_only" && mode != "relay_preferred") {
			return &nodeConfigValueError{key}
		}
	case "listener_protocols":
		protocols, ok := value.([]any)
		if !ok {
			return &nodeConfigValueError{key}
		}
		allowed := map[string]bool{"tcp": true, "udp": true, "ws": true, "wss": true, "quic": true, "wg": true, "faketcp": true}
		for _, item := range protocols {
			p, ok := item.(string)
			if !ok || !allowed[p] {
				return &nodeConfigValueError{key}
			}
		}
	case "socks5_port":
		port, ok := value.(float64)
		if !ok || port < 1 || port > 65535 || port != float64(int(port)) {
			return &nodeConfigValueError{key}
		}
	case "manual_route_ids":
		if _, ok := value.([]any); !ok {
			return &nodeConfigValueError{key}
		}
	case "listener_settings":
		settings, ok := value.(map[string]any)
		if !ok {
			return &nodeConfigValueError{key}
		}
		allowed := map[string]bool{"tcp": true, "udp": true, "ws": true, "wss": true, "quic": true, "wg": true, "faketcp": true}
		for protocol, raw := range settings {
			setting, ok := raw.(map[string]any)
			if !allowed[protocol] || !ok {
				return &nodeConfigValueError{key}
			}
			port, portOK := setting["port"].(float64)
			address, addressOK := setting["mapped_address"].(string)
			if !portOK || port < 0 || port > 65535 || port != float64(int(port)) || !addressOK {
				return &nodeConfigValueError{key}
			}
			if address != "" {
				parsed, err := url.Parse(address)
				if err != nil || parsed.Scheme != protocol || parsed.Hostname() == "" || parsed.Port() == "" {
					return &nodeConfigValueError{key}
				}
				if _, err := strconv.Atoi(parsed.Port()); err != nil {
					return &nodeConfigValueError{key}
				}
			}
		}
	default:
		if _, ok := value.(bool); !ok {
			return &nodeConfigValueError{key}
		}
	}
	return nil
}

type nodeConfigValueError struct{ key string }

func (e *nodeConfigValueError) Error() string { return "invalid value for node config field: " + e.key }

func (a *API) handlePutNodePeerRelay(w http.ResponseWriter, r *http.Request) {
	tid, id := r.PathValue("tid"), r.PathValue("id")
	n, err := a.Store.GetNode(id)
	if err != nil || n == nil || n.TenantID != tid {
		writeJSON(w, 404, map[string]any{"error": "node not found"})
		return
	}
	var req struct {
		Enabled *bool `json:"enabled"`
	}
	if json.NewDecoder(r.Body).Decode(&req) != nil || req.Enabled == nil {
		writeJSON(w, 400, map[string]any{"error": "enabled is required"})
		return
	}
	if err := a.Store.SaveNodePeerRelay(tid, id, *req.Enabled); err != nil {
		writeJSON(w, 500, map[string]any{"error": err.Error()})
		return
	}
	applied := a.applyNodeConfig(tid, n)
	a.audit(r, "node.peer_relay.update", "node", id, map[string]any{"enabled": *req.Enabled, "applied": applied})
	writeJSON(w, 200, map[string]any{"enabled": *req.Enabled, "applied": applied})
}

func (a *API) applyNodeConfig(tid string, n *store.Node) bool {
	if a.ConfigSRV == nil || !a.ConfigSRV.Enabled() {
		return false
	}
	sessions, err := a.ConfigSRV.ListSessions()
	if err != nil {
		return false
	}
	var userID int64
	found := false
	for _, session := range sessions {
		if session.MachineID == n.MachineID {
			userID, found = session.UserID, true
			break
		}
	}
	if !found {
		return false
	}
	network, err := a.Store.GetNetwork(n.NetworkID)
	if err != nil || network == nil {
		return false
	}
	secret, err := a.Store.NetworkSecret(network.ID)
	if err != nil {
		return false
	}
	config, err := a.Store.GetNetworkConfig(tid, network.ID)
	if err != nil || config == nil {
		return false
	}
	acl, _ := a.Store.GetNetworkACL(tid, network.ID)
	var forwards []store.ServiceTunnel
	if tunnels, e := a.Store.ListServiceTunnelsByNetwork(tid, network.ID); e == nil {
		for _, tunnel := range tunnels {
			if tunnel.SourceNodeID != nil && *tunnel.SourceNodeID == n.ID {
				forwards = append(forwards, tunnel)
			}
		}
	}
	payload := map[string]any{"inst_id": uuidParts(n.InstanceID), "config": a.buildNodeNetworkConfig(tid, n, network, secret, config, acl, forwards), "overwrite": true, "source": 2}
	_, err = a.ConfigSRV.ProxyRPC(userID, n.MachineID, "api.manage.WebClientService", "run_network_instance", payload)
	return err == nil
}

func (a *API) buildNodeNetworkConfig(tid string, n *store.Node, network *store.Network, secret string, config *store.NetworkConfig, acl *store.NetworkACL, forwards []store.ServiceTunnel) map[string]any {
	out := buildClientNetworkConfigWithForwards(n, network, secret, config, acl, forwards)
	override, _, _ := a.Store.GetNodeConfigOverride(tid, n.ID)
	relay, hasRelay, _, _ := a.Store.GetNodePeerRelay(tid, n.ID)
	var relayPtr *bool
	if hasRelay {
		relayPtr = &relay
	}
	netcfg.ApplyNodeOverrides(out, override, relayPtr)
	if enabled, ok := override["manual_routes_enabled"].(bool); ok {
		selected, _ := override["manual_route_ids"].([]any)
		selectedIDs := map[string]bool{}
		for _, id := range selected {
			if value, ok := id.(string); ok {
				selectedIDs[value] = true
			}
		}
		var cidrs []string
		if routes, err := a.Store.ListSubnetRoutes(n.NetworkID); err == nil {
			for _, route := range routes {
				if route.Enabled && selectedIDs[route.ID] {
					cidrs = append(cidrs, route.CIDR)
				}
			}
		}
		netcfg.ApplyManualRoutes(out, enabled, cidrs)
	}
	return out
}
