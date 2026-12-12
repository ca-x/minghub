package api

import (
	"net/http"
	"sort"
	"time"

	"github.com/easytier/private-console/server/internal/store"
)

// 监控视图接口，对齐官方：
//   GET /tenants/:tid/observability/overview     总览（网络/设备/采集器）
//   GET /tenants/:tid/observability/pair-traffic 实例对流量
// 两者返回同一套 range / granularity / resolution_options 契约。

// observabilityResolutions 供前端「采样粒度」下拉：Auto 由窗口长度推导，其余为固定桶。
var observabilityResolutions = map[string]struct {
	window time.Duration
	bucket int64
}{
	"1h":  {time.Hour, 60},
	"6h":  {6 * time.Hour, 300},
	"24h": {24 * time.Hour, 900},
	"7d":  {7 * 24 * time.Hour, 3600},
	"30d": {30 * 24 * time.Hour, 6 * 3600},
}

// resolveObservabilityRange 解析 range + resolution，返回窗口、桶宽与展示用的粒度名。
func resolveObservabilityRange(r *http.Request) (rangeStr string, window time.Duration, bucket int64, granularity string) {
	rangeStr = r.URL.Query().Get("range")
	spec, ok := observabilityResolutions[rangeStr]
	if !ok {
		rangeStr, spec = "24h", observabilityResolutions["24h"]
	}
	window, bucket = spec.window, spec.bucket
	// 显式指定分辨率时覆盖自动值，分辨率必须比 range 细才有意义。
	switch r.URL.Query().Get("resolution") {
	case "5m":
		if window > 6*time.Hour {
			bucket = 300
		}
	case "15m":
		if window > 24*time.Hour {
			bucket = 900
		}
	case "1h":
		if window > 24*time.Hour {
			bucket = 3600
		}
	}
	granularity = map[int64]string{60: "1m", 300: "5m", 900: "15m", 1800: "30m", 3600: "1h", 6 * 3600: "6h"}[bucket]
	if granularity == "" {
		granularity = "15m"
	}
	return
}

// resolutionOptions 输出「Auto · 5m / Fine · 5m / Balanced · 15m / Overview · 1h」选项。
func resolutionOptions(bucket int64) []map[string]any {
	opts := []map[string]any{{"label": "Auto · " + shortResolution(bucket), "value": "auto"}}
	for _, v := range []string{"5m", "15m", "1h"} {
		opts = append(opts, map[string]any{"label": titleResolution(v), "value": v})
	}
	return opts
}

func shortResolution(bucket int64) string {
	if s := map[int64]string{60: "1m", 300: "5m", 900: "15m", 3600: "1h", 6 * 3600: "6h"}[bucket]; s != "" {
		return s
	}
	return "15m"
}

func titleResolution(v string) string {
	switch v {
	case "5m":
		return "Fine · 5m"
	case "15m":
		return "Balanced · 15m"
	case "1h":
		return "Overview · 1h"
	}
	return v
}

// fillSeriesGaps 把有样本的桶补齐成连续时间轴。
// 官方趋势图用 has_sample=false 表示「该时间段还没有可用数据，不代表流量为零」。
func fillSeriesGaps(points []store.TrafficPoint, since, bucket, now int64) []map[string]any {
	byBucket := make(map[int64]store.TrafficPoint, len(points))
	for _, p := range points {
		if t, err := time.Parse(time.RFC3339, p.BucketStart); err == nil {
			byBucket[t.Unix()] = p
		}
	}
	start := (since / bucket) * bucket
	out := []map[string]any{}
	for ts := start; ts <= now; ts += bucket {
		p, ok := byBucket[ts]
		out = append(out, map[string]any{
			"bucket_start":   time.Unix(ts, 0).UTC().Format(time.RFC3339),
			"tx_bytes":       p.TxBytes,
			"rx_bytes":       p.RxBytes,
			"total_bytes":    p.TotalBytes,
			"billable_bytes": p.RxBytes,
			"relay_bytes":    p.RelayBytes,
			"has_sample":     ok,
		})
	}
	return out
}

