package store

import (
	"database/sql"
	"encoding/json"
)

func (s *Store) GetNodeConfigOverride(tenantID, nodeID string) (map[string]any, string, error) {
	var raw, updated string
	err := s.DB.QueryRow(`SELECT override_json,updated_at FROM node_config_overrides WHERE node_id=? AND tenant_id=?`, nodeID, tenantID).Scan(&raw, &updated)
	if err == sql.ErrNoRows {
		return map[string]any{}, "", nil
	}
	if err != nil {
		return nil, "", err
	}
	values := map[string]any{}
	err = json.Unmarshal([]byte(raw), &values)
	return values, updated, err
}

func (s *Store) SaveNodeConfigOverride(tenantID, nodeID string, values map[string]any) error {
	raw, err := json.Marshal(values)
	if err != nil {
		return err
	}
	_, err = s.DB.Exec(`INSERT INTO node_config_overrides(node_id,tenant_id,override_json,updated_at) VALUES(?,?,?,?)
		ON CONFLICT(node_id) DO UPDATE SET override_json=excluded.override_json,updated_at=excluded.updated_at`,
		nodeID, tenantID, string(raw), now())
	return err
}

func (s *Store) GetNodePeerRelay(tenantID, nodeID string) (bool, bool, string, error) {
	var enabled int
	var updated string
	err := s.DB.QueryRow(`SELECT enabled,updated_at FROM node_peer_relay WHERE node_id=? AND tenant_id=?`, nodeID, tenantID).Scan(&enabled, &updated)
	if err == sql.ErrNoRows {
		return false, false, "", nil
	}
	return enabled != 0, err == nil, updated, err
}

func (s *Store) SaveNodePeerRelay(tenantID, nodeID string, enabled bool) error {
	_, err := s.DB.Exec(`INSERT INTO node_peer_relay(node_id,tenant_id,enabled,updated_at) VALUES(?,?,?,?)
		ON CONFLICT(node_id) DO UPDATE SET enabled=excluded.enabled,updated_at=excluded.updated_at`,
		nodeID, tenantID, b2i(enabled), now())
	return err
}
