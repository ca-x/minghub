package store

import (
	"database/sql"
	"sort"
	"strings"
	"time"
)

// ---------- Devices ----------

const deviceCols = `id,tenant_id,owner_user_id,enrollment_key_id,machine_id,hostname,public_ip,os,os_version,
	os_distribution,version,display_name,tags,approval_state,connectivity_state,lifecycle_state,bind_token,last_seen,created_at,updated_at`

func scanDevice(scan func(...any) error) (*Device, error) {
	d := &Device{}
	var keyID, publicIP, dispName, lastSeen sql.NullString
	var tags string
	var bindToken sql.NullString
	err := scan(&d.ID, &d.TenantID, &d.OwnerUserID, &keyID, &d.MachineID, &d.Hostname, &publicIP, &d.OS,
		&d.OSVersion, &d.OSDistribution, &d.Version, &dispName, &tags, &d.ApprovalState,
		&d.ConnectivityState, &d.LifecycleState, &bindToken, &lastSeen, &d.CreatedAt, &d.UpdatedAt)
	if err == sql.ErrNoRows {
		return nil, nil
	}
	if err != nil {
		return nil, err
	}
	if keyID.Valid {
		d.EnrollmentKeyID = &keyID.String
	}
	if publicIP.Valid {
		d.PublicIP = &publicIP.String
	}
	if dispName.Valid {
		d.DisplayName = &dispName.String
	}
	if lastSeen.Valid {
		d.LastSeen = &lastSeen.String
	}
	d.Tags = parseArr(tags)
	d.DesiredState = "present"
	d.Permissions = DevicePermissions{CanManageDevice: true, CanShare: true, CanManageNodes: true}
	return d, nil
}

func (s *Store) GetDevice(id string) (*Device, error) {
	row := s.DB.QueryRow(`SELECT `+deviceCols+` FROM devices WHERE id=?`, id)
	return scanDevice(row.Scan)
}

func (s *Store) GetDeviceByMachine(tenantID, machineID string) (*Device, error) {
	row := s.DB.QueryRow(`SELECT `+deviceCols+` FROM devices WHERE tenant_id=? AND machine_id=?`, tenantID, machineID)
	return scanDevice(row.Scan)
}

func (s *Store) ListDevices(tenantID string) ([]Device, error) {
	rows, err := s.DB.Query(`SELECT `+deviceCols+` FROM devices WHERE tenant_id=? AND lifecycle_state='active' ORDER BY created_at DESC`, tenantID)
	if err != nil {
		return nil, err
	}
	defer rows.Close()
	var out []Device
	for rows.Next() {
		d, err := scanDevice(rows.Scan)
		if err != nil {
			return nil, err
		}
		// 补充到期计算字段
		_ = s.DB.QueryRow(`SELECT COUNT(*) FROM nodes WHERE device_id=? AND status='online'`, d.ID).Scan(&d.ActiveInstanceCount)
		_ = s.DB.QueryRow(`SELECT COALESCE(SUM(tx_bytes+rx_bytes),0) FROM traffic_samples WHERE node_id IN (SELECT id FROM nodes WHERE device_id=?) AND ts>?`,
			d.ID, time.Now().Add(-24*time.Hour).Unix()).Scan(&d.Usage24hBytes)
		if d.EnrollmentKeyID != nil {
			if k, _ := s.GetEnrollmentKey(*d.EnrollmentKeyID); k != nil {
				name := k.DisplayName
				d.EnrollmentKeyName = &name
			}
		}
		out = append(out, *d)
	}
	return out, rows.Err()
}

