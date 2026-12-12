package api

import (
	"encoding/json"
	"fmt"
	"net/http"
	"net/url"
	"strings"
	"time"

	"github.com/easytier/private-console/server/internal/store"
)

// 设备码登录（RFC 8628）：easytier-pro-installer 用它在浏览器完成授权后拿到 Bearer 令牌。
// 与官方 /api/v1/auth/device、/api/v1/auth/device/token 对齐。

func (a *API) handleDeviceAuthInit(w http.ResponseWriter, r *http.Request) {
	_ = r.ParseForm()
	const ttl = 10 * time.Minute
	c, err := a.Store.CreateDeviceAuthCode(ttl, 5)
	if err != nil {
		writeJSON(w, 500, map[string]any{"error": err.Error()})
		return
	}
	verify := strings.TrimRight(a.Cfg.PublicURL, "/") + "/console/#/device"
	verifyComplete := fmt.Sprintf("%s?user_code=%s", verify, url.QueryEscape(c.UserCode))
	writeJSON(w, 200, map[string]any{
		"device_code":               c.DeviceCode,
		"user_code":                 c.UserCode,
		"verification_uri":          verify,
		"verification_uri_complete": verifyComplete,
		"expires_in":                int(ttl.Seconds()),
		"interval":                  c.Interval,
	})
}

func (a *API) handleDeviceAuthToken(w http.ResponseWriter, r *http.Request) {
	_ = r.ParseForm()
	deviceCode := r.FormValue("device_code")
	if deviceCode == "" {
		writeJSON(w, 400, map[string]any{"error": "invalid_request", "error_description": "device_code required"})
		return
	}
	c, err := a.Store.GetDeviceAuthCode(deviceCode)
	if err != nil {
		writeJSON(w, 400, map[string]any{"error": "invalid_grant", "error_description": "unknown device code"})
		return
	}
	switch c.Status {
	case "pending":
		writeJSON(w, 400, map[string]any{"error": "authorization_pending"})
		return
	case "expired":
		writeJSON(w, 400, map[string]any{"error": "expired_token"})
		return
	case "denied":
		writeJSON(w, 400, map[string]any{"error": "access_denied"})
		return
	case "consumed":
		writeJSON(w, 400, map[string]any{"error": "invalid_grant", "error_description": "code already used"})
		return
	}
	if c.UserID == "" {
		writeJSON(w, 400, map[string]any{"error": "authorization_pending"})
		return
	}
	tok, err := a.Store.CreateOAuthToken(c.UserID, c.TenantID, 30*24*time.Hour)
	if err != nil {
		writeJSON(w, 500, map[string]any{"error": "server_error", "error_description": err.Error()})
		return
	}
	_ = a.Store.ConsumeDeviceAuthCode(deviceCode)
	a.Store.AddAudit(c.TenantID, c.UserID, "user", "auth.device_login", "user", c.UserID, map[string]any{}, clientIP(r))
	writeJSON(w, 200, map[string]any{
		"access_token": tok,
		"token_type":   "Bearer",
		"expires_in":   30 * 24 * 3600,
	})
}

// handleDeviceAuthInfo 供前端展示验证码对应状态（已登录用户可查）。
func (a *API) handleDeviceAuthInfo(w http.ResponseWriter, r *http.Request) {
	userCode := r.URL.Query().Get("user_code")
	if userCode == "" {
		writeJSON(w, 400, map[string]any{"error": "user_code required"})
		return
	}
	c, err := a.Store.GetDeviceAuthCodeByUserCode(userCode)
	if err != nil {
		writeJSON(w, 404, map[string]any{"error": "code not found"})
		return
	}
	writeJSON(w, 200, map[string]any{
		"user_code":  c.UserCode,
		"status":     c.Status,
		"expires_at": c.ExpiresAt,
		"client":     clientLabel(r),
	})
}

