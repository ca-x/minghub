package api

import (
	"net/http"
)

func (a *API) handleGetOperation(w http.ResponseWriter, r *http.Request) {
	tid, operationID := r.PathValue("tid"), r.PathValue("id")
	operation, _, err := a.Store.GetNodeOperation(tid, operationID)
	if err != nil {
		writeJSON(w, http.StatusInternalServerError, map[string]any{"error": err.Error()})
		return
	}
	if operation == nil {
		writeJSON(w, http.StatusNotFound, map[string]any{"error": "operation not found"})
		return
	}
	writeJSON(w, http.StatusOK, operation)
}

func (a *API) handleRetryNodeOperation(w http.ResponseWriter, r *http.Request) {
	tid, nodeID, operationID := r.PathValue("tid"), r.PathValue("id"), r.PathValue("operation_id")
	operation, operationNodeID, err := a.Store.GetNodeOperation(tid, operationID)
	if err != nil {
		writeJSON(w, http.StatusInternalServerError, map[string]any{"error": err.Error()})
		return
	}
	if operation == nil || operationNodeID != nodeID {
		writeJSON(w, http.StatusNotFound, map[string]any{"error": "operation not found"})
		return
	}
	node, err := a.Store.GetNode(nodeID)
	if err != nil || node == nil || node.TenantID != tid {
		writeJSON(w, http.StatusNotFound, map[string]any{"error": "node not found"})
		return
	}
	if a.ConfigSRV == nil || !a.ConfigSRV.Enabled() {
		_ = a.Store.SetNodeOperationWaiting(tid, operationID, "config_server_unavailable", "configuration server is unavailable")
		writeJSON(w, http.StatusServiceUnavailable, map[string]any{"error": "configuration server is unavailable"})
		return
	}
	sessions, err := a.ConfigSRV.ListSessions()
	if err != nil {
		_ = a.Store.SetNodeOperationWaiting(tid, operationID, "session_lookup_failed", err.Error())
		writeJSON(w, http.StatusBadGateway, map[string]any{"error": err.Error()})
		return
	}
	for _, session := range sessions {
		if session.MachineID != node.MachineID {
			continue
		}
		if a.applyNodeConfig(tid, node) {
			_ = a.Store.CompleteNodeOperation(tid, operationID)
			writeJSON(w, http.StatusOK, map[string]any{"id": operationID, "status": "succeeded", "phase": "completed"})
			return
		}
		_ = a.Store.SetNodeOperationWaiting(tid, operationID, "apply_failed", "node configuration could not be applied")
		writeJSON(w, http.StatusBadGateway, map[string]any{"error": "node configuration could not be applied"})
		return
	}
	_ = a.Store.SetNodeOperationWaiting(tid, operationID, "device_offline", "device is offline")
	writeJSON(w, http.StatusConflict, map[string]any{"error": "device is offline"})
}
