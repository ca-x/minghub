package store

import (
	"crypto/rand"
	"database/sql"
	_ "embed"
	"encoding/hex"
	"encoding/json"
	"fmt"
	"strings"
	"time"

	_ "modernc.org/sqlite"
)

//go:embed schema.sql
var schemaSQL string

type Store struct {
	DB *sql.DB
}

func Open(path string) (*Store, error) {
	dsn := path + "?_pragma=busy_timeout(5000)&_pragma=foreign_keys(1)"
	db, err := sql.Open("sqlite", dsn)
	if err != nil {
		return nil, err
	}
	db.SetMaxOpenConns(8)
	if _, err := db.Exec(schemaSQL); err != nil {
		return nil, fmt.Errorf("apply schema: %w", err)
	}
	if err := migrate(db); err != nil {
		return nil, fmt.Errorf("migrate: %w", err)
	}
	return &Store{DB: db}, nil
}

// migrate 为既有数据库补充新增列（CREATE TABLE IF NOT EXISTS 不会加列）。
func migrate(db *sql.DB) error {
	alters := []struct{ table, column, ddl string }{
		{"networks", "no_tun", `ALTER TABLE networks ADD COLUMN no_tun INTEGER NOT NULL DEFAULT 0`},
		{"networks", "enable_exit_node", `ALTER TABLE networks ADD COLUMN enable_exit_node INTEGER NOT NULL DEFAULT 0`},
		{"network_configs", "relay_protocol", `ALTER TABLE network_configs ADD COLUMN relay_protocol TEXT NOT NULL DEFAULT 'udp'`},
		{"traffic_samples", "relay_bytes", `ALTER TABLE traffic_samples ADD COLUMN relay_bytes INTEGER NOT NULL DEFAULT 0`},
		{"traffic_cursors", "relay_total", `ALTER TABLE traffic_cursors ADD COLUMN relay_total INTEGER NOT NULL DEFAULT 0`},
	}
	for _, a := range alters {
		rows, err := db.Query(`SELECT name FROM pragma_table_info(?)`, a.table)
		if err != nil {
			return err
		}
		exists := false
		for rows.Next() {
			var n string
			if err := rows.Scan(&n); err != nil {
				rows.Close()
				return err
			}
			if n == a.column {
				exists = true
			}
		}
		rows.Close()
		if !exists {
			if _, err := db.Exec(a.ddl); err != nil {
				return err
			}
		}
	}
	// 私有化部署不区分套餐：放开既有工作区的配额字段（旧库默认值仅 2 个网络 / 20 个节点）。
	if _, err := db.Exec(`UPDATE tenants SET
		plan='personal',
		max_nodes=1000000, max_networks=1000000, max_members=1000000, max_subnet_routes=1000000,
		relay_bandwidth_limit=0, included_relay_traffic_bytes=0`); err != nil {
		return err
	}
	return nil
}

func now() string { return time.Now().UTC().Format(time.RFC3339Nano) }

// NewID 生成 UUIDv4 形式的主键，与官方 console 一致。
func NewID() string {
	b := make([]byte, 16)
	_, _ = rand.Read(b)
	b[6] = (b[6] & 0x0f) | 0x40
	b[8] = (b[8] & 0x3f) | 0x80
	return fmt.Sprintf("%x-%x-%x-%x-%x", b[0:4], b[4:6], b[6:8], b[8:10], b[10:16])
}

func RandomToken(nBytes int) string {
	b := make([]byte, nBytes)
	_, _ = rand.Read(b)
	return hex.EncodeToString(b)
}

func jsonArr(v []string) string {
	if v == nil {
		v = []string{}
	}
	b, _ := json.Marshal(v)
	return string(b)
}

func parseArr(s string) []string {
	out := []string{}
	_ = json.Unmarshal([]byte(s), &out)
	if out == nil {
		out = []string{}
	}
	return out
}

func b2i(b bool) int {
	if b {
		return 1
	}
	return 0
}

// ---------- Users ----------

