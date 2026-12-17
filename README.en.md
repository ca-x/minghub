<img src="logo.png" width="96" align="right" alt="MingHub">

# MingHub

[简体中文](README.md) · [Downloads](https://github.com/ca-x/minghub/releases/latest) · [LazyCat relay](https://github.com/lazycat-contrib/minghub-lzcapp) · [Security notes (Chinese)](SECURITY.md) · [Build and configuration](docs/build.md) · [ming and ming-cli (Chinese)](ming/README.md)

Manage EasyTier devices at home, at work and on the road from one server. Approve devices, assign fixed IPs and reach your home NAS through a subnet router. When two devices cannot connect directly, the built-in relay can carry their traffic.

![Traffic from Studio-Mini to a relay with a route to Office-NAS](docs/screenshots/english.png)

## ming and ming-cli

[Download ming 0.1.15](https://github.com/ca-x/minghub/releases/tag/ming-v0.1.15) · [Client guide (Chinese)](ming/README.md)

Use ming to check latency, see which peers connect directly and find devices on your network. On a headless server, use `ming-cli` to start or stop the daemon. It keeps running when you quit the terminal interface.

Desktop connection view with sample data

![ming](docs/screenshots/ming-overview-en-v0.1.15.png)

| Networks | Device details |
| --- | --- |
| ![Network list and Magic DNS domains](docs/screenshots/ming-networks-en-v0.1.15.png) | ![Device status and copyable addresses](docs/screenshots/ming-device-en-v0.1.15.png) |

<details><summary>More client screenshots</summary>

| Device setup | Console sign-in |
| --- | --- |
| ![Device setup](docs/screenshots/ming-setup-en-v0.1.15.png) | ![Console sign-in](docs/screenshots/ming-login-en-v0.1.15.png) |

| Device list | File transfers |
| --- | --- |
| ![Device list](docs/screenshots/ming-list-en-v0.1.15.png) | ![File transfers](docs/screenshots/ming-receive-en-v0.1.15.png) |

| Settings | About |
| --- | --- |
| ![Settings](docs/screenshots/ming-settings-en-v0.1.15.png) | ![About](docs/screenshots/ming-about-en-v0.1.15.png) |

</details>

<details><summary>Compact dark preview</summary>

<img src="docs/screenshots/ming-mobile-en-v0.1.15.png" width="320" alt="Connection state, virtual address, traffic and bottom navigation">

</details>

<details><summary>Manage the daemon with ming-cli</summary>

![ming-cli showing the running daemon and traffic counters](docs/screenshots/ming-daemon-en-v0.1.7.png)

</details>

## Start the console

Use a Linux amd64 or arm64 server. Install ming or an official EasyTier client that supports encrypted configuration servers on each device. We tested EasyTier 2.7.1. One executable contains the web console, configuration server and relay.

### Docker Compose

Extract `minghub-linux-*.tar.gz` for your architecture or clone this repository. In the directory containing `compose.yaml`, run:

```sh
umask 077
cp -n .env.example .env
openssl rand -hex 24
```

Save the generated password in a password manager and set `MINGHUB_ADMIN_PASSWORD` in `.env`. For a built-in relay, set `MINGHUB_HOST` to a DNS name or IPv4 address your devices can reach, such as `et.example.org`. Omit the scheme, port and path.

| Relay | Command |
|---|---|
| Built-in | `docker compose -f compose.yaml -f compose.relay.yaml up -d` |
| Existing shared EasyTier peer | `docker compose up -d` |

Compose pulls `ghcr.io/ca-x/minghub:latest`. For offline installations, download `minghub-image-amd64.tar.gz` or `minghub-image-arm64.tar.gz` from the same release, run `docker load -i FILE` and set `MINGHUB_IMAGE=minghub:local` in `.env` before starting Compose.

### Standalone executable

Verify the archive against `SHA256SUMS` from the same release. Extract it and run as an unprivileged user in a writable directory:

```bash
umask 077
read -rsp 'Initial admin password: ' MINGHUB_ADMIN_PASSWORD; echo
export MINGHUB_ADMIN_PASSWORD
export MINGHUB_HOST=et.example.org
./minghub
```

Open <http://127.0.0.1:8080> and sign in as `admin`. For a remote server, run `ssh -L 8080:127.0.0.1:8080 user@server` on your computer first. Keep the HTTP port private. Use an access-controlled HTTPS reverse proxy for team access.

## Timed access

Open **Connect device**. Both options are off by default. Set either or both in local time, choose **Create timed link**, and share the link, QR code or token. Review each new machine ID before approval.

- **Enrollment deadline** blocks new registrations after the cutoff. Registered devices can reconnect.
- **Device expiration** revokes devices, stops online network instances and blocks reconnection. Issue a fresh link and approve the device again to restore access.

Keep both clocks synchronized. The server enforces the deadlines. Starting in 0.1.4, ming and ming-cli also stop the network locally if the control connection drops. Official EasyTier clients may keep an existing network running until the control connection returns. Anyone who knows the underlying mesh secret can still configure the mesh independently.

After revoking and deleting a device, reconnect using a valid enrollment link to submit a new approval request. If the link has expired, create a new one.

Network administrators can search Deleted devices by name or ID and permanently remove device records. Audit logs are kept.

## Connect two devices

1. Select **New network**. Name the network. If using an external shared peer, enter its URL, for example `tcp://relay.example.org:11010`. To join an existing network, enter the supplied EasyTier network name and password separately from the local display name. For a new network, the EasyTier network name and password are optional. Blank fields are generated automatically. Keep the defaults for regular devices. No TUN skips the system virtual adapter.
2. Select **Connect device → ming → Create Ming link**. If the device can reach the console, scan the QR code, paste the `ming://` link into the CLI or desktop app, or select **Open ming** to launch the installed desktop app. If only the configuration port is reachable, expand **Connect over TCP** and use the link or its QR code. For EasyTier Pro, select **EasyTier Pro** and copy the server address and token separately. Core and official GUI users can use the configuration link or command under **Core / GUI**. Keep setup QR codes private.

   ```sh
   easytier-core --config-server 'tcp://et.example.org:22020/dek_REPLACE_WITH_YOUR_KEY'
   ```

3. Check each machine ID, OS and hostname before approval. Select **Assign address** in device details to reserve an address from `.2` to `.254` on the network's `10.77.N.0/24` subnet. Give cloned machines distinct IDs.
4. Approve both devices. Wait until they report running, then access a service on the other device's virtual IP. Heartbeats arrive roughly every five seconds. After 20 seconds without one, the device appears offline.

| [Sign in](docs/screenshots/login.png) | [Create a network](docs/screenshots/create.png) | [Device approval](docs/screenshots/devices.png) |
|---|---|---|
| ![](docs/screenshots/login.png) | ![](docs/screenshots/create.png) | ![](docs/screenshots/devices.png) |

Share the enrollment URL only with trusted devices. Clients report their own machine IDs. Revocation removes the managed instance at the next valid heartbeat. Wait for it to stop before rotating the enrollment key, then distribute the new URL to remaining devices. Offline copies cannot be erased remotely. Create a new network if the data-plane key leaks. Enrollment key rotation does not change it.

## Forward relay ports

Suppose `et.example.org` points to your router's public IPv4 address and your server has a fixed LAN address of `192.168.1.20`. Add these forwarding rules and allow the same protocols through host and cloud firewalls. For LAN-only access use the LAN IP and skip public forwarding.

| Purpose | WAN port | Forward to | Docker mapping |
|---|---|---|---|
| Configuration and heartbeat | TCP 22020 | `192.168.1.20:22020` | `22020:22020/tcp` |
| First relay | TCP 11010 | `192.168.1.20:11010` | `11010:11010/tcp` |
| UDP on the same relay | UDP 11010 | `192.168.1.20:11010` | `11010:11010/udp` |
| Console | Do not forward | Loopback only | `127.0.0.1:8080:8080/tcp` |

**LazyCat:** In the LAN port forwarding tool (局域网端口转发工具), select the physical network interface as the source and MingHub as the target. Enable **TCP 22020, TCP 11010 and UDP 11010**, keeping each port unchanged. Run the generated forwarding app. TCP 22020 carries configuration and heartbeats only. Do not use client policy rules or switch to host networking. If the router owns the public IPv4, forward all three entries to the LazyCat LAN IP there too. Use DNS only on Cloudflare. Run **Check** under **Relays** for TCP and UDP separately. Verify from a mobile hotspot even if both checks pass.

Choose **Shared relay** to reuse a single TCP/UDP port pair across networks. Each network keeps its own secret and subnet. If your relay base is `10010`, another shared network still uses `10010`. Configuration traffic uses its own port. Upgrading shares the base listener and preserves existing dedicated ports.

**Dedicated relay** needs a separate TCP/UDP pair. Check **Relays** for the assigned port. Beyond `11010–11013`, extend both ranges in `compose.relay.yaml` and update router and firewall rules. Keep public, host and container ports identical. An external peer needs no local relay listener. Use HTTP proxies only for the console.

### Connect with WireGuard

On a built-in network, admins and workspace owners can select **WireGuard → Add client**. Create one profile per device. Each active profile uses one device slot. Forward one additional UDP port per network with a portal, starting at `51820`. Compose and LazyCat reserve `51820–51823`. On LazyCat, add the corresponding UDP rule in the LAN forwarding tool too.

Scan the QR code in WireGuard or import the `.conf` file. Both contain a private key. The code hides after 60 seconds. Only the virtual `/24` is routed by default. Reimport after changing the hostname. Revoke lost devices; revoking the last client closes the listener. An external `wg://` EasyTier peer is not a WireGuard portal.

![WireGuard clients](docs/screenshots/wireguard.png)

### Network settings

Under **Settings → Network policy**, tune TCP/UDP hole punching, low-latency routing and peer relay preference. UDP forward error correction can help on lossy links at the cost of extra traffic and requires client support. Relay-only mode skips direct connections. Compare individual fields in policy history and restore selected values to a draft before saving.

Professional offers Magic DNS with the fixed suffix `et.net`. Ultimate also supports custom suffixes such as `home.arpa` for `nas.home.arpa`. Clients need system DNS integration. Free hides this setting.

**To change `aa.home.arpa` to `cc.home.arpa`**, expand device `aa` and its device overrides. With Magic DNS enabled, enter only `cc` in **Magic DNS hostname**, check the preview and select **Save policy**. Use 1–32 ASCII letters, digits or hyphens, without leading or trailing hyphens. Avoid names already used by approved devices on this network. Select **Restore default hostname** and save again to remove the override. This changes the EasyTier instance hostname, not the system hostname or device note.

If your router's WAN address is private or in `100.64.0.0/10`, check for upstream NAT. Forward ports at every NAT layer. If your ISP blocks inbound access, request a public address or use a public VPS. For LAN clients that cannot reach the public name, use split DNS or NAT loopback.

## Edit network policies

Open **Network policy**, edit a rule, then select **Apply to draft** and **Save policy**. Network policies apply to all approved devices. Use a device override to change only one client.

- **Routes:** Keep automatic routing unless you need a specific route list. Adding a manual route replaces automatic routing. Use subnet advertising to share a LAN.
- **Port forwarding:** For example, listen on TCP `127.0.0.1:8081` and forward to the virtual IP of your NAS on port `80`. Open `http://127.0.0.1:8081` on the client. This does not expose a LazyCat relay.
- **Access control:** To block Telnet, add an inbound TCP rule named `Block Telnet`, choose **Deny** and enter destination port `23`. A blank source matches any source. Higher priority numbers run first.

## Reach a NAS from your laptop

Approve both devices on one network. In **Tunnels → Add service**, select the laptop as the source and the NAS as the destination. Choose HTTP and open `http://127.0.0.1:8080` **on the laptop** to reach port 80 on the NAS. Other presets include HTTPS, RDP, SSH, TCP and UDP. HTTPS still requires a matching hostname.

Open HTTP/HTTPS loopback links or launch the downloaded RDP file **on the source device**. The console does not proxy web pages or remote desktops.

![SSH tunnel from a laptop to a NAS](docs/screenshots/tunnels.png)

The listener binds to `127.0.0.1` on the source. No extra router or LazyCat port mapping is needed. Other local users may reach the listener, so keep authentication enabled. The client must support port forwarding and the destination service must accept connections via its virtual IP. Changes sync at the next heartbeat and may briefly reconnect the client. Enabled does not mean reachable: check local port conflicts, the destination firewall, listening address and network policy.

**SSH** defaults to `2222 → 22`. Enter the remote login and run the copied command on the source. Verify the host fingerprint independently before connecting. The command skips SSH configuration files and uses public key authentication only. Add `-i ~/.ssh/your_key` after `ssh` for a non-default identity. Keep OpenSSH security patches current on both ends.

### Optional five-minute SSH certificates

1. Prepare a dedicated Ed25519 CA. Mount a read-only directory with its unencrypted private key `ca` (mode `0600`, readable only by the service) and `grants.json`. Set `MINGHUB_SSH_CA_DIR` to the absolute path inside the container. Leave it unset to disable issuance. Never reuse a licensing key.
2. Register the user's **Ed25519 public key** in `grants.json`. Use the destination UUID after `HostKeyAlias=minghub-` in the command. Set `expires` to the grant deadline in Unix seconds; the example is expired. Match the workspace ID and account exactly.

```json
[{"workspace":"default","account":"alice","destination":"11111111-1111-4111-8111-111111111111","login":"ops","public_key":"<entire line from the user's id_ed25519.pub>","expires":0}]
```

3. On the destination, configure `sshd` with the CA **public key** in `TrustedUserCAKeys` and `AuthorizedPrincipalsFile /etc/ssh/minghub/%u`. Put `minghub:11111111-1111-4111-8111-111111111111:ops` in `/etc/ssh/minghub/ops` only, substituting the actual device UUID. Keep these files and directories administrator-controlled. Keep an existing session open and run `sshd -t` before reloading.
4. Download the certificate on the source. From Downloads, insert `-o CertificateFile=./minghub-cert.pub` after `ssh`. The matching private key stays local. Certificates exclude `root` and grant only the PTY extension. Each issuance rereads grants and logs an audit event. Removing a grant blocks new certificates; existing certificates last up to five minutes and existing sessions stay connected. Device separation depends on correct principal files. Certificates do not restrict the source IP.

### Web terminal, approvals and replay

Use a built-in relay and the dedicated SSH CA above. Set `MINGHUB_PUBLIC_URL` to the console's HTTPS URL, e.g. `https://hub.example.org` or `https://hub.example.org/console`. Your reverse proxy must preserve Origin and support WebSocket upgrades at the corresponding `/api/ssh/stream` path. The web terminal connects through the relay's virtual address `.1`, not the laptop's forwarded port. Allow that source on the destination.

For subpath hosting, set `MINGHUB_PUBLIC_URL=https://hub.example.org/console` and forward `/console/` requests to the management HTTP listener without stripping the prefix. Assets, APIs, device-login redirects and terminal WebSockets use that path. `/console` redirects to `/console/` while retaining the query. An unset value or root URL retains root hosting; `/healthz` remains reserved for health checks and cannot be the console prefix. At most one trailing slash is allowed. Path segments accept letters, digits, hyphens and underscores only; credentials, queries and fragments are rejected. Browser Origin checks still compare only scheme, host and port, never the path.

Ask the user to copy **Terminal identity** from **Tunnels → Web terminal**. Verify the destination Ed25519 host key's SHA256 fingerprint independently. Add this `web` object to the matching grant in `grants.json`, replacing the identity, fingerprint and port. For web-only access omit `public_key` to prevent separate certificate downloads. Register a new identity after renaming, changing credentials or recreating the account.

```json
{"web":{"subject":"<terminal identity>","fingerprint":"SHA256:<host fingerprint>","port":22,"approval":true,"record":false}}
```

Select **Request web terminal**. With `approval: true`, a different administrator or owner in the same workspace must approve. A solo operator may explicitly set `false` for a trusted grant. Select **Open terminal** once ready. Requests expire within 15 minutes; idle sessions disconnect after 5 minutes. Disabling a tunnel, revoking a device, signing out or removing a grant closes web access on the next permission check (normally about 2 seconds).

`record: true` buffers terminal output in memory, including echoes and potentially sensitive data. Notify users before enabling. Only administrators and workspace owners may replay closed sessions before the request expires. A 1 MiB recording limit ends the session; restarting clears recordings. Audit events cover requests, approvals, connections, termination and replay, without terminal content.

## Advertise a subnet or use an exit node

Expand **Device overrides** on an approved device. Review your draft and click **Save policy**. Applying a change can briefly disconnect clients.

- To reach a home NAS, advertise its private IPv4 subnet, such as `192.168.50.0/24`, from a device that can reach it. Avoid overlaps with the mesh and the remote device's LAN. Limit access with ACLs before sharing the subnet.
- Enable **Offer as exit node** on a trusted gateway and save. On the laptop, select that gateway under **Use an exit node** and save. Exits can observe forwarded traffic. EasyTier uses the exit for traffic entering the tunnel without a more specific route. For system-wide routing, configure the client OS separately and preserve direct routes to the configuration server and relay.
- Device fields override network policy. Lists replace inherited lists. Each scope retains ten previous policies. Select **History**, load a draft and save it to restore settings. Save `{}` to reset that scope.

| [Subnet router](docs/screenshots/gateway.png) | [Exit node](docs/screenshots/exit.png) | [ACL, forwarding and history](docs/screenshots/policy.png) |
|---|---|---|
| ![](docs/screenshots/gateway.png) | ![](docs/screenshots/exit.png) | ![](docs/screenshots/policy.png) |

## Troubleshoot connections

Choose an online device and select **View traffic**. Samples arrive every four seconds. Green indicates outbound traffic and blue indicates inbound traffic. Rates use per-connection byte counts starting with the second sample and include heartbeats. Dashed branches show reachable destinations, not per-destination throughput. **Diagnose** shows NAT, latency, loss and routes.

| Symptom | What to check |
|---|---|
| No console | Run `curl -fsS http://127.0.0.1:8080/healthz` on the server. Expect `ok`. |
| No heartbeat | Test `nc -vz et.example.org 22020` from another network. Check the URL, key and client version. |
| Online but unreachable | Check relay ports, TUN permissions, overlapping subnets, ACLs, service bindings and the destination firewall. |
| Unsure if the relay works | Enable **Relay only** to disable P2P. Confirm two peers, access a service from the other device and watch the byte counts. Turn relay-only mode off after testing. |

| [Diagnostics](docs/screenshots/diagnostics.png) | [Relays](docs/screenshots/relay.png) | [Light theme](docs/screenshots/overview.png) |
|---|---|---|
| ![](docs/screenshots/diagnostics.png) | ![](docs/screenshots/relay.png) | ![](docs/screenshots/overview.png) |

Locally running wide console and relay status overview

![MingHub 0.3.35 relay status overview with IPv4 and IPv6 listeners and a one-click check](docs/screenshots/relay-overview-v0.3.35.png)

Active connections match approved devices by virtual IP within the same network. Each connection retains its Peer ID, protocol and latency. Blue and green bars show cumulative bytes received and sent, scaled to the largest one-way total in the current network. Select **Rates** on a built-in relay to see bytes per second between samples. Missing samples, counter resets and long gaps show a dash.

![Sample relay traffic](docs/screenshots/relay-traffic-en.png)

Open **Relays** and choose **Check** next to a relay. Expand each transport to compare listeners, public addresses, handshake results and timing. Retrying UDP retains the TCP result. Results expire when the network revision changes or the server restarts. Test again from a mobile hotspot to confirm the actual client path. Routers without NAT loopback may fail the console check even when external access works.

Built-in relays keep TCP and UDP. Under **Configure built-in transports**, administrators can add WS and WSS on separate TCP ports and WG and QUIC on separate UDP ports. Saving restarts that network’s relay. WG is a peer transport distinct from WireGuard client access. FakeTCP requires a dedicated TCP port, Linux with `CAP_NET_RAW` for ming and MingHub, and compatible networking.

Use **Add relay** to enroll an approved gateway or deploy a dedicated Linux host. Each self-hosted transport has its own listener and public mapping. Forward TCP and UDP separately. For example, forward public TCP port 43111 to TCP port 11010 on 192.168.1.10. Publish corresponding ports in Docker. Both ming clients report transport capabilities from 0.1.1. Confirm optional transports manually for other builds. The original peer remains available as a fallback.

Administrators can set a domain or IPv4 address in **Relays**. It defaults to `MINGHUB_HOST`. Saving updates built-in relays across all workspaces and newly copied configuration URLs without changing ports. Manually update clients using the old URL. Select **Restore installation default** to follow the deployment setting again. External relays and license bindings are unaffected.

![Relay checks](docs/screenshots/check-en.png)

## Members and backups

- **Members → Workspace name**: admins and workspace owners can change the header for everyone in the workspace without changing its ID. Leave blank to restore the default.
- **Expand a device → Edit device note**: add a searchable note even when a device is offline. Notes belong to the current network and never change the hostname or DNS. Save an empty note to clear it.
- **Profile → Mask addresses**: off by default. Hide relay and enrollment addresses in this browser. The eye reveals one address for 30 seconds or until you switch tabs. Clipboard contents, QR codes and exports still contain the original data.

Select your username in the header to edit your display name, username or password. Leave the display name blank to show your username. Changing the username ends all sessions. Sign in again with the new username.

Member accounts are created directly, without email invitations. Viewers can inspect device status. Operators can approve devices, retrieve enrollment keys and edit policies. Administrators can create isolated workspaces. Changing a password ends every session for that account. Filter the audit log by account and event keyword and export the current page of up to 50 records as JSON.

### Instance licensing

Free allows 50 approved devices, Professional allows 200, and Ultimate has no device limit. All workspaces share the quota. A machine ID counts once across networks. Pending and revoked devices do not count.

Open **About** to check the version. Administrators can review device usage and expiry there and select **Upgrade license** to import a `.vk` file offline. For a host-bound license, set `MINGHUB_HOST` to the domain or IPv4 address used at issuance. Perpetual licenses need no renewal. When a timed license expires, the free limit applies. Devices over the limit pause without losing their configuration. Approve them again after renewal.

![Instance license](docs/screenshots/license-en.png)

| [Members](docs/screenshots/members-en.png) | [Audit log](docs/screenshots/audit.png) |
|---|---|
| ![](docs/screenshots/members-en.png) | ![](docs/screenshots/audit.png) |

Stop the service before upgrading. Back up `/data` or the standalone `minghub.db` file and its journals. Encrypt backups because they contain keys. Keep the data volume and avoid `docker compose down -v`. Restore the matching program and database together. Changing the initial password variable does not reset an existing account.

<details><summary>Mobile screenshots</summary>

<img src="docs/screenshots/mobile-topology.png" width="31%" alt="Topology"> <img src="docs/screenshots/mobile-relay.png" width="31%" alt="Relays"> <img src="docs/screenshots/mobile-members-en.png" width="31%" alt="Members">

</details>

### Online licensing service

Administrators can open About → Upgrade license to purchase, redeem a discount, pay through Alipay or transfer a license using the original purchase email. Set MINGHUB_HOST to the licensed domain or IPv4 and persist minghub-device.key with the database. A transfer retains expiry and revokes the previous grant. Offline imports remain supported. An online grant covers one instance. Daily renewal permits offline operation until the last signed lease expires, up to seven days and never beyond purchase expiry. A verified refund, revocation or transfer notice disables the previous grant. Only manage authorized networks and devices. Purchase and support services do not limit GPLv3 rights.
