package store

import (
	"database/sql"
	"encoding/json"
	"time"
)

// CollectorRun 记录一次流量采集轮次，对应官方 observability 的 collector 状态。
type CollectorRun struct {
	Status       string   `json:"status"`
	StartedAt    string   `json:"started_at"`
	FinishedAt   *string  `json:"finished_at"`
	TargetCount  int      `json:"target_count"`
	SuccessCount int      `json:"success_count"`
	FailureCount int      `json:"failure_count"`
	SkippedCount int      `json:"skipped_count"`
	Errors       []string `json:"-"`
}

// StartCollectorRun 开启一轮采集，返回自增 id。
func (s *Store) StartCollectorRun(tenantID string) (int64, error) {
	res, err := s.DB.Exec(`INSERT INTO collector_runs(tenant_id,started_at,status) VALUES(?,?,'running')`,
		tenantID, time.Now().UTC().Format(time.RFC3339Nano))
	if err != nil {
		return 0, err
	}
	return res.LastInsertId()
}

// FinishCollectorRun 落盘一轮采集的结果与错误样本。
func (s *Store) FinishCollectorRun(id int64, status string, targets, success, failure, skipped int, errs []string) {
	if errs == nil {
		errs = []string{}
	}
	raw, _ := json.Marshal(errs)
	_, _ = s.DB.Exec(`UPDATE collector_runs SET finished_at=?,status=?,target_count=?,success_count=?,
		failure_count=?,skipped_count=?,errors=? WHERE id=?`,
		time.Now().UTC().Format(time.RFC3339Nano), status, targets, success, failure, skipped, string(raw), id)
}

// RecentCollectorRuns 返回最近 n 轮采集记录（新到旧）。
func (s *Store) RecentCollectorRuns(tenantID string, n int) ([]CollectorRun, error) {
	rows, err := s.DB.Query(`SELECT status,started_at,finished_at,target_count,success_count,failure_count,skipped_count,errors
		FROM collector_runs WHERE tenant_id=? ORDER BY id DESC LIMIT ?`, tenantID, n)
	if err != nil {
		return nil, err
	}
	defer rows.Close()
	out := []CollectorRun{}
	for rows.Next() {
		var r CollectorRun
		var finished *string
		var errs string
		if err := rows.Scan(&r.Status, &r.StartedAt, &finished, &r.TargetCount, &r.SuccessCount,
			&r.FailureCount, &r.SkippedCount, &errs); err != nil {
			return nil, err
		}
		r.FinishedAt = finished
		r.Errors = []string{}
		_ = json.Unmarshal([]byte(errs), &r.Errors)
		out = append(out, r)
	}
	return out, rows.Err()
}

// TrafficCursor 读取某节点上一轮累计流量；不存在时返回 nil。
func (s *Store) TrafficCursor(nodeID string) (txTotal, rxTotal int64, ok bool) {
	err := s.DB.QueryRow(`SELECT tx_total,rx_total FROM traffic_cursors WHERE node_id=?`, nodeID).Scan(&txTotal, &rxTotal)
	return txTotal, rxTotal, err == nil
}

// SetTrafficCursor 保存本轮累计流量，供下一轮差分。
func (s *Store) SetTrafficCursor(nodeID string, txTotal, rxTotal int64) {
	_, _ = s.DB.Exec(`INSERT INTO traffic_cursors(node_id,tx_total,rx_total,sampled_at) VALUES(?,?,?,?)
		ON CONFLICT(node_id) DO UPDATE SET tx_total=excluded.tx_total,rx_total=excluded.rx_total,sampled_at=excluded.sampled_at`,
		nodeID, txTotal, rxTotal, time.Now().UTC().Format(time.RFC3339Nano))
}

// SetNodePeerID 缓存节点的 EasyTier peer id，采集器用它把对端映射回控制面节点。
func (s *Store) SetNodePeerID(nodeID string, peerID int64) {
	_, _ = s.DB.Exec(`INSERT INTO node_peer_ids(node_id,peer_id,seen_at) VALUES(?,?,?)
		ON CONFLICT(node_id) DO UPDATE SET peer_id=excluded.peer_id,seen_at=excluded.seen_at`,
		nodeID, peerID, time.Now().UTC().Format(time.RFC3339Nano))
}