func (s *Store) CreateUser(email, displayName, passwordHash string) (*User, error) {
	id := NewID()
	t := now()
	_, err := s.DB.Exec(`INSERT INTO users(id,email,display_name,password_hash,created_at,updated_at)
		VALUES(?,?,?,?,?,?)`, id, strings.ToLower(email), displayName, passwordHash, t, t)
	if err != nil {
		return nil, err
	}
	return s.GetUserByID(id)
}

const userCols = `id,email,display_name,locale,is_platform_admin,is_subaccount,parent_user_id,state,password_hash`

func scanUser(scan func(...any) error) (*User, error) {
	u := &User{}
	var parent sql.NullString
	var isAdmin, isSub int
	if err := scan(&u.ID, &u.Email, &u.DisplayName, &u.Locale, &isAdmin, &isSub, &parent, &u.State, &u.PasswordHash); err != nil {
		return nil, err
	}
	u.IsPlatformAdmin = isAdmin == 1
	u.IsSubaccount = isSub == 1
	if parent.Valid {
		u.ParentUserID = &parent.String
	}
	if u.IsSubaccount {
		u.AccountType = "subaccount"
	} else {
		u.AccountType = "standard"
	}
	return u, nil
}

func (s *Store) GetUserByID(id string) (*User, error) {
	row := s.DB.QueryRow(`SELECT `+userCols+` FROM users WHERE id=?`, id)
	u, err := scanUser(row.Scan)
	if err == sql.ErrNoRows {
		return nil, nil
	}
	return u, err
}

func (s *Store) GetUserByEmail(email string) (*User, error) {
	row := s.DB.QueryRow(`SELECT `+userCols+` FROM users WHERE email=?`, strings.ToLower(email))
	u, err := scanUser(row.Scan)
	if err == sql.ErrNoRows {
		return nil, nil
	}
	return u, err
}

func (s *Store) SetUserLocale(id, locale string) error {
	_, err := s.DB.Exec(`UPDATE users SET locale=?,updated_at=? WHERE id=?`, locale, now(), id)
	return err
}

func (s *Store) SetUserDisplayName(id, name string) error {
	_, err := s.DB.Exec(`UPDATE users SET display_name=?,updated_at=? WHERE id=?`, name, now(), id)
	return err
}

func (s *Store) CountUsers() (int, error) {
	var n int
	err := s.DB.QueryRow(`SELECT COUNT(*) FROM users`).Scan(&n)
	return n, err
}

// ---------- Sessions ----------

func (s *Store) CreateSession(userID, tenantID string, ttl time.Duration) (string, error) {
	tok := RandomToken(32)
	t := now()
	exp := time.Now().UTC().Add(ttl).Format(time.RFC3339Nano)
	_, err := s.DB.Exec(`INSERT INTO sessions(token,user_id,active_tenant_id,expires_at,created_at)
		VALUES(?,?,?,?,?)`, tok, userID, tenantID, exp, t)
	return tok, err
}

func (s *Store) GetSession(token string) (userID string, tenantID string, ok bool) {
	var uid, tid sql.NullString
	var exp string
	err := s.DB.QueryRow(`SELECT user_id,active_tenant_id,expires_at FROM sessions WHERE token=?`, token).
		Scan(&uid, &tid, &exp)
	if err != nil {
		return "", "", false
	}
	if e, perr := time.Parse(time.RFC3339Nano, exp); perr == nil && time.Now().UTC().After(e) {
		_, _ = s.DB.Exec(`DELETE FROM sessions WHERE token=?`, token)
		return "", "", false
	}
	return uid.String, tid.String, true
}

func (s *Store) SetSessionTenant(token, tenantID string) error {
	_, err := s.DB.Exec(`UPDATE sessions SET active_tenant_id=? WHERE token=?`, tenantID, token)
	return err
}

func (s *Store) DeleteSession(token string) error {
	_, err := s.DB.Exec(`DELETE FROM sessions WHERE token=?`, token)
	return err
}

