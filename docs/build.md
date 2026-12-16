# Build MingHub

Use Rust stable 1.95 or later, a C toolchain, Python 3.12+, curl, Node 24, npm, Buf 1.76 and `protoc`. Run commands from the repository root.

```sh
python3 scripts/prepare.py
buf ls-files
buf build --as-file-descriptor-set -o /tmp/easytier.bin
npm ci --prefix web
npm run build --prefix web
cargo fmt --check
cargo clippy --locked --all-targets --all-features -- -D warnings
cargo test --locked
cargo build --release --locked
```

`upstream.rev` pins EasyTier. `scripts/prepare.py` extracts that commit and the Git dependencies in its lockfile under `.upstream`. Set `EASYTIER_SRC=../EasyTier` to use a local Git checkout for the main source archive. The script never edits the checkout. `buf.yaml` points at the official schema directory. `rust/app/build.rs` runs Buf and passes the descriptor to Prost for `web` and `api.manage`. Shared types, custom RPC services and tunnels come from the same EasyTier revision. The result is `target/release/minghub`. Rebuild the web assets before recompiling Rust after UI changes.

To update EasyTier, keep the old descriptor, move `.upstream` aside, update the full SHA in `upstream.rev`, rerun preparation and run `buf breaking --against /tmp/easytier.bin`. Run `cargo test` and review `Cargo.lock`. The weekly [upstream workflow](../.github/workflows/upstream.yml) checks HEAD and proposes compatible updates by pull request. Enable Actions pull request creation in the repository to allow this.

Build the image locally with `docker build -t minghub:local .`. CI tests Linux amd64 and arm64 and verifies the runtime container on both. Main publishes `edge`; a `vX.Y.Z` tag publishes release archives, offline images, `easytier.bin`, `SHA256SUMS` and a multi-architecture image. See [porting notes](../PORTING.md) for the Go reference and compatibility tests.

| Variable | Default | Purpose |
|---|---|---|
| `MINGHUB_ADMIN_PASSWORD` | Required on first start | Initial admin password, 12 to 256 bytes |
| `DATABASE_URL` | `sqlite://minghub.db?mode=rwc` | SeaORM SQLite connection |
| `MINGHUB_HTTP` | `127.0.0.1:8080` | HTTP listener, `0.0.0.0:8080` inside Docker |
| `MINGHUB_CONTROL` | `0.0.0.0:22020` | EasyTier configuration server |
| `MINGHUB_HOST` | Unset | Client-facing DNS name or IPv4 for new built-in relays. Existing relay URLs are stored in SQLite. |
| `MINGHUB_RELAY_BASE` | `11010` | First TCP and UDP port for relay allocation |

### Enrollment limits

| Environment variable | Default | Scope |
| --- | ---: | --- |
| `MINGHUB_PENDING_PER_NETWORK` | 20 | Pending requests per virtual network |
| `MINGHUB_PENDING_PER_IP` | 5 | Pending requests from the same observed IP in a network |
| `MINGHUB_PENDING_TTL_SECONDS` | 86400 | Lifetime of pending requests with no IP assignment |
| `MINGHUB_CONTROL_MAX_CONNECTIONS` | 512 | Simultaneous configuration connections |
| `MINGHUB_CONTROL_CONNECTIONS_PER_IP` | 20 | Simultaneous configuration connections from the same observed IP |
| `MINGHUB_CONTROL_FIRST_HEARTBEAT_SECONDS` | 15 | Time from TCP accept through the first successful heartbeat |
| `MINGHUB_REGISTRATIONS_PER_IP_MINUTE` | 5 | New registrations per observed IP in a minute |
| `MINGHUB_REGISTRATIONS_PER_KEY_MINUTE` | 20 | New registrations per enrollment key in a minute |
| `MINGHUB_REGISTRATION_BUCKETS` | 8192 | Maximum tracked registration-rate buckets |

The configuration listener uses the transport peer IP. Behind NAT or a TCP forwarder such as Lazycat, several devices can share that address. Adjust the pending, connection and registration limits per IP for the expected number of devices behind the forwarder. Existing devices bypass the new-registration rate and pending quotas. If a leaked key fills the shared network queue, reject the unwanted requests and rotate the key.

| Environment variable | Default | Scope |
| --- | ---: | --- |
| `MINGHUB_PRO_REGISTRATIONS_PER_KEY` | 100 | Current Pro device registrations per bootstrap key |
| `MINGHUB_PRO_UNATTACHED_TTL_SECONDS` | 2592000 | Idle Pro registration lifetime when the device has no network membership |
| `MINGHUB_AUTH_MAX_CHALLENGES` | 256 | Simultaneous web device-login challenges |
| `MINGHUB_AUTH_CHALLENGES_PER_IP` | 5 | Simultaneous web device-login challenges per client IP |
| `MINGHUB_TRUSTED_PROXIES` | empty | Comma-separated HTTP proxy IP addresses or CIDRs |

HTTP login uses the connecting peer IP by default. For device login challenges and sign-in throttling, a peer explicitly trusted by `MINGHUB_TRUSTED_PROXIES` may supply `X-Forwarded-For`. Configure each trusted proxy to overwrite or append the observed peer address. Do not trust arbitrary connecting clients. HTTP proxy settings do not change the configuration socket's source IP.
