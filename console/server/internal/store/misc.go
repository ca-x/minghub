package store

import "database/sql"

type sqlNullString = sql.NullString

// 少量补充方法，保持各文件职责内聚。

func (s *Store) SetPasswordHash(userID, hash string) error {
	_, err := s.DB.Exec(`UPDATE users SET password_hash=?,updated_at=? WHERE id=?`, hash, now(), userID)
	return err
}

func (s *Store) UpdateDeviceMeta(id string, displayName *string, tags []string) error {
	if displayName != nil && tags != nil {
		_, err := s.DB.Exec(`UPDATE devices SET display_name=?,tags=?,updated_at=? WHERE id=?`,
			displayName, jsonArr(tags), now(), id)
		return err
	}
	if displayName != nil {
		_, err := s.DB.Exec(`UPDATE devices SET display_name=?,updated_at=? WHERE id=?`, displayName, now(), id)
		return err
	}
	_, err := s.DB.Exec(`UPDATE devices SET tags=?,updated_at=? WHERE id=?`, jsonArr(tags), now(), id)
	return err
}

func (s *Store) UpsertEnrollmentKeyDefault(tenantID, ownerID, displayName string) (*EnrollmentKey, error) {
	k, err := s.CreateEnrollmentKey(tenantID, ownerID, displayName, true, true)
	if err != nil {
		return nil, err
	}
	_, _ = s.DB.Exec(`UPDATE enrollment_keys SET is_member_default=1 WHERE id=?`, k.ID)
	return s.GetEnrollmentKey(k.ID)
}

func (s *Store) ListAllAudit(limit int) ([]AuditLog, error) {
	rows, err := s.DB.Query(`SELECT id,tenant_id,actor_id,actor_type,action,resource_type,resource_id,details,ip_address,created_at
		FROM audit_logs ORDER BY id DESC LIMIT ?`, limit)
	if err != nil {
		return nil, err
	}
	defer rows.Close()
	var out []AuditLog
	for rows.Next() {
		var a AuditLog
		var actor, ip sqlNullString
		var details string
		if err := rows.Scan(&a.ID, &a.TenantID, &actor, &a.ActorType, &a.Action, &a.ResourceType, &a.ResourceID, &details, &ip, &a.CreatedAt); err != nil {
			return nil, err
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
	return out, rows.Err()
}