// ---------- Tenants ----------

const tenantCols = `id,name,slug,plan,created_by_user_id,join_policy,default_member_role,personal_workspace,
	max_nodes,max_networks,max_members,max_subnet_routes,relay_bandwidth_limit,included_relay_traffic_bytes,created_at,updated_at`

func scanTenant(scan func(...any) error) (*Tenant, error) {
	t := &Tenant{}
	var personal int
	err := scan(&t.ID, &t.Name, &t.Slug, &t.Plan, &t.CreatedByUserID, &t.JoinPolicy, &t.DefaultMemberRole,
		&personal, &t.MaxNodes, &t.MaxNetworks, &t.MaxMembers, &t.MaxSubnetRoutes,
		&t.RelayBandwidthLimit, &t.IncludedRelayTraffic, &t.CreatedAt, &t.UpdatedAt)
	if err != nil {
		return nil, err
	}
	t.PersonalWorkspace = personal == 1
	t.Features = []string{}
	return t, nil
}

func (s *Store) CreateTenant(name, slug, ownerID string, personal bool) (*Tenant, error) {
	id := NewID()
	t := now()
	p := 0
	if personal {
		p = 1
	}
	_, err := s.DB.Exec(`INSERT INTO tenants(id,name,slug,plan,created_by_user_id,personal_workspace,created_at,updated_at)
		VALUES(?,?,?,'personal',?,?,?,?)`, id, name, slug, ownerID, p, t, t)
	if err != nil {
		return nil, err
	}
	_, err = s.DB.Exec(`INSERT INTO members(tenant_id,user_id,role,capabilities,created_at) VALUES(?,?,?,?,?)`,
		id, ownerID, "owner", jsonArr(OwnerCapabilities), t)
	if err != nil {
		return nil, err
	}
	return s.GetTenant(id)
}

func (s *Store) GetTenant(id string) (*Tenant, error) {
	row := s.DB.QueryRow(`SELECT `+tenantCols+` FROM tenants WHERE id=?`, id)
	t, err := scanTenant(row.Scan)
	if err == sql.ErrNoRows {
		return nil, nil
	}
	if err != nil {
		return nil, err
	}
	_ = s.DB.QueryRow(`SELECT COUNT(*) FROM networks WHERE tenant_id=?`, id).Scan(&t.NetworkCount)
	_ = s.DB.QueryRow(`SELECT COUNT(*) FROM devices WHERE tenant_id=? AND lifecycle_state='active'`, id).Scan(&t.DeviceCount)
	return t, nil
}

func (s *Store) UpdateTenant(id string, name, joinPolicy, defaultRole string) error {
	_, err := s.DB.Exec(`UPDATE tenants SET name=?,join_policy=?,default_member_role=?,updated_at=? WHERE id=?`,
		name, joinPolicy, defaultRole, now(), id)
	return err
}

// ---------- Members ----------

var OwnerCapabilities = []string{
	"tenant.settings.read", "tenant.settings.write", "tenant.members.read", "tenant.members.write",
	"tenant.invitations.write", "tenant.network.read", "tenant.network.write", "tenant.device.read",
	"tenant.device.read_all", "tenant.device.write", "tenant.device_enrollment_key.read",
	"tenant.device_enrollment_key.write", "tenant.operation.read", "tenant.operation.write",
	"tenant.audit.read", "tenant.billing.read", "tenant.billing.write", "tenant.access_policy.read",
	"tenant.access_policy.write", "tenant.service_tunnel.read", "tenant.service_tunnel.write",
	"tenant.support.read", "tenant.support.write",
}

var MemberCapabilities = []string{
	"tenant.settings.read", "tenant.members.read", "tenant.device.read", "tenant.device.write",
	"tenant.operation.read", "tenant.network.read", "tenant.device_enrollment_key.read",
	"tenant.billing.read", "tenant.device.read_all",
}

func capabilitiesForRole(role string) []string {
	if role == "owner" || role == "admin" {
		return OwnerCapabilities
	}
	return MemberCapabilities
}

