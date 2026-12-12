package api

import (
	"net/http"
	"time"

	"github.com/easytier/private-console/server/internal/store"
)

// 计费页在私有化部署里只做「用量视图」：不接支付、不区分套餐/免费版，
// 但仍按官方字段返回，前端页面可以原样照搬。

func (a *API) handleBillingOverview(w http.ResponseWriter, r *http.Request) {
	tid := r.PathValue("tid")
	nets, _ := a.Store.ListNetworks(tid)
	netCount, _ := a.Store.CountNetworks(tid)
	nodeCount, _ := a.Store.CountNodes(tid)
	members, _ := a.Store.ListMembers(tid)
	tunnels, _ := a.Store.ListServiceTunnels(tid)
	keys, _ := a.Store.ListEnrollmentKeys(tid)

	// 本月用量（自然月，与官方 calendar_month 一致）
	nowT := time.Now().UTC()
	monthStart := time.Date(nowT.Year(), nowT.Month(), 1, 0, 0, 0, 0, time.UTC).Unix()
	var totalBytes, totalTx, totalRx, billable int64
	var lastAt *string
	perNetwork := make([]map[string]any, 0, len(nets))
	totalAll := int64(0)
	for i := range nets {
		tx, rx, last := a.Store.NetworkUsageSince(nets[i].ID, monthStart)
		used := tx + rx
		totalBytes += used
		totalTx += tx
		totalRx += rx
		// 私有化：中继转发的部分按官方口径计入“计费流量”，没有中继用量则为 0。
		relay := a.relayBytesForNetwork(nets[i].ID, monthStart)
		billable += relay
		if last != nil && (lastAt == nil || *last > *lastAt) {
			lastAt = last
		}
		perNetwork = append(perNetwork, map[string]any{
			"network_id":   nets[i].ID,
			"name":         nets[i].Name,
			"total_bytes":  used,
			"tx_bytes":     tx,
			"rx_bytes":     rx,
			"relay_bytes":  relay,
			"last_usage_at": last,
		})
		totalAll += used
	}
	// 最近一次采样时间（全工作区）
	_ = a.Store.DB.QueryRow(`SELECT MAX(ts) FROM traffic_samples WHERE tenant_id=?`, tid).Scan(new(int64))

	usage := map[string]any{
		"networks":              netCount,
		"nodes":                 nodeCount,
		"regions":               len(a.regionList(tid)),
		"service_tunnels":       len(tunnels),
		"wireguard_clients":     0,
		"members":               len(members),
		"device_enrollment_keys": len(keys),
	}
	writeJSON(w, 200, map[string]any{
		// 私有化部署没有余额、订阅和套餐，字段保持为中性值，前端照官方渲染即可。
		"balance":                        0,
		"currency":                       "CNY",
		"access":                         map[string]any{"blocked": false},
		"allow_traffic_balance_deduction": false,
		"subscription_state":             "none",
		"subscription_plan":              nil,
		"plan":                           "self-hosted",
		"plan_name":                      "私有化部署",
		"features":                       []string{"observability", "service_tunnels", "wireguard"},
		"limits": map[string]any{
			"max_networks":                  -1,
			"max_nodes":                     -1,
			"max_regions":                   -1,
			"max_subnet_routes":             -1,
			"max_service_tunnels":           -1,
			"max_wireguard_clients":         -1,
			"max_members_per_workspace":     -1,
			"max_device_enrollment_keys":    -1,
			"max_observability_window_seconds": 0,
			"max_access_policy_rules":       -1,
			"relay_bandwidth_limit":         0,
			"included_relay_traffic_bytes":  0,
		},
		"usage":  usage,
		"traffic": map[string]any{
			"availability":       "gap",
			"has_sample":         totalBytes > 0,
			"period_start":       time.Unix(monthStart, 0).UTC().Format(time.RFC3339),
			"period_end":         nowT.Format(time.RFC3339),
			"period_kind":        "calendar_month",
			"source":             "relay_forwarded",
			"total_bytes":        totalAll,
			"tx_bytes":           totalTx,
			"rx_bytes":           totalRx,
			"billable_bytes":     billable,
			"included_bytes":     0,
			"overage_bytes":      0,
			"charged_overage_bytes": 0,
			"charged_amount":     0,
			"estimated_amount":   0,
			"price_per_gib":      0,
			"bgp_price_per_gib":  0,
			"standard_billable_bytes": billable,
			"bgp_billable_bytes": 0,
			"bgp_billing_state":  "n",
			"last_sample_at":     lastAt,
		},
		"networks": perNetwork,
	})
}

func (a *API) handleBillingTransactions(w http.ResponseWriter, r *http.Request) {
	writeJSON(w, 200, map[string]any{"transactions": []any{}})
}

// relayBytesForNetwork 汇总某网络在 since 之后的中继转发字节数。
func (a *API) relayBytesForNetwork(networkID string, since int64) int64 {
	var sum int64
	_ = a.Store.DB.QueryRow(`SELECT COALESCE(SUM(relay_bytes),0) FROM traffic_samples
		WHERE node_id IN (SELECT id FROM nodes WHERE network_id=?) AND ts>=?`, networkID, since).Scan(&sum)
	return sum
}

var _ = store.NewID

// regionList 返回该工作区实际使用的区域集合（取自网络所属中继节点）。
func (a *API) regionList(tid string) []string {
	rows, err := a.Store.DB.Query(`SELECT DISTINCT rn.region FROM relay_nodes rn
		WHERE rn.enabled=1 AND rn.region<>''`)
	if err != nil {
		return nil
	}
	defer rows.Close()
	var out []string
	for rows.Next() {
		var r string
		if rows.Scan(&r) == nil {
			out = append(out, r)
		}
	}
	return out
}
