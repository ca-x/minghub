// Package api 提供与官方 console 对齐的 REST 接口（/api/v1/...）。
package api

import (
	"encoding/json"
	"net"
	"net/http"
	"strconv"
	"strings"
	"time"

	"github.com/easytier/private-console/server/internal/configsrv"
	"github.com/easytier/private-console/server/internal/consolecfg"
	"github.com/easytier/private-console/server/internal/hashutil"
	"github.com/easytier/private-console/server/internal/store"
)

type API struct {
	Store     *store.Store
	Cfg       *consolecfg.Config
	ConfigSRV *configsrv.Client
}

func (a *API) Handler() http.Handler {
	mux := http.NewServeMux()

	// 认证
	mux.HandleFunc("POST /api/v1/auth/login", a.handleLogin)
	mux.HandleFunc("POST /api/v1/auth/logout", a.handleLogout)
	mux.HandleFunc("GET /api/v1/auth/me", a.auth(a.handleMe))
	mux.HandleFunc("PUT /api/v1/auth/password", a.auth(a.handleChangePassword))

	// 设备码登录（安装器）与公开发布信息
	mux.HandleFunc("POST /api/v1/auth/device", a.handleDeviceAuthInit)
	mux.HandleFunc("POST /api/v1/auth/device/token", a.handleDeviceAuthToken)
	mux.HandleFunc("GET /api/v1/auth/device/info", a.handleDeviceAuthInfo)
	mux.HandleFunc("POST /api/v1/auth/device/approve", a.auth(a.handleDeviceAuthApprove))
	mux.HandleFunc("GET /api/v1/releases/latest", a.handleLatestRelease)

	// 工作区
	mux.HandleFunc("GET /api/v1/tenants", a.auth(a.handleListTenants))
	mux.HandleFunc("GET /api/v1/tenants/{tid}", a.tenant(a.handleGetTenant))
	mux.HandleFunc("PATCH /api/v1/tenants/{tid}", a.tenant(a.handleUpdateTenant))

	// 设备
	mux.HandleFunc("GET /api/v1/tenants/{tid}/devices", a.tenant(a.handleListDevices))
	mux.HandleFunc("GET /api/v1/tenants/{tid}/devices/{id}", a.tenant(a.handleGetDevice))
	mux.HandleFunc("PATCH /api/v1/tenants/{tid}/devices/{id}", a.tenant(a.handleUpdateDevice))
	mux.HandleFunc("DELETE /api/v1/tenants/{tid}/devices/{id}", a.tenant(a.handleDeleteDevice))
	mux.HandleFunc("POST /api/v1/tenants/{tid}/devices/{id}/approve", a.tenant(a.handleApproveDevice(true)))
	mux.HandleFunc("POST /api/v1/tenants/{tid}/devices/{id}/reject", a.tenant(a.handleApproveDevice(false)))

	// 接入密钥
	mux.HandleFunc("GET /api/v1/tenants/{tid}/device-enrollment-keys", a.tenant(a.handleListKeys))
	mux.HandleFunc("POST /api/v1/tenants/{tid}/device-enrollment-keys", a.tenant(a.handleCreateKey))
	mux.HandleFunc("DELETE /api/v1/tenants/{tid}/device-enrollment-keys/{id}", a.tenant(a.handleRevokeKey))
	mux.HandleFunc("GET /api/v1/tenants/{tid}/device-enrollment-keys/{id}/secret", a.tenant(a.handleDeviceEnrollmentKeySecret))
	mux.HandleFunc("GET /api/v1/tenants/{tid}/machines/{machine_id}", a.tenant(a.handleMachineStatus))
	mux.HandleFunc("GET /api/v1/tenants/{tid}/billing/regions", a.tenant(a.handleRegionAvailability))

	// 网络
	mux.HandleFunc("GET /api/v1/tenants/{tid}/networks", a.tenant(a.handleListNetworks))
	mux.HandleFunc("POST /api/v1/tenants/{tid}/networks", a.tenant(a.handleCreateNetwork))
	mux.HandleFunc("GET /api/v1/tenants/{tid}/networks/{id}", a.tenant(a.handleGetNetwork))
	mux.HandleFunc("PATCH /api/v1/tenants/{tid}/networks/{id}", a.tenant(a.handleUpdateNetwork))
	mux.HandleFunc("DELETE /api/v1/tenants/{tid}/networks/{id}", a.tenant(a.handleDeleteNetwork))
	mux.HandleFunc("GET /api/v1/tenants/{tid}/networks/{id}/nodes", a.tenant(a.handleListNodes))
	mux.HandleFunc("GET /api/v1/tenants/{tid}/nodes/{id}/config", a.tenant(a.handleGetNodeConfig))
	mux.HandleFunc("PUT /api/v1/tenants/{tid}/nodes/{id}/config", a.tenant(a.handlePutNodeConfig))
	mux.HandleFunc("PUT /api/v1/tenants/{tid}/nodes/{id}/peer-relay", a.tenant(a.handlePutNodePeerRelay))
	mux.HandleFunc("POST /api/v1/tenants/{tid}/networks/{id}/nodes", a.tenant(a.handleAttachNode))
	mux.HandleFunc("DELETE /api/v1/tenants/{tid}/networks/{id}/nodes/{nid}", a.tenant(a.handleRemoveNode))
	mux.HandleFunc("GET /api/v1/tenants/{tid}/operations/{id}", a.tenant(a.handleGetOperation))
	mux.HandleFunc("POST /api/v1/tenants/{tid}/nodes/{id}/operations/{operation_id}/retry", a.tenant(a.handleRetryNodeOperation))
	mux.HandleFunc("GET /api/v1/tenants/{tid}/networks/{id}/subnet-routes", a.tenant(a.handleListSubnetRoutes))
	mux.HandleFunc("PUT /api/v1/tenants/{tid}/networks/{id}/subnet-routes", a.tenant(a.handlePutSubnetRoutes))
	mux.HandleFunc("GET /api/v1/tenants/{tid}/networks/{id}/config", a.tenant(a.handleGetNetworkConfig))
	mux.HandleFunc("PUT /api/v1/tenants/{tid}/networks/{id}/config", a.tenant(a.handlePutNetworkConfig))
	mux.HandleFunc("POST /api/v1/tenants/{tid}/networks/{id}/config/apply", a.tenant(a.handleApplyNetworkConfig))
	mux.HandleFunc("POST /api/v1/tenants/{tid}/networks/{id}/relay-preflight", a.tenant(a.handleRelayPreflight))
	mux.HandleFunc("GET /api/v1/tenants/{tid}/networks/{id}/access-policy", a.tenant(a.handleGetAccessPolicy))
	mux.HandleFunc("PUT /api/v1/tenants/{tid}/networks/{id}/access-policy/draft", a.tenant(a.handlePutAccessPolicyDraft))
	mux.HandleFunc("POST /api/v1/tenants/{tid}/networks/{id}/access-policy/publish", a.tenant(a.handlePublishAccessPolicy))
	mux.HandleFunc("GET /api/v1/tenants/{tid}/networks/{id}/wireguard", a.tenant(a.handleWireGuardList))
	mux.HandleFunc("POST /api/v1/tenants/{tid}/networks/{id}/wireguard/authorizations", a.tenant(a.handleWireGuardCreate))
	mux.HandleFunc("PATCH /api/v1/tenants/{tid}/networks/{id}/wireguard/authorizations/{authid}", a.tenant(a.handleWireGuardUpdate))
	mux.HandleFunc("DELETE /api/v1/tenants/{tid}/networks/{id}/wireguard/authorizations/{authid}", a.tenant(a.handleWireGuardDelete))
	mux.HandleFunc("POST /api/v1/tenants/{tid}/networks/{id}/wireguard/authorizations/{authid}/config", a.tenant(a.handleWireGuardConfig))

	// 成员
	mux.HandleFunc("GET /api/v1/tenants/{tid}/members", a.tenant(a.handleListMembers))
	mux.HandleFunc("PATCH /api/v1/tenants/{tid}/members/{uid}", a.tenant(a.handleUpdateMember))
	mux.HandleFunc("DELETE /api/v1/tenants/{tid}/members/{uid}", a.tenant(a.handleRemoveMember))

	// 审计与监控
	mux.HandleFunc("GET /api/v1/tenants/{tid}/audit-logs", a.tenant(a.handleAudit))
	mux.HandleFunc("GET /api/v1/tenants/{tid}/observability/overview", a.tenant(a.handleObservability))
	mux.HandleFunc("GET /api/v1/tenants/{tid}/observability/pair-traffic", a.tenant(a.handlePairTraffic))

	// 服务穿透（对齐官方 service-tunnels）
	mux.HandleFunc("GET /api/v1/tenants/{tid}/service-tunnels", a.tenant(a.handleListServiceTunnels))
	mux.HandleFunc("GET /api/v1/tenants/{tid}/service-tunnels/ssh-key", a.tenant(a.handleGetServiceTunnelSSHKey))
	mux.HandleFunc("POST /api/v1/tenants/{tid}/service-tunnels/ssh-key", a.tenant(a.handleCreateServiceTunnelSSHKey))
	mux.HandleFunc("DELETE /api/v1/tenants/{tid}/service-tunnels/ssh-key", a.tenant(a.handleDeleteServiceTunnelSSHKey))
	mux.HandleFunc("GET /api/v1/tenants/{tid}/service-tunnels/{id}", a.tenant(a.handleGetServiceTunnel))
	mux.HandleFunc("PATCH /api/v1/tenants/{tid}/service-tunnels/{id}", a.tenant(a.handleUpdateServiceTunnel))
	mux.HandleFunc("DELETE /api/v1/tenants/{tid}/service-tunnels/{id}", a.tenant(a.handleDeleteServiceTunnel))
	mux.HandleFunc("POST /api/v1/tenants/{tid}/service-tunnels/{id}/probe", a.tenant(a.handleProbeServiceTunnel))
	mux.HandleFunc("GET /api/v1/tenants/{tid}/service-tunnels/{id}/open/", a.handleServiceTunnelOpen)
	mux.HandleFunc("GET /api/v1/tenants/{tid}/service-tunnels/{id}/terminal", a.tenant(a.handleServiceTunnelTerminal))
	mux.HandleFunc("POST /api/v1/tenants/{tid}/networks/{id}/service-tunnels", a.tenant(a.handleCreateServiceTunnel))
	mux.HandleFunc("GET /api/v1/tenants/{tid}/networks/{id}/service-tunnels", a.tenant(a.handleListNetworkServiceTunnels))

	// 问题反馈（对齐官方 support-tickets）
	mux.HandleFunc("GET /api/v1/tenants/{tid}/support-tickets", a.tenant(a.handleListSupportTickets))
	mux.HandleFunc("POST /api/v1/tenants/{tid}/support-tickets", a.tenant(a.handleCreateSupportTicket))
	mux.HandleFunc("GET /api/v1/tenants/{tid}/support-tickets/{id}", a.tenant(a.handleGetSupportTicket))
	mux.HandleFunc("POST /api/v1/tenants/{tid}/support-tickets/{id}/messages", a.tenant(a.handleReplySupportTicket))
	mux.HandleFunc("PATCH /api/v1/tenants/{tid}/support-tickets/{id}", a.tenant(a.handleUpdateSupportTicket))

	// 计费（私有化部署：仅展示用量，不产生账单）
	mux.HandleFunc("GET /api/v1/tenants/{tid}/billing/overview", a.tenant(a.handleBillingOverview))
	mux.HandleFunc("GET /api/v1/tenants/{tid}/billing/transactions", a.tenant(a.handleBillingTransactions))

	// 中继登记与配置生成（自建中继）
	mux.HandleFunc("GET /api/v1/relays", a.auth(a.handleListRelays))
	mux.HandleFunc("POST /api/v1/relays", a.auth(a.handleCreateRelay))
	mux.HandleFunc("DELETE /api/v1/relays/{id}", a.auth(a.handleDeleteRelay))
	mux.HandleFunc("GET /api/v1/relays/{id}/config", a.auth(a.handleRelayConfig))

	// 中继节点（对齐官方 admin/infra/relay-nodes）
	mux.HandleFunc("GET /api/v1/infra/relay-nodes", a.auth(a.handleListRelayNodes))
	mux.HandleFunc("POST /api/v1/infra/relay-nodes", a.auth(a.handleCreateRelayNode))
	mux.HandleFunc("PUT /api/v1/infra/relay-nodes/{id}", a.auth(a.handleUpdateRelayNode))
	mux.HandleFunc("DELETE /api/v1/infra/relay-nodes/{id}", a.auth(a.handleDeleteRelayNode))
	mux.HandleFunc("GET /api/v1/infra/relay-nodes/{id}/enrollment", a.auth(a.handleRelayNodeEnrollment))
	mux.HandleFunc("POST /api/v1/infra/relay-nodes/probe", a.auth(a.handleProbeRelayNodes))
	mux.HandleFunc("GET /api/v1/infra/relay-nodes/{id}/install.sh", a.handleRelayInstallScript)

	// 终端状态与节点运行时（依赖配置服务器 internal API）
	mux.HandleFunc("GET /api/v1/tenants/{tid}/runtime/sessions", a.tenant(a.handleRuntimeSession))
	mux.HandleFunc("GET /api/v1/tenants/{tid}/nodes/{id}/runtime/{view}", a.tenant(a.handleNodeRuntime))
	mux.HandleFunc("GET /api/v1/tenants/{tid}/nodes/{id}/traffic-history", a.tenant(a.handleNodeTrafficHistory))
	mux.HandleFunc("GET /api/v1/tenants/{tid}/devices/{id}/traffic-history", a.tenant(a.handleDeviceTrafficHistory))
	mux.HandleFunc("POST /api/v1/tenants/{tid}/devices/{id}/kick", a.tenant(a.handleKickSession))

	mux.HandleFunc("GET /api/v1/healthz", func(w http.ResponseWriter, r *http.Request) {
		writeJSON(w, 200, map[string]any{"ok": true, "version": a.Cfg.Version})
	})
	return withCORS(mux)
}

