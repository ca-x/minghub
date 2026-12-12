package api

import (
	"database/sql"
	"net/http"
	"strings"
	"time"

	"github.com/easytier/private-console/server/internal/store"
)

// 问题反馈对齐官方 /tenants/:tid/support-tickets。

type SupportTicket struct {
	ID        string  `json:"id"`
	TenantID  string  `json:"tenant_id"`
	UserID    string  `json:"user_id"`
	Subject   string  `json:"subject"`
	Category  string  `json:"category"`
	Status    string  `json:"status"`
	Priority  string  `json:"priority"`
	Body      string  `json:"body"`
	CreatedAt string  `json:"created_at"`
	UpdatedAt string  `json:"updated_at"`
	Messages  []any   `json:"messages,omitempty"`
}

func (a *API) handleListSupportTickets(w http.ResponseWriter, r *http.Request) {
	tid := r.PathValue("tid")
	status := strings.TrimSpace(r.URL.Query().Get("status"))
	q := `SELECT id,tenant_id,user_id,subject,category,status,priority,body,created_at,updated_at
		FROM support_tickets WHERE tenant_id=?`
	args := []any{tid}
	if status != "" && status != "all" {
		q += ` AND status=?`
		args = append(args, status)
	}
	q += ` ORDER BY created_at DESC`
	rows, err := a.Store.DB.Query(q, args...)
	if err != nil {
		writeJSON(w, 500, map[string]any{"error": err.Error()})
		return
	}
	defer rows.Close()
	tickets := []SupportTicket{}
	for rows.Next() {
		t, err := scanTicket(rows.Scan)
		if err != nil {
			writeJSON(w, 500, map[string]any{"error": err.Error()})
			return
		}
		tickets = append(tickets, *t)
	}
	counts := map[string]int{"open": 0, "pending": 0, "resolved": 0, "closed": 0}
	for _, t := range tickets {
		counts[t.Status]++
	}
	writeJSON(w, 200, map[string]any{
		"tickets": tickets,
		"total":   len(tickets),
		"counts":  counts,
	})
}

func scanTicket(scan func(...any) error) (*SupportTicket, error) {
	t := &SupportTicket{}
	if err := scan(&t.ID, &t.TenantID, &t.UserID, &t.Subject, &t.Category, &t.Status,
		&t.Priority, &t.Body, &t.CreatedAt, &t.UpdatedAt); err != nil {
		return nil, err
	}
	return t, nil
}

func (a *API) handleCreateSupportTicket(w http.ResponseWriter, r *http.Request) {
	tid := r.PathValue("tid")
	var req struct {
		Subject  string `json:"subject"`
		Category string `json:"category"`
		Priority string `json:"priority"`
		Body     string `json:"body"`
	}
	if err := decodeJSON(r, &req); err != nil {
		writeJSON(w, 400, map[string]any{"error": "bad request"})
		return
	}
	req.Subject = strings.TrimSpace(req.Subject)
	if req.Subject == "" {
		writeJSON(w, 400, map[string]any{"error": "subject is required"})
		return
	}
	if req.Category == "" {
		req.Category = "other"
	}
	if req.Priority == "" {
		req.Priority = "normal"
	}
	u := userFrom(r)
	uid := ""
	if u != nil {
		uid = u.ID
	}
	ts := store.NewID()
	n := nowRFC3339()
	_, err := a.Store.DB.Exec(`INSERT INTO support_tickets(id,tenant_id,user_id,subject,category,status,priority,body,created_at,updated_at)
		VALUES(?,?,?,?,?,?,?,?,?,?)`, ts, tid, uid, req.Subject, req.Category, "open", req.Priority, req.Body, n, n)
	if err != nil {
		writeJSON(w, 500, map[string]any{"error": err.Error()})
		return
	}
	if strings.TrimSpace(req.Body) != "" {
		_, _ = a.Store.DB.Exec(`INSERT INTO support_ticket_messages(ticket_id,author_type,author_name,body,created_at)
			VALUES(?,?,?,?,?)`, ts, "user", displayName(u), req.Body, n)
	}
	a.audit(r, "support.ticket.create", "support_ticket", ts, map[string]any{"subject": req.Subject})
	t, _ := a.loadTicket(tid, ts)
	writeJSON(w, 201, t)
}

