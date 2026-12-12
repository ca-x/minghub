package api

import (
	"log"
	"net"
	"strings"
	"time"
)

// 流量采集器：定期经配置服务器的 proxy-rpc 拉取在线节点的对端累计流量，
// 与上一轮累计值做差分后写入 traffic_samples。官方 Dashboard 的
// 「流量采集」状态、24h 流量与各网络流量都来自这条链路。

const collectorInterval = 2 * time.Minute

// StartCollector 启动后台采集循环；未配置配置服务器 internal API 时静默跳过。
func (a *API) StartCollector() {
	if a.ConfigSRV == nil || !a.ConfigSRV.Enabled() {
		log.Printf("traffic collector disabled: config server internal api not configured")
		return
	}
	go func() {
		// 启动时稍等，避免与 webhook 首轮心跳抢资源。
		time.Sleep(20 * time.Second)
		for {
			// 心跳驱动的下线清扫：设备超过 3 个采集周期没有心跳即视为离线。
			if n, err := a.Store.SweepStaleDevices(3 * collectorInterval); err == nil && n > 0 {
				log.Printf("collector: marked %d device(s) offline after heartbeat timeout", n)
			}
			a.collectTrafficOnce()
			time.Sleep(collectorInterval)
		}
	}()
}

// collectTrafficOnce 对每个工作区跑一轮采集。
func (a *API) collectTrafficOnce() {
	tenants, err := a.Store.ListAllTenantIDs()
	if err != nil {
		log.Printf("collector: list tenants: %v", err)
		return
	}
	for _, tid := range tenants {
		a.collectTenant(tid)
	}
}

func (a *API) collectTenant(tenantID string) {
	runID, err := a.Store.StartCollectorRun(tenantID)
	if err != nil {
		log.Printf("collector: start run: %v", err)
		return
	}
	nodes, err := a.Store.ListAllNodes(tenantID)
	if err != nil {
		a.Store.FinishCollectorRun(runID, "failed", 0, 0, 0, 0, []string{err.Error()})
		return
	}
	devices, _ := a.Store.ListDevices(tenantID)
	onlineDevice := map[string]bool{}
	for _, d := range devices {
		if d.ConnectivityState == "online" {
			onlineDevice[d.ID] = true
		}
	}
	sessions, err := a.ConfigSRV.ListSessions()
	if err != nil {
		a.Store.FinishCollectorRun(runID, "failed", len(nodes), 0, 0, len(nodes), []string{err.Error()})
		return
	}
	byMachine := map[string]int64{}
	for _, s := range sessions {
		byMachine[s.MachineID] = s.UserID
	}
	// 中继主机集合在一轮采集内不变，先算好避免每条链路重复查库。
	relayHosts := a.relayHosts()

	targets, success, failure, skipped := 0, 0, 0, 0
	var errs []string
	for _, n := range nodes {
		// 设备本身已离线时不作为采集目标：它的流量不会更新，
		// 这类情况由 Dashboard 的「已批准设备离线」提醒覆盖。
		if !onlineDevice[n.DeviceID] {
			continue
		}
		targets++
		userID, ok := byMachine[n.MachineID]
		if !ok {
			// 设备标记在线但暂无会话（心跳抖动）：计入 skipped。
			skipped++
			continue
		}
		raw, err := a.ConfigSRV.ProxyRPC(userID, n.MachineID,
			"api.instance.PeerManageRpcService", "ListPeer", map[string]any{})
		if err != nil {
			failure++
			if len(errs) < 5 {
				errs = append(errs, err.Error())
			}
			continue
		}
		selfPeerID, links := parsePeerLinks(decodeRawMap(raw), relayHosts)
		tx, rx, relay, ok := sumPeerStats(links)
		if !ok {
			skipped++
			continue
		}
		if selfPeerID != 0 {
			a.Store.SetNodePeerID(n.ID, selfPeerID)
		}
		success++
		// 差分：只记录两次采样之间新增的字节，避免把累计值当增量重复计入。
		prevTx, prevRx, seen := a.Store.TrafficCursor(n.ID)
		dTx, dRx := tx-prevTx, rx-prevRx
		prevRelay, _ := a.Store.RelayCursor(n.ID)
		dRelay := relay - prevRelay
		if !seen || dTx < 0 || dRx < 0 || dRelay < 0 {
			// 首轮或节点重启（累计值归零）时不写入，只重置游标。
			dTx, dRx, dRelay = 0, 0, 0
		}
		if dTx > 0 || dRx > 0 {
			a.Store.AddTrafficSampleWithRelay(tenantID, n.ID, dTx, dRx, dRelay)
		}
		a.Store.SetTrafficCursor(n.ID, tx, rx)
		a.Store.SetRelayCursor(n.ID, relay)
		// 节点对流量：按对端 peer id 映射到同一网络里的另一个节点后差分记账。
		for _, l := range links {
			peerNode, _ := a.Store.NodeByPeerID(n.NetworkID, l.PeerID)
			if peerNode == nil || peerNode.ID == n.ID {
				continue
			}
			prevPTx, prevPRx, seenPair := a.Store.PairCursor(n.ID, peerNode.ID)
			dPTx, dPRx := l.Tx-prevPTx, l.Rx-prevPRx
			if !seenPair || dPTx < 0 || dPRx < 0 {
				dPTx, dPRx = 0, 0
			}
			if dPTx > 0 || dPRx > 0 {
				a.Store.AddPairSample(tenantID, n.NetworkID, n.ID, peerNode.ID, dPTx, dPRx)
			}
			a.Store.SetPairCursor(n.ID, peerNode.ID, l.Tx, l.Rx)
		}
	}

	status := "success"
	switch {
	case failure > 0 && success == 0:
		status = "failed"
	case failure > 0 || skipped > 0:
		status = "partial"
	}
	a.Store.FinishCollectorRun(runID, status, targets, success, failure, skipped, errs)
}