// ---------- 中间件 ----------

type ctxKey string

const (
	ctxUser   ctxKey = "user"
	ctxTenant ctxKey = "tenant"
	ctxMember ctxKey = "member"
)

func tokenFrom(r *http.Request) string {
	if c, err := r.Cookie("easytier_console_session"); err == nil && c.Value != "" {
		return c.Value
	}
	if h := r.Header.Get("Authorization"); strings.HasPrefix(h, "Bearer ") {
		return strings.TrimPrefix(h, "Bearer ")
	}
	return ""
}

func (a *API) currentUser(r *http.Request) (*store.User, string) {
	tok := tokenFrom(r)
	if tok == "" {
		return nil, ""
	}
	uid, tid, ok := a.Store.GetSession(tok)
	if !ok {
		return nil, ""
	}
	u, _ := a.Store.GetUserByID(uid)
	return u, tid
}

func (a *API) auth(next http.HandlerFunc) http.HandlerFunc {
	return func(w http.ResponseWriter, r *http.Request) {
		u, tid := a.currentUser(r)
		if u == nil {
			writeJSON(w, 401, map[string]any{"error": "unauthorized"})
			return
		}
		r = r.WithContext(withVal(r.Context(), ctxUser, u))
		if tid != "" {
			r = r.WithContext(withVal(r.Context(), ctxTenant, tid))
		}
		next(w, r)
	}
}

