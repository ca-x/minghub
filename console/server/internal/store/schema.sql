PRAGMA journal_mode = WAL;
PRAGMA foreign_keys = ON;

CREATE TABLE IF NOT EXISTS users (
    id            TEXT PRIMARY KEY,
    email         TEXT NOT NULL UNIQUE,
    display_name  TEXT NOT NULL DEFAULT '',
    password_hash TEXT NOT NULL DEFAULT '',
    locale        TEXT NOT NULL DEFAULT 'zh-CN',
    is_platform_admin INTEGER NOT NULL DEFAULT 0,
    is_subaccount INTEGER NOT NULL DEFAULT 0,
    parent_user_id TEXT,
    state         TEXT NOT NULL DEFAULT 'active',
    created_at    TEXT NOT NULL,
    updated_at    TEXT NOT NULL
);

-- 工作区（对应官方 console 的 tenant）
CREATE TABLE IF NOT EXISTS tenants (
    id            TEXT PRIMARY KEY,
    name          TEXT NOT NULL,
    slug          TEXT NOT NULL UNIQUE,
    plan          TEXT NOT NULL DEFAULT 'personal',
    created_by_user_id TEXT NOT NULL REFERENCES users(id),
    join_policy   TEXT NOT NULL DEFAULT 'invite_only',
    default_member_role TEXT NOT NULL DEFAULT 'member',
    personal_workspace INTEGER NOT NULL DEFAULT 0,
    max_nodes     INTEGER NOT NULL DEFAULT 1000000,
    max_networks  INTEGER NOT NULL DEFAULT 1000000,
    max_members   INTEGER NOT NULL DEFAULT 1000000,
    max_subnet_routes INTEGER NOT NULL DEFAULT 1000000,
    relay_bandwidth_limit INTEGER NOT NULL DEFAULT 0,
    included_relay_traffic_bytes INTEGER NOT NULL DEFAULT 0,
    created_at    TEXT NOT NULL,
    updated_at    TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS members (
    tenant_id   TEXT NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id     TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    role        TEXT NOT NULL DEFAULT 'member',
    is_customized INTEGER NOT NULL DEFAULT 0,
    capabilities TEXT NOT NULL DEFAULT '[]',
    created_at  TEXT NOT NULL,
    PRIMARY KEY (tenant_id, user_id)
);

CREATE TABLE IF NOT EXISTS sessions (
    token       TEXT PRIMARY KEY,
    user_id     TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    active_tenant_id TEXT,
    expires_at  TEXT NOT NULL,
    created_at  TEXT NOT NULL
);

-- 接入密钥（设备用 key_code 引导登录配置服务器）
CREATE TABLE IF NOT EXISTS enrollment_keys (
    id            TEXT PRIMARY KEY,
    tenant_id     TEXT NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    owner_user_id TEXT NOT NULL REFERENCES users(id),
    display_name  TEXT NOT NULL DEFAULT '',
    key_code      TEXT NOT NULL UNIQUE,
    is_member_default INTEGER NOT NULL DEFAULT 0,
    reusable      INTEGER NOT NULL DEFAULT 1,
    pre_approved  INTEGER NOT NULL DEFAULT 1,
    revoked       INTEGER NOT NULL DEFAULT 0,
    revoked_at    TEXT,
    expires_at    TEXT,
    used_count    INTEGER NOT NULL DEFAULT 0,
    created_at    TEXT NOT NULL
);

-- 设备（一台机器）
CREATE TABLE IF NOT EXISTS devices (
    id            TEXT PRIMARY KEY,
    tenant_id     TEXT NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    owner_user_id TEXT NOT NULL REFERENCES users(id),
    enrollment_key_id TEXT REFERENCES enrollment_keys(id) ON DELETE SET NULL,
    machine_id    TEXT NOT NULL,
    hostname      TEXT NOT NULL DEFAULT '',
    public_ip     TEXT,
    os            TEXT NOT NULL DEFAULT '',
    os_version    TEXT NOT NULL DEFAULT '',
    os_distribution TEXT NOT NULL DEFAULT '',
    version       TEXT NOT NULL DEFAULT '',
    display_name  TEXT,
    tags          TEXT NOT NULL DEFAULT '[]',
    approval_state TEXT NOT NULL DEFAULT 'pending',
    connectivity_state TEXT NOT NULL DEFAULT 'offline',
    lifecycle_state TEXT NOT NULL DEFAULT 'active',
    bind_token    TEXT,
    last_seen     TEXT,
    created_at    TEXT NOT NULL,
    updated_at    TEXT NOT NULL,
    UNIQUE (tenant_id, machine_id)
);

CREATE TABLE IF NOT EXISTS networks (
    id            TEXT PRIMARY KEY,
    tenant_id     TEXT NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    name          TEXT NOT NULL,
    network_name  TEXT NOT NULL,
    network_secret TEXT NOT NULL,
    ipv4_cidr     TEXT NOT NULL,
    dns_suffix    TEXT,
    relay_urls    TEXT NOT NULL DEFAULT '[]',
    no_tun        INTEGER NOT NULL DEFAULT 0,
    enable_exit_node INTEGER NOT NULL DEFAULT 0,
    lifecycle_state TEXT NOT NULL DEFAULT 'active',
    created_at    TEXT NOT NULL,
    updated_at    TEXT NOT NULL
);

-- 网络节点（设备加入网络后的实例）
CREATE TABLE IF NOT EXISTS nodes (
    id            TEXT PRIMARY KEY,
    tenant_id     TEXT NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    network_id    TEXT NOT NULL REFERENCES networks(id) ON DELETE CASCADE,
    device_id     TEXT NOT NULL REFERENCES devices(id) ON DELETE CASCADE,
    machine_id    TEXT NOT NULL,
    instance_id   TEXT NOT NULL,
    hostname      TEXT NOT NULL DEFAULT '',
    ipv4_addr     TEXT NOT NULL,
    os            TEXT NOT NULL DEFAULT '',
    os_version    TEXT NOT NULL DEFAULT '',
    os_distribution TEXT NOT NULL DEFAULT '',
    version       TEXT NOT NULL DEFAULT '',
    status        TEXT NOT NULL DEFAULT 'offline',
    lifecycle_state TEXT NOT NULL DEFAULT 'active',
    created_at    TEXT NOT NULL,
    updated_at    TEXT NOT NULL,
    UNIQUE (network_id, machine_id)
);

CREATE TABLE IF NOT EXISTS node_operations (
    id            TEXT PRIMARY KEY,
    tenant_id     TEXT NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    node_id       TEXT NOT NULL UNIQUE REFERENCES nodes(id) ON DELETE CASCADE,
    status        TEXT NOT NULL,
    phase         TEXT NOT NULL,
    wait_reason   TEXT,
    next_attempt_at TEXT,
    last_error    TEXT,
    created_at    TEXT NOT NULL,
    updated_at    TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_node_operations_tenant ON node_operations(tenant_id, node_id, status);

CREATE TABLE IF NOT EXISTS node_config_overrides (
    node_id       TEXT PRIMARY KEY REFERENCES nodes(id) ON DELETE CASCADE,
    tenant_id     TEXT NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    override_json TEXT NOT NULL DEFAULT '{}',
    updated_at    TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS node_peer_relay (
    node_id    TEXT PRIMARY KEY REFERENCES nodes(id) ON DELETE CASCADE,
    tenant_id  TEXT NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    enabled    INTEGER NOT NULL DEFAULT 1,
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS audit_logs (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    tenant_id     TEXT NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    actor_id      TEXT,
    actor_type    TEXT NOT NULL DEFAULT 'user',
    action        TEXT NOT NULL,
    resource_type TEXT NOT NULL DEFAULT '',
    resource_id   TEXT NOT NULL DEFAULT '',
    details       TEXT NOT NULL DEFAULT '{}',
    ip_address    TEXT,
    created_at    TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS traffic_samples (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    tenant_id   TEXT NOT NULL,
    node_id     TEXT NOT NULL,
    ts          INTEGER NOT NULL,
    tx_bytes    INTEGER NOT NULL DEFAULT 0,
    rx_bytes    INTEGER NOT NULL DEFAULT 0,
    relay_bytes INTEGER NOT NULL DEFAULT 0
);

CREATE INDEX IF NOT EXISTS idx_traffic_node_ts ON traffic_samples(node_id, ts);

-- 实例对（节点对）流量采样，采集状态页与「实例对流量」标签页的数据源。
CREATE TABLE IF NOT EXISTS traffic_pair_samples (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    tenant_id   TEXT NOT NULL,
    network_id  TEXT NOT NULL,
    source_node_id TEXT NOT NULL,
    target_node_id TEXT NOT NULL,
    ts          INTEGER NOT NULL,
    tx_bytes    INTEGER NOT NULL DEFAULT 0,
    rx_bytes    INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX IF NOT EXISTS idx_pair_samples_net_ts ON traffic_pair_samples(network_id, ts);

-- 节点对的累计流量游标，用于差分出每轮增量。
CREATE TABLE IF NOT EXISTS traffic_pair_cursors (
    node_id        TEXT NOT NULL,
    peer_node_id   TEXT NOT NULL,
    tx_total       INTEGER NOT NULL DEFAULT 0,
    rx_total       INTEGER NOT NULL DEFAULT 0,
    sampled_at     TEXT NOT NULL,
    PRIMARY KEY (node_id, peer_node_id)
);

-- 节点的 EasyTier peer id 缓存：采集器用它把对端映射回本控制面的节点。
CREATE TABLE IF NOT EXISTS node_peer_ids (
    node_id   TEXT PRIMARY KEY,
    peer_id   INTEGER NOT NULL,
    seen_at   TEXT NOT NULL
);

-- 流量采集器运行记录（对齐官方 observability collector 状态）
CREATE TABLE IF NOT EXISTS collector_runs (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    tenant_id     TEXT NOT NULL,
    started_at    TEXT NOT NULL,
    finished_at   TEXT,
    status        TEXT NOT NULL DEFAULT 'running',
    target_count  INTEGER NOT NULL DEFAULT 0,
    success_count INTEGER NOT NULL DEFAULT 0,
    failure_count INTEGER NOT NULL DEFAULT 0,
    skipped_count INTEGER NOT NULL DEFAULT 0,
    errors        TEXT NOT NULL DEFAULT '[]'
);
CREATE INDEX IF NOT EXISTS idx_collector_runs_tenant ON collector_runs(tenant_id, id DESC);

-- 节点累计流量游标：采集器用上一轮累计值做差分，得到本区间增量
CREATE TABLE IF NOT EXISTS traffic_cursors (
    node_id     TEXT PRIMARY KEY,
    tx_total    INTEGER NOT NULL DEFAULT 0,
    rx_total    INTEGER NOT NULL DEFAULT 0,
    relay_total INTEGER NOT NULL DEFAULT 0,
    sampled_at  TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_audit_tenant_ts ON audit_logs(tenant_id, id DESC);
CREATE INDEX IF NOT EXISTS idx_devices_tenant ON devices(tenant_id);
CREATE INDEX IF NOT EXISTS idx_nodes_network ON nodes(network_id);

CREATE TABLE IF NOT EXISTS wireguard_authorizations (
    id          TEXT PRIMARY KEY,
    tenant_id   TEXT NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    network_id  TEXT NOT NULL REFERENCES networks(id) ON DELETE CASCADE,
    name        TEXT NOT NULL,
    region      TEXT NOT NULL DEFAULT '',
    virtual_ipv4 TEXT NOT NULL,
    tags        TEXT NOT NULL DEFAULT '[]',
    created_at  TEXT NOT NULL,
    UNIQUE (network_id, virtual_ipv4)
);
CREATE INDEX IF NOT EXISTS idx_wireguard_auth_tenant_network ON wireguard_authorizations(tenant_id, network_id);

CREATE TABLE IF NOT EXISTS invites (
    id          TEXT PRIMARY KEY,
    tenant_id   TEXT NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    email       TEXT NOT NULL,
    role        TEXT NOT NULL DEFAULT 'member',
    state       TEXT NOT NULL DEFAULT 'pending',
    invited_by  TEXT NOT NULL,
    created_at  TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS relays (
    id          TEXT PRIMARY KEY,
    name        TEXT NOT NULL,
    address     TEXT NOT NULL,
    protocol    TEXT NOT NULL DEFAULT 'tcp',
    port        INTEGER NOT NULL DEFAULT 11010,
    network     TEXT NOT NULL DEFAULT '',
    region      TEXT NOT NULL DEFAULT '',
    created_at  TEXT NOT NULL,
    updated_at  TEXT NOT NULL
);

-- 中继节点（对应官方 admin/infra/relay-nodes）：公共基础设施，由平台管理员维护。
CREATE TABLE IF NOT EXISTS relay_nodes (
    id            TEXT PRIMARY KEY,
    name          TEXT NOT NULL,
    region        TEXT NOT NULL DEFAULT '',
    host          TEXT NOT NULL,
    relay_port    INTEGER NOT NULL DEFAULT 11010,
    ws_port       INTEGER NOT NULL DEFAULT 0,
    protocols     TEXT NOT NULL DEFAULT '["tcp","udp"]',
    enabled       INTEGER NOT NULL DEFAULT 1,
    -- healthy | unhealthy | unknown
    health_state  TEXT NOT NULL DEFAULT 'unknown',
    latency_ms    INTEGER NOT NULL DEFAULT 0,
    last_checked  TEXT,
    last_error    TEXT,
    -- 中继自身接入 overlay 用的网络标识，用于与业务网络同网段转发
    network_name  TEXT NOT NULL DEFAULT '',
    join_token    TEXT NOT NULL DEFAULT '',
    created_at    TEXT NOT NULL,
    updated_at    TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_relay_nodes_region ON relay_nodes(region);

-- 子网路由：把节点背后的局域网网段发布到 overlay（对应官方 subnet-routes）。
CREATE TABLE IF NOT EXISTS subnet_routes (
    id            TEXT PRIMARY KEY,
    tenant_id     TEXT NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    network_id    TEXT NOT NULL REFERENCES networks(id) ON DELETE CASCADE,
    cidr          TEXT NOT NULL,
    via_node_id   TEXT REFERENCES nodes(id) ON DELETE CASCADE,
    description   TEXT NOT NULL DEFAULT '',
    enabled       INTEGER NOT NULL DEFAULT 1,
    created_at    TEXT NOT NULL,
    updated_at    TEXT NOT NULL,
    UNIQUE (network_id, cidr)
);

CREATE INDEX IF NOT EXISTS idx_subnet_routes_network ON subnet_routes(network_id);

-- 网络运行时配置（对应官方 networks/{id}/config）。
-- 主键即 network_id，一条网络一份配置。
CREATE TABLE IF NOT EXISTS network_configs (
    network_id                TEXT PRIMARY KEY REFERENCES networks(id) ON DELETE CASCADE,
    tenant_id                 TEXT NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    network_name              TEXT NOT NULL DEFAULT '',
    ipv4_cidr                 TEXT NOT NULL DEFAULT '',
    allow_relay               INTEGER NOT NULL DEFAULT 1,
    kcp_proxy_enabled         INTEGER NOT NULL DEFAULT 1,
    kcp_input_enabled         INTEGER NOT NULL DEFAULT 0,
    quic_proxy_enabled        INTEGER NOT NULL DEFAULT 0,
    quic_input_enabled        INTEGER NOT NULL DEFAULT 0,
    no_tun                    INTEGER NOT NULL DEFAULT 0,
    hole_punch_udp_enabled    INTEGER NOT NULL DEFAULT 1,
    hole_punch_tcp_enabled    INTEGER NOT NULL DEFAULT 1,
    disable_sym_hole_punching INTEGER NOT NULL DEFAULT 0,
    p2p_mode                  TEXT NOT NULL DEFAULT 'auto',
    proxy_forward_by_system   INTEGER NOT NULL DEFAULT 0,
    lazy_p2p                  INTEGER NOT NULL DEFAULT 0,
    need_p2p                  INTEGER NOT NULL DEFAULT 0,
    magic_dns_enabled         INTEGER NOT NULL DEFAULT 1,
    latency_first             INTEGER NOT NULL DEFAULT 0,
    userspace_stack           INTEGER NOT NULL DEFAULT 0,
    listener_protocols        TEXT NOT NULL DEFAULT '["tcp","udp"]',
    relay_protocol            TEXT NOT NULL DEFAULT 'udp',
    ttl_seconds               INTEGER NOT NULL DEFAULT 0,
    exit_nodes                TEXT NOT NULL DEFAULT '[]',
    updated_at                TEXT NOT NULL
);

-- 访问控制（ACL）草稿与已发布版本，对应官方 access-policy。
CREATE TABLE IF NOT EXISTS network_acl (
    network_id       TEXT PRIMARY KEY REFERENCES networks(id) ON DELETE CASCADE,
    tenant_id        TEXT NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    draft_rules      TEXT NOT NULL DEFAULT '[]',
    published_rules  TEXT NOT NULL DEFAULT '[]',
    draft_revision   INTEGER NOT NULL DEFAULT 0,
    published_revision INTEGER NOT NULL DEFAULT 0,
    draft_updated_at TEXT,
    published_at     TEXT,
    updated_at       TEXT NOT NULL
);

-- 设备码登录（RFC 8628），供 easytier-pro-installer 等 CLI 完成授权。
CREATE TABLE IF NOT EXISTS device_auth_codes (
    device_code    TEXT PRIMARY KEY,
    user_code      TEXT NOT NULL UNIQUE,
    user_id        TEXT REFERENCES users(id) ON DELETE CASCADE,
    tenant_id      TEXT,
    status         TEXT NOT NULL DEFAULT 'pending',
    interval       INTEGER NOT NULL DEFAULT 5,
    expires_at     TEXT NOT NULL,
    created_at     TEXT NOT NULL,
    approved_at    TEXT
);

CREATE TABLE IF NOT EXISTS oauth_tokens (
    token          TEXT PRIMARY KEY,
    user_id        TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    tenant_id      TEXT,
    expires_at     TEXT NOT NULL,
    created_at     TEXT NOT NULL
);

-- 服务穿透（对应官方 service-tunnels）。
-- tcp/udp 是下发到源节点的端口转发；http/ssh/rdp 由 Console 侧经 overlay 网关代理。
CREATE TABLE IF NOT EXISTS service_tunnels (
    id                TEXT PRIMARY KEY,
    tenant_id         TEXT NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    network_id        TEXT NOT NULL REFERENCES networks(id) ON DELETE CASCADE,
    source_node_id    TEXT REFERENCES nodes(id) ON DELETE SET NULL,
    type              TEXT NOT NULL DEFAULT 'http',
    name              TEXT NOT NULL,
    slug              TEXT NOT NULL DEFAULT '',
    target_type       TEXT NOT NULL DEFAULT 'node',
    node_id           TEXT,
    subnet_route_id   TEXT,
    target_host       TEXT NOT NULL DEFAULT '',
    target_scheme     TEXT NOT NULL DEFAULT 'http',
    target_port       INTEGER NOT NULL DEFAULT 0,
    source_port       INTEGER NOT NULL DEFAULT 0,
    bind_ip           TEXT NOT NULL DEFAULT '0.0.0.0',
    auth_mode         TEXT NOT NULL DEFAULT 'console',
    basic_auth_username TEXT NOT NULL DEFAULT '',
    basic_auth_password TEXT NOT NULL DEFAULT '',
    visibility        TEXT NOT NULL DEFAULT '{"mode":"all","tags":[],"member_ids":[]}',
    status            TEXT NOT NULL DEFAULT 'active',
    probe_status      TEXT NOT NULL DEFAULT 'unknown',
    probe_reason      TEXT NOT NULL DEFAULT '',
    probe_http_status INTEGER NOT NULL DEFAULT 0,
    probe_checked_at  TEXT,
    last_error        TEXT,
    created_by        TEXT NOT NULL DEFAULT '',
    created_at        TEXT NOT NULL,
    updated_at        TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_service_tunnels_tenant ON service_tunnels(tenant_id);
CREATE INDEX IF NOT EXISTS idx_service_tunnels_net ON service_tunnels(network_id);

-- 服务穿透的访问密钥（SSH 终端用），对齐官方 service-tunnels/ssh-key。
CREATE TABLE IF NOT EXISTS service_tunnel_ssh_key (
    tenant_id    TEXT PRIMARY KEY REFERENCES tenants(id) ON DELETE CASCADE,
    public_key   TEXT NOT NULL,
    private_key  TEXT NOT NULL,
    fingerprint  TEXT NOT NULL,
    created_at   TEXT NOT NULL,
    updated_at   TEXT NOT NULL
);

-- 支持工单（对应官方 support-tickets）。
CREATE TABLE IF NOT EXISTS support_tickets (
    id          TEXT PRIMARY KEY,
    tenant_id   TEXT NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id     TEXT NOT NULL DEFAULT '',
    subject     TEXT NOT NULL,
    category    TEXT NOT NULL DEFAULT 'other',
    status      TEXT NOT NULL DEFAULT 'open',
    priority    TEXT NOT NULL DEFAULT 'normal',
    body        TEXT NOT NULL DEFAULT '',
    created_at  TEXT NOT NULL,
    updated_at  TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_support_tickets_tenant ON support_tickets(tenant_id, created_at DESC);

-- 工单消息（工单详情里的对话记录）。
CREATE TABLE IF NOT EXISTS support_ticket_messages (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    ticket_id   TEXT NOT NULL REFERENCES support_tickets(id) ON DELETE CASCADE,
    author_type TEXT NOT NULL DEFAULT 'user',
    author_name TEXT NOT NULL DEFAULT '',
    body        TEXT NOT NULL,
    created_at  TEXT NOT NULL
);
