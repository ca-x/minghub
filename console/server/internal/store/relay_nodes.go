package store

import (
	"database/sql"
	"encoding/json"
	"strconv"
	"strings"
)

// RelayNode 对应官方 console 的 admin/infra/relay-nodes 资源。
// 它是平台级（跨工作区）的公共基础设施，由平台管理员维护。
type RelayNode struct {
	ID           string   `json:"id"`
	Name         string   `json:"name"`
	Region       string   `json:"region"`
	Host         string   `json:"host"`
	RelayPort    int      `json:"relay_port"`
	WSPort       int      `json:"ws_port"`
	Protocols    []string `json:"protocols"`
	Enabled      bool     `json:"enabled"`
	HealthState  string   `json:"health_state"`
	LatencyMS    int64    `json:"latency_ms"`
	LastChecked  *string  `json:"last_checked"`
	LastError    *string  `json:"last_error"`
	NetworkName  string   `json:"network_name"`
	CreatedAt    string   `json:"created_at"`
	UpdatedAt    string   `json:"updated_at"`
	// 派生字段：供前端直接渲染
	RelayURL   string `json:"relay_url"`
	WSSURL     string `json:"ws_url"`
	HealthHint string `json:"health_hint"`
}

const relayNodeCols = `id,name,region,host,relay_port,ws_port,protocols,enabled,health_state,latency_ms,
	last_checked,last_error,network_name,created_at,updated_at`

func scanRelayNode(scan func(...any) error) (*RelayNode, error) {
	r := &RelayNode{}
	var protocols string
	var enabled int
	var lastChecked, lastErr sql.NullString
	err := scan(&r.ID, &r.Name, &r.Region, &r.Host, &r.RelayPort, &r.WSPort, &protocols, &enabled,
		&r.HealthState, &r.LatencyMS, &lastChecked, &lastErr, &r.NetworkName, &r.CreatedAt, &r.UpdatedAt)
	if err == sql.ErrNoRows {
		return nil, nil
	}
	if err != nil {
		return nil, err
	}
	r.Protocols = parseArr(protocols)
	r.Enabled = enabled != 0
	if lastChecked.Valid {
		r.LastChecked = &lastChecked.String
	}
	if lastErr.Valid {
		r.LastError = &lastErr.String
	}
	r.RelayURL = primaryListenURL(r)
	if r.WSPort > 0 {
		scheme := "ws"
		for _, p := range r.Protocols {
			if strings.EqualFold(strings.TrimSpace(p), "wss") {
				scheme = "wss"
			}
		}
		r.WSSURL = scheme + "://" + r.Host + ":" + strconv.Itoa(r.WSPort)
	}
	switch {
	case !r.Enabled:
		r.HealthHint = "已停用"
	case r.HealthState == "healthy":
		r.HealthHint = "可用"
	case r.HealthState == "unhealthy":
		r.HealthHint = "不可达"
	case r.HealthState == "unknown":
		r.HealthHint = "无法主动探测（非 TCP 协议）"
	default:
		r.HealthHint = "未探测"
	}
	return r, nil
}

func (s *Store) ListRelayNodes() ([]RelayNode, error) {
	rows, err := s.DB.Query(`SELECT ` + relayNodeCols + ` FROM relay_nodes ORDER BY region,name`)
	if err != nil {
		return nil, err
	}
	defer rows.Close()
	out := []RelayNode{}
	for rows.Next() {
		r, err := scanRelayNode(rows.Scan)
		if err != nil {
			return nil, err
		}
		out = append(out, *r)
	}
	return out, rows.Err()
}

func (s *Store) GetRelayNode(id string) (*RelayNode, error) {
	row := s.DB.QueryRow(`SELECT `+relayNodeCols+` FROM relay_nodes WHERE id=?`, id)
	return scanRelayNode(row.Scan)
}

// RelayNodeInput 是创建/更新中继节点的入参。
type RelayNodeInput struct {
	Name        string
	Region      string
	Host        string
	RelayPort   int
	WSPort      int
	Protocols   []string
	Enabled     *bool
	NetworkName string
}

func (in *RelayNodeInput) normalize() {
	in.Name = strings.TrimSpace(in.Name)
	in.Region = strings.TrimSpace(in.Region)
	in.Host = strings.TrimSpace(in.Host)
	if in.RelayPort == 0 {
		in.RelayPort = 11010
	}
	if len(in.Protocols) == 0 {
		// 官方同一网络的中继一次只启用一种协议，默认 UDP。
		in.Protocols = []string{"udp"}
	}
}

func (s *Store) CreateRelayNode(in RelayNodeInput) (*RelayNode, error) {
	in.normalize()
	id := NewID()
	t := now()
	enabled := 1
	if in.Enabled != nil && !*in.Enabled {
		enabled = 0
	}
	_, err := s.DB.Exec(`INSERT INTO relay_nodes(id,name,region,host,relay_port,ws_port,protocols,enabled,
		health_state,latency_ms,network_name,join_token,created_at,updated_at)
		VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?)`,
		id, in.Name, in.Region, in.Host, in.RelayPort, in.WSPort, jsonArr(in.Protocols), enabled,
		"unknown", 0, in.NetworkName, RandomToken(16), t, t)
	if err != nil {
		return nil, err
	}
	return s.GetRelayNode(id)
}