func (s *Store) GetMember(tenantID, userID string) (*Member, error) {
	m := &Member{}
	var caps string
	var customized int
	err := s.DB.QueryRow(`SELECT tenant_id,user_id,role,is_customized,capabilities FROM members WHERE tenant_id=? AND user_id=?`,
		tenantID, userID).Scan(&m.TenantID, &m.UserID, &m.Role, &customized, &caps)
	if err == sql.ErrNoRows {
		return nil, nil
	}
	if err != nil {
		return nil, err
	}
	m.IsCustomized = customized == 1
	m.Capabilities = parseArr(caps)
	m.IsOwner = m.Role == "owner"
	return m, nil
}

func (s *Store) ListMembers(tenantID string) ([]Member, error) {
	rows, err := s.DB.Query(`SELECT tenant_id,user_id,role,is_customized,capabilities FROM members WHERE tenant_id=?`, tenantID)
	if err != nil {
		return nil, err
	}
	defer rows.Close()
	var out []Member
	for rows.Next() {
		m := Member{}
		var caps string
		var customized int
		if err := rows.Scan(&m.TenantID, &m.UserID, &m.Role, &customized, &caps); err != nil {
			return nil, err
		}
		m.IsCustomized = customized == 1
		m.Capabilities = parseArr(caps)
		m.IsOwner = m.Role == "owner"
		if u, err := s.GetUserByID(m.UserID); err == nil && u != nil {
			m.User = u
		}
		out = append(out, m)
	}
	return out, rows.Err()
}

func (s *Store) ListUserTenants(userID string) ([]Tenant, error) {
	rows, err := s.DB.Query(`SELECT t.id,t.name,t.slug,t.plan,t.created_by_user_id,t.join_policy,t.default_member_role,
		t.personal_workspace,t.max_nodes,t.max_networks,t.max_members,t.max_subnet_routes,
		t.relay_bandwidth_limit,t.included_relay_traffic_bytes,t.created_at,t.updated_at
		FROM tenants t JOIN members m ON m.tenant_id=t.id WHERE m.user_id=? ORDER BY t.created_at`, userID)
	if err != nil {
		return nil, err
	}
	defer rows.Close()
	var out []Tenant
	for rows.Next() {
		t, err := scanTenant(rows.Scan)
		if err != nil {
			return nil, err
		}
		_ = s.DB.QueryRow(`SELECT COUNT(*) FROM networks WHERE tenant_id=?`, t.ID).Scan(&t.NetworkCount)
		_ = s.DB.QueryRow(`SELECT COUNT(*) FROM devices WHERE tenant_id=? AND lifecycle_state='active'`, t.ID).Scan(&t.DeviceCount)
		out = append(out, *t)
	}
	return out, rows.Err()
}

func (s *Store) AddMember(tenantID, userID, role string) (*Member, error) {
	_, err := s.DB.Exec(`INSERT OR REPLACE INTO members(tenant_id,user_id,role,capabilities,created_at) VALUES(?,?,?,?,?)`,
		tenantID, userID, role, jsonArr(capabilitiesForRole(role)), now())
	if err != nil {
		return nil, err
	}
	return s.GetMember(tenantID, userID)
}

func (s *Store) RemoveMember(tenantID, userID string) error {
	_, err := s.DB.Exec(`DELETE FROM members WHERE tenant_id=? AND user_id=?`, tenantID, userID)
	return err
}

func (s *Store) SetMemberRole(tenantID, userID, role string) error {
	_, err := s.DB.Exec(`UPDATE members SET role=?,capabilities=? WHERE tenant_id=? AND user_id=?`,
		role, jsonArr(capabilitiesForRole(role)), tenantID, userID)
	return err
}

func (s *Store) CountMembers(tenantID string) (int, error) {
	var n int
	err := s.DB.QueryRow(`SELECT COUNT(*) FROM members WHERE tenant_id=?`, tenantID).Scan(&n)
	return n, err
}

