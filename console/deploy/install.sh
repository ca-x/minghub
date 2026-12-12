#!/usr/bin/env bash
# EasyTier 私有控制台一键部署（Console + 配置服务器）
# 用法: sudo bash install.sh <console二进制路径> <easytier二进制目录>
set -euo pipefail

CONSOLE_BIN=${1:?用法: install.sh <console二进制> <easytier目录>}
ET_DIR=${2:-/opt/easytier}
DEST=/opt/easytier-console

command -v systemctl >/dev/null || { echo "需要 systemd"; exit 1; }
[ -x "$CONSOLE_BIN" ] || { echo "$CONSOLE_BIN 不可执行"; exit 1; }

id -u | grep -qx 0 || { echo "请用 root 运行"; exit 1; }

mkdir -p "$DEST"/{data,logs}
install -m 0755 "$CONSOLE_BIN" "$DEST/console-bin"
chmod +x "$ET_DIR/easytier-web" "$ET_DIR/easytier-core" 2>/dev/null || true

if [ ! -f "$DEST/console.env" ]; then
  cp "$(dirname "$0")/console.env.example" "$DEST/console.env"
  # 生成随机 webhook 密钥
  secret=$(head -c 24 /dev/urandom | od -An -tx1 | tr -d ' \n')
  sed -i "s|CHANGE_ME_RANDOM_TOKEN|$secret|" "$DEST/console.env"
  sed -i "s|CHANGE_ME_STRONG_PASSWORD|$(head -c 12 /dev/urandom | base64 | tr -d '/+=')|" "$DEST/console.env"
  echo "已生成 $DEST/console.env，请按需修改公开地址后再启动。"
fi

set -a; . "$DEST/console.env"; set +a

install -m 0644 "$(dirname "$0")/systemd/easytier-console.service" /etc/systemd/system/
install -m 0644 "$(dirname "$0")/systemd/easytier-config-server.service" /etc/systemd/system/
sed -i "s|\${CONSOLE_WEBHOOK_SECRET}|${CONSOLE_WEBHOOK_SECRET}|" /etc/systemd/system/easytier-config-server.service
sed -i "s|/opt/easytier/easytier-web|$ET_DIR/easytier-web|" /etc/systemd/system/easytier-config-server.service

systemctl daemon-reload
systemctl enable --now easytier-console.service easytier-config-server.service
sleep 2
systemctl --no-pager --lines=0 status easytier-console.service | head -3
echo "Console 已启动: $CONSOLE_PUBLIC_URL"
echo "初始管理员: $CONSOLE_BOOTSTRAP_EMAIL"