// UpsertDeviceFromHeartbeat 依据设备心跳登记或更新设备；返回设备与是否首次登记。
func (s *Store) UpsertDeviceFromHeartbeat(tenantID, ownerUserID, machineID, keyID, hostname, osType, osVersion, osDist, version, publicIP string, preApproved bool) (*Device, bool, error) {
	existing, err := s.GetDeviceByMachine(tenantID, machineID)
	if err != nil {
		return nil, false, err
	}
	t := now()
	if existing != nil {
		_, err := s.DB.Exec(`UPDATE devices SET hostname=?,os=?,os_version=?,os_distribution=?,version=?,public_ip=?,
			connectivity_state='online',last_seen=?,updated_at=? WHERE id=?`,
			hostname, osType, osVersion, osDist, version, publicIP, t, t, existing.ID)
		if err != nil {
			return nil, false, err
		}
		d, _ := s.GetDevice(existing.ID)
		return d, false, nil
	}
	approval := "pending"
	if preApproved {
		approval = "approved"
	}
	id := NewID()
	var keyRef any
	if keyID != "" {
		keyRef = keyID
	}
	_, err = s.DB.Exec(`INSERT INTO devices(id,tenant_id,owner_user_id,enrollment_key_id,machine_id,hostname,public_ip,
		os,os_version,os_distribution,version,approval_state,connectivity_state,lifecycle_state,last_seen,created_at,updated_at)
		VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)`,
		id, tenantID, ownerUserID, keyRef, machineID, hostname, publicIP, osType, osVersion, osDist, version, approval, "online", "active", t, t, t)
	if err != nil {
		return nil, false, err
	}
	if keyID != "" {
		s.IncrementKeyUsage(keyID)
	}
	d, err := s.GetDevice(id)
	return d, true, err
}

func (s *Store) SetDeviceApproval(id, state string) error {
	_, err := s.DB.Exec(`UPDATE devices SET approval_state=?,updated_at=? WHERE id=?`, state, now(), id)
	return err
}

func (s *Store) SetDeviceConnectivity(id, state string) error {
	_, err := s.DB.Exec(`UPDATE devices SET connectivity_state=?,last_seen=?,updated_at=? WHERE id=?`, state, now(), now(), id)
	return err
}

func (s *Store) SetDeviceDisplayName(id string, name *string) error {
	_, err := s.DB.Exec(`UPDATE devices SET display_name=?,updated_at=? WHERE id=?`, name, now(), id)
	return err
}

func (s *Store) DeleteDevice(id string) error {
	_, err := s.DB.Exec(`UPDATE devices SET lifecycle_state='deleted',connectivity_state='offline',updated_at=? WHERE id=?`, now(), id)
	return err
}

// ActiveMachines 返回某工作区中允许通信（已批准）的设备 machine_id 集合。
func (s *Store) ActiveMachines(tenantID string) (map[string]*Device, error) {
	list, err := s.ListDevices(tenantID)
	if err != nil {
		return nil, err
	}
	m := map[string]*Device{}
	for i := range list {
		m[list[i].MachineID] = &list[i]
	}
	return m, nil
}

// ---------- Networks ----------

func (s *Store) CreateNetwork(tenantID, name, ipv4CIDR string, relayURLs []string) (*Network, error) {
	// 网络名与密钥由控制面生成，与官方形如 nt_<tenant>_<rand> 一致
	return s.CreateNetworkFull(tenantID, name, ipv4CIDR, relayURLs, false, false)
}

func (s *Store) CreateNetworkFull(tenantID, name, ipv4CIDR string, relayURLs []string, noTun, exitNode bool) (*Network, error) {
	id := NewID()
	t := now()
	networkName := "nt_" + strings.ReplaceAll(tenantID, "-", "")[:12] + "_" + RandomToken(6)
	secret := RandomToken(24)
	b2i := func(b bool) int {
		if b {
			return 1
		}
		return 0
	}
	_, err := s.DB.Exec(`INSERT INTO networks(id,tenant_id,name,network_name,network_secret,ipv4_cidr,relay_urls,no_tun,enable_exit_node,created_at,updated_at)
		VALUES(?,?,?,?,?,?,?,?,?,?,?)`, id, tenantID, name, networkName, secret, ipv4CIDR, jsonArr(relayURLs), b2i(noTun), b2i(exitNode), t, t)
	if err != nil {
		return nil, err
	}
	return s.GetNetwork(id)
}

func (s *Store) GetNetwork(id string) (*Network, error) {
	n := &Network{}
	var dnsSuffix sql.NullString
	var relayURLs string
	var noTun, exitNode int
	err := s.DB.QueryRow(`SELECT id,tenant_id,name,network_name,ipv4_cidr,dns_suffix,relay_urls,no_tun,enable_exit_node,lifecycle_state,created_at,updated_at
		FROM networks WHERE id=?`, id).Scan(&n.ID, &n.TenantID, &n.Name, &n.NetworkName, &n.IPv4CIDR, &dnsSuffix,
		&relayURLs, &noTun, &exitNode, &n.LifecycleState, &n.CreatedAt, &n.UpdatedAt)
	if err == sql.ErrNoRows {
		return nil, nil
	}
	if err != nil {
		return nil, err
	}
	if dnsSuffix.Valid {
		n.DNSSuffix = &dnsSuffix.String
	}
	n.RelayURLs = parseArr(relayURLs)
	n.NoTun = noTun == 1
	n.EnableExitNode = exitNode == 1
	_ = s.DB.QueryRow(`SELECT COUNT(*) FROM nodes WHERE network_id=? AND status='online'`, id).Scan(&n.InstanceCount)
	return n, nil
}