// handleDeviceAuthApprove 由已登录用户在浏览器确认授权。
func (a *API) handleDeviceAuthApprove(w http.ResponseWriter, r *http.Request) {
	var req struct {
		UserCode string `json:"user_code"`
		Approve  *bool  `json:"approve"`
		TenantID string `json:"tenant_id"`
	}
	if err := json.NewDecoder(r.Body).Decode(&req); err != nil || req.UserCode == "" {
		writeJSON(w, 400, map[string]any{"error": "user_code required"})
		return
	}
	u := userFrom(r)
	approve := req.Approve == nil || *req.Approve
	if !approve {
		c, err := a.Store.GetDeviceAuthCodeByUserCode(req.UserCode)
		if err != nil {
			writeJSON(w, 404, map[string]any{"error": "code not found"})
			return
		}
		_ = a.Store.ConsumeDeviceAuthCode(c.DeviceCode)
		writeJSON(w, 200, map[string]any{"status": "denied"})
		return
	}
	tid := strings.TrimSpace(req.TenantID)
	if tid == "" {
		tenants, _ := a.Store.ListUserTenants(u.ID)
		if len(tenants) == 0 {
			writeJSON(w, 400, map[string]any{"error": "user has no workspace"})
			return
		}
		tid = tenants[0].ID
	}
	if m, _ := a.Store.GetMember(tid, u.ID); m == nil {
		writeJSON(w, 403, map[string]any{"error": "not a member of this workspace"})
		return
	}
	c, err := a.Store.ApproveDeviceAuthCode(req.UserCode, u.ID, tid)
	if err != nil {
		writeJSON(w, 400, map[string]any{"error": "code expired or not found"})
		return
	}
	writeJSON(w, 200, map[string]any{"status": "approved", "user_code": c.UserCode, "tenant_id": tid})
}

func clientLabel(r *http.Request) string {
	ua := r.Header.Get("User-Agent")
	if ua == "" {
		return "easytier-pro-installer"
	}
	return ua
}

// ---------- 安装器辅助接口 ----------

// handleDeviceEnrollmentKeySecret 返回某密钥可用于部署的 bootstrap token（即 key_code）。
func (a *API) handleDeviceEnrollmentKeySecret(w http.ResponseWriter, r *http.Request) {
	k, err := a.Store.GetEnrollmentKey(r.PathValue("id"))
	if err != nil || k == nil || k.TenantID != r.PathValue("tid") || k.Revoked {
		writeJSON(w, 404, map[string]any{"code": "device_enrollment_key_secret_unavailable", "error": "key secret unavailable"})
		return
	}
	writeJSON(w, 200, map[string]any{"bootstrap_token": k.KeyCode, "key_code": k.KeyCode})
}

// handleMachineStatus 返回安装器轮询所需的设备与已加入网络信息。
func (a *API) handleMachineStatus(w http.ResponseWriter, r *http.Request) {
	tid, machineID := r.PathValue("tid"), r.PathValue("machine_id")
	d, err := a.Store.GetDeviceByMachine(tid, machineID)
	if err != nil || d == nil {
		writeJSON(w, 404, map[string]any{"code": "device_not_found", "error": "device not found"})
		return
	}
	type netSummary struct {
		ID       string  `json:"id"`
		Name     string  `json:"name"`
		IPv4CIDR string  `json:"ipv4_cidr"`
		NodeIPv4 *string `json:"node_ipv4"`
	}
	out := []netSummary{}
	devices := []store.Device{*d}
	for _, dev := range devices {
		networks, _ := a.Store.ListNetworks(tid)
		for _, n := range networks {
			nodes, _ := a.Store.ListNodes(n.ID)
			for _, nd := range nodes {
				if nd.MachineID != dev.MachineID {
					continue
				}
				ip := nd.IPv4Addr
				out = append(out, netSummary{ID: n.ID, Name: n.Name, IPv4CIDR: n.IPv4CIDR, NodeIPv4: &ip})
			}
		}
	}
	writeJSON(w, 200, map[string]any{
		"device": map[string]any{
			"id": d.ID, "hostname": d.Hostname,
			"approval_state": d.ApprovalState, "connectivity_state": d.ConnectivityState,
		},
		"networks": out,
	})
}

// handleLatestRelease 返回客户端下载版本与配置服务器地址。
func (a *API) handleLatestRelease(w http.ResponseWriter, r *http.Request) {
	version := a.Cfg.ClientVersion
	if version == "" {
		version = "2.6.4"
	}
	writeJSON(w, 200, map[string]any{
		"stable":                 map[string]any{"version": version},
		"testing":                map[string]any{"version": version},
		"web_config_server_url":  a.Cfg.ConfigServerURL,
	})
}

// handleRegionAvailability 返回可选地域；私有化部署以中继所在区域代表。
func (a *API) handleRegionAvailability(w http.ResponseWriter, r *http.Request) {
	regions := []map[string]any{}
	if len(a.Cfg.DefaultRelayURLs) > 0 {
		regions = append(regions, map[string]any{
			"code": "default", "display_name": "默认中继", "available": true,
		})
	}
	writeJSON(w, 200, regions)
}
