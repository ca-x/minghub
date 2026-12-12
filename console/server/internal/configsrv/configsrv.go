// Package configsrv 访问 easytier-web 的 internal REST API（X-Internal-Auth 鉴权），
// 用于获取在线会话、下发/查询节点运行时信息。对应官方 console 的 infra 通道。
package configsrv

import (
	"bytes"
	"encoding/json"
	"fmt"
	"io"
	"net/http"
	"time"
)

type Client struct {
	BaseURL string
	Token   string
	HTTP    *http.Client
}

func New(baseURL, token string) *Client {
	return &Client{
		BaseURL: baseURL,
		Token:   token,
		HTTP:    &http.Client{Timeout: 10 * time.Second},
	}
}

// Enabled 表示 internal API 是否已配置（未配置则相关功能降级）。
func (c *Client) Enabled() bool {
	return c != nil && c.BaseURL != "" && c.Token != ""
}

// Session 对应 easytier-web 的 StorageToken。
type Session struct {
	Token     string `json:"token"`
	ClientURL string `json:"client_url"`
	MachineID string `json:"machine_id"`
	UserID    int64  `json:"user_id"`
}

func (c *Client) do(method, path string, body any, out any) error {
	if !c.Enabled() {
		return fmt.Errorf("config server internal api not configured")
	}
	var rdr io.Reader
	if body != nil {
		b, err := json.Marshal(body)
		if err != nil {
			return err
		}
		rdr = bytes.NewReader(b)
	}
	req, err := http.NewRequest(method, c.BaseURL+path, rdr)
	if err != nil {
		return err
	}
	req.Header.Set("X-Internal-Auth", c.Token)
	if body != nil {
		req.Header.Set("Content-Type", "application/json")
	}
	resp, err := c.HTTP.Do(req)
	if err != nil {
		return err
	}
	defer resp.Body.Close()
	data, _ := io.ReadAll(io.LimitReader(resp.Body, 4<<20))
	if resp.StatusCode >= 300 {
		return fmt.Errorf("config server %s %s: %d %s", method, path, resp.StatusCode, string(data))
	}
	if out != nil && len(data) > 0 {
		return json.Unmarshal(data, out)
	}
	return nil
}

// ListSessions 返回配置服务器当前持有的全部在线会话。
func (c *Client) ListSessions() ([]Session, error) {
	var out []Session
	if err := c.do(http.MethodGet, "/api/internal/sessions", nil, &out); err != nil {
		return nil, err
	}
	return out, nil
}

// DisconnectSession 主动断开某用户某机器的配置通道（用于“踢下线”）。
func (c *Client) DisconnectSession(userID int64, machineID string) error {
	return c.do(http.MethodDelete,
		fmt.Sprintf("/api/internal/users/%d/sessions/%s", userID, machineID), nil, nil)
}

// ProxyRPC 经由配置服务器向指定机器的 easytier-core 发起 RPC，
// service/method 形如 api.instance.PeerManageRpcService / show_node_info。
func (c *Client) ProxyRPC(userID int64, machineID, service, method string, payload any) (json.RawMessage, error) {
	body := map[string]any{"service_name": service, "method_name": method, "payload": payload}
	var out json.RawMessage
	err := c.do(http.MethodPost,
		fmt.Sprintf("/api/internal/users/%d/machines/%s/proxy-rpc", userID, machineID), body, &out)
	return out, err
}

// ListMachines 返回某用户的机器列表（含网络实例数量）。
func (c *Client) ListMachines(userID int64) (json.RawMessage, error) {
	var out json.RawMessage
	err := c.do(http.MethodGet, fmt.Sprintf("/api/internal/users/%d/machines", userID), nil, &out)
	return out, err
}
