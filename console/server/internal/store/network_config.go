package store

import (
	"database/sql"
	"encoding/json"
)

// NetworkConfig 是网络的运行参数（对应官方 networks/{id}/config）。
type NetworkConfig struct {
	NetworkID             string   `json:"network_id"`
	NetworkName           string   `json:"network_name"`
	IPv4CIDR              string   `json:"ipv4_cidr"`
	AllowRelay            bool     `json:"allow_relay"`
	KCPProxyEnabled       bool     `json:"kcp_proxy_enabled"`
	KCPInputEnabled       bool     `json:"kcp_input_enabled"`
	QUICProxyEnabled      bool     `json:"quic_proxy_enabled"`
	QUICInputEnabled      bool     `json:"quic_input_enabled"`
	NoTun                 bool     `json:"no_tun"`
	HolePunchUDPEnabled   bool     `json:"hole_punch_udp_enabled"`
	HolePunchTCPEnabled   bool     `json:"hole_punch_tcp_enabled"`
	DisableSymHolePunching bool    `json:"disable_sym_hole_punching"`
	P2PMode               string   `json:"p2p_mode"`
	ProxyForwardBySystem  bool     `json:"proxy_forward_by_system"`
	LazyP2P               bool     `json:"lazy_p2p"`
	NeedP2P               bool     `json:"need_p2p"`
	MagicDNSEnabled       bool     `json:"magic_dns_enabled"`
	LatencyFirst          bool     `json:"latency_first"`
	UserspaceStack        bool     `json:"userspace_stack"`
	ListenerProtocols     []string `json:"listener_protocols"`
	RelayProtocol         string   `json:"relay_protocol"`
	TTLSeconds            int      `json:"ttl_seconds"`
	ExitNodes             []string `json:"exit_nodes"`
	UpdatedAt             string   `json:"updated_at"`
}

// GetNetworkConfig 返回配置；若尚未初始化则用网络表的既有字段生成默认值并落库。
func (s *Store) GetNetworkConfig(tenantID, networkID string) (*NetworkConfig, error) {
	row := s.DB.QueryRow(`SELECT network_id,network_name,ipv4_cidr,allow_relay,kcp_proxy_enabled,kcp_input_enabled,
		quic_proxy_enabled,quic_input_enabled,no_tun,hole_punch_udp_enabled,hole_punch_tcp_enabled,
		disable_sym_hole_punching,p2p_mode,proxy_forward_by_system,lazy_p2p,need_p2p,magic_dns_enabled,
		latency_first,userspace_stack,listener_protocols,relay_protocol,ttl_seconds,exit_nodes,updated_at
		FROM network_configs WHERE network_id=?`, networkID)
	cfg, err := scanNetworkConfig(row)
	if err == nil {
		return cfg, nil
	}
	if err != sql.ErrNoRows {
		return nil, err
	}
	n, err := s.GetNetwork(networkID)
	if err != nil {
		return nil, err
	}
	if n == nil || n.TenantID != tenantID {
		return nil, nil
	}
	def := defaultNetworkConfig(n)
	if err := s.insertNetworkConfig(tenantID, def); err != nil {
		return nil, err
	}
	return def, nil
}

func defaultNetworkConfig(n *Network) *NetworkConfig {
	return &NetworkConfig{
		NetworkID:           n.ID,
		NetworkName:         n.NetworkName,
		IPv4CIDR:            n.IPv4CIDR,
		AllowRelay:          true,
		KCPProxyEnabled:     true,
		HolePunchUDPEnabled: true,
		HolePunchTCPEnabled: true,
		P2PMode:             "auto",
		MagicDNSEnabled:     true,
		NoTun:               n.NoTun,
		ListenerProtocols:   []string{"tcp", "udp"},
		RelayProtocol:       "udp",
		ExitNodes:           []string{},
		UpdatedAt:           now(),
	}
}