// ---------- Enrollment keys ----------

func (s *Store) CreateEnrollmentKey(tenantID, ownerID, displayName string, reusable, preApproved bool) (*EnrollmentKey, error) {
	id := NewID()
	code := "dek_" + RandomToken(4)
	b2i := func(b bool) int {
		if b {
			return 1
		}
		return 0
	}
	_, err := s.DB.Exec(`INSERT INTO enrollment_keys(id,tenant_id,owner_user_id,display_name,key_code,reusable,pre_approved,created_at)
		VALUES(?,?,?,?,?,?,?,?)`, id, tenantID, ownerID, displayName, code, b2i(reusable), b2i(preApproved), now())
	if err != nil {
		return nil, err
	}
	return s.GetEnrollmentKey(id)
}

func (s *Store) GetEnrollmentKey(id string) (*EnrollmentKey, error) {
	row := s.DB.QueryRow(`SELECT id,tenant_id,owner_user_id,display_name,key_code,is_member_default,reusable,pre_approved,
		revoked,revoked_at,expires_at,used_count,created_at FROM enrollment_keys WHERE id=?`, id)
	return scanEnrollmentKey(row.Scan)
}

func (s *Store) GetEnrollmentKeyByCode(code string) (*EnrollmentKey, error) {
	row := s.DB.QueryRow(`SELECT id,tenant_id,owner_user_id,display_name,key_code,is_member_default,reusable,pre_approved,
		revoked,revoked_at,expires_at,used_count,created_at FROM enrollment_keys WHERE key_code=?`, code)
	return scanEnrollmentKey(row.Scan)
}

func scanEnrollmentKey(scan func(...any) error) (*EnrollmentKey, error) {
	k := &EnrollmentKey{}
	var memberDefault, reusable, preApproved, revoked int
	var revokedAt, expiresAt sql.NullString
	err := scan(&k.ID, &k.TenantID, &k.OwnerUserID, &k.DisplayName, &k.KeyCode, &memberDefault, &reusable,
		&preApproved, &revoked, &revokedAt, &expiresAt, &k.UsedCount, &k.CreatedAt)
	if err == sql.ErrNoRows {
		return nil, nil
	}
	if err != nil {
		return nil, err
	}
	k.IsMemberDefault = memberDefault == 1
	k.Reusable = reusable == 1
	k.PreApproved = preApproved == 1
	k.Revoked = revoked == 1
	if revokedAt.Valid {
		k.RevokedAt = &revokedAt.String
	}
	if expiresAt.Valid {
		k.ExpiresAt = &expiresAt.String
	}
	k.Tags = []string{}
	if k.Revoked {
		k.LifecycleState = "revoked"
	} else {
		k.LifecycleState = "active"
	}
	return k, nil
}

func (s *Store) ListEnrollmentKeys(tenantID string) ([]EnrollmentKey, error) {
	rows, err := s.DB.Query(`SELECT id FROM enrollment_keys WHERE tenant_id=? ORDER BY created_at DESC`, tenantID)
	if err != nil {
		return nil, err
	}
	var ids []string
	for rows.Next() {
		var id string
		if err := rows.Scan(&id); err != nil {
			rows.Close()
			return nil, err
		}
		ids = append(ids, id)
	}
	rows.Close()
	out := make([]EnrollmentKey, 0, len(ids))
	for _, id := range ids {
		k, err := s.GetEnrollmentKey(id)
		if err != nil {
			return nil, err
		}
		if k != nil {
			out = append(out, *k)
		}
	}
	return out, nil
}

func (s *Store) RevokeEnrollmentKey(id string) error {
	t := now()
	_, err := s.DB.Exec(`UPDATE enrollment_keys SET revoked=1,revoked_at=? WHERE id=?`, t, id)
	return err
}

func (s *Store) IncrementKeyUsage(id string) {
	_, _ = s.DB.Exec(`UPDATE enrollment_keys SET used_count=used_count+1 WHERE id=?`, id)
}