func (s *Store) NetworkSecret(id string) (string, error) {
	var secret string
	err := s.DB.QueryRow(`SELECT network_secret FROM networks WHERE id=?`, id).Scan(&secret)
	return secret, err
}

func (s *Store) ListNetworks(tenantID string) ([]Network, error) {
	rows, err := s.DB.Query(`SELECT id FROM networks WHERE tenant_id=? AND lifecycle_state='active' ORDER BY created_at`, tenantID)
	if err != nil {
		return nil, err
	}
	var ids []string
	for rows.Next() {
		var id string
		if err := rows.Scan(&id); err != nil {
			rows.Close()
			return nil, err
		}
		ids = append(ids, id)
	}
	rows.Close()
	out := make([]Network, 0, len(ids))
	for _, id := range ids {
		n, err := s.GetNetwork(id)
		if err != nil {
			return nil, err
		}
		if n != nil {
			out = append(out, *n)
		}
	}
	return out, nil
}

func (s *Store) UpdateNetwork(id, name, ipv4CIDR string, relayURLs []string) error {
	_, err := s.DB.Exec(`UPDATE networks SET name=?,ipv4_cidr=?,relay_urls=?,updated_at=? WHERE id=?`,
		name, ipv4CIDR, jsonArr(relayURLs), now(), id)
	return err
}

func (s *Store) DeleteNetwork(id string) error {
	_, err := s.DB.Exec(`UPDATE networks SET lifecycle_state='deleted',updated_at=? WHERE id=?`, now(), id)
	return err
}

func (s *Store) CountNetworks(tenantID string) (int, error) {
	var n int
	err := s.DB.QueryRow(`SELECT COUNT(*) FROM networks WHERE tenant_id=? AND lifecycle_state='active'`, tenantID).Scan(&n)
	return n, err
}

// NetworkSecretByName 依据 network_name 查找网络密钥，供中继节点生成同网段配置。
func (s *Store) NetworkSecretByName(networkName string) (string, error) {
	if networkName == "" {
		return "", nil
	}
	var secret string
	err := s.DB.QueryRow(`SELECT network_secret FROM networks WHERE network_name=? AND lifecycle_state='active' LIMIT 1`, networkName).Scan(&secret)
	if err == sql.ErrNoRows {
		return "", nil
	}
	return secret, err
}

// ---------- Nodes ----------

const nodeCols = `id,tenant_id,network_id,device_id,machine_id,instance_id,hostname,ipv4_addr,os,os_version,
	os_distribution,version,status,lifecycle_state,created_at,updated_at`

func scanNode(scan func(...any) error) (*Node, error) {
	n := &Node{}
	err := scan(&n.ID, &n.TenantID, &n.NetworkID, &n.DeviceID, &n.MachineID, &n.InstanceID, &n.Hostname, &n.IPv4Addr,
		&n.OS, &n.OSVersion, &n.OSDistribution, &n.Version, &n.Status, &n.LifecycleState, &n.CreatedAt, &n.UpdatedAt)
	if err == sql.ErrNoRows {
		return nil, nil
	}
	return n, err
}

func (s *Store) GetNode(id string) (*Node, error) {
	row := s.DB.QueryRow(`SELECT `+nodeCols+` FROM nodes WHERE id=?`, id)
	return scanNode(row.Scan)
}