// handleObservability 汇总网络、设备、采集器与趋势数据。
func (a *API) handleObservability(w http.ResponseWriter, r *http.Request) {
	tid := r.PathValue("tid")
	rangeStr, window, bucket, granularity := resolveObservabilityRange(r)
	now := time.Now()
	since := now.Add(-window).Unix()

	allSeries, err := a.Store.TrafficSeries(tid, since, bucket)
	if err != nil {
		writeJSON(w, 500, map[string]any{"error": err.Error()})
		return
	}
	nets, _ := a.Store.ListNetworks(tid)

	// network_id 聚焦：只统计该网络的范围。
	scopeNet := r.URL.Query().Get("network_id")
	scoped := false
	for _, n := range nets {
		if n.ID == scopeNet {
			scoped = true
		}
	}
	if !scoped {
		scopeNet = ""
	}

	var series []store.TrafficPoint
	netStats := make([]map[string]any, 0, len(nets))
	var totalTx, totalRx, totalRelay int64
	for _, n := range nets {
		nTx, nRx, lastAt := a.Store.NetworkUsageSince(n.ID, since)
		item := map[string]any{
			"network_id":            n.ID,
			"network_name":          n.Name,
			"regions":               []string{},
			"node_count":            n.InstanceCount,
			"deployment_count":      n.InstanceCount,
			"recent_tx_bytes":       nTx,
			"recent_rx_bytes":       nRx,
			"recent_total_bytes":    nTx + nRx,
			"recent_billable_bytes": nRx,
			"tx_bytes":              nTx,
			"rx_bytes":              nRx,
			"total_bytes":           nTx + nRx,
			"billable_bytes":        nRx,
			"state":                 "active",
		}
		if lastAt != nil {
			item["last_collected_at"] = *lastAt
			if ts, err := time.Parse(time.RFC3339Nano, *lastAt); err == nil && time.Since(ts) > 3*collectorInterval {
				item["state"] = "stale"
			}
		} else {
			item["state"] = "stale"
		}
		netStats = append(netStats, item)
		// 聚焦到单个网络时，汇总数字与趋势都只取该网络。
		if scopeNet == n.ID {
			if ss, err := a.Store.TrafficSeriesForNetwork(n.ID, since, bucket); err == nil {
				series = ss
			}
			totalTx += nTx
			totalRx += nRx
		} else if scopeNet == "" {
			totalTx += nTx
			totalRx += nRx
		}
	}
	if scopeNet == "" {
		series = allSeries
	}
	if series == nil {
		series = []store.TrafficPoint{}
	}
	for _, p := range series {
		totalRelay += p.RelayBytes
	}

	staleCount := 0
	var lastCollected *string
	for _, s := range netStats {
		if s["state"] == "stale" {
			staleCount++
		}
		if v, ok := s["last_collected_at"].(string); ok && (lastCollected == nil || v > *lastCollected) {
			value := v
			lastCollected = &value
		}
	}
	coverage := 100
	if len(nets) > 0 {
		coverage = int(float64(len(nets)-staleCount) / float64(len(nets)) * 100)
	}

	topDevices := a.deviceTrafficRanks(tid, scopeNet, since, bucket)
	topNodes := a.nodeTrafficRanks(nets, scopeNet, since, bucket)

	writeJSON(w, 200, map[string]any{
		"range":                       rangeStr,
		"granularity":                 granularity,
		"collection_interval_seconds": int64(collectorInterval / time.Second),
		"resolution_options":          resolutionOptions(bucket),
		"summary": map[string]any{
			"tx_bytes":                totalTx,
			"rx_bytes":                totalRx,
			"total_bytes":             totalTx + totalRx,
			"billable_bytes":          totalRx,
			"relay_bytes":             totalRelay,
			"active_network_count":    len(nets),
			"monitored_network_count": len(nets),
			"stale_network_count":     staleCount,
			"coverage_percent":        coverage,
			"coverage_availability":   "available",
			"last_collected_at":       lastCollected,
		},
		"series":                         fillSeriesGaps(series, since, bucket, now.Unix()),
		"series_availability":            seriesAvailability(series),
		"series_source":                  "traffic_samples",
		"deployment_summary":             map[string]any{"total_bytes": totalTx + totalRx, "billable_bytes": totalRx, "last_collected_at": lastCollected},
		"deployment_series":              []any{},
		"deployment_series_availability": "available",
		"deployment_series_source":       "traffic_samples",
		"relay_nodes":                    a.relayNodeStats(since),
		"networks":                       netStats,
		"top_deployments":                topNodes,
		"top_nodes":                      topNodes,
		"top_devices":                    topDevices,
		"devices":                        deviceBasics(a, tid),
		"wireguard_clients":              []any{},
		"collector":                      a.collectorStatus(tid, 3*collectorInterval),
		"links":                          map[string]any{"grafana_url": nil, "victoria_metrics_url": nil},
	})
}