// peerLink 是本节点视角下的一条链路：对端 peer id、双方向累计字节、是否经中继。
type peerLink struct {
	PeerID  int64
	Tx      int64
	Rx      int64
	IsRelay bool
}

// parsePeerLinks 解析 ListPeer 输出，返回本节点 peer id 与全部链路。
func parsePeerLinks(raw map[string]any, relayHosts map[string]bool) (selfPeerID int64, links []peerLink) {
	peers, _ := raw["peer_infos"].([]any)
	for _, p := range peers {
		pm, _ := p.(map[string]any)
		conns, _ := pm["conns"].([]any)
		for _, c := range conns {
			cm, _ := c.(map[string]any)
			if selfPeerID == 0 {
				selfPeerID = toInt64(cm["my_peer_id"])
			}
			stats, _ := cm["stats"].(map[string]any)
			tunnel, _ := cm["tunnel"].(map[string]any)
			links = append(links, peerLink{
				PeerID:  toInt64(cm["peer_id"]),
				Tx:      toInt64(stats["tx_bytes"]),
				Rx:      toInt64(stats["rx_bytes"]),
				IsRelay: tunnelTouchesRelay(tunnel, relayHosts),
			})
		}
	}
	return selfPeerID, links
}

// tunnelTouchesRelay 判断一条隧道是否经中继转发。
// P2P 直连时两端地址都是节点自身的监听地址；只要有一端落在已知中继主机上，
// 这条链路的流量就是由中继转发的。
func tunnelTouchesRelay(tunnel map[string]any, relayHosts map[string]bool) bool {
	if tunnel == nil {
		return false
	}
	for _, key := range []string{"local_addr", "remote_addr", "resolved_remote_addr"} {
		addr, _ := tunnel[key].(map[string]any)
		if addr == nil {
			continue
		}
		url, _ := addr["url"].(string)
		if relayHosts[hostOfURL(url)] {
			return true
		}
	}
	return false
}