func (s *Store) ListNodes(networkID string) ([]Node, error) {
	rows, err := s.DB.Query(`SELECT `+nodeCols+` FROM nodes WHERE network_id=? AND lifecycle_state='active' ORDER BY ipv4_addr`, networkID)
	if err != nil {
		return nil, err
	}
	defer rows.Close()
	var out []Node
	for rows.Next() {
		n, err := scanNode(rows.Scan)
		if err != nil {
			return nil, err
		}
		var displayName sql.NullString
		if err := s.DB.QueryRow(`SELECT display_name FROM devices WHERE id=?`, n.DeviceID).Scan(&displayName); err != nil {
			return nil, err
		}
		if displayName.Valid {
			n.DisplayName = &displayName.String
		}
		n.NodeOperation, err = s.GetCurrentNodeOperation(n.TenantID, n.ID)
		if err != nil {
			return nil, err
		}
		if n.NodeOperation != nil {
			n.CurrentOperationID = &n.NodeOperation.ID
			n.LastOperationError = n.NodeOperation.LastError
		}
		_ = s.DB.QueryRow(`SELECT COALESCE(SUM(tx_bytes+rx_bytes),0) FROM traffic_samples WHERE node_id=? AND ts>?`,
			n.ID, time.Now().Add(-24*time.Hour).Unix()).Scan(&n.Usage24hBytes)
		_ = s.DB.QueryRow(`SELECT COALESCE(SUM(relay_bytes),0) FROM traffic_samples WHERE node_id=? AND ts>?`,
			n.ID, time.Now().Add(-24*time.Hour).Unix()).Scan(&n.RelayUsage24hBytes)
		out = append(out, *n)
	}
	return out, rows.Err()
}

// ListNodesByDevice 返回某台设备在各个网络里的实例（设备详情页用）。
func (s *Store) ListNodesByDevice(tenantID, deviceID string) ([]Node, error) {
	rows, err := s.DB.Query(`SELECT `+nodeCols+` FROM nodes WHERE device_id=? AND tenant_id=? AND lifecycle_state='active' ORDER BY ipv4_addr`,
		deviceID, tenantID)
	if err != nil {
		return nil, err
	}
	defer rows.Close()
	var out []Node
	for rows.Next() {
		n, err := scanNode(rows.Scan)
		if err != nil {
			return nil, err
		}
		n.NodeOperation, err = s.GetCurrentNodeOperation(n.TenantID, n.ID)
		if err != nil {
			return nil, err
		}
		if n.NodeOperation != nil {
			n.CurrentOperationID = &n.NodeOperation.ID
			n.LastOperationError = n.NodeOperation.LastError
		}
		_ = s.DB.QueryRow(`SELECT COALESCE(SUM(tx_bytes+rx_bytes),0) FROM traffic_samples WHERE node_id=? AND ts>?`,
			n.ID, time.Now().Add(-24*time.Hour).Unix()).Scan(&n.Usage24hBytes)
		_ = s.DB.QueryRow(`SELECT COALESCE(SUM(relay_bytes),0) FROM traffic_samples WHERE node_id=? AND ts>?`,
			n.ID, time.Now().Add(-24*time.Hour).Unix()).Scan(&n.RelayUsage24hBytes)
		out = append(out, *n)
	}
	return out, rows.Err()
}

// allocIPv4 在网段内分配下一个可用主机地址（.2 起步，网络名用 .1 保留给网关语义）。
func (s *Store) allocIPv4(networkID, cidr string) (string, error) {
	base, size, err := parseCIDR(cidr)
	if err != nil {
		return "", err
	}
	used := map[string]bool{}
	rows, err := s.DB.Query(`SELECT ipv4_addr FROM nodes WHERE network_id=? AND lifecycle_state='active'`, networkID)
	if err != nil {
		return "", err
	}
	for rows.Next() {
		var ip string
		_ = rows.Scan(&ip)
		used[ip] = true
	}
	rows.Close()
	for host := 2; host < size-1; host++ {
		ip := ipFromBase(base, host)
		if !used[ip] {
			return ip, nil
		}
	}
	return "", errNoIP
}

var errNoIP = &ipError{"network address pool exhausted"}

type ipError struct{ msg string }

func (e *ipError) Error() string { return e.msg }

// AttachDeviceToNetwork 将设备加入网络，分配虚拟 IP 并创建节点。
func (s *Store) AttachDeviceToNetwork(tenantID, networkID string, dev *Device) (*Node, error) {
	net, err := s.GetNetwork(networkID)
	if err != nil {
		return nil, err
	}
	if net == nil {
		return nil, errNotFound
	}
	// 已在网络内则直接返回
	var existID string
	_ = s.DB.QueryRow(`SELECT id FROM nodes WHERE network_id=? AND machine_id=?`, networkID, dev.MachineID).Scan(&existID)
	if existID != "" {
		return s.GetNode(existID)
	}
	ip, err := s.allocIPv4(networkID, net.IPv4CIDR)
	if err != nil {
		return nil, err
	}
	id := NewID()
	t := now()
	_, err = s.DB.Exec(`INSERT INTO nodes(id,tenant_id,network_id,device_id,machine_id,instance_id,hostname,ipv4_addr,
		os,os_version,os_distribution,version,status,lifecycle_state,created_at,updated_at)
		VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)`,
		id, tenantID, networkID, dev.ID, dev.MachineID, NewID(), dev.Hostname, ip, dev.OS, dev.OSVersion,
		dev.OSDistribution, dev.Version, "offline", "active", t, t)
	if err != nil {
		return nil, err
	}
	return s.GetNode(id)
}

