package main

import (
	"embed"
	"io/fs"
	"log"
	"mime"
	"net/http"
	"os"
	"path"
	"strings"
	"time"

	"github.com/easytier/private-console/server/internal/api"
	"github.com/easytier/private-console/server/internal/consolecfg"
	"github.com/easytier/private-console/server/internal/configsrv"
	"github.com/easytier/private-console/server/internal/hashutil"
	"github.com/easytier/private-console/server/internal/nodeauth"
	"github.com/easytier/private-console/server/internal/store"
)

//go:embed all:webdist
var webFS embed.FS

func main() {
	cfg := consolecfg.Load()
	if err := os.MkdirAll(cfg.DataDir, 0o755); err != nil {
		log.Fatalf("create data dir: %v", err)
	}
	st, err := store.Open(cfg.DBPath)
	if err != nil {
		log.Fatalf("open store: %v", err)
	}
	if err := bootstrap(st, cfg); err != nil {
		log.Fatalf("bootstrap: %v", err)
	}

	a := &api.API{Store: st, Cfg: cfg, ConfigSRV: configsrv.New(cfg.ConfigServerAPI, cfg.InternalAuthToken)}
	a.StartCollector()
	na := &nodeauth.Server{Store: st, Secret: cfg.WebhookSecret, ConfigHost: cfg.ConfigServerURL}

	root := http.NewServeMux()
	// Console REST API 与配置服务器 webhook 分别挂在独立前缀下，
	// 生产环境通常由反代按路径拆分到不同端口。
	prefix := cfg.PathPrefix
	apiHandler, hookHandler := a.Handler(), http.StripPrefix("/hook", na.Handler())
	root.Handle("/api/", apiHandler)
	root.Handle("/hook/", hookHandler)
	if prefix != "" {
		// 反代可能保留前缀转发，因此同时接受 /console/api 与 /console/hook
		root.Handle(prefix+"/api/", http.StripPrefix(prefix, apiHandler))
		root.Handle(prefix+"/hook/", http.StripPrefix(prefix+"/hook", hookHandler))
	}
	root.Handle("/", spaHandler(prefix))

	srv := &http.Server{
		Addr:              cfg.Addr,
		Handler:           logRequests(root),
		ReadHeaderTimeout: 10 * time.Second,
	}
	log.Printf("private console listening on %s (db=%s)", cfg.Addr, cfg.DBPath)
	log.Printf("config server advertised to nodes: %s", cfg.ConfigServerURL)
	if err := srv.ListenAndServe(); err != nil {
		log.Fatal(err)
	}
}

// bootstrap 首次启动时创建管理员、个人工作区与默认接入密钥。
func bootstrap(st *store.Store, cfg *consolecfg.Config) error {
	n, err := st.CountUsers()
	if err != nil {
		return err
	}
	if n > 0 {
		return nil
	}
	u, err := st.CreateUser(cfg.BootstrapEmail, cfg.BootstrapName, hashutil.Hash(cfg.BootstrapPassword))
	if err != nil {
		return err
	}
	_, _ = st.DB.Exec(`UPDATE users SET is_platform_admin=1 WHERE id=?`, u.ID)
	t, err := st.CreateTenant(cfg.BootstrapName, slugify(cfg.BootstrapName)+"-"+u.ID[:8], u.ID, true)
	if err != nil {
		return err
	}
	if _, err := st.UpsertEnrollmentKeyDefault(t.ID, u.ID, "默认接入密钥"); err != nil {
		return err
	}
	log.Printf("bootstrapped admin %s / workspace %s", cfg.BootstrapEmail, t.Name)
	return nil
}

func slugify(s string) string {
	var b strings.Builder
	for _, r := range strings.ToLower(s) {
		if (r >= 'a' && r <= 'z') || (r >= '0' && r <= '9') {
			b.WriteRune(r)
		} else {
			b.WriteByte('-')
		}
	}
	out := strings.Trim(b.String(), "-")
	if out == "" {
		out = "workspace"
	}
	return out
}

func spaHandler(prefix string) http.Handler {
	sub, err := fs.Sub(webFS, "webdist")
	if err != nil {
		return http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
			_, _ = w.Write([]byte("console frontend not built"))
		})
	}
	files := http.FileServer(http.FS(sub))
	return http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		p := r.URL.Path
		if prefix != "" {
			if !strings.HasPrefix(p, prefix) {
				// 前缀之外一律回退到 index，交由反代决定是否可达
				serveIndex(w, sub)
				return
			}
			p = strings.TrimPrefix(p, prefix)
			r = r.Clone(r.Context())
			r.URL.Path = p
		}
		clean := strings.TrimPrefix(path.Clean(p), "/")
		if clean == "" {
			clean = "index.html"
		}
		if _, err := fs.Stat(sub, clean); err != nil {
			// SPA 回退到 index.html
			serveIndex(w, sub)
			return
		}
		if ct := mime.TypeByExtension(path.Ext(clean)); ct != "" {
			w.Header().Set("Content-Type", ct)
		}
		files.ServeHTTP(w, r)
	})
}

func serveIndex(w http.ResponseWriter, sub fs.FS) {
	data, err := fs.ReadFile(sub, "index.html")
	if err != nil {
		w.WriteHeader(404)
		return
	}
	w.Header().Set("Content-Type", "text/html; charset=utf-8")
	w.WriteHeader(200)
	_, _ = w.Write(data)
}

func logRequests(next http.Handler) http.Handler {
	return http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		start := time.Now()
		next.ServeHTTP(w, r)
		if strings.HasPrefix(r.URL.Path, "/api/") || strings.HasPrefix(r.URL.Path, "/hook/") {
			log.Printf("%s %s %s", r.Method, r.URL.Path, time.Since(start))
		}
	})
}

