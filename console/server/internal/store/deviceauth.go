package store

import (
	"database/sql"
	"strings"
	"time"
)

// DeviceAuthCode 对应 RFC 8628 设备授权码。
type DeviceAuthCode struct {
	DeviceCode string
	UserCode   string
	UserID     string
	TenantID   string
	Status     string // pending / approved / denied / consumed
	Interval   int
	ExpiresAt  string
	CreatedAt  string
	ApprovedAt string
}

// userCodeAlphabet 去掉易混淆字符（0/O、1/I/L），与官方验证码体验一致。
const userCodeAlphabet = "BCDFGHJKMNPQRSTVWXZ23456789"

func genUserCode() string {
	tok := RandomToken(8)
	var b strings.Builder
	for i := 0; i < 8 && i < len(tok); i++ {
		b.WriteByte(userCodeAlphabet[int(tok[i])%len(userCodeAlphabet)])
	}
	s := b.String()
	if len(s) < 8 {
		return s + strings.Repeat("X", 8-len(s))
	}
	return s[:4] + "-" + s[4:8]
}

func (s *Store) CreateDeviceAuthCode(ttl time.Duration, interval int) (*DeviceAuthCode, error) {
	dc := "dc_" + RandomToken(24)
	uc := genUserCode()
	t := now()
	exp := time.Now().UTC().Add(ttl).Format(time.RFC3339Nano)
	_, err := s.DB.Exec(`INSERT INTO device_auth_codes(device_code,user_code,status,interval,expires_at,created_at)
		VALUES(?,?,?,?,?,?)`, dc, uc, "pending", interval, exp, t)
	if err != nil {
		return nil, err
	}
	return &DeviceAuthCode{
		DeviceCode: dc, UserCode: uc, Status: "pending",
		Interval: interval, ExpiresAt: exp, CreatedAt: t,
	}, nil
}

func (s *Store) GetDeviceAuthCode(deviceCode string) (*DeviceAuthCode, error) {
	row := s.DB.QueryRow(`SELECT device_code,user_code,COALESCE(user_id,''),COALESCE(tenant_id,''),
		status,interval,expires_at,created_at,COALESCE(approved_at,'')
		FROM device_auth_codes WHERE device_code=?`, deviceCode)
	return scanDeviceAuth(row)
}

func (s *Store) GetDeviceAuthCodeByUserCode(userCode string) (*DeviceAuthCode, error) {
	row := s.DB.QueryRow(`SELECT device_code,user_code,COALESCE(user_id,''),COALESCE(tenant_id,''),
		status,interval,expires_at,created_at,COALESCE(approved_at,'')
		FROM device_auth_codes WHERE upper(user_code)=upper(?)`, strings.TrimSpace(userCode))
	return scanDeviceAuth(row)
}

func scanDeviceAuth(row *sql.Row) (*DeviceAuthCode, error) {
	c := &DeviceAuthCode{}
	err := row.Scan(&c.DeviceCode, &c.UserCode, &c.UserID, &c.TenantID,
		&c.Status, &c.Interval, &c.ExpiresAt, &c.CreatedAt, &c.ApprovedAt)
	if err != nil {
		return nil, err
	}
	if e, perr := time.Parse(time.RFC3339Nano, c.ExpiresAt); perr == nil && time.Now().UTC().After(e) && c.Status == "pending" {
		c.Status = "expired"
	}
	return c, nil
}

// ApproveDeviceAuthCode 由浏览器端登录用户批准设备码。
func (s *Store) ApproveDeviceAuthCode(userCode, userID, tenantID string) (*DeviceAuthCode, error) {
	c, err := s.GetDeviceAuthCodeByUserCode(userCode)
	if err != nil {
		return nil, err
	}
	if c.Status == "expired" {
		return c, sql.ErrNoRows
	}
	_, err = s.DB.Exec(`UPDATE device_auth_codes SET user_id=?,tenant_id=?,status='approved',approved_at=?
		WHERE device_code=?`, userID, tenantID, now(), c.DeviceCode)
	if err != nil {
		return nil, err
	}
	c.UserID, c.TenantID, c.Status = userID, tenantID, "approved"
	return c, nil
}

func (s *Store) ConsumeDeviceAuthCode(deviceCode string) error {
	_, err := s.DB.Exec(`UPDATE device_auth_codes SET status='consumed' WHERE device_code=?`, deviceCode)
	return err
}

// CreateOAuthToken 为 CLI 签发长期 Bearer 令牌（与浏览器会话同表鉴权）。
func (s *Store) CreateOAuthToken(userID, tenantID string, ttl time.Duration) (string, error) {
	tok := "etp_cli_" + RandomToken(24)
	t := now()
	exp := time.Now().UTC().Add(ttl).Format(time.RFC3339Nano)
	_, err := s.DB.Exec(`INSERT INTO oauth_tokens(token,user_id,tenant_id,expires_at,created_at)
		VALUES(?,?,?,?,?)`, tok, userID, tenantID, exp, t)
	if err != nil {
		return "", err
	}
	// 同步写入 sessions，使现有 Bearer 鉴权直接可用。
	_, err = s.DB.Exec(`INSERT INTO sessions(token,user_id,active_tenant_id,expires_at,created_at)
		VALUES(?,?,?,?,?)`, tok, userID, tenantID, exp, t)
	return tok, err
}