// seriesAvailability 与官方一致：有样本 available，否则 gap。
func seriesAvailability(points []store.TrafficPoint) string {
	for _, p := range points {
		if p.TotalBytes > 0 {
			return "available"
		}
	}
	return "gap"
}

// deviceTrafficRanks 按窗口内各设备全部节点实例的流量排序，供「流量排行」使用。
func (a *API) deviceTrafficRanks(tid, scopeNet string, since, bucket int64) []map[string]any {
	devices, _ := a.Store.ListDevices(tid)
	out := make([]map[string]any, 0, len(devices))
	for _, d := range devices {
		nodes, _ := a.Store.ListNodesByDevice(tid, d.ID)
		var tx, rx, relay int64
		var lastAt *string
		for _, n := range nodes {
			if scopeNet != "" && n.NetworkID != scopeNet {
				continue
			}
			pts, _ := a.Store.TrafficSeriesForNode(n.ID, since, bucket)
			for _, p := range pts {
				tx += p.TxBytes
				rx += p.RxBytes
				relay += p.RelayBytes
			}
			if v := a.Store.NodeLastSample(n.ID); v != nil {
				lastAt = v
			}
		}
		out = append(out, map[string]any{
			"device_id":             d.ID,
			"machine_id":            d.MachineID,
			"display_name":          d.DisplayName,
			"hostname":              d.Hostname,
			"connectivity_state":    d.ConnectivityState,
			"approval_state":        d.ApprovalState,
			"active_instance_count": d.ActiveInstanceCount,
			"os":                    d.OS,
			"os_version":            d.OSVersion,
			"os_distribution":       d.OSDistribution,
			"tx_bytes":              tx,
			"rx_bytes":              rx,
			"total_bytes":           tx + rx,
			"relay_bytes":           relay,
			"last_collected_at":     lastAt,
		})
	}
	sort.SliceStable(out, func(i, j int) bool {
		return toInt64(out[i]["total_bytes"]) > toInt64(out[j]["total_bytes"])
	})
	if len(out) > 8 {
		out = out[:8]
	}
	return out
}

// nodeTrafficRanks 输出网络内每个节点实例的窗口流量。
func (a *API) nodeTrafficRanks(nets []store.Network, scopeNet string, since, bucket int64) []map[string]any {
	out := []map[string]any{}
	for _, n := range nets {
		if scopeNet != "" && n.ID != scopeNet {
			continue
		}
		nodes, _ := a.Store.ListNodes(n.ID)
		for _, node := range nodes {
			pts, _ := a.Store.TrafficSeriesForNode(node.ID, since, bucket)
			var tx, rx, relay int64
			for _, p := range pts {
				tx += p.TxBytes
				rx += p.RxBytes
				relay += p.RelayBytes
			}
			out = append(out, map[string]any{
				"network_id":        n.ID,
				"network_name":      n.Name,
				"node_id":           node.ID,
				"device_id":         node.DeviceID,
				"machine_id":        node.MachineID,
				"hostname":          node.Hostname,
				"instance_id":       node.InstanceID,
				"os":                node.OS,
				"os_version":        node.OSVersion,
				"os_distribution":   node.OSDistribution,
				"tx_bytes":          tx,
				"rx_bytes":          rx,
				"total_bytes":       tx + rx,
				"billable_bytes":    rx,
				"relay_bytes":       relay,
				"last_collected_at": a.Store.NodeLastSample(node.ID),
			})
		}
	}
	sort.SliceStable(out, func(i, j int) bool {
		return toInt64(out[i]["total_bytes"]) > toInt64(out[j]["total_bytes"])
	})
	return out
}

