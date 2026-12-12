package api

import (
	"encoding/base64"
	"encoding/json"
	"fmt"
	"net"
	"net/http"
	"net/netip"
	"strings"

	"golang.org/x/crypto/curve25519"

	"github.com/easytier/private-console/server/internal/store"
)

func (a *API) handleWireGuardList(w http.ResponseWriter, r *http.Request) {
	tid, networkID := r.PathValue("tid"), r.PathValue("id")
	network, err := a.Store.GetNetwork(networkID)
	if err != nil || network == nil || network.TenantID != tid {
		writeJSON(w, 404, map[string]any{"error": "network not found"})
		return
	}
	items, err := a.Store.ListWireGuardAuthorizations(tid, networkID)
	if err != nil {
		writeJSON(w, 500, map[string]any{"error": err.Error()})
		return
	}
	writeJSON(w, 200, map[string]any{
		"authorizations":      items,
		"available_regions":   []any{map[string]any{"id": "self-hosted", "name": "自建入口"}},
		"policy_tags":         []string{},
		"quota_used":          len(items),
		"quota_limit":         -1,
		"endpoint_configured": a.Cfg.WireGuardEndpoint != "",
		"endpoint":            a.Cfg.WireGuardEndpoint,
	})
}

func (a *API) handleWireGuardCreate(w http.ResponseWriter, r *http.Request) {
	tid, networkID := r.PathValue("tid"), r.PathValue("id")
	network, err := a.Store.GetNetwork(networkID)
	if err != nil || network == nil || network.TenantID != tid {
		writeJSON(w, 404, map[string]any{"error": "network not found"})
		return
	}
	_, networkPrefix, networkErr := net.ParseCIDR(network.IPv4CIDR)
	_, clientPrefix, clientErr := net.ParseCIDR(a.Cfg.WireGuardCIDR)
	if networkErr != nil || clientErr != nil || networkPrefix.Contains(clientPrefix.IP) || clientPrefix.Contains(networkPrefix.IP) {
		writeJSON(w, 400, map[string]any{"error": "WireGuard client CIDR overlaps the network or is invalid"})
		return
	}
	var req struct {
		Name   string   `json:"name"`
		Region string   `json:"region"`
		Tags   []string `json:"tags"`
	}
	if err := json.NewDecoder(r.Body).Decode(&req); err != nil {
		writeJSON(w, 400, map[string]any{"error": "bad request"})
		return
	}
	req.Name = strings.TrimSpace(req.Name)
	if req.Name == "" {
		writeJSON(w, 400, map[string]any{"error": "name is required"})
		return
	}
	if req.Region == "" {
		req.Region = "self-hosted"
	}
	item, err := a.Store.CreateWireGuardAuthorization(tid, networkID, req.Name, req.Region, a.Cfg.WireGuardCIDR, req.Tags)
	if err != nil {
		writeJSON(w, 400, map[string]any{"error": err.Error()})
		return
	}
	a.audit(r, "wireguard.authorization.create", "wireguard_authorization", item.ID, map[string]any{"network_id": networkID, "virtual_ipv4": item.VirtualIPv4})
	itemMap := wireGuardItemMap(item)
	itemMap["convergence_state"] = "converged"
	itemMap["runtime_state"] = "offline"
	itemMap["config_stale"] = false
	writeJSON(w, 201, itemMap)
}

func (a *API) handleWireGuardUpdate(w http.ResponseWriter, r *http.Request) {
	tid, networkID, id := r.PathValue("tid"), r.PathValue("id"), r.PathValue("authid")
	var req struct {
		Name *string   `json:"name"`
		Tags *[]string `json:"tags"`
	}
	if err := json.NewDecoder(r.Body).Decode(&req); err != nil {
		writeJSON(w, 400, map[string]any{"error": "bad request"})
		return
	}
	item, err := a.Store.UpdateWireGuardAuthorization(tid, networkID, id, req.Name, req.Tags)
	if err != nil {
		writeJSON(w, 404, map[string]any{"error": "authorization not found"})
		return
	}
	writeJSON(w, 200, wireGuardItemMap(item))
}

func (a *API) handleWireGuardDelete(w http.ResponseWriter, r *http.Request) {
	tid, networkID, id := r.PathValue("tid"), r.PathValue("id"), r.PathValue("authid")
	if err := a.Store.DeleteWireGuardAuthorization(tid, networkID, id); err != nil {
		writeJSON(w, 500, map[string]any{"error": err.Error()})
		return
	}
	a.audit(r, "wireguard.authorization.delete", "wireguard_authorization", id, map[string]any{"network_id": networkID})
	w.WriteHeader(204)
}

