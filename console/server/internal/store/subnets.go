package store

import (
	"database/sql"
)

// SubnetRoute 是一条发布到 overlay 的子网路由。
type SubnetRoute struct {
	ID          string  `json:"id"`
	TenantID    string  `json:"tenant_id"`
	NetworkID   string  `json:"network_id"`
	CIDR        string  `json:"cidr"`
	ViaNodeID   *string `json:"via_node_id"`
	ViaHostname string  `json:"via_hostname,omitempty"`
	Description string  `json:"description"`
	Enabled     bool    `json:"enabled"`
	CreatedAt   string  `json:"created_at"`
	UpdatedAt   string  `json:"updated_at"`
}

func (s *Store) ListSubnetRoutes(networkID string) ([]SubnetRoute, error) {
	rows, err := s.DB.Query(`SELECT r.id,r.tenant_id,r.network_id,r.cidr,r.via_node_id,r.description,r.enabled,
		r.created_at,r.updated_at,COALESCE(n.hostname,'')
		FROM subnet_routes r LEFT JOIN nodes n ON n.id=r.via_node_id
		WHERE r.network_id=? ORDER BY r.cidr`, networkID)
	if err != nil {
		return nil, err
	}
	defer rows.Close()
	out := []SubnetRoute{}
	for rows.Next() {
		var r SubnetRoute
		var via sql.NullString
		var enabled int
		if err := rows.Scan(&r.ID, &r.TenantID, &r.NetworkID, &r.CIDR, &via, &r.Description, &enabled,
			&r.CreatedAt, &r.UpdatedAt, &r.ViaHostname); err != nil {
			return nil, err
		}
		if via.Valid {
			r.ViaNodeID = &via.String
		}
		r.Enabled = enabled != 0
		out = append(out, r)
	}
	return out, rows.Err()
}

// ReplaceSubnetRoutes 以整表替换语义更新某网络的子网路由（与官方 PUT 语义一致）。
func (s *Store) ReplaceSubnetRoutes(tenantID, networkID string, routes []SubnetRoute) error {
	tx, err := s.DB.Begin()
	if err != nil {
		return err
	}
	defer tx.Rollback()
	if _, err := tx.Exec(`DELETE FROM subnet_routes WHERE network_id=?`, networkID); err != nil {
		return err
	}
	t := now()
	for _, r := range routes {
		id := NewID()
		var via any
		if r.ViaNodeID != nil && *r.ViaNodeID != "" {
			via = *r.ViaNodeID
		}
		enabled := 1
		if !r.Enabled && r.ID != "" {
			enabled = 0
		}
		if _, err := tx.Exec(`INSERT INTO subnet_routes(id,tenant_id,network_id,cidr,via_node_id,description,enabled,created_at,updated_at)
			VALUES(?,?,?,?,?,?,?,?,?)`, id, tenantID, networkID, r.CIDR, via, r.Description, enabled, t, t); err != nil {
			return err
		}
	}
	return tx.Commit()
}
