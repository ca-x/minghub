package store

import (
	"encoding/binary"
	"fmt"
	"net/netip"
)

type WireGuardAuthorization struct {
	ID          string   `json:"id"`
	TenantID    string   `json:"tenant_id"`
	NetworkID   string   `json:"network_id"`
	Name        string   `json:"name"`
	Region      string   `json:"region"`
	VirtualIPv4 string   `json:"virtual_ipv4"`
	Tags        []string `json:"tags"`
	CreatedAt   string   `json:"created_at"`
}

func (s *Store) ListWireGuardAuthorizations(tenantID, networkID string) ([]WireGuardAuthorization, error) {
	rows, err := s.DB.Query(`SELECT id,tenant_id,network_id,name,region,virtual_ipv4,tags,created_at
		FROM wireguard_authorizations WHERE tenant_id=? AND network_id=? ORDER BY created_at,id`, tenantID, networkID)
	if err != nil {
		return nil, err
	}
	defer rows.Close()
	result := []WireGuardAuthorization{}
	for rows.Next() {
		var item WireGuardAuthorization
		var tags string
		if err := rows.Scan(&item.ID, &item.TenantID, &item.NetworkID, &item.Name, &item.Region, &item.VirtualIPv4, &tags, &item.CreatedAt); err != nil {
			return nil, err
		}
		item.Tags = parseArr(tags)
		result = append(result, item)
	}
	return result, rows.Err()
}

func (s *Store) CreateWireGuardAuthorization(tenantID, networkID, name, region, cidr string, tags []string) (*WireGuardAuthorization, error) {
	pool, err := netip.ParsePrefix(cidr)
	if err != nil || !pool.Addr().Is4() || pool.Bits() < 16 || pool.Bits() > 30 {
		return nil, fmt.Errorf("invalid WireGuard client CIDR")
	}
	tx, err := s.DB.Begin()
	if err != nil {
		return nil, err
	}
	defer tx.Rollback()
	used := map[netip.Addr]bool{}
	rows, err := tx.Query(`SELECT virtual_ipv4 FROM wireguard_authorizations WHERE network_id=?`, networkID)
	if err != nil {
		return nil, err
	}
	for rows.Next() {
		var value string
		if err := rows.Scan(&value); err != nil {
			rows.Close()
			return nil, err
		}
		if ip, parseErr := netip.ParseAddr(value); parseErr == nil {
			used[ip] = true
		}
	}
	if err := rows.Err(); err != nil {
		rows.Close()
		return nil, err
	}
	rows.Close()
	baseBytes := pool.Masked().Addr().As4()
	base := binary.BigEndian.Uint32(baseBytes[:])
	poolSize := uint32(1) << (32 - pool.Bits())
	for value := base + 2; value < base+poolSize-1; value++ {
		bytes := [4]byte{}
		binary.BigEndian.PutUint32(bytes[:], value)
		ip := netip.AddrFrom4(bytes)
		if !used[ip] {
			item := &WireGuardAuthorization{ID: NewID(), TenantID: tenantID, NetworkID: networkID, Name: name, Region: region, VirtualIPv4: ip.String(), Tags: tags, CreatedAt: now()}
			if _, err := tx.Exec(`INSERT INTO wireguard_authorizations(id,tenant_id,network_id,name,region,virtual_ipv4,tags,created_at) VALUES(?,?,?,?,?,?,?,?)`, item.ID, tenantID, networkID, name, region, item.VirtualIPv4, jsonArr(tags), item.CreatedAt); err != nil {
				return nil, err
			}
			if err := tx.Commit(); err != nil {
				return nil, err
			}
			return item, nil
		}
	}
	return nil, fmt.Errorf("WireGuard client address pool exhausted")
}

func (s *Store) UpdateWireGuardAuthorization(tenantID, networkID, id string, name *string, tags *[]string) (*WireGuardAuthorization, error) {
	item := &WireGuardAuthorization{}
	var rawTags string
	err := s.DB.QueryRow(`SELECT id,tenant_id,network_id,name,region,virtual_ipv4,tags,created_at FROM wireguard_authorizations WHERE tenant_id=? AND network_id=? AND id=?`, tenantID, networkID, id).Scan(&item.ID, &item.TenantID, &item.NetworkID, &item.Name, &item.Region, &item.VirtualIPv4, &rawTags, &item.CreatedAt)
	if err != nil {
		return nil, err
	}
	item.Tags = parseArr(rawTags)
	if name != nil {
		item.Name = *name
	}
	if tags != nil {
		item.Tags = *tags
	}
	_, err = s.DB.Exec(`UPDATE wireguard_authorizations SET name=?,tags=? WHERE tenant_id=? AND network_id=? AND id=?`, item.Name, jsonArr(item.Tags), tenantID, networkID, id)
	return item, err
}

func (s *Store) DeleteWireGuardAuthorization(tenantID, networkID, id string) error {
	_, err := s.DB.Exec(`DELETE FROM wireguard_authorizations WHERE tenant_id=? AND network_id=? AND id=?`, tenantID, networkID, id)
	return err
}