func (a *API) handleWireGuardConfig(w http.ResponseWriter, r *http.Request) {
	tid, networkID, id := r.PathValue("tid"), r.PathValue("id"), r.PathValue("authid")
	if a.Cfg.WireGuardEndpoint == "" {
		writeJSON(w, 503, map[string]any{"error": "WireGuard public endpoint is not configured"})
		return
	}
	network, err := a.Store.GetNetwork(networkID)
	if err != nil || network == nil || network.TenantID != tid {
		writeJSON(w, 404, map[string]any{"error": "network not found"})
		return
	}
	var item store.WireGuardAuthorization
	var rawTags string
	err = a.Store.DB.QueryRow(`SELECT id,tenant_id,network_id,name,region,virtual_ipv4,tags,created_at FROM wireguard_authorizations WHERE tenant_id=? AND network_id=? AND id=?`, tid, networkID, id).Scan(&item.ID, &item.TenantID, &item.NetworkID, &item.Name, &item.Region, &item.VirtualIPv4, &rawTags, &item.CreatedAt)
	if err != nil {
		writeJSON(w, 404, map[string]any{"error": "authorization not found"})
		return
	}
	serverKey, clientKey := wireGuardPortalKeys(network.NetworkName, mustNetworkSecret(a, networkID))
	_, networkPrefix, err := net.ParseCIDR(network.IPv4CIDR)
	if err != nil {
		writeJSON(w, 500, map[string]any{"error": "network has invalid IPv4 CIDR"})
		return
	}
	_, err = netip.ParseAddr(item.VirtualIPv4)
	if err != nil {
		writeJSON(w, 500, map[string]any{"error": "authorization has invalid virtual IP"})
		return
	}
	clientPrefix, clientNet, err := net.ParseCIDR(a.Cfg.WireGuardCIDR)
	if err != nil || !clientPrefix.Equal(clientNet.IP) {
		writeJSON(w, 500, map[string]any{"error": "invalid WireGuard client CIDR"})
		return
	}
	content := fmt.Sprintf("[Interface]\nPrivateKey = %s\nAddress = %s/32\n\n[Peer]\nPublicKey = %s\nAllowedIPs = %s\nEndpoint = %s\nPersistentKeepalive = 25\n",
		base64.StdEncoding.EncodeToString(clientKey), item.VirtualIPv4, base64.StdEncoding.EncodeToString(serverKey), networkPrefix.String(), a.Cfg.WireGuardEndpoint)
	writeJSON(w, 200, map[string]any{"filename": safeWireGuardFilename(item.Name) + ".conf", "content": content, "endpoint": a.Cfg.WireGuardEndpoint})
}

func wireGuardItemMap(item *store.WireGuardAuthorization) map[string]any {
	return map[string]any{"id": item.ID, "name": item.Name, "region": item.Region, "virtual_ipv4": item.VirtualIPv4, "tags": item.Tags, "created_at": item.CreatedAt}
}

func safeWireGuardFilename(name string) string {
	name = strings.TrimSpace(name)
	var b strings.Builder
	for _, r := range name {
		if r >= 'a' && r <= 'z' || r >= 'A' && r <= 'Z' || r >= '0' && r <= '9' || r == '-' || r == '_' {
			b.WriteRune(r)
		}
	}
	if b.Len() == 0 {
		return "easytier-wireguard"
	}
	return b.String()
}

func mustNetworkSecret(a *API, networkID string) string {
	secret, _ := a.Store.NetworkSecret(networkID)
	return secret
}

func wireGuardPortalKeys(networkName, networkSecret string) (serverPublic, clientPrivate []byte) {
	seed := networkName + networkSecret
	serverSeed := rustDefaultDigest("server", seed)
	serverPublic, _ = curve25519.X25519(serverSeed, curve25519.Basepoint)
	clientPrivate = rustDefaultDigest("client", seed)
	return serverPublic, clientPrivate
}

func rustDefaultDigest(first, second string) []byte {
	state := sip13([]byte(first + second))
	digest := make([]byte, 32)
	for i := 0; i < 4; i++ {
		for j := 0; j < 8; j++ {
			digest[i*8+j] = byte(state >> (56 - 8*j))
		}
		state = sip13(append([]byte(first+second), digest[:(i+1)*8]...))
	}
	return digest
}

func sip13(data []byte) uint64 {
	v0, v1, v2, v3 := uint64(0x736f6d6570736575), uint64(0x646f72616e646f6d), uint64(0x6c7967656e657261), uint64(0x7465646279746573)
	round := func() {
		v0 += v1
		v1 = rotate(v1, 13)
		v1 ^= v0
		v0 = rotate(v0, 32)
		v2 += v3
		v3 = rotate(v3, 16)
		v3 ^= v2
		v0 += v3
		v3 = rotate(v3, 21)
		v3 ^= v0
		v2 += v1
		v1 = rotate(v1, 17)
		v1 ^= v2
		v2 = rotate(v2, 32)
	}
	remaining := data
	for len(remaining) >= 8 {
		m := uint64(remaining[0]) | uint64(remaining[1])<<8 | uint64(remaining[2])<<16 | uint64(remaining[3])<<24 | uint64(remaining[4])<<32 | uint64(remaining[5])<<40 | uint64(remaining[6])<<48 | uint64(remaining[7])<<56
		v3 ^= m
		round()
		v0 ^= m
		remaining = remaining[8:]
	}
	b := uint64(len(data)) << 56
	for i, c := range remaining {
		b |= uint64(c) << (8 * i)
	}
	v3 ^= b
	round()
	v0 ^= b
	v2 ^= 0xff
	round()
	round()
	round()
	return v0 ^ v1 ^ v2 ^ v3
}

func rotate(x uint64, n int) uint64 { return x<<n | x>>(64-n) }