// tenant 在 auth 基础上解析 URL 中的 {tid} 并校验成员身份。
func (a *API) tenant(next http.HandlerFunc) http.HandlerFunc {
	return a.auth(func(w http.ResponseWriter, r *http.Request) {
		u := userFrom(r)
		tid := r.PathValue("tid")
		m, err := a.Store.GetMember(tid, u.ID)
		if err != nil || m == nil {
			writeJSON(w, 403, map[string]any{"error": "not a member of this workspace"})
			return
		}
		r = r.WithContext(withVal(r.Context(), ctxTenant, tid))
		r = r.WithContext(withVal(r.Context(), ctxMember, m))
		next(w, r)
	})
}

func withCORS(next http.Handler) http.Handler {
	return http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		origin := r.Header.Get("Origin")
		if origin != "" {
			w.Header().Set("Access-Control-Allow-Origin", origin)
			w.Header().Set("Access-Control-Allow-Credentials", "true")
			w.Header().Set("Access-Control-Allow-Headers", "Content-Type,Authorization")
			w.Header().Set("Access-Control-Allow-Methods", "GET,POST,PUT,PATCH,DELETE,OPTIONS")
		}
		if r.Method == http.MethodOptions {
			w.WriteHeader(204)
			return
		}
		next.ServeHTTP(w, r)
	})
}