func (a *API) handleGetSupportTicket(w http.ResponseWriter, r *http.Request) {
	t, err := a.loadTicket(r.PathValue("tid"), r.PathValue("id"))
	if err != nil {
		writeJSON(w, 404, map[string]any{"error": "ticket not found"})
		return
	}
	writeJSON(w, 200, t)
}

func (a *API) handleReplySupportTicket(w http.ResponseWriter, r *http.Request) {
	tid, id := r.PathValue("tid"), r.PathValue("id")
	var req struct {
		Body string `json:"body"`
	}
	if err := decodeJSON(r, &req); err != nil || strings.TrimSpace(req.Body) == "" {
		writeJSON(w, 400, map[string]any{"error": "body is required"})
		return
	}
	if _, err := a.loadTicket(tid, id); err != nil {
		writeJSON(w, 404, map[string]any{"error": "ticket not found"})
		return
	}
	n := nowRFC3339()
	_, err := a.Store.DB.Exec(`INSERT INTO support_ticket_messages(ticket_id,author_type,author_name,body,created_at)
		VALUES(?,?,?,?,?)`, id, "user", displayName(userFrom(r)), req.Body, n)
	if err != nil {
		writeJSON(w, 500, map[string]any{"error": err.Error()})
		return
	}
	_, _ = a.Store.DB.Exec(`UPDATE support_tickets SET status='open',updated_at=? WHERE id=?`, n, id)
	t, _ := a.loadTicket(tid, id)
	writeJSON(w, 200, t)
}

func (a *API) handleUpdateSupportTicket(w http.ResponseWriter, r *http.Request) {
	tid, id := r.PathValue("tid"), r.PathValue("id")
	if _, err := a.loadTicket(tid, id); err != nil {
		writeJSON(w, 404, map[string]any{"error": "ticket not found"})
		return
	}
	var req struct {
		Status string `json:"status"`
	}
	if err := decodeJSON(r, &req); err != nil || req.Status == "" {
		writeJSON(w, 400, map[string]any{"error": "status is required"})
		return
	}
	_, err := a.Store.DB.Exec(`UPDATE support_tickets SET status=?,updated_at=? WHERE id=?`, req.Status, nowRFC3339(), id)
	if err != nil {
		writeJSON(w, 500, map[string]any{"error": err.Error()})
		return
	}
	t, _ := a.loadTicket(tid, id)
	writeJSON(w, 200, t)
}

func (a *API) loadTicket(tid, id string) (*SupportTicket, error) {
	row := a.Store.DB.QueryRow(`SELECT id,tenant_id,user_id,subject,category,status,priority,body,created_at,updated_at
		FROM support_tickets WHERE tenant_id=? AND id=?`, tid, id)
	t, err := scanTicket(row.Scan)
	if err != nil {
		return nil, err
	}
	rows, err := a.Store.DB.Query(`SELECT author_type,author_name,body,created_at
		FROM support_ticket_messages WHERE ticket_id=? ORDER BY id`, id)
	if err != nil {
		return t, nil
	}
	defer rows.Close()
	t.Messages = []any{}
	for rows.Next() {
		var authorType, authorName, body, at string
		if err := rows.Scan(&authorType, &authorName, &body, &at); err != nil {
			return t, nil
		}
		t.Messages = append(t.Messages, map[string]any{
			"author_type": authorType, "author_name": authorName, "body": body, "created_at": at,
		})
	}
	return t, nil
}

func displayName(u *store.User) string {
	if u == nil {
		return ""
	}
	if u.DisplayName != "" {
		return u.DisplayName
	}
	return u.Email
}

func nowRFC3339() string { return time.Now().UTC().Format(time.RFC3339Nano) }

var _ = sql.ErrNoRows