func (s *Store) insertNetworkConfig(tenantID string, c *NetworkConfig) error {
	_, err := s.DB.Exec(`INSERT OR REPLACE INTO network_configs(network_id,tenant_id,network_name,ipv4_cidr,
		allow_relay,kcp_proxy_enabled,kcp_input_enabled,quic_proxy_enabled,quic_input_enabled,no_tun,
		hole_punch_udp_enabled,hole_punch_tcp_enabled,disable_sym_hole_punching,p2p_mode,
		proxy_forward_by_system,lazy_p2p,need_p2p,magic_dns_enabled,latency_first,userspace_stack,
		listener_protocols,relay_protocol,ttl_seconds,exit_nodes,updated_at)
		VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)`,
		c.NetworkID, tenantID, c.NetworkName, c.IPv4CIDR, b2i(c.AllowRelay), b2i(c.KCPProxyEnabled),
		b2i(c.KCPInputEnabled), b2i(c.QUICProxyEnabled), b2i(c.QUICInputEnabled), b2i(c.NoTun),
		b2i(c.HolePunchUDPEnabled), b2i(c.HolePunchTCPEnabled), b2i(c.DisableSymHolePunching),
		c.P2PMode, b2i(c.ProxyForwardBySystem), b2i(c.LazyP2P), b2i(c.NeedP2P), b2i(c.MagicDNSEnabled),
		b2i(c.LatencyFirst), b2i(c.UserspaceStack), jsonArr(c.ListenerProtocols), c.RelayProtocol, c.TTLSeconds,
		jsonArr(c.ExitNodes), c.UpdatedAt)
	return err
}

// SaveNetworkConfig 全量覆盖某网络的配置。
func (s *Store) SaveNetworkConfig(tenantID string, c *NetworkConfig) error {
	c.UpdatedAt = now()
	return s.insertNetworkConfig(tenantID, c)
}

type configScanner interface {
	Scan(dest ...any) error
}

func scanNetworkConfig(row configScanner) (*NetworkConfig, error) {
	c := &NetworkConfig{}
	var allowRelay, kcpProxy, kcpInput, quicProxy, quicInput, noTun, hpUDP, hpTCP, disableSym int
	var proxySys, lazy, need, magicDNS, latencyFirst, userspace int
	var listenerProtocols, exitNodes string
	err := row.Scan(&c.NetworkID, &c.NetworkName, &c.IPv4CIDR, &allowRelay, &kcpProxy, &kcpInput,
		&quicProxy, &quicInput, &noTun, &hpUDP, &hpTCP, &disableSym, &c.P2PMode, &proxySys, &lazy,
		&need, &magicDNS, &latencyFirst, &userspace, &listenerProtocols, &c.RelayProtocol, &c.TTLSeconds, &exitNodes, &c.UpdatedAt)
	if err != nil {
		return nil, err
	}
	c.AllowRelay = allowRelay != 0
	c.KCPProxyEnabled = kcpProxy != 0
	c.KCPInputEnabled = kcpInput != 0
	c.QUICProxyEnabled = quicProxy != 0
	c.QUICInputEnabled = quicInput != 0
	c.NoTun = noTun != 0
	c.HolePunchUDPEnabled = hpUDP != 0
	c.HolePunchTCPEnabled = hpTCP != 0
	c.DisableSymHolePunching = disableSym != 0
	c.ProxyForwardBySystem = proxySys != 0
	c.LazyP2P = lazy != 0
	c.NeedP2P = need != 0
	c.MagicDNSEnabled = magicDNS != 0
	c.LatencyFirst = latencyFirst != 0
	c.UserspaceStack = userspace != 0
	c.ListenerProtocols = parseArr(listenerProtocols)
	c.ExitNodes = parseArr(exitNodes)
	return c, nil
}

// NetworkACL 保存 ACL 草稿与已发布版本。
type NetworkACL struct {
	NetworkID         string          `json:"network_id"`
	DraftRules        json.RawMessage `json:"draft_rules"`
	PublishedRules    json.RawMessage `json:"published_rules"`
	DraftRevision     int             `json:"draft_revision"`
	PublishedRevision int             `json:"published_revision"`
	DraftUpdatedAt    *string         `json:"draft_updated_at"`
	PublishedAt       *string         `json:"published_at"`
	HasUnpublished    bool            `json:"has_unpublished_changes"`
}

