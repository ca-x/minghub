#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
work=$(mktemp -d)
export DATABASE_URL="sqlite://$work/test.db?mode=rwc"
export MINGHUB_HTTP=127.0.0.1:19839 MINGHUB_CONTROL=127.0.0.1:29839 MINGHUB_RELAY_BASE=19841 MINGHUB_HOST=127.0.0.1
export MING_TEST_URL=http://127.0.0.1:19839/test
export MING_EXPECT_PROTOCOL=ming-v1
export MINGHUB_PUBLIC_URL=$MING_TEST_URL
MINGHUB_ADMIN_PASSWORD=$(openssl rand -hex 24)
export MINGHUB_ADMIN_PASSWORD
target/debug/minghub &
pid=$!
trap 'kill "$pid" 2>/dev/null || true; wait "$pid" || true; rm -rf "$work"' EXIT
curl -fsS --retry 8 --retry-connrefused http://127.0.0.1:19839/healthz
kill -0 "$pid"
cargo test --manifest-path ming/ext/ming-native/Cargo.toml live_hub -- --ignored