func clientIP(r *http.Request) string {
	if xff := r.Header.Get("X-Forwarded-For"); xff != "" {
		return strings.TrimSpace(strings.Split(xff, ",")[0])
	}
	host, _, err := net.SplitHostPort(r.RemoteAddr)
	if err != nil {
		return r.RemoteAddr
	}
	return host
}

// ---------- 认证 ----------

func (a *API) handleLogin(w http.ResponseWriter, r *http.Request) {
	var req struct {
		Email    string `json:"email"`
		Password string `json:"password"`
	}
	if err := json.NewDecoder(r.Body).Decode(&req); err != nil {
		writeJSON(w, 400, map[string]any{"error": "bad request"})
		return
	}
	u, err := a.Store.GetUserByEmail(strings.TrimSpace(req.Email))
	if err != nil || u == nil || u.PasswordHash == "" || !hashutil.Check(u.PasswordHash, req.Password) {
		writeJSON(w, 401, map[string]any{"error": "invalid email or password"})
		return
	}
	tenants, _ := a.Store.ListUserTenants(u.ID)
	active := ""
	if len(tenants) > 0 {
		active = tenants[0].ID
	}
	tok, err := a.Store.CreateSession(u.ID, active, 7*24*time.Hour)
	if err != nil {
		writeJSON(w, 500, map[string]any{"error": err.Error()})
		return
	}
	http.SetCookie(w, &http.Cookie{
		Name: "easytier_console_session", Value: tok, Path: "/",
		HttpOnly: true, SameSite: http.SameSiteLaxMode, MaxAge: 7 * 24 * 3600,
	})
	a.Store.AddAudit(active, u.ID, "user", "auth.login", "user", u.ID, map[string]any{}, clientIP(r))
	writeJSON(w, 200, a.mePayload(u, active))
}