func (s *Store) SetNodeStatus(id, status string) error {
	_, err := s.DB.Exec(`UPDATE nodes SET status=?,updated_at=? WHERE id=?`, status, now(), id)
	return err
}

// SetNodesStatusByDevice 批量更新某设备在所有网络实例的运行状态。
func (s *Store) SetNodesStatusByDevice(deviceID, status string) error {
	_, err := s.DB.Exec(`UPDATE nodes SET status=?,updated_at=? WHERE device_id=? AND lifecycle_state='active'`, status, now(), deviceID)
	return err
}

// SweepStaleDevices 把超过 threshold 没有心跳的设备及其节点标记为离线。
// 节点上下线 webhook 可能丢失（例如 Console 重启期间），心跳时间是最可靠的依据。
func (s *Store) SweepStaleDevices(threshold time.Duration) (int64, error) {
	cutoff := time.Now().Add(-threshold).UTC().Format(time.RFC3339Nano)
	res, err := s.DB.Exec(`UPDATE devices SET connectivity_state='offline',updated_at=?
		WHERE lifecycle_state='active' AND connectivity_state='online'
		AND (last_seen IS NULL OR last_seen < ?)`, now(), cutoff)
	if err != nil {
		return 0, err
	}
	n, _ := res.RowsAffected()
	if n > 0 {
		_, _ = s.DB.Exec(`UPDATE nodes SET status='offline',updated_at=?
			WHERE lifecycle_state='active' AND status='online'
			AND device_id IN (SELECT id FROM devices WHERE connectivity_state='offline' OR last_seen IS NULL OR last_seen < ?)`,
			now(), cutoff)
	}
	return n, nil
}

func (s *Store) RemoveNode(id string) error {
	_, err := s.DB.Exec(`UPDATE nodes SET lifecycle_state='deleted',updated_at=? WHERE id=?`, now(), id)
	return err
}

func (s *Store) CountNodes(tenantID string) (int, error) {
	var n int
	err := s.DB.QueryRow(`SELECT COUNT(*) FROM nodes WHERE tenant_id=? AND lifecycle_state='active'`, tenantID).Scan(&n)
	return n, err
}

var errNotFound = &ipError{"not found"}

// ---------- Audit ----------

func (s *Store) AddAudit(tenantID, actorID, actorType, action, resType, resID string, details map[string]any, ip string) {
	if details == nil {
		details = map[string]any{}
	}
	b, _ := jsonMarshal(details)
	var actor any
	if actorID != "" {
		actor = actorID
	}
	_, _ = s.DB.Exec(`INSERT INTO audit_logs(tenant_id,actor_id,actor_type,action,resource_type,resource_id,details,ip_address,created_at)
		VALUES(?,?,?,?,?,?,?,?,?)`, tenantID, actor, actorType, action, resType, resID, string(b), ip, now())
}

func (s *Store) ListAudit(tenantID string, limit, offset int) ([]AuditLog, int, error) {
	var total int
	_ = s.DB.QueryRow(`SELECT COUNT(*) FROM audit_logs WHERE tenant_id=?`, tenantID).Scan(&total)
	rows, err := s.DB.Query(`SELECT id,tenant_id,actor_id,actor_type,action,resource_type,resource_id,details,ip_address,created_at
		FROM audit_logs WHERE tenant_id=? ORDER BY id DESC LIMIT ? OFFSET ?`, tenantID, limit, offset)
	if err != nil {
		return nil, 0, err
	}
	defer rows.Close()
	var out []AuditLog
	for rows.Next() {
		var a AuditLog
		var actor, ip sql.NullString
		var details string
		if err := rows.Scan(&a.ID, &a.TenantID, &actor, &a.ActorType, &a.Action, &a.ResourceType, &a.ResourceID, &details, &ip, &a.CreatedAt); err != nil {
			return nil, 0, err
		}
		if actor.Valid {
			a.ActorID = &actor.String
		}
		if ip.Valid {
			a.IPAddress = &ip.String
		}
		a.Details = jsonAny(details)
		out = append(out, a)
	}
	return out, total, rows.Err()
}