// NodeByPeerID 在同一网络内按 peer id 反查节点；找不到返回 nil。
func (s *Store) NodeByPeerID(networkID string, peerID int64) (*Node, error) {
	row := s.DB.QueryRow(`SELECT `+nodeCols+` FROM nodes n
		JOIN node_peer_ids p ON p.node_id=n.id
		WHERE n.network_id=? AND p.peer_id=? AND n.lifecycle_state='active'`, networkID, peerID)
	n, err := scanNode(row.Scan)
	if err != nil {
		return nil, nil
	}
	return n, nil
}

// AddPairSample 记录节点对在一轮采集中的增量。
func (s *Store) AddPairSample(tenantID, networkID, sourceNodeID, targetNodeID string, tx, rx int64) {
	_, _ = s.DB.Exec(`INSERT INTO traffic_pair_samples(tenant_id,network_id,source_node_id,target_node_id,ts,tx_bytes,rx_bytes)
		VALUES(?,?,?,?,?,?,?)`, tenantID, networkID, sourceNodeID, targetNodeID, time.Now().Unix(), tx, rx)
}

// PairCursor 读取节点对上一轮的累计流量。
func (s *Store) PairCursor(nodeID, peerNodeID string) (txTotal, rxTotal int64, ok bool) {
	err := s.DB.QueryRow(`SELECT tx_total,rx_total FROM traffic_pair_cursors WHERE node_id=? AND peer_node_id=?`,
		nodeID, peerNodeID).Scan(&txTotal, &rxTotal)
	return txTotal, rxTotal, err == nil
}

// SetPairCursor 保存节点对本轮累计流量。
func (s *Store) SetPairCursor(nodeID, peerNodeID string, txTotal, rxTotal int64) {
	_, _ = s.DB.Exec(`INSERT INTO traffic_pair_cursors(node_id,peer_node_id,tx_total,rx_total,sampled_at) VALUES(?,?,?,?,?)
		ON CONFLICT(node_id,peer_node_id) DO UPDATE SET tx_total=excluded.tx_total,rx_total=excluded.rx_total,sampled_at=excluded.sampled_at`,
		nodeID, peerNodeID, txTotal, rxTotal, time.Now().UTC().Format(time.RFC3339Nano))
}

// NetworkUsageSince 返回单个网络自 since 起的流量与最后采样时间。
func (s *Store) NetworkUsageSince(networkID string, since int64) (tx, rx int64, lastAt *string) {
	var last sql.NullInt64
	_ = s.DB.QueryRow(`SELECT COALESCE(SUM(tx_bytes),0),COALESCE(SUM(rx_bytes),0),MAX(ts)
		FROM traffic_samples WHERE node_id IN (SELECT id FROM nodes WHERE network_id=?) AND ts>=?`,
		networkID, since).Scan(&tx, &rx, &last)
	if last.Valid {
		v := time.Unix(last.Int64, 0).UTC().Format(time.RFC3339Nano)
		lastAt = &v
	}
	return
}

// NodeLastSample 返回单个节点最近一次采样时间。
func (s *Store) NodeLastSample(nodeID string) *string {
	var last sql.NullInt64
	_ = s.DB.QueryRow(`SELECT MAX(ts) FROM traffic_samples WHERE node_id=?`, nodeID).Scan(&last)
	if !last.Valid {
		return nil
	}
	v := time.Unix(last.Int64, 0).UTC().Format(time.RFC3339Nano)
	return &v
}

// NetworkLastSample 返回单个网络最近一次采样时间。
func (s *Store) NetworkLastSample(networkID string) *string {
	var last sql.NullInt64
	_ = s.DB.QueryRow(`SELECT MAX(ts) FROM traffic_samples WHERE node_id IN (SELECT id FROM nodes WHERE network_id=?)`,
		networkID).Scan(&last)
	if !last.Valid {
		return nil
	}
	v := time.Unix(last.Int64, 0).UTC().Format(time.RFC3339Nano)
	return &v
}

// RelayUsageSince 返回某个中继主机在窗口内的转发量。
// 目前按隧道地址命中中继的样本汇总；未采集中继自身统计时返回 0。
func (s *Store) RelayUsageSince(host string, since int64) (tx, rx int64, lastAt *string) {
	var last sql.NullInt64
	_ = s.DB.QueryRow(`SELECT COALESCE(SUM(tx_bytes),0),COALESCE(SUM(rx_bytes),0),MAX(ts)
		FROM traffic_samples WHERE relay_bytes>0 AND ts>=?`, since).Scan(&tx, &rx, &last)
	if !last.Valid {
		return 0, 0, nil
	}
	v := time.Unix(last.Int64, 0).UTC().Format(time.RFC3339Nano)
	return tx, rx, &v
}

