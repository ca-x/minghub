package api

import (
	"net"
	"net/http"
	"strings"

	"github.com/easytier/private-console/server/internal/store"
)

// 子网路由对齐官方 /tenants/:tid/networks/:id/subnet-routes。

func (a *API) handleListSubnetRoutes(w http.ResponseWriter, r *http.Request) {
	nw, err := a.Store.GetNetwork(r.PathValue("id"))
	if err != nil || nw == nil || nw.TenantID != r.PathValue("tid") {
		writeJSON(w, 404, map[string]any{"error": "network not found"})
		return
	}
	list, err := a.Store.ListSubnetRoutes(nw.ID)
	if err != nil {
		writeJSON(w, 500, map[string]any{"error": err.Error()})
		return
	}
	writeJSON(w, 200, list)
}

type subnetRouteReq struct {
	Routes []struct {
		ID          string  `json:"id"`
		CIDR        string  `json:"cidr"`
		ViaNodeID   *string `json:"via_node_id"`
		Description string  `json:"description"`
		Enabled     *bool   `json:"enabled"`
	} `json:"routes"`
}

func (a *API) handlePutSubnetRoutes(w http.ResponseWriter, r *http.Request) {
	nw, err := a.Store.GetNetwork(r.PathValue("id"))
	if err != nil || nw == nil || nw.TenantID != r.PathValue("tid") {
		writeJSON(w, 404, map[string]any{"error": "network not found"})
		return
	}
	var req subnetRouteReq
	if err := decodeJSON(r, &req); err != nil {
		writeJSON(w, 400, map[string]any{"error": "bad request"})
		return
	}
	// 校验网段格式并与 overlay 自身网段去重
	_, overlay, err := net.ParseCIDR(nw.IPv4CIDR)
	if err != nil {
		writeJSON(w, 500, map[string]any{"error": "network cidr invalid"})
		return
	}
	out := make([]store.SubnetRoute, 0, len(req.Routes))
	seen := map[string]bool{}
	for _, rt := range req.Routes {
		cidr := strings.TrimSpace(rt.CIDR)
		if cidr == "" {
			continue
		}
		ip, ipnet, err := net.ParseCIDR(cidr)
		if err != nil || ip.To4() == nil {
			writeJSON(w, 400, map[string]any{"error": "invalid cidr: " + cidr})
			return
		}
		normalized := ipnet.String()
		if seen[normalized] {
			continue
		}
		if overlay.Contains(ipnet.IP) {
			writeJSON(w, 400, map[string]any{"error": "subnet overlaps overlay network: " + normalized})
			return
		}
		seen[normalized] = true
		enabled := true
		if rt.Enabled != nil {
			enabled = *rt.Enabled
		}
		out = append(out, store.SubnetRoute{
			ID: rt.ID, CIDR: normalized, ViaNodeID: rt.ViaNodeID,
			Description: rt.Description, Enabled: enabled,
		})
	}
	if err := a.Store.ReplaceSubnetRoutes(nw.TenantID, nw.ID, out); err != nil {
		writeJSON(w, 500, map[string]any{"error": err.Error()})
		return
	}
	a.audit(r, "network.subnet_routes.update", "network", nw.ID, map[string]any{"count": len(out)})
	list, _ := a.Store.ListSubnetRoutes(nw.ID)
	writeJSON(w, 200, list)
}
