package store

import (
	"database/sql"
	"time"
)

// Relay 表示一台自建中继节点。
type Relay struct {
	ID        string `json:"id"`
	Name      string `json:"name"`
	Address   string `json:"address"`   // 公网可达地址，如 42.193.122.117
	Protocol  string `json:"protocol"`  // tcp/udp/ws
	Port      int    `json:"port"`      // 中继监听端口，默认 11010
	Network   string `json:"network"`   // 中继所在网络标识（可选，用于白名单）
	Region    string `json:"region"`
	CreatedAt string `json:"created_at"`
	UpdatedAt string `json:"updated_at"`
}

func (s *Store) CreateRelay(name, address, protocol string, port int, network, region string) (*Relay, error) {
	id := NewID()
	t := now()
	_, err := s.DB.Exec(`INSERT INTO relays(id,name,address,protocol,port,network,region,created_at,updated_at)
		VALUES(?,?,?,?,?,?,?,?,?)`, id, name, address, protocol, port, network, region, t, t)
	if err != nil {
		return nil, err
	}
	return s.GetRelay(id)
}

func (s *Store) GetRelay(id string) (*Relay, error) {
	r := &Relay{}
	err := s.DB.QueryRow(`SELECT id,name,address,protocol,port,network,region,created_at,updated_at FROM relays WHERE id=?`, id).
		Scan(&r.ID, &r.Name, &r.Address, &r.Protocol, &r.Port, &r.Network, &r.Region, &r.CreatedAt, &r.UpdatedAt)
	if err == sql.ErrNoRows {
		return nil, nil
	}
	return r, err
}

func (s *Store) ListRelays() ([]Relay, error) {
	rows, err := s.DB.Query(`SELECT id,name,address,protocol,port,network,region,created_at,updated_at FROM relays ORDER BY created_at`)
	if err != nil {
		return nil, err
	}
	defer rows.Close()
	var out []Relay
	for rows.Next() {
		var r Relay
		if err := rows.Scan(&r.ID, &r.Name, &r.Address, &r.Protocol, &r.Port, &r.Network, &r.Region, &r.CreatedAt, &r.UpdatedAt); err != nil {
			return nil, err
		}
		out = append(out, r)
	}
	return out, rows.Err()
}

func (s *Store) DeleteRelay(id string) error {
	_, err := s.DB.Exec(`DELETE FROM relays WHERE id=?`, id)
	return err
}

func (s *Store) RelayURL(r *Relay) string {
	return r.Protocol + "://" + r.Address + ":" + itoa(r.Port)
}

func itoa(n int) string {
	if n == 0 {
		return "0"
	}
	var b [12]byte
	i := len(b)
	for n > 0 {
		i--
		b[i] = byte('0' + n%10)
		n /= 10
	}
	return string(b[i:])
}

var _ = time.Now