func (s *Store) GetNetworkACL(tenantID, networkID string) (*NetworkACL, error) {
	a := &NetworkACL{}
	var draft, published string
	var draftAt, publishedAt sql.NullString
	err := s.DB.QueryRow(`SELECT network_id,draft_rules,published_rules,draft_revision,published_revision,
		draft_updated_at,published_at FROM network_acl WHERE network_id=?`, networkID).
		Scan(&a.NetworkID, &draft, &published, &a.DraftRevision, &a.PublishedRevision, &draftAt, &publishedAt)
	if err == sql.ErrNoRows {
		n, nerr := s.GetNetwork(networkID)
		if nerr != nil {
			return nil, nerr
		}
		if n == nil || n.TenantID != tenantID {
			return nil, nil
		}
		a = &NetworkACL{
			NetworkID:         networkID,
			DraftRules:        json.RawMessage("[]"),
			PublishedRules:    json.RawMessage("[]"),
			DraftRevision:     0,
			PublishedRevision: 0,
		}
		return a, nil
	}
	if err != nil {
		return nil, err
	}
	a.DraftRules = json.RawMessage(draft)
	a.PublishedRules = json.RawMessage(published)
	if draftAt.Valid {
		a.DraftUpdatedAt = &draftAt.String
	}
	if publishedAt.Valid {
		a.PublishedAt = &publishedAt.String
	}
	a.HasUnpublished = a.DraftRevision != a.PublishedRevision
	return a, nil
}

// SaveACLDraft 写入草稿并递增草稿版本。
func (s *Store) SaveACLDraft(tenantID, networkID string, rules json.RawMessage) (*NetworkACL, error) {
	cur, err := s.GetNetworkACL(tenantID, networkID)
	if err != nil {
		return nil, err
	}
	if cur == nil {
		return nil, nil
	}
	t := now()
	rev := cur.DraftRevision + 1
	if cur.PublishedRevision == 0 && cur.DraftRevision == 0 {
		rev = 1
	}
	_, err = s.DB.Exec(`INSERT INTO network_acl(network_id,tenant_id,draft_rules,published_rules,
		draft_revision,published_revision,draft_updated_at,published_at,updated_at)
		VALUES(?,?,?,?,?,?,?,?,?)
		ON CONFLICT(network_id) DO UPDATE SET draft_rules=excluded.draft_rules,
		draft_revision=excluded.draft_revision,draft_updated_at=excluded.draft_updated_at,
		updated_at=excluded.updated_at`,
		networkID, tenantID, string(rules), string(cur.PublishedRules), rev, cur.PublishedRevision,
		t, nullableTime(cur.PublishedAt), t)
	if err != nil {
		return nil, err
	}
	return s.GetNetworkACL(tenantID, networkID)
}

// PublishACL 把草稿提升为已发布版本。
func (s *Store) PublishACL(tenantID, networkID string) (*NetworkACL, error) {
	cur, err := s.GetNetworkACL(tenantID, networkID)
	if err != nil {
		return nil, err
	}
	if cur == nil {
		return nil, nil
	}
	t := now()
	rev := cur.DraftRevision
	if rev == 0 {
		rev = cur.PublishedRevision + 1
	}
	_, err = s.DB.Exec(`INSERT INTO network_acl(network_id,tenant_id,draft_rules,published_rules,
		draft_revision,published_revision,draft_updated_at,published_at,updated_at)
		VALUES(?,?,?,?,?,?,?,?,?)
		ON CONFLICT(network_id) DO UPDATE SET published_rules=excluded.published_rules,
		published_revision=excluded.published_revision,published_at=excluded.published_at,
		updated_at=excluded.updated_at`,
		networkID, tenantID, string(cur.DraftRules), string(cur.DraftRules), rev, rev,
		nullableTime(cur.DraftUpdatedAt), t, t)
	if err != nil {
		return nil, err
	}
	return s.GetNetworkACL(tenantID, networkID)
}

func nullableTime(p *string) any {
	if p == nil {
		return nil
	}
	return *p
}