// TrafficSeriesForNetwork 返回单个网络按时间分桶的流量。
func (s *Store) TrafficSeriesForNetwork(networkID string, since, bucketSec int64) ([]TrafficPoint, error) {
	return s.trafficSeries(`WHERE node_id IN (SELECT id FROM nodes WHERE network_id=?) AND ts>=?`, networkID, since, bucketSec)
}

// PairTraffic 返回网络内按 (源,目标) 汇总的节点对流量，可按源/目标过滤。
func (s *Store) PairTraffic(networkID string, since, bucketSec int64, source, target string) ([]map[string]any, error) {
	query := `SELECT p.source_node_id,p.target_node_id,
			COALESCE(sn.hostname,''),COALESCE(sn.instance_id,''),COALESCE(tn.hostname,''),COALESCE(tn.instance_id,''),
			COALESCE(SUM(p.tx_bytes),0),COALESCE(SUM(p.rx_bytes),0)
		FROM traffic_pair_samples p
		LEFT JOIN nodes sn ON sn.id=p.source_node_id
		LEFT JOIN nodes tn ON tn.id=p.target_node_id
		WHERE p.network_id=? AND p.ts>=?`
	args := []any{networkID, since}
	if source != "" {
		query += ` AND p.source_node_id=?`
		args = append(args, source)
	}
	if target != "" {
		query += ` AND p.target_node_id=?`
		args = append(args, target)
	}
	query += ` GROUP BY p.source_node_id,p.target_node_id ORDER BY SUM(p.tx_bytes+p.rx_bytes) DESC`
	rows, err := s.DB.Query(query, args...)
	if err != nil {
		return nil, err
	}
	defer rows.Close()
	out := []map[string]any{}
	for rows.Next() {
		var srcID, dstID, srcHost, srcInst, dstHost, dstInst string
		var tx, rx int64
		if err := rows.Scan(&srcID, &dstID, &srcHost, &srcInst, &dstHost, &dstInst, &tx, &rx); err != nil {
			return nil, err
		}
		out = append(out, map[string]any{
			"source": map[string]any{"node_id": srcID, "hostname": srcHost, "instance_id": srcInst},
			"target": map[string]any{"node_id": dstID, "hostname": dstHost, "instance_id": dstInst},
			"tx_bytes": tx, "rx_bytes": rx, "total_bytes": tx + rx,
		})
	}
	return out, rows.Err()
}

// PairSeries 返回单对节点的时间序列，target 为空时汇总该源的全部对端。
func (s *Store) PairSeries(networkID, source, target string, since, bucketSec int64) ([]TrafficPoint, error) {
	query := `SELECT (ts/?)*? AS b,COALESCE(SUM(tx_bytes),0),COALESCE(SUM(rx_bytes),0)
		FROM traffic_pair_samples WHERE network_id=? AND source_node_id=? AND ts>=?`
	args := []any{bucketSec, bucketSec, networkID, source, since}
	if target != "" {
		query += ` AND target_node_id=?`
		args = append(args, target)
	}
	query += ` GROUP BY b ORDER BY b`
	rows, err := s.DB.Query(query, args...)
	if err != nil {
		return nil, err
	}
	defer rows.Close()
	out := []TrafficPoint{}
	for rows.Next() {
		var b, tx, rx int64
		if err := rows.Scan(&b, &tx, &rx); err != nil {
			return nil, err
		}
		out = append(out, TrafficPoint{
			BucketStart: time.Unix(b, 0).UTC().Format(time.RFC3339),
			TxBytes:     tx, RxBytes: rx, TotalBytes: tx + rx,
		})
	}
	return out, rows.Err()
}

// RelayCursor 读取某节点上一轮累计的中继转发字节（随流量游标一起保存）。
func (s *Store) RelayCursor(nodeID string) (int64, bool) {
	var v int64
	err := s.DB.QueryRow(`SELECT relay_total FROM traffic_cursors WHERE node_id=?`, nodeID).Scan(&v)
	return v, err == nil
}

// SetRelayCursor 与 SetTrafficCursor 同事务语义：单独更新中继累计值。
func (s *Store) SetRelayCursor(nodeID string, relayTotal int64) {
	_, _ = s.DB.Exec(`UPDATE traffic_cursors SET relay_total=? WHERE node_id=?`, relayTotal, nodeID)
}