// relayHosts 汇总当前已知的中继主机（默认中继地址 + 已登记的中继节点）。
// 命中这些主机的隧道即视为经中继转发。
func (a *API) relayHosts() map[string]bool {
	hosts := map[string]bool{}
	add := func(rawURL string) {
		if h := hostOfURL(rawURL); h != "" {
			hosts[h] = true
		}
	}
	if a.Cfg != nil {
		for _, u := range a.Cfg.DefaultRelayURLs {
			add(u)
		}
	}
	if nodes, err := a.Store.ListRelayNodes(); err == nil {
		for _, rn := range nodes {
			hosts[rn.Host] = true
		}
	}
	if relays, err := a.Store.ListRelays(); err == nil {
		for _, r := range relays {
			hosts[r.Address] = true
		}
	}
	return hosts
}

// hostOfURL 从 tcp://1.2.3.4:11010 这类地址里取出主机部分。
func hostOfURL(rawURL string) string {
	if rawURL == "" {
		return ""
	}
	rest := rawURL
	if i := strings.Index(rest, "://"); i >= 0 {
		rest = rest[i+3:]
	}
	if j := strings.IndexAny(rest, "/?"); j >= 0 {
		rest = rest[:j]
	}
	if h, _, err := net.SplitHostPort(rest); err == nil {
		return h
	}
	return rest
}

// sumPeerStats 汇总本节点视角下所有链路的累计 tx/rx 字节与其中经中继转发的部分。
//
// 官方采集器也是逐节点采样（每个节点统计自己看到的链路），因此这里保持同样口径：
// 单节点内的每条链路只出现一次，求和即为该节点自身的收发量。
// 因此「设备 24h 流量」是准确的；工作区/网络汇总会是各端计数器之和，
// P2P 链路的字节在两端各计一次——这与官方 instrument 的口径一致。
func sumPeerStats(links []peerLink) (tx, rx, relay int64, ok bool) {
	if links == nil {
		return 0, 0, 0, false
	}
	for _, l := range links {
		tx += l.Tx
		rx += l.Rx
		if l.IsRelay {
			relay += l.Tx + l.Rx
		}
	}
	return tx, rx, relay, true
}

func toInt64(v any) int64 {
	switch x := v.(type) {
	case float64:
		return int64(x)
	case int64:
		return x
	case int:
		return int64(x)
	case string:
		var n int64
		for _, r := range x {
			if r < '0' || r > '9' {
				return 0
			}
			n = n*10 + int64(r-'0')
		}
		return n
	}
	return 0
}

// collectorStatus 汇总采集器健康度，供 Dashboard 与监控视图使用。
func (a *API) collectorStatus(tenantID string, staleAfter time.Duration) map[string]any {
	runs, _ := a.Store.RecentCollectorRuns(tenantID, 6)
	out := map[string]any{
		"availability":           "available",
		"status":                 "idle",
		"recent_runs":            runs,
		"reachable_target_count": 0,
		"total_target_count":     0,
		"error_samples":          []string{},
	}
	if len(runs) == 0 {
		out["availability"] = "gap"
		return out
	}
	latest := runs[0]
	out["last_run_started_at"] = latest.StartedAt
	out["last_run_finished_at"] = latest.FinishedAt
	out["last_run_target_count"] = latest.TargetCount
	out["last_run_success_count"] = latest.SuccessCount
	out["last_run_failure_count"] = latest.FailureCount
	out["last_run_skipped_count"] = latest.SkippedCount
	out["reachable_target_count"] = latest.SuccessCount
	out["total_target_count"] = latest.TargetCount
	out["error_samples"] = latest.Errors
	if latest.Status == "running" {
		out["status"] = "running"
		return out
	}
	if latest.FinishedAt == nil {
		out["status"] = latest.Status
		return out
	}
	if t, err := time.Parse(time.RFC3339Nano, *latest.FinishedAt); err == nil && time.Since(t) > staleAfter {
		out["status"] = "stale"
		return out
	}
	out["status"] = latest.Status
	return out
}