func (a *API) handleLogout(w http.ResponseWriter, r *http.Request) {
	if tok := tokenFrom(r); tok != "" {
		_ = a.Store.DeleteSession(tok)
	}
	http.SetCookie(w, &http.Cookie{Name: "easytier_console_session", Value: "", Path: "/", MaxAge: -1})
	writeJSON(w, 200, map[string]any{"ok": true})
}

func (a *API) handleMe(w http.ResponseWriter, r *http.Request) {
	u := userFrom(r)
	tid, _ := r.Context().Value(valueKey{ctxTenant}).(string)
	if tid == "" {
		tenants, _ := a.Store.ListUserTenants(u.ID)
		if len(tenants) > 0 {
			tid = tenants[0].ID
		}
	}
	writeJSON(w, 200, a.mePayload(u, tid))
}

type tenantSummary struct {
	ID                string   `json:"id"`
	Name              string   `json:"name"`
	Slug              string   `json:"slug"`
	Role              string   `json:"role"`
	Capabilities      []string `json:"capabilities"`
	IsCustomized      bool     `json:"is_customized"`
	Plan              string   `json:"plan"`
	Features          []string `json:"features"`
	State             string   `json:"state"`
	PersonalWorkspace bool     `json:"personal_workspace"`
}

func (a *API) mePayload(u *store.User, activeTenant string) map[string]any {
	tenants, _ := a.Store.ListUserTenants(u.ID)
	var summaries []tenantSummary
	for _, t := range tenants {
		m, _ := a.Store.GetMember(t.ID, u.ID)
		role, caps := "member", []string{}
		if m != nil {
			role, caps = m.Role, m.Capabilities
		}
		summaries = append(summaries, tenantSummary{
			ID: t.ID, Name: t.Name, Slug: t.Slug, Role: role, Capabilities: caps,
			Plan: t.Plan, Features: t.Features, State: "active", PersonalWorkspace: t.PersonalWorkspace,
		})
	}
	if summaries == nil {
		summaries = []tenantSummary{}
	}
	user := map[string]any{
		"id": u.ID, "email": u.Email, "display_name": u.DisplayName, "avatar_url": nil,
		"locale": u.Locale, "is_platform_admin": u.IsPlatformAdmin,
		"account_type": u.AccountType, "login_name": "", "subaccount_state": "",
		"managed_workspace_id": nil,
	}
	return map[string]any{
		"user": user, "tenants": summaries,
		"active_tenant_id":    activeTenant,
		"pending_invitations": []any{}, "declined_invitations": []any{},
		"notifications":                        map[string]any{"unread_count": 0, "availability": "available"},
		"service_tunnel_public_access_enabled": false,
		"service_tunnel_public_access_state":   "disabled",
		"wireguard_client_self_service_state":  "disabled",
	}
}

