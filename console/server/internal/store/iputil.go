package store

import (
	"encoding/binary"
	"encoding/json"
	"fmt"
	"net"
)

func jsonMarshal(v any) ([]byte, error) { return json.Marshal(v) }

func jsonAny(s string) any {
	var v any
	if err := json.Unmarshal([]byte(s), &v); err != nil {
		return map[string]any{}
	}
	return v
}

// parseCIDR 返回网络基址（uint32）与可容纳主机数。
func parseCIDR(cidr string) (uint32, int, error) {
	_, ipnet, err := net.ParseCIDR(cidr)
	if err != nil {
		return 0, 0, fmt.Errorf("invalid cidr %q: %w", cidr, err)
	}
	ones, bits := ipnet.Mask.Size()
	if bits != 32 {
		return 0, 0, fmt.Errorf("only IPv4 cidr supported: %q", cidr)
	}
	if ones > 30 {
		return 0, 0, fmt.Errorf("cidr too small: %q", cidr)
	}
	base := binary.BigEndian.Uint32(ipnet.IP.To4())
	size := 1 << (32 - ones)
	return base, size, nil
}

func ipFromBase(base uint32, host int) string {
	b := make([]byte, 4)
	binary.BigEndian.PutUint32(b, base+uint32(host))
	return net.IP(b).String()
}
