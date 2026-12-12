package consolecfg

import (
	"os"
	"strconv"
	"strings"
)

// Config 汇总 console 服务的全部运行参数（环境变量优先）。
type Config struct {
	Addr                     string
	DataDir                  string
	DBPath                   string
	Version                  string
	PublicURL                string
	BootstrapEmail           string
	BootstrapPassword        string
	BootstrapName            string
	DefaultRelayURLs         []string
	WebhookSecret            string
	ConfigServerURL          string // 下发给节点的配置服务器地址，如 tcp://42.193.122.117:22020
	ConfigServerAPI          string // 配置服务器 internal REST API 基址，如 http://127.0.0.1:11211
	InternalAuthToken        string // 与 easytier-web --internal-auth-token 保持一致
	PathPrefix               string // 反向代理子路径，如 /console；为空表示根路径
	TrustProxy               bool   // 是否信任 X-Forwarded-* 头
	ClientVersion            string // 下发给安装器的 easytier 客户端版本
	OverlaySocks5            string // overlay 网关（easytier-core --socks5），如 127.0.0.1:11080
	ServiceTunnelDomain      string // 服务穿透公开域名后缀，如 tunnels.example.com
	ServiceTunnelGatewayHost string // tcp/udp 穿透对外展示的主机名
	WireGuardEndpoint        string // 公网 WireGuard 入口，如 vpn.example.com:22022
	WireGuardCIDR            string // 分配给 WireGuard 客户端的地址池
}

func Load() *Config {
	c := &Config{
		Addr:                     env("CONSOLE_ADDR", ":8080"),
		DataDir:                  env("CONSOLE_DATA_DIR", "./data"),
		Version:                  env("CONSOLE_VERSION", "1.0.0-private"),
		PublicURL:                env("CONSOLE_PUBLIC_URL", "http://127.0.0.1:8080"),
		BootstrapEmail:           env("CONSOLE_BOOTSTRAP_EMAIL", "admin@example.com"),
		BootstrapPassword:        env("CONSOLE_BOOTSTRAP_PASSWORD", "admin12345"),
		BootstrapName:            env("CONSOLE_BOOTSTRAP_NAME", "管理员"),
		WebhookSecret:            env("CONSOLE_WEBHOOK_SECRET", ""),
		ConfigServerURL:          env("CONSOLE_CONFIG_SERVER_URL", "tcp://127.0.0.1:22020"),
		ConfigServerAPI:          env("CONSOLE_CONFIG_SERVER_API", "http://127.0.0.1:11211"),
		InternalAuthToken:        env("CONSOLE_INTERNAL_AUTH_TOKEN", ""),
		PathPrefix:               normalizePrefix(env("CONSOLE_PATH_PREFIX", "")),
		TrustProxy:               env("CONSOLE_TRUST_PROXY", "true") != "false",
		ClientVersion:            env("CONSOLE_CLIENT_VERSION", "2.6.4"),
		OverlaySocks5:            env("CONSOLE_OVERLAY_SOCKS5", ""),
		ServiceTunnelDomain:      env("CONSOLE_SERVICE_TUNNEL_DOMAIN", ""),
		ServiceTunnelGatewayHost: env("CONSOLE_SERVICE_TUNNEL_HOST", ""),
		WireGuardEndpoint:        env("CONSOLE_WIREGUARD_ENDPOINT", ""),
		WireGuardCIDR:            env("CONSOLE_WIREGUARD_CIDR", "10.21.0.0/24"),
	}
	c.DBPath = env("CONSOLE_DB", c.DataDir+"/console.db")
	if v := os.Getenv("CONSOLE_DEFAULT_RELAY_URLS"); v != "" {
		for _, s := range strings.Split(v, ",") {
			if s = strings.TrimSpace(s); s != "" {
				c.DefaultRelayURLs = append(c.DefaultRelayURLs, s)
			}
		}
	}
	return c
}

func normalizePrefix(p string) string {
	p = strings.TrimSpace(p)
	if p == "" || p == "/" {
		return ""
	}
	if !strings.HasPrefix(p, "/") {
		p = "/" + p
	}
	return strings.TrimRight(p, "/")
}

func env(k, def string) string {
	if v, ok := os.LookupEnv(k); ok && v != "" {
		return v
	}
	return def
}

func envInt(k string, def int) int {
	if v, ok := os.LookupEnv(k); ok {
		if n, err := strconv.Atoi(v); err == nil {
			return n
		}
	}
	return def
}

var _ = envInt
