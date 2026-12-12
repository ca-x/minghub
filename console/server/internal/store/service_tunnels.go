package store

import (
	"crypto/rand"
	"crypto/rsa"
	"crypto/x509"
	"database/sql"
	"encoding/json"
	"encoding/pem"
	"strings"

	"golang.org/x/crypto/ssh"
)

// ServiceTunnel 对应官方 /tenants/:tid/service-tunnels 的资源。
// type=tcp/udp 走源节点的 port_forwards；type=http/ssh/rdp 由 Console 侧网关代理。
type ServiceTunnel struct {
	ID                  string          `json:"id"`
	TenantID            string          `json:"tenant_id"`
	NetworkID           string          `json:"network_id"`
	SourceNodeID        *string         `json:"source_node_id"`
	NodeID              *string         `json:"node_id"`
	SubnetRouteID       *string         `json:"subnet_route_id"`
	Type                string          `json:"type"`
	Name                string          `json:"name"`
	Slug                string          `json:"slug"`
	TargetType          string          `json:"target_type"`
	TargetHost          string          `json:"target_host"`
	TargetScheme        string          `json:"target_scheme"`
	TargetPort          int             `json:"target_port"`
	SourcePort          int             `json:"source_port"`
	BindIP              string          `json:"bind_ip"`
	AuthMode            string          `json:"auth_mode"`
	BasicAuthUsername   string          `json:"basic_auth_username"`
	BasicAuthConfigured bool            `json:"basic_auth_configured"`
	Visibility          json.RawMessage `json:"visibility"`
	Status              string          `json:"status"`
	ProbeStatus         string          `json:"probe_status"`
	ProbeReason         string          `json:"probe_reason"`
	ProbeHTTPStatus     int             `json:"probe_http_status"`
	ProbeCheckedAt      *string         `json:"probe_checked_at"`
	LastError           *string         `json:"last_error"`
	PublicHost          string          `json:"public_host"`
	PublicURL           string          `json:"public_url"`
	CreatedBy           string          `json:"created_by"`
	CreatedAt           string          `json:"created_at"`
	UpdatedAt           string          `json:"updated_at"`
	// BasicAuthPassword 只用于服务端代理，不参与 JSON 输出。
	BasicAuthPassword string `json:"-"`
}

const serviceTunnelCols = `id,tenant_id,network_id,source_node_id,node_id,subnet_route_id,type,name,slug,
	target_type,target_host,target_scheme,target_port,source_port,bind_ip,auth_mode,basic_auth_username,
	basic_auth_password,visibility,status,probe_status,probe_reason,probe_http_status,probe_checked_at,
	last_error,created_by,created_at,updated_at`

func scanServiceTunnel(scan func(...any) error) (*ServiceTunnel, error) {
	t := &ServiceTunnel{}
	var sourceNode, nodeID, subnetRoute, probeAt, lastErr sql.NullString
	var visibility, password string
	err := scan(&t.ID, &t.TenantID, &t.NetworkID, &sourceNode, &nodeID, &subnetRoute, &t.Type, &t.Name, &t.Slug,
		&t.TargetType, &t.TargetHost, &t.TargetScheme, &t.TargetPort, &t.SourcePort, &t.BindIP,
		&t.AuthMode, &t.BasicAuthUsername, &password, &visibility, &t.Status, &t.ProbeStatus,
		&t.ProbeReason, &t.ProbeHTTPStatus, &probeAt, &lastErr, &t.CreatedBy, &t.CreatedAt, &t.UpdatedAt)
	if err == sql.ErrNoRows {
		return nil, nil
	}
	if err != nil {
		return nil, err
	}
	if sourceNode.Valid {
		t.SourceNodeID = &sourceNode.String
	}
	if nodeID.Valid {
		t.NodeID = &nodeID.String
	}
	if subnetRoute.Valid {
		t.SubnetRouteID = &subnetRoute.String
	}
	if probeAt.Valid {
		t.ProbeCheckedAt = &probeAt.String
	}
	if lastErr.Valid {
		t.LastError = &lastErr.String
	}
	if strings.TrimSpace(visibility) == "" {
		visibility = `{"mode":"all","tags":[],"member_ids":[]}`
	}
	t.Visibility = json.RawMessage(visibility)
	t.BasicAuthPassword = password
	t.BasicAuthConfigured = password != ""
	return t, nil
}

