package store

import (
	"database/sql"
)

func (s *Store) StartNodeAttachOperation(tenantID, nodeID string, online bool) (*NodeOperation, error) {
	if online {
		if err := s.CompleteNodeOperationsForNode(tenantID, nodeID); err != nil {
			return nil, err
		}
		return nil, nil
	}
	operation := &NodeOperation{ID: NewID(), Status: "waiting", Phase: "attach", WaitReason: stringPtr("device_offline")}
	timestamp := now()
	_, err := s.DB.Exec(`INSERT INTO node_operations(id,tenant_id,node_id,status,phase,wait_reason,created_at,updated_at)
		VALUES(?,?,?,?,?,?,?,?) ON CONFLICT(node_id) DO UPDATE SET id=excluded.id,status=excluded.status,
		phase=excluded.phase,wait_reason=excluded.wait_reason,next_attempt_at=NULL,last_error=NULL,updated_at=excluded.updated_at`,
		operation.ID, tenantID, nodeID, operation.Status, operation.Phase, *operation.WaitReason, timestamp, timestamp)
	if err != nil {
		return nil, err
	}
	return s.GetCurrentNodeOperation(tenantID, nodeID)
}

func (s *Store) CompleteNodeOperationsForNode(tenantID, nodeID string) error {
	_, err := s.DB.Exec(`UPDATE node_operations SET status='succeeded',phase='completed',wait_reason=NULL,
		next_attempt_at=NULL,last_error=NULL,updated_at=? WHERE tenant_id=? AND node_id=?
		AND status IN ('pending','running','waiting','retrying')`, now(), tenantID, nodeID)
	return err
}

func (s *Store) GetCurrentNodeOperation(tenantID, nodeID string) (*NodeOperation, error) {
	operation := &NodeOperation{}
	var waitReason, nextAttempt, lastError sql.NullString
	err := s.DB.QueryRow(`SELECT id,status,phase,wait_reason,next_attempt_at,last_error FROM node_operations
		WHERE tenant_id=? AND node_id=? AND status IN ('pending','running','waiting','retrying') ORDER BY updated_at DESC LIMIT 1`,
		tenantID, nodeID).Scan(&operation.ID, &operation.Status, &operation.Phase, &waitReason, &nextAttempt, &lastError)
	if err == sql.ErrNoRows {
		return nil, nil
	}
	if err != nil {
		return nil, err
	}
	if waitReason.Valid {
		operation.WaitReason = &waitReason.String
	}
	if nextAttempt.Valid {
		operation.NextAttemptAt = &nextAttempt.String
	}
	if lastError.Valid {
		operation.LastError = &lastError.String
	}
	return operation, nil
}

func (s *Store) GetNodeOperation(tenantID, operationID string) (*NodeOperation, string, error) {
	operation := &NodeOperation{}
	var nodeID string
	var waitReason, nextAttempt, lastError sql.NullString
	err := s.DB.QueryRow(`SELECT id,node_id,status,phase,wait_reason,next_attempt_at,last_error FROM node_operations
		WHERE tenant_id=? AND id=?`, tenantID, operationID).Scan(&operation.ID, &nodeID, &operation.Status,
		&operation.Phase, &waitReason, &nextAttempt, &lastError)
	if err == sql.ErrNoRows {
		return nil, "", nil
	}
	if err != nil {
		return nil, "", err
	}
	if waitReason.Valid {
		operation.WaitReason = &waitReason.String
	}
	if nextAttempt.Valid {
		operation.NextAttemptAt = &nextAttempt.String
	}
	if lastError.Valid {
		operation.LastError = &lastError.String
	}
	return operation, nodeID, nil
}

func (s *Store) CompleteNodeOperationsByDevice(deviceID string) error {
	_, err := s.DB.Exec(`UPDATE node_operations SET status='succeeded',phase='completed',wait_reason=NULL,
		next_attempt_at=NULL,last_error=NULL,updated_at=? WHERE node_id IN
		(SELECT id FROM nodes WHERE device_id=?) AND status IN ('pending','running','waiting','retrying')`, now(), deviceID)
	return err
}

func (s *Store) SetNodeOperationWaiting(tenantID, operationID, reason, lastError string) error {
	_, err := s.DB.Exec(`UPDATE node_operations SET status='waiting',phase='attach',wait_reason=?,last_error=?,
		next_attempt_at=NULL,updated_at=? WHERE tenant_id=? AND id=?`, nullableString(reason), nullableString(lastError), now(), tenantID, operationID)
	return err
}

func (s *Store) CompleteNodeOperation(tenantID, operationID string) error {
	_, err := s.DB.Exec(`UPDATE node_operations SET status='succeeded',phase='completed',wait_reason=NULL,
		next_attempt_at=NULL,last_error=NULL,updated_at=? WHERE tenant_id=? AND id=?`, now(), tenantID, operationID)
	return err
}

func nullableString(value string) any {
	if value == "" {
		return nil
	}
	return value
}

func stringPtr(value string) *string { return &value }
