package api

import (
	"encoding/json"
	"net"
	"net/http"
	"strconv"
	"sync"
	"time"

	"github.com/gorilla/websocket"
	"golang.org/x/crypto/ssh"
)

// 浏览器内 SSH 终端：WebSocket 前端 <-> Console <-> (socks5 网关) <-> 目标 SSH。
// SSH 认证优先使用服务穿透统一密钥（服务端持有的私钥），
// 目标机把该公钥写进 authorized_keys 后即可免密登录，与官方“SSH 终端”一致。

var sshUpgrader = websocket.Upgrader{
	ReadBufferSize:  32 * 1024,
	WriteBufferSize: 32 * 1024,
	CheckOrigin:     func(r *http.Request) bool { return true },
}

// handleServiceTunnelTerminal: GET /tenants/:tid/service-tunnels/:id/terminal (WebSocket)
func (a *API) handleServiceTunnelTerminal(w http.ResponseWriter, r *http.Request) {
	tid, id := r.PathValue("tid"), r.PathValue("id")
	t, err := a.Store.GetServiceTunnel(tid, id)
	if err != nil || t == nil {
		http.Error(w, "service tunnel not found", http.StatusNotFound)
		return
	}
	if t.Type != "ssh" {
		http.Error(w, "not an ssh tunnel", http.StatusBadRequest)
		return
	}
	ws, err := sshUpgrader.Upgrade(w, r, nil)
	if err != nil {
		return
	}
	defer ws.Close()

	conn, err := a.dialOverlay(t.NetworkID, t.TargetHost, t.TargetPort, 10*time.Second)
	if err != nil {
		_ = ws.WriteJSON(map[string]any{"type": "error", "message": "无法连接目标: " + err.Error()})
		return
	}
	defer conn.Close()

	// 认证方式：统一密钥（私钥）优先；未配置密钥时退回密码（前端首帧下发）。
	var auths []ssh.AuthMethod
	key, _ := a.Store.GetServiceTunnelSSHKey(tid)
	if key != nil && key.Configured && key.PrivateKey != "" {
		if signer, err := ssh.ParsePrivateKey([]byte(key.PrivateKey)); err == nil {
			auths = append(auths, ssh.PublicKeys(signerAlgorithms(signer)...))
		}
	}

	type authMsg struct {
		Type     string `json:"type"`
		Username string `json:"username"`
		Password string `json:"password"`
		Cols     int    `json:"cols"`
		Rows     int    `json:"rows"`
	}
	// 首帧由前端发送用户名/密码/终端尺寸。
	_ = ws.SetReadDeadline(time.Now().Add(20 * time.Second))
	var first authMsg
	if err := ws.ReadJSON(&first); err != nil {
		return
	}
	_ = ws.SetReadDeadline(time.Time{})
	user := first.Username
	if user == "" {
		user = "root"
	}
	if first.Password != "" {
		auths = append(auths, ssh.Password(first.Password))
		auths = append(auths, ssh.KeyboardInteractive(func(_, _ string, questions []string, echos []bool) ([]string, error) {
			ans := make([]string, len(questions))
			for i := range questions {
				ans[i] = first.Password
			}
			return ans, nil
		}))
	}

	cfg := &ssh.ClientConfig{
		User:            user,
		Auth:            auths,
		HostKeyCallback: ssh.InsecureIgnoreHostKey(),
		Timeout:         10 * time.Second,
	}
	cc, chans, reqs, err := ssh.NewClientConn(conn, net.JoinHostPort(t.TargetHost, strconv.Itoa(t.TargetPort)), cfg)
	if err != nil {
		_ = ws.WriteJSON(map[string]any{"type": "error", "message": "SSH 认证失败: " + err.Error()})
		return
	}
	client := ssh.NewClient(cc, chans, reqs)
	defer client.Close()

	session, err := client.NewSession()
	if err != nil {
		_ = ws.WriteJSON(map[string]any{"type": "error", "message": err.Error()})
		return
	}
	defer session.Close()

	cols, rows := first.Cols, first.Rows
	if cols <= 0 {
		cols = 120
	}
	if rows <= 0 {
		rows = 32
	}
	_ = session.RequestPty("xterm-256color", rows, cols, ssh.TerminalModes{
		ssh.ECHO:          1,
		ssh.TTY_OP_ISPEED: 14400,
		ssh.TTY_OP_OSPEED: 14400,
	})
	stdin, err := session.StdinPipe()
	if err != nil {
		_ = ws.WriteJSON(map[string]any{"type": "error", "message": err.Error()})
		return
	}
	stdout, err := session.StdoutPipe()
	if err != nil {
		_ = ws.WriteJSON(map[string]any{"type": "error", "message": err.Error()})
		return
	}
	stderr, _ := session.StderrPipe()
	if err := session.Shell(); err != nil {
		_ = ws.WriteJSON(map[string]any{"type": "error", "message": err.Error()})
		return
	}

	var writeMu sync.Mutex
	writeWS := func(v any) error {
		writeMu.Lock()
		defer writeMu.Unlock()
		return ws.WriteJSON(v)
	}
	_ = writeWS(map[string]any{"type": "ready"})

	// 目标输出 -> 前端
	pump := func(r interface{ Read([]byte) (int, error) }) {
		buf := make([]byte, 16*1024)
		for {
			n, err := r.Read(buf)
			if n > 0 {
				_ = writeWS(map[string]any{"type": "data", "data": string(buf[:n])})
			}
			if err != nil {
				return
			}
		}
	}
	go pump(stdout)
	if stderr != nil {
		go pump(stderr)
	}

	// 前端输入 -> 目标；支持 resize/close 控制帧
	for {
		_, raw, err := ws.ReadMessage()
		if err != nil {
			return
		}
		var msg struct {
			Type string `json:"type"`
			Data string `json:"data"`
			Cols int    `json:"cols"`
			Rows int    `json:"rows"`
		}
		if json.Unmarshal(raw, &msg) != nil {
			continue
		}
		switch msg.Type {
		case "input":
			_, _ = stdin.Write([]byte(msg.Data))
		case "resize":
			if msg.Cols > 0 && msg.Rows > 0 {
				_ = session.WindowChange(msg.Rows, msg.Cols)
			}
		case "close":
			return
		}
	}
}

// signerAlgorithms 让 RSA 密钥同时声明 SHA-2 签名算法。
// 新版 OpenSSH 默认关闭 ssh-rsa（SHA-1），只保留 ssh-rsa 会被服务端拒绝。
func signerAlgorithms(signer ssh.Signer) []ssh.Signer {
	if signer.PublicKey().Type() != ssh.KeyAlgoRSA {
		return []ssh.Signer{signer}
	}
	out := []ssh.Signer{signer}
	for _, alg := range []string{ssh.KeyAlgoRSASHA256, ssh.KeyAlgoRSASHA512} {
		if s, err := ssh.NewSignerWithAlgorithms(signer.(ssh.AlgorithmSigner), []string{alg}); err == nil {
			out = append(out, s)
		}
	}
	return out
}