func (s *Store) ListServiceTunnels(tenantID string) ([]ServiceTunnel, error) {
	rows, err := s.DB.Query(`SELECT `+serviceTunnelCols+` FROM service_tunnels WHERE tenant_id=? ORDER BY created_at DESC`, tenantID)
	if err != nil {
		return nil, err
	}
	defer rows.Close()
	var out []ServiceTunnel
	for rows.Next() {
		t, err := scanServiceTunnel(rows.Scan)
		if err != nil {
			return nil, err
		}
		out = append(out, *t)
	}
	return out, nil
}

func (s *Store) ListServiceTunnelsByNetwork(tenantID, networkID string) ([]ServiceTunnel, error) {
	rows, err := s.DB.Query(`SELECT `+serviceTunnelCols+` FROM service_tunnels
		WHERE tenant_id=? AND network_id=? ORDER BY created_at DESC`, tenantID, networkID)
	if err != nil {
		return nil, err
	}
	defer rows.Close()
	var out []ServiceTunnel
	for rows.Next() {
		t, err := scanServiceTunnel(rows.Scan)
		if err != nil {
			return nil, err
		}
		out = append(out, *t)
	}
	return out, nil
}

func (s *Store) GetServiceTunnel(tenantID, id string) (*ServiceTunnel, error) {
	row := s.DB.QueryRow(`SELECT `+serviceTunnelCols+` FROM service_tunnels WHERE tenant_id=? AND id=?`, tenantID, id)
	return scanServiceTunnel(row.Scan)
}

func (s *Store) SaveServiceTunnel(t *ServiceTunnel) error {
	t.UpdatedAt = now()
	if t.CreatedAt == "" {
		t.CreatedAt = t.UpdatedAt
	}
	if t.ID == "" {
		t.ID = NewID()
	}
	_, err := s.DB.Exec(`INSERT INTO service_tunnels(`+serviceTunnelCols+`) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)
		ON CONFLICT(id) DO UPDATE SET source_node_id=excluded.source_node_id,node_id=excluded.node_id,
		subnet_route_id=excluded.subnet_route_id,type=excluded.type,name=excluded.name,slug=excluded.slug,
		target_type=excluded.target_type,target_host=excluded.target_host,target_scheme=excluded.target_scheme,
		target_port=excluded.target_port,source_port=excluded.source_port,bind_ip=excluded.bind_ip,
		auth_mode=excluded.auth_mode,basic_auth_username=excluded.basic_auth_username,
		basic_auth_password=excluded.basic_auth_password,visibility=excluded.visibility,
		status=excluded.status,last_error=excluded.last_error,updated_at=excluded.updated_at`,
		t.ID, t.TenantID, t.NetworkID, t.SourceNodeID, t.NodeID, t.SubnetRouteID, t.Type, t.Name, t.Slug,
		t.TargetType, t.TargetHost, t.TargetScheme, t.TargetPort, t.SourcePort, t.BindIP, t.AuthMode,
		t.BasicAuthUsername, t.BasicAuthPassword, string(t.Visibility), t.Status, t.ProbeStatus,
		t.ProbeReason, t.ProbeHTTPStatus, nullableTime(t.ProbeCheckedAt), nullableTime(t.LastError),
		t.CreatedBy, t.CreatedAt, t.UpdatedAt)
	return err
}