// ---------- Traffic ----------

func (s *Store) AddTrafficSample(tenantID, nodeID string, tx, rx int64) {
	s.AddTrafficSampleWithRelay(tenantID, nodeID, tx, rx, 0)
}

// AddTrafficSampleWithRelay 记录一轮增量；relay 为其中经中继转发的字节数。
func (s *Store) AddTrafficSampleWithRelay(tenantID, nodeID string, tx, rx, relay int64) {
	_, _ = s.DB.Exec(`INSERT INTO traffic_samples(tenant_id,node_id,ts,tx_bytes,rx_bytes,relay_bytes) VALUES(?,?,?,?,?,?)`,
		tenantID, nodeID, time.Now().Unix(), tx, rx, relay)
}

type TrafficPoint struct {
	BucketStart string `json:"bucket_start"`
	TxBytes     int64  `json:"tx_bytes"`
	RxBytes     int64  `json:"rx_bytes"`
	TotalBytes  int64  `json:"total_bytes"`
	RelayBytes  int64  `json:"relay_bytes"`
}

func (s *Store) TrafficSeries(tenantID string, since int64, bucketSec int64) ([]TrafficPoint, error) {
	rows, err := s.DB.Query(`SELECT (ts/?)*? AS b,COALESCE(SUM(tx_bytes),0),COALESCE(SUM(rx_bytes),0),COALESCE(SUM(relay_bytes),0)
		FROM traffic_samples WHERE tenant_id=? AND ts>=? GROUP BY b ORDER BY b`, bucketSec, bucketSec, tenantID, since)
	if err != nil {
		return nil, err
	}
	defer rows.Close()
	var out []TrafficPoint
	for rows.Next() {
		var b, tx, rx, relay int64
		if err := rows.Scan(&b, &tx, &rx, &relay); err != nil {
			return nil, err
		}
		out = append(out, TrafficPoint{
			BucketStart: time.Unix(b, 0).UTC().Format(time.RFC3339),
			TxBytes:     tx, RxBytes: rx, TotalBytes: tx + rx, RelayBytes: relay,
		})
	}
	sort.Slice(out, func(i, j int) bool { return out[i].BucketStart < out[j].BucketStart })
	return out, rows.Err()
}

func (s *Store) TrafficTotals(tenantID string, since int64) (tx, rx int64) {
	_ = s.DB.QueryRow(`SELECT COALESCE(SUM(tx_bytes),0),COALESCE(SUM(rx_bytes),0) FROM traffic_samples WHERE tenant_id=? AND ts>=?`,
		tenantID, since).Scan(&tx, &rx)
	return
}

// TrafficSeriesForNode 返回单节点按时间分桶的流量。
func (s *Store) TrafficSeriesForNode(nodeID string, since, bucketSec int64) ([]TrafficPoint, error) {
	return s.trafficSeries(`WHERE node_id=? AND ts>=?`, nodeID, since, bucketSec)
}

// TrafficSeriesForDevice 返回单设备（其全部网络节点汇总）按时间分桶的流量。
func (s *Store) TrafficSeriesForDevice(deviceID string, since, bucketSec int64) ([]TrafficPoint, error) {
	return s.trafficSeries(`WHERE node_id IN (SELECT id FROM nodes WHERE device_id=?) AND ts>=?`, deviceID, since, bucketSec)
}

func (s *Store) trafficSeries(where string, arg any, since, bucketSec int64) ([]TrafficPoint, error) {
	rows, err := s.DB.Query(`SELECT (ts/?)*? AS b,COALESCE(SUM(tx_bytes),0),COALESCE(SUM(rx_bytes),0),COALESCE(SUM(relay_bytes),0)
		FROM traffic_samples `+where+` GROUP BY b ORDER BY b`, bucketSec, bucketSec, arg, since)
	if err != nil {
		return nil, err
	}
	defer rows.Close()
	out := []TrafficPoint{}
	for rows.Next() {
		var b, tx, rx, relay int64
		if err := rows.Scan(&b, &tx, &rx, &relay); err != nil {
			return nil, err
		}
		out = append(out, TrafficPoint{
			BucketStart: time.Unix(b, 0).UTC().Format(time.RFC3339),
			TxBytes:     tx, RxBytes: rx, TotalBytes: tx + rx, RelayBytes: relay,
		})
	}
	return out, rows.Err()
}
