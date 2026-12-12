package netcfg

import "github.com/easytier/private-console/server/internal/store"

// PortForwards 把服务穿透中的 tcp/udp 记录转成 easytier 的 port_forwards（PB JSON 形式）。
// 注意：managed network config 里的 port_forwards 使用 api_manage.PortForwardConfig
// （bind_ip/bind_port/dst_ip/dst_port/proto 五个字符串/数字字段），
// 不是 common.proto 的 SocketAddr 结构。
func PortForwards(list []store.ServiceTunnel) []map[string]any {
	out := make([]map[string]any, 0, len(list))
	for _, t := range list {
		if t.Type != "tcp" && t.Type != "udp" {
			continue
		}
		out = append(out, map[string]any{
			"bind_ip":   t.BindIP,
			"bind_port": t.SourcePort,
			"dst_ip":    t.TargetHost,
			"dst_port":  t.TargetPort,
			"proto":     t.Type,
		})
	}
	return out
}

// 仅用于文档：api_manage.PortForwardConfig = {bind_ip string, bind_port uint32,
// dst_ip string, dst_port uint32, proto string}。
