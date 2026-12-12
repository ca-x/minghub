package store

// 与官方 console 的 JSON 字段保持一致，前端可直接复用其数据契约。

type User struct {
	ID              string  `json:"id"`
	Email           string  `json:"email"`
	DisplayName     string  `json:"display_name"`
	Locale          string  `json:"locale"`
	IsPlatformAdmin bool    `json:"is_platform_admin"`
	AccountType     string  `json:"account_type"`
	IsSubaccount    bool    `json:"is_subaccount"`
	ParentUserID    *string `json:"-"`
	State           string  `json:"-"`
	PasswordHash    string  `json:"-"`
}

type Tenant struct {
	ID                   string   `json:"id"`
	Name                 string   `json:"name"`
	Slug                 string   `json:"slug"`
	Plan                 string   `json:"plan"`
	CreatedByUserID      string   `json:"created_by_user_id"`
	JoinPolicy           string   `json:"join_policy"`
	DefaultMemberRole    string   `json:"default_member_role"`
	PersonalWorkspace    bool     `json:"personal_workspace"`
	MaxNodes             int      `json:"max_nodes"`
	MaxNetworks          int      `json:"max_networks"`
	MaxMembers           int      `json:"max_members_per_workspace"`
	MaxSubnetRoutes      int      `json:"max_subnet_routes"`
	RelayBandwidthLimit  int64    `json:"relay_bandwidth_limit"`
	IncludedRelayTraffic int64    `json:"included_relay_traffic_bytes"`
	CreatedAt            string   `json:"created_at"`
	UpdatedAt            string   `json:"updated_at"`
	Features             []string `json:"features"`
	// 冗余计数，列表页直接使用
	NetworkCount int `json:"-"`
	DeviceCount  int `json:"-"`
}

type Member struct {
	TenantID     string   `json:"tenant_id"`
	UserID       string   `json:"user_id"`
	Role         string   `json:"role"`
	IsCustomized bool     `json:"is_customized"`
	Capabilities []string `json:"capabilities"`
	IsOwner      bool     `json:"is_owner"`
	User         *User    `json:"user,omitempty"`
}

type EnrollmentKey struct {
	ID              string   `json:"id"`
	TenantID        string   `json:"tenant_id"`
	OwnerUserID     string   `json:"owner_user_id"`
	DisplayName     string   `json:"display_name"`
	KeyCode         string   `json:"key_code"`
	IsMemberDefault bool     `json:"is_member_default"`
	Reusable        bool     `json:"reusable"`
	PreApproved     bool     `json:"pre_approved"`
	Revoked         bool     `json:"revoked"`
	RevokedAt       *string  `json:"revoked_at"`
	ExpiresAt       *string  `json:"expires_at"`
	UsedCount       int      `json:"used_count"`
	CreatedAt       string   `json:"created_at"`
	Tags            []string `json:"tags"`
	LifecycleState  string   `json:"lifecycle_state"`
}

type DevicePermissions struct {
	CanManageDevice bool `json:"can_manage_device"`
	CanShare        bool `json:"can_share"`
	CanManageNodes  bool `json:"can_manage_nodes"`
}

type Device struct {
	Permissions         DevicePermissions `json:"permissions"`
	ID                  string            `json:"id"`
	TenantID            string            `json:"tenant_id"`
	OwnerUserID         string            `json:"owner_user_id"`
	EnrollmentKeyID     *string           `json:"enrollment_key_id"`
	EnrollmentKeyName   *string           `json:"enrollment_key_name"`
	PublicIP            *string           `json:"public_ip"`
	MachineID           string            `json:"machine_id"`
	DisplayName         *string           `json:"display_name"`
	Tags                []string          `json:"tags"`
	Hostname            string            `json:"hostname"`
	OS                  string            `json:"os"`
	OSVersion           string            `json:"os_version"`
	OSDistribution      string            `json:"os_distribution"`
	Version             string            `json:"version"`
	ApprovalState       string            `json:"approval_state"`
	ConnectivityState   string            `json:"connectivity_state"`
	LifecycleState      string            `json:"lifecycle_state"`
	DesiredState        string            `json:"desired_state"`
	ActiveInstanceCount int               `json:"active_instance_count"`
	Usage24hBytes       int64             `json:"usage_24h_bytes"`
	RelayUsage24hBytes  int64             `json:"relay_usage_24h_bytes"`
	LastSeen            *string           `json:"last_seen"`
	CreatedAt           string            `json:"created_at"`
	UpdatedAt           string            `json:"updated_at"`
}

type Network struct {
	ID             string   `json:"id"`
	TenantID       string   `json:"tenant_id"`
	Name           string   `json:"name"`
	NetworkName    string   `json:"network_name"`
	IPv4CIDR       string   `json:"ipv4_cidr"`
	DNSSuffix      *string  `json:"dns_suffix"`
	RelayURLs      []string `json:"relay_urls"`
	NoTun          bool     `json:"no_tun"`
	EnableExitNode bool     `json:"enable_exit_node"`
	LifecycleState string   `json:"lifecycle_state"`
	InstanceCount  int      `json:"instance_count"`
	CreatedAt      string   `json:"created_at"`
	UpdatedAt      string   `json:"updated_at"`
}

type Node struct {
	ID                 string         `json:"id"`
	DisplayName        *string        `json:"display_name"`
	TenantID           string         `json:"tenant_id"`
	NetworkID          string         `json:"network_id"`
	DeviceID           string         `json:"device_id"`
	MachineID          string         `json:"machine_id"`
	InstanceID         string         `json:"instance_id"`
	Hostname           string         `json:"hostname"`
	IPv4Addr           string         `json:"ipv4_addr"`
	OS                 string         `json:"os"`
	OSVersion          string         `json:"os_version"`
	OSDistribution     string         `json:"os_distribution"`
	Version            string         `json:"version"`
	Status             string         `json:"status"`
	LifecycleState     string         `json:"lifecycle_state"`
	Usage24hBytes      int64          `json:"usage_24h_bytes"`
	RelayUsage24hBytes int64          `json:"relay_usage_24h_bytes"`
	CreatedAt          string         `json:"created_at"`
	UpdatedAt          string         `json:"updated_at"`
	CurrentOperationID *string        `json:"current_operation_id"`
	NodeOperation      *NodeOperation `json:"node_operation,omitempty"`
	LastOperationError *string        `json:"last_operation_error"`
}

type NodeOperation struct {
	ID            string  `json:"id"`
	Status        string  `json:"status"`
	Phase         string  `json:"phase"`
	WaitReason    *string `json:"wait_reason"`
	NextAttemptAt *string `json:"next_attempt_at"`
	LastError     *string `json:"last_error"`
}

type AuditLog struct {
	ID           int64   `json:"id"`
	TenantID     string  `json:"tenant_id"`
	ActorID      *string `json:"actor_id"`
	ActorType    string  `json:"actor_type"`
	Action       string  `json:"action"`
	ResourceType string  `json:"resource_type"`
	ResourceID   string  `json:"resource_id"`
	Details      any     `json:"details"`
	IPAddress    *string `json:"ip_address"`
	CreatedAt    string  `json:"created_at"`
}

type Invite struct {
	ID        string `json:"id"`
	TenantID  string `json:"tenant_id"`
	Email     string `json:"email"`
	Role      string `json:"role"`
	State     string `json:"state"`
	InvitedBy string `json:"invited_by"`
	CreatedAt string `json:"created_at"`
}