// deviceBasics 输出设备基础列表（设备历史趋势用）。
func deviceBasics(a *API, tid string) []map[string]any {
	devices, _ := a.Store.ListDevices(tid)
	out := make([]map[string]any, 0, len(devices))
	for _, d := range devices {
		out = append(out, map[string]any{
			"id":                    d.ID,
			"machine_id":            d.MachineID,
			"display_name":          d.DisplayName,
			"hostname":              d.Hostname,
			"connectivity_state":    d.ConnectivityState,
			"approval_state":        d.ApprovalState,
			"active_instance_count": d.ActiveInstanceCount,
			"os":                    d.OS,
			"os_version":            d.OSVersion,
			"os_distribution":       d.OSDistribution,
		})
	}
	return out
}

// relayNodeStats 汇总已登记中继节点在窗口内的转发量。
func (a *API) relayNodeStats(since int64) []map[string]any {
	nodes, err := a.Store.ListRelayNodes()
	if err != nil {
		return []map[string]any{}
	}
	out := make([]map[string]any, 0, len(nodes))
	for _, n := range nodes {
		tx, rx, lastAt := a.Store.RelayUsageSince(n.Host, since)
		out = append(out, map[string]any{
			"relay_node_id":     n.ID,
			"name":              n.Name,
			"region":            n.Region,
			"host":              n.Host,
			"health_state":      n.HealthState,
			"latency_ms":        n.LatencyMS,
			"tx_bytes":          tx,
			"rx_bytes":          rx,
			"total_bytes":       tx + rx,
			"last_collected_at": lastAt,
		})
	}
	return out
}

// handlePairTraffic 输出所选网络内的节点对流量。
func (a *API) handlePairTraffic(w http.ResponseWriter, r *http.Request) {
	tid := r.PathValue("tid")
	networkID := r.URL.Query().Get("network_id")
	if networkID == "" {
		writeJSON(w, 400, map[string]any{"error": "network_id required"})
		return
	}
	net, _ := a.Store.GetNetwork(networkID)
	if net == nil || net.TenantID != tid {
		writeJSON(w, 404, map[string]any{"error": "network not found"})
		return
	}
	rangeStr, window, bucket, granularity := resolveObservabilityRange(r)
	now := time.Now()
	since := now.Add(-window).Unix()
	source, target := r.URL.Query().Get("source_node_id"), r.URL.Query().Get("target_node_id")

	pairs, err := a.Store.PairTraffic(networkID, since, bucket, source, target)
	if err != nil {
		writeJSON(w, 500, map[string]any{"error": err.Error()})
		return
	}
	// 单对聚焦时同时给出该对的时间序列。
	var series []store.TrafficPoint
	var tx, rx int64
	if source != "" {
		series, _ = a.Store.PairSeries(networkID, source, target, since, bucket)
		for _, p := range series {
			tx += p.TxBytes
			rx += p.RxBytes
		}
	} else {
		for _, p := range pairs {
			tx += toInt64(p["tx_bytes"])
			rx += toInt64(p["rx_bytes"])
		}
	}
	writeJSON(w, 200, map[string]any{
		"range":                       rangeStr,
		"granularity":                 granularity,
		"collection_interval_seconds": int64(collectorInterval / time.Second),
		"resolution_options":          resolutionOptions(bucket),
		"network":                     map[string]any{"id": net.ID, "name": net.Name},
		"summary":                     map[string]any{"tx_bytes": tx, "rx_bytes": rx, "total_bytes": tx + rx, "last_collected_at": a.Store.NetworkLastSample(networkID)},
		"series":                      fillSeriesGaps(series, since, bucket, now.Unix()),
		"series_availability":         seriesAvailability(series),
		"series_source":               "traffic_pair_samples",
		"pairs":                       pairs,
	})
}
