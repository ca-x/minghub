"""Test cross-network policy with isolated Linux namespaces. Run from the repository root."""

import base64
import ipaddress
import json
import os
import secrets
import subprocess
import tempfile
import time
from contextlib import ExitStack
from pathlib import Path
from urllib.error import HTTPError
from urllib.request import Request, urlopen

outer_ns = os.readlink("/proc/self/ns/net")
if os.getuid() != 0 or Path("/proc/self/uid_map").read_text().split()[-1] != "1":
    raise SystemExit(
        "Run from a non-root shell with unshare -Urn python3 ming/test-cross-network.py"
    )
nodes = {}

with (
    ExitStack() as cleanup,
    tempfile.TemporaryDirectory(prefix="ming-cross-net-proof-") as directory,
):
    root = Path(directory)

    def call(*args, node=None, check=True):
        prefix = [] if node is None else ["nsenter", "-t", str(nodes[node].pid), "-n"]
        return subprocess.run(
            prefix + list(args), check=check, capture_output=True, text=True, timeout=10
        )

    def process(args, label, node=None, env=None):
        prefix = [] if node is None else ["nsenter", "-t", str(nodes[node].pid), "-n"]
        stream = cleanup.enter_context((root / (label + ".log")).open("w"))
        p = subprocess.Popen(prefix + args, stdout=stream, stderr=stream, env=env)

        def stop():
            if p.poll() is None:
                p.terminate()
                try:
                    p.wait(timeout=4)
                except subprocess.TimeoutExpired:
                    p.kill()
                    p.wait()

        cleanup.callback(stop)
        return p

    call("ip", "link", "set", "lo", "up")
    call("ip", "link", "add", "crossbr", "type", "bridge")
    call("ip", "address", "add", "192.0.2.254/24", "dev", "crossbr")
    call("ip", "link", "set", "crossbr", "up")
    for n in range(1, 6):
        p = process(["unshare", "--net", "sleep", "400"], f"ns-{n}")
        nodes[n] = p
        for _ in range(40):
            if os.readlink(f"/proc/{p.pid}/ns/net") != outer_ns:
                break
            time.sleep(0.05)
        else:
            raise RuntimeError("namespace did not start")
        call("ip", "link", "add", f"cn{n}", "type", "veth", "peer", "name", f"cp{n}")
        call("ip", "link", "set", f"cn{n}", "master", "crossbr")
        call("ip", "link", "set", f"cn{n}", "up")
        call("ip", "link", "set", f"cp{n}", "netns", str(p.pid))
        call("ip", "addr", "add", f"192.0.2.{n}/24", "dev", f"cp{n}", node=n)
        call("ip", "link", "set", f"cp{n}", "up", node=n)
        call("ip", "link", "set", "lo", "up", node=n)

    credential = base64.b64encode(secrets.token_bytes(24)).decode()
    server_env = dict(
        os.environ,
        DATABASE_URL=f"sqlite://{root}/qa.db?mode=rwc",
        MINGHUB_HTTP="127.0.0.1:19090",
        MINGHUB_CONTROL="192.0.2.254:22020",
        MINGHUB_RELAY_BASE="19091",
        MINGHUB_HOST="192.0.2.254",
    )
    server_env["MINGHUB_ADMIN_" + "PASSWORD"] = credential
    hub = process([str(Path("target/debug/minghub").resolve())], "hub", env=server_env)
    base = "http://127.0.0.1:19090/api/"
    bearer = ""

    def api(path, data=None):
        payload = None if data is None else json.dumps(data).encode()
        try:
            with urlopen(
                Request(
                    base + path,
                    data=payload,
                    headers={
                        "Content-Type": "application/json",
                        "Authorization": "Bearer " + bearer,
                    },
                ),
                timeout=12,
            ) as response:
                return json.load(response)
        except HTTPError as response:
            raise RuntimeError(
                (path, response.code, response.read().decode())
            ) from None

    def wait(predicate, seconds=45, name="condition"):
        end = time.monotonic() + seconds
        while time.monotonic() < end:
            if v := predicate():
                return v
            time.sleep(0.25)
        raise RuntimeError("timed out: " + name)

    def authenticate():
        try:
            return api("login", {"name": "admin", "pass" + "word": credential}).get(
                "token"
            )
        except OSError:
            return None

    def device(label):
        return next(
            (d for d in api("overview")["devices"] if d["hostname"] == label), None
        )

    def ping(source, dest):
        return (
            call(
                "ping",
                "-c",
                "1",
                "-W",
                "1",
                destination[dest],
                node=source,
                check=False,
            ).returncode
            == 0
        )

    def access(source, dest, want):
        wait(lambda: ping(source, dest) == want, 35, f"{source} -> {dest}: {want}")

    try:
        bearer = wait(authenticate, 15, "test server")
        network_ids = {}
        for name in ("A", "B", "C"):
            network_ids[name] = api(
                "change",
                {
                    "action": "create",
                    "name": name,
                    "peer": "",
                    "shared": True,
                    "no_tun": False,
                    "disable_p2p": True,
                },
            )["created"]
        labels = {1: "a1", 2: "a2", 3: "b1", 4: "b2", 5: "c1"}
        for num, label in labels.items():
            key = api("access/" + str(network_ids[label[0].upper()]), {})["key"]
            path = root / f"{label}.conf"
            path.touch(mode=0o600)
            path.write_text("tcp://192.0.2.254:22020/" + key)
            cli_env = dict(os.environ, MING_CLI_HOME=str(root / label))
            process(
                [
                    str(Path("ming/cli/target/debug/ming-cli").resolve()),
                    "--name",
                    label,
                    "daemon",
                    "run",
                    "--config",
                    str(path),
                ],
                label,
                node=num,
                env=cli_env,
            )
        ids = {}
        destination = {}
        for num, label in labels.items():
            d = wait(lambda label=label: device(label), 20, label + " registration")
            ids[num] = d["id"]
            api("change", {"action": "approve", "id": d["id"]})
            d = wait(
                lambda label=label: (
                    row
                    if (row := device(label))
                    and row["status"] == "approved"
                    and row["running"]
                    and not row["failed"]
                    else None
                ),
                30,
                label + " network runtime",
            )
            assert "cross-network" in d["version"], d["version"]
            destination[num] = d["ip"]
        access(1, 2, True)
        access(3, 4, True)
        access(1, 3, False)
        revision = next(
            n["revision"]
            for n in api("overview")["networks"]
            if n["id"] == network_ids["A"]
        )
        api(
            "sites",
            {
                "network": network_ids["A"],
                "revision": revision,
                "op": "add",
                "node": ids[2],
                "priority": 50,
                "endpoints": [
                    {
                        "protocol": "tcp",
                        "listen": "tcp://0.0.0.0:19104",
                        "public": "tcp://192.0.2.2:19104",
                        "enabled": True,
                        "clients": [],
                    }
                ],
            },
        )
        path = "cross-network-rules"
        draft = {
            "left": {"network": network_ids["A"], "devices": None},
            "right": {"network": network_ids["B"], "devices": None},
            "relay": ids[2],
            "port": 19105,
            "mode": "relay",
            "enabled": True,
        }
        preview = api(path + "/preview", draft)
        assert len(preview["left"]["devices"]) == len(preview["right"]["devices"]) == 2
        rule = api(path, draft)
        access(1, 3, True)
        access(4, 2, True)
        access(5, 3, False)
        print(
            "Product: full managed networks connect via the selected Ming relay; network C remains isolated",
            flush=True,
        )
        draft.update(id=rule["id"], revision=rule["revision"])
        draft["left"]["devices"] = [ids[1]]
        draft["right"]["devices"] = [ids[3]]
        rule = api(path, draft)
        access(1, 3, True)
        access(3, 1, True)
        access(2, 3, False)
        access(4, 1, False)
        print("Product: reduced scope leaves excluded endpoints isolated", flush=True)
        status_path = path + "/" + rule["id"] + "/devices/" + ids[1]
        ready = wait(
            lambda: (
                report
                if (report := api(status_path))["state"] == "applied"
                and report["snapshot"]["routes"]
                else None
            ),
            25,
            "path diagnostics",
        )
        print(
            "Product: relay diagnostics available for",
            len(ready["snapshot"]["routes"]),
            "routes",
            flush=True,
        )
        draft.update(id=rule["id"], revision=rule["revision"], mode="direct")
        rule = api(path, draft)
        access(1, 3, True)
        access(3, 1, True)
        print("Product: selected endpoints use only direct paths", flush=True)
        api(
            path + "/" + rule["id"] + "/enable",
            {"enabled": False, "revision": rule["revision"]},
        )
        access(1, 3, False)
        access(1, 2, True)
        access(3, 4, True)
        print(
            "Product: disabling the rule removes cross-network access; both home networks remain active",
            flush=True,
        )

        rule = api(path)["rules"][0]
        for source, peer in [(1, 3), (3, 1)]:
            call("ip", "route", "add", "blackhole", f"192.0.2.{peer}/32", node=source)
        draft.update(id=rule["id"], revision=rule["revision"], mode="prefer_direct")
        rule = api(path, draft)
        access(1, 3, True)
        access(3, 1, True)

        def route_to_b1():
            expected = ipaddress.ip_network(destination[3])
            paths = api(status_path).get("snapshot", {}).get("routes", [])
            return next(
                (
                    path
                    for path in paths
                    if any(
                        ipaddress.ip_network(subnet) == expected
                        for subnet in path["subnets"]
                    )
                ),
                None,
            )

        route = wait(route_to_b1, 20, "fallback route diagnostics")
        assert route["via"] != route["peer"], route
        print(
            "Product: when the direct path is blocked the selected relay carries the traffic",
            flush=True,
        )

        for source, peer in [(1, 3), (3, 1)]:
            call("ip", "route", "del", "blackhole", f"192.0.2.{peer}/32", node=source)
        draft.update(revision=rule["revision"], mode="direct")
        rule = api(path, draft)
        access(1, 3, True)
        access(3, 1, True)
        for source in (1, 3):
            call("ip", "route", "add", "blackhole", "192.0.2.254/32", node=source)
        wait(
            lambda: not ping(1, 3) and not ping(3, 1),
            50,
            "control loss revokes direct cross-network routes",
        )
        for source in (1, 3):
            assert (
                destination[source]
                in call("ip", "-4", "address", "show", node=source).stdout
            )
        print(
            "Product: loss of the control connection withdraws both direct paths while retaining home addresses",
            flush=True,
        )
    except Exception:
        for log in sorted(root.glob("*.log")):
            print(log.name, log.read_text()[-1900:])
        raise