func (s *Store) SetServiceTunnelProbe(id, status, reason string, httpStatus int) error {
	at := now()
	_, err := s.DB.Exec(`UPDATE service_tunnels SET probe_status=?,probe_reason=?,probe_http_status=?,
		probe_checked_at=?,updated_at=? WHERE id=?`, status, reason, httpStatus, at, at, id)
	return err
}

func (s *Store) DeleteServiceTunnel(tenantID, id string) error {
	_, err := s.DB.Exec(`DELETE FROM service_tunnels WHERE tenant_id=? AND id=?`, tenantID, id)
	return err
}

// SSHKey 是服务穿透统一使用的 RSA 密钥对。
type SSHKey struct {
	Configured  bool    `json:"configured"`
	PublicKey   string  `json:"public_key"`
	Fingerprint string  `json:"fingerprint"`
	CreatedAt   *string `json:"created_at"`
	UpdatedAt   *string `json:"updated_at"`
	// PrivateKey 仅服务端终端会话使用。
	PrivateKey string `json:"-"`
}

func (s *Store) GetServiceTunnelSSHKey(tenantID string) (*SSHKey, error) {
	k := &SSHKey{}
	var created, updated string
	err := s.DB.QueryRow(`SELECT public_key,private_key,fingerprint,created_at,updated_at
		FROM service_tunnel_ssh_key WHERE tenant_id=?`, tenantID).
		Scan(&k.PublicKey, &k.PrivateKey, &k.Fingerprint, &created, &updated)
	if err == sql.ErrNoRows {
		return k, nil
	}
	if err != nil {
		return nil, err
	}
	k.Configured = true
	k.CreatedAt, k.UpdatedAt = &created, &updated
	return k, nil
}

// ensureSSHKey 在需要时生成 RSA 2048 密钥对（等同官方“生成 SSH 密钥”）。
func (s *Store) ensureSSHKey(tenantID string) (*SSHKey, error) {
	k, err := s.GetServiceTunnelSSHKey(tenantID)
	if err != nil || k.Configured {
		return k, err
	}
	priv, err := rsa.GenerateKey(rand.Reader, 2048)
	if err != nil {
		return nil, err
	}
	privDER := x509.MarshalPKCS1PrivateKey(priv)
	// 用 ssh 库生成标准 OpenSSH 公钥与指纹（手写 wire format 易出错）。
	sshPub, err := ssh.NewPublicKey(&priv.PublicKey)
	if err != nil {
		return nil, err
	}
	publicKey := strings.TrimSpace(string(ssh.MarshalAuthorizedKey(sshPub))) + " easytier-console"
	sum := ssh.FingerprintSHA256(sshPub)
	fingerprint := sum
	privatePEM := string(pem.EncodeToMemory(&pem.Block{Type: "RSA PRIVATE KEY", Bytes: privDER}))
	t := now()
	_, err = s.DB.Exec(`INSERT INTO service_tunnel_ssh_key(tenant_id,public_key,private_key,fingerprint,created_at,updated_at)
		VALUES(?,?,?,?,?,?)
		ON CONFLICT(tenant_id) DO UPDATE SET public_key=excluded.public_key,private_key=excluded.private_key,
		fingerprint=excluded.fingerprint,updated_at=excluded.updated_at`,
		tenantID, publicKey, privatePEM, fingerprint, t, t)
	if err != nil {
		return nil, err
	}
	return s.GetServiceTunnelSSHKey(tenantID)
}

func (s *Store) RegenerateServiceTunnelSSHKey(tenantID string) (*SSHKey, error) {
	_, err := s.DB.Exec(`DELETE FROM service_tunnel_ssh_key WHERE tenant_id=?`, tenantID)
	if err != nil {
		return nil, err
	}
	return s.ensureSSHKey(tenantID)
}

func (s *Store) DeleteServiceTunnelSSHKey(tenantID string) error {
	_, err := s.DB.Exec(`DELETE FROM service_tunnel_ssh_key WHERE tenant_id=?`, tenantID)
	return err
}

