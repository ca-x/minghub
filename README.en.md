<img src="logo.png" width="96" align="right" alt="MingHub">

# MingHub

[简体中文](README.md) · [Downloads](https://github.com/ca-x/minghub/releases/latest) · [LazyCat relay](https://github.com/lazycat-contrib/minghub-lzcapp) · [Security notes (Chinese)](SECURITY.md) · [Build and configuration](docs/build.md)

Manage EasyTier devices at home, at work and on the road from one server. Approve devices, assign fixed IPs and reach your home NAS through a subnet router. When two devices cannot connect directly, the built-in relay can carry their traffic.

![Traffic from Studio-Mini to a relay with a route to Office-NAS](docs/screenshots/english.png)

## Start the console

Use a Linux amd64 or arm64 server. Install the official EasyTier client with encrypted configuration server support on each device. We tested EasyTier 2.7.1. One executable contains the web console, configuration server and relay.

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

## Connect two devices

1. Select **New network**. Name the network. If using an external shared peer, enter its URL, for example `tcp://relay.example.org:11010`. Keep the defaults for regular devices. No TUN skips the system virtual adapter.
2. Select **Connect device**. Paste the URL into the configuration server field of the official GUI, or copy the CLI command. Verify the hostname is reachable from the device, especially when using an SSH tunnel.

   ```sh
   easytier-core --config-server 'tcp://et.example.org:22020/dek_REPLACE_WITH_YOUR_KEY'
   ```

3. Check each machine ID, OS and hostname before approval. Select **Assign fixed IP** to reserve an address from `.2` to `.254` on the network's `10.77.N.0/24` subnet. Give cloned machines distinct IDs.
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

Relays start when you create a network. Check **Relays** for the assigned port. Compose reserves TCP and UDP ports `11010` through `11013` for four networks. For a fifth, extend both ranges to `11014` in `compose.relay.yaml`, rerun the Compose command and update forwarding and firewall rules. Keep public, host and container ports identical. Use layer 4 forwarding for EasyTier traffic. An HTTP proxy handles only the console.

If your router's WAN address is private or in `100.64.0.0/10`, check for upstream NAT. Forward ports at every NAT layer. If your ISP blocks inbound access, request a public address or use a public VPS. For LAN clients that cannot reach the public name, use split DNS or NAT loopback.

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

Open **Relay checks** and select **Run checks** for a built-in relay. Check the resolved IPv4 address, local TCP and UDP listeners, TCP connections to the configuration service and relay, and the EasyTier UDP handshake. The tests run on the server. A router without NAT loopback may fail the tests even if port forwarding works. Verify a device heartbeat and relay connection from another network, such as a mobile hotspot.

Administrators can set a domain or IPv4 address in **Relay checks**. It defaults to `MINGHUB_HOST`. Saving updates built-in relays across all workspaces and newly copied configuration URLs without changing ports. Manually update clients using the old URL. Select **Restore installation default** to follow the deployment setting again. External relays and license bindings are unaffected.

![Relay checks](docs/screenshots/check-en.png)

## Members and backups

Select your username in the header to edit your display name, username or password. Leave the display name blank to show your username. Changing the username ends all sessions. Sign in again with the new username.

Viewers can inspect device status. Operators can approve devices, retrieve enrollment keys and edit policies. Administrators can create isolated workspaces. Changing a password ends every session for that account. The audit view lists the latest 100 actions.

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
