# EasyTier 私有控制台

可私有化部署的 EasyTier 控制面，界面对齐官方 `console.easytier.net`。

- `server/` — Go 后端，内置前端静态资源，纯 Go 无 CGO
- `web/` — Vue 3 + naive-ui + ECharts 前端
- `deploy/` — systemd 单元、环境变量样例与一键安装脚本

完整说明见 [`docs/private-console.md`](../docs/private-console.md)。

```bash
cd web && npm install && npm run build
cd ../server && CGO_ENABLED=0 go build -o console-bin ./cmd/console
```

首次启动自动创建管理员，默认 `admin@example.com / admin12345`（用 `CONSOLE_BOOTSTRAP_*` 覆盖）。