func (s *Store) UpdateRelayNode(id string, in RelayNodeInput) (*RelayNode, error) {
	in.normalize()
	cur, err := s.GetRelayNode(id)
	if err != nil {
		return nil, err
	}
	if cur == nil {
		return nil, nil
	}
	enabled := 1
	if in.Enabled != nil {
		if !*in.Enabled {
			enabled = 0
		}
	} else if cur.Enabled {
		enabled = 1
	}
	_, err = s.DB.Exec(`UPDATE relay_nodes SET name=?,region=?,host=?,relay_port=?,ws_port=?,protocols=?,
		enabled=?,network_name=?,updated_at=? WHERE id=?`,
		in.Name, in.Region, in.Host, in.RelayPort, in.WSPort, jsonArr(in.Protocols), enabled, in.NetworkName, now(), id)
	if err != nil {
		return nil, err
	}
	return s.GetRelayNode(id)
}

func (s *Store) DeleteRelayNode(id string) error {
	_, err := s.DB.Exec(`DELETE FROM relay_nodes WHERE id=?`, id)
	return err
}

func (s *Store) SetRelayNodeHealth(id, state string, latencyMS int64, errMsg string) error {
	var e any
	if errMsg != "" {
		e = errMsg
	}
	_, err := s.DB.Exec(`UPDATE relay_nodes SET health_state=?,latency_ms=?,last_checked=?,last_error=?,updated_at=? WHERE id=?`,
		state, latencyMS, now(), e, now(), id)
	return err
}

// ListenerURLs 按协议生成中继监听地址。官方同一网络的中继一次只启用一种协议：
// UDP 最省开销且对 NAT 友好，TCP 兼容性最好，WSS 走反代 TLS，QUIC 适合高丢包链路。
func (r *RelayNode) ListenerURLs() []string {
	port := strconv.Itoa(r.RelayPort)
	wssPort := strconv.Itoa(r.WSPort)
	if r.WSPort <= 0 {
		wssPort = port
	}
	seen := map[string]bool{}
	out := []string{}
	add := func(u string) {
		if !seen[u] {
			seen[u] = true
			out = append(out, u)
		}
	}
	for _, p := range r.Protocols {
		switch strings.ToLower(strings.TrimSpace(p)) {
		case "udp":
			add("udp://0.0.0.0:" + port)
		case "tcp":
			add("tcp://0.0.0.0:" + port)
		case "ws":
			add("ws://0.0.0.0:" + wssPort)
		case "wss":
			add("wss://0.0.0.0:" + wssPort)
		case "quic":
			add("quic://0.0.0.0:" + port)
		}
	}
	if len(out) == 0 {
		add("udp://0.0.0.0:" + port)
		add("tcp://0.0.0.0:" + port)
	}
	return out
}

// primaryListenURL 返回该中继对外主用地址，与 ListenerURLs 的主协议保持一致。
func primaryListenURL(r *RelayNode) string {
	proto := "udp"
	if len(r.Protocols) > 0 {
		proto = strings.ToLower(strings.TrimSpace(r.Protocols[0]))
	}
	port := r.RelayPort
	if (proto == "ws" || proto == "wss") && r.WSPort > 0 {
		port = r.WSPort
	}
	return proto + "://" + r.Host + ":" + strconv.Itoa(port)
}

func (s *Store) RelayNodeJoinToken(id string) (string, error) {
	var tok string
	err := s.DB.QueryRow(`SELECT join_token FROM relay_nodes WHERE id=?`, id).Scan(&tok)
	if err == sql.ErrNoRows {
		return "", nil
	}
	return tok, err
}

// RelayNodeConfigTOML 生成中继节点 easytier-core 的启动配置。
func RelayNodeConfigTOML(r *RelayNode, networkSecret string, peers []string) string {
	network := r.NetworkName
	if network == "" {
		network = "et-relay-" + r.Region
	}
	secret := networkSecret
	if secret == "" {
		secret = "REPLACE_WITH_LONG_RANDOM_SECRET"
	}
	listeners := r.ListenerURLs()
	lb, _ := json.Marshal(listeners)
	pb, _ := json.Marshal(peers)
	body := "listeners = " + string(lb) + "\n\n"
	body += "[network_identity]\nnetwork_name = " + strconv.Quote(network) + "\nnetwork_secret = " + strconv.Quote(secret) + "\n\n"
	// relay_network_whitelist="*" 会被当成字面量网络名导致握手失败，私有模式关闭即可承载任意网络。
	body += "[flags]\nrelay_all_peer_rpc = true\nprivate_mode = false\nno_tun = true\n"
	if len(peers) > 0 {
		body += "\n[peer]\npeers = " + string(pb) + "\n"
	}
	return body
}
