package api

import (
	"context"
	"crypto/tls"
	"crypto/x509"
	"net"
	"strconv"
	"testing"
	"time"

	"github.com/easytier/private-console/server/internal/store"
)

// startWSSTestServer 起一个只回 101 的 TLS 服务，用于验证 wss 探测路径。
func startWSSTestServer(t *testing.T) (host string, port int, certPEM []byte, stop func()) {
	t.Helper()
	cert, err := tls.X509KeyPair([]byte(testCertPEM), []byte(testKeyPEM))
	if err != nil {
		t.Fatalf("load cert: %v", err)
	}
	ln, err := tls.Listen("tcp", "127.0.0.1:0", &tls.Config{Certificates: []tls.Certificate{cert}})
	if err != nil {
		t.Fatalf("listen: %v", err)
	}
	done := make(chan struct{})
	go func() {
		for {
			conn, err := ln.Accept()
			if err != nil {
				close(done)
				return
			}
			go func(c net.Conn) {
				defer c.Close()
				buf := make([]byte, 1024)
				_ = c.SetReadDeadline(time.Now().Add(2 * time.Second))
				if _, err := c.Read(buf); err != nil {
					return
				}
				_, _ = c.Write([]byte("HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\r\n"))
			}(conn)
		}
	}()
	addr := ln.Addr().(*net.TCPAddr)
	return "127.0.0.1", addr.Port, []byte(testCertPEM), func() {
		_ = ln.Close()
		<-done
	}
}

func collectCheck(level *string, msg *string) func(string, string, string, string) {
	return func(l, _ /*relay*/, m, _ /*hint*/ string) {
		*level, *msg = l, m
	}
}

func newCertPool(pem []byte) *x509.CertPool {
	pool := x509.NewCertPool()
	pool.AppendCertsFromPEM(pem)
	return pool
}

func relayNodeForTest(wsPort, relayPort int) store.RelayNode {
	return store.RelayNode{WSPort: wsPort, RelayPort: relayPort}
}

func TestCheckWebSocketTLSSuccess(t *testing.T) {
	host, port, certPEM, stop := startWSSTestServer(t)
	defer stop()

	pool := newCertPool(certPEM)
	var level, msg string
	checkWebSocketTLSWithConfig(context.Background(), host, port, "relay-test",
		&tls.Config{RootCAs: pool, MinVersion: tls.VersionTLS12}, collectCheck(&level, &msg))

	if level != "info" {
		t.Fatalf("want info (101 handshake), got %q: %s", level, msg)
	}
	if want := "WSS " + strconv.Itoa(port) + " TLS + WebSocket 握手成功"; msg != want {
		t.Fatalf("message = %q, want %q", msg, want)
	}
}

func TestCheckWebSocketTLSNoServer(t *testing.T) {
	host, port, _, stop := startWSSTestServer(t)
	stop() // 立刻关闭端口，模拟“有 ws 端口但没有反代”

	var level, msg string
	checkWebSocketTLS(context.Background(), host, port, "relay-test", collectCheck(&level, &msg))
	if level != "error" {
		t.Fatalf("want error for closed port, got %q: %s", level, msg)
	}
}

func TestCheckWebSocketTLSUntrustedCert(t *testing.T) {
	host, port, _, stop := startWSSTestServer(t)
	defer stop()

	var level, msg string
	checkWebSocketTLS(context.Background(), host, port, "relay-test", collectCheck(&level, &msg))
	if level != "warning" {
		t.Fatalf("want warning for untrusted cert, got %q: %s", level, msg)
	}
}

func TestRelayListenPort(t *testing.T) {
	cases := []struct {
		name  string
		wspt  int
		port  int
		proto string
		want  int
	}{
		{"udp default", 0, 11010, "udp", 11010},
		{"tcp custom", 0, 21010, "tcp", 21010},
		{"wss with ws port", 443, 11010, "wss", 443},
		{"wss without ws port", 0, 11010, "wss", 11013},
		{"quic fallback", 0, 0, "quic", 11012},
	}
	for _, c := range cases {
		got := relayListenPort(relayNodeForTest(c.wspt, c.port), c.proto)
		if got != c.want {
			t.Fatalf("%s: got %d want %d", c.name, got, c.want)
		}
	}
}
