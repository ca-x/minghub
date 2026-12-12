package store

// 采集器与总览页用到的跨工作区查询。

// ListAllTenantIDs 返回全部工作区 id（采集器逐区采集）。
func (s *Store) ListAllTenantIDs() ([]string, error) {
	rows, err := s.DB.Query(`SELECT id FROM tenants ORDER BY created_at`)
	if err != nil {
		return nil, err
	}
	defer rows.Close()
	var out []string
	for rows.Next() {
		var id string
		if err := rows.Scan(&id); err != nil {
			return nil, err
		}
		out = append(out, id)
	}
	return out, rows.Err()
}

// ListAllNodes 返回工作区内全部活跃节点实例（含离线，采集器需要把离线记入 skipped）。
func (s *Store) ListAllNodes(tenantID string) ([]Node, error) {
	rows, err := s.DB.Query(`SELECT `+nodeCols+` FROM nodes WHERE tenant_id=? AND lifecycle_state='active' ORDER BY ipv4_addr`, tenantID)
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
		out = append(out, *n)
	}
	return out, rows.Err()
}