func (a *API) handleChangePassword(w http.ResponseWriter, r *http.Request) {
	u := userFrom(r)
	var req struct {
		OldPassword string `json:"old_password"`
		NewPassword string `json:"new_password"`
	}
	if err := json.NewDecoder(r.Body).Decode(&req); err != nil || len(req.NewPassword) < 8 {
		writeJSON(w, 400, map[string]any{"error": "password too short (>=8)"})
		return
	}
	if u.PasswordHash != "" && !hashutil.Check(u.PasswordHash, req.OldPassword) {
		writeJSON(w, 400, map[string]any{"error": "old password mismatch"})
		return
	}
	if err := a.Store.SetPasswordHash(u.ID, hashutil.Hash(req.NewPassword)); err != nil {
		writeJSON(w, 500, map[string]any{"error": err.Error()})
		return
	}
	writeJSON(w, 200, map[string]any{"ok": true})
}

// ---------- 工作区 ----------

func (a *API) handleListTenants(w http.ResponseWriter, r *http.Request) {
	u := userFrom(r)
	tenants, err := a.Store.ListUserTenants(u.ID)
	if err != nil {
		writeJSON(w, 500, map[string]any{"error": err.Error()})
		return
	}
	if tenants == nil {
		tenants = []store.Tenant{}
	}
	writeJSON(w, 200, tenants)
}

func (a *API) handleGetTenant(w http.ResponseWriter, r *http.Request) {
	t := a.tenantFrom(r)
	writeJSON(w, 200, t)
}

func (a *API) handleUpdateTenant(w http.ResponseWriter, r *http.Request) {
	t := a.tenantFrom(r)
	var req struct {
		Name        *string `json:"name"`
		JoinPolicy  *string `json:"join_policy"`
		DefaultRole *string `json:"default_member_role"`
	}
	if err := json.NewDecoder(r.Body).Decode(&req); err != nil {
		writeJSON(w, 400, map[string]any{"error": "bad request"})
		return
	}
	name, jp, dr := t.Name, t.JoinPolicy, t.DefaultMemberRole
	if req.Name != nil && *req.Name != "" {
		name = *req.Name
	}
	if req.JoinPolicy != nil {
		jp = *req.JoinPolicy
	}
	if req.DefaultRole != nil {
		dr = *req.DefaultRole
	}
	if err := a.Store.UpdateTenant(t.ID, name, jp, dr); err != nil {
		writeJSON(w, 500, map[string]any{"error": err.Error()})
		return
	}
	a.audit(r, "tenant.update", "tenant", t.ID, map[string]any{"name": name})
	nt, _ := a.Store.GetTenant(t.ID)
	writeJSON(w, 200, nt)
}

// ---------- 通用工具 ----------

func writeJSON(w http.ResponseWriter, code int, v any) {
	w.Header().Set("Content-Type", "application/json; charset=utf-8")
	w.WriteHeader(code)
	_ = json.NewEncoder(w).Encode(v)
}

// decodeJSON 解析请求体，允许空对象；错误时返回 error 以便调用方回 400。
func decodeJSON(r *http.Request, v any) error {
	if r.Body == nil {
		return nil
	}
	err := json.NewDecoder(r.Body).Decode(v)
	if err != nil && err.Error() == "EOF" {
		return nil
	}
	return err
}

func (a *API) audit(r *http.Request, action, resType, resID string, details map[string]any) {
	u := userFrom(r)
	tid, _ := r.Context().Value(valueKey{ctxTenant}).(string)
	actor := ""
	if u != nil {
		actor = u.ID
	}
	a.Store.AddAudit(tid, actor, "user", action, resType, resID, details, clientIP(r))
}

func queryInt(r *http.Request, key string, def int) int {
	if v := r.URL.Query().Get(key); v != "" {
		if n, err := strconv.Atoi(v); err == nil {
			return n
		}
	}
	return def
}

// toMap 将结构体按 JSON tag 转为 map，便于附加展示字段。
func toMap(v any) map[string]any {
	b, _ := json.Marshal(v)
	m := map[string]any{}
	_ = json.Unmarshal(b, &m)
	return m
}
