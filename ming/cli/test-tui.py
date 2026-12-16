import fcntl
import json
import os
import pty
import re
import select
import struct
import subprocess
import tempfile
import termios
import time
from pathlib import Path

cli = os.environ.get("MING_CLI_BIN", os.path.abspath("ming/cli/target/debug/ming-cli"))
tmp = tempfile.TemporaryDirectory()
os.environ.update(MING_CLI_HOME=tmp.name, TERM="xterm-256color", MING_LANG="en")


def cmd(*args, data=None):
    return subprocess.run(
        [cli, *args],
        check=False,
        input=data,
        capture_output=True,
        text=True,
        timeout=20,
    )


def status():
    return json.loads(cmd("daemon", "status").stdout)


def launch():
    global m, s, p, original
    m, s = pty.openpty()
    fcntl.ioctl(s, termios.TIOCSWINSZ, struct.pack("HHHH", 28, 90, 0, 0))
    original = termios.tcgetattr(s)
    p = subprocess.Popen([cli], stdin=s, stdout=s, stderr=s)
    return send("")


def send(keys, delay=0.4):
    os.write(m, keys.encode())
    buf = b""
    t = time.time() + delay
    while time.time() < t:
        if select.select([m], [], [], 0.04)[0]:
            buf += os.read(m, 65536)
    return re.sub(r"\x1b\[[?0-9;]*[a-zA-Z]", "", buf.decode(errors="ignore"))


def quit():
    send("q")
    assert p.wait(5) == 0
    assert termios.tcgetattr(s) == original
    os.close(m)
    os.close(s)


url = "tcp://127.0.0.1:29902/dek_hidden"
try:
    print("initial", status(), flush=True)
    screen = launch()
    assert "鸣台" in screen and os.uname().nodename in screen
    assert "语言" in send("3i")
    assert "Language" in send("i")
    send("3")
    flag = os.path.join(tmp.name, "telemetry")
    assert not os.path.exists(flag)
    send("t")
    assert Path(flag).read_text() == "1"
    send("t")
    assert Path(flag).read_text() == "0"
    assert not os.path.exists(os.path.join(tmp.name, "last-report"))
    send("3s")
    assert "dek_hidden" not in send(url)
    assert "127.0.0.1" in send("\r")
    send("y", 1.5)
    print("started", status(), flush=True)
    assert "pid" in status()
    assert cmd("daemon", "start", data=url).returncode != 0
    quit()
    assert "pid" in status()
    assert "PID" in launch()
    send("dy", 2.5)
    assert status()["state"] == "stopped"
    quit()
    print("TUI daemon start / duplicate / detach / stop / restore ok")
    assert cmd("daemon", "start", data=url).returncode == 0
    assert cmd("daemon", "stop").returncode == 0
    assert cmd("--name", "  ", "daemon", "start", data=url).returncode != 0
    assert cmd("--name", "Studio 桌面", "daemon", "start", data=url).returncode == 0
    assert status()["name"] == "Studio 桌面"
    assert cmd("daemon", "stop").returncode == 0
    print("stdin daemon commands and custom names ok")
    del os.environ["MING_LANG"]
    launch()
    send("3I")
    quit()
    launch()
    assert "语言" in send("3")
    send("i")
    send("3e")
    send("鸣 Lab 01\r")
    assert Path(tmp.name, "name").read_text() == "鸣 Lab 01"
    send("1c")
    assert "dek_hidden" not in send(url)
    send("\r")
    send("y", 1)
    file = Path(tmp.name, "connection")
    send("s")
    send("\x1b")
    assert not file.exists()
    send("sy")
    assert file.read_text() == url and file.stat().st_mode & 0o077 == 0
    machine = Path(tmp.name, "machine").read_text()
    quit()
    screen = launch()
    assert "鸣台" in screen and re.search(r"鸣\s*Lab\s*01", screen), screen
    send("r", 1)
    send("by", 2)
    assert "pid" in status()
    assert status()["name"] == "鸣 Lab 01"
    assert Path(tmp.name, "machine").read_text() == machine
    quit()
    assert "pid" in status()
    assert cmd("daemon", "stop").returncode == 0
    launch()
    send("2x")
    assert file.exists()
    send("\x1b")
    assert file.exists()
    send("xy")
    assert not file.exists()
    quit()
    print("language / consent / reconnect / handoff / clear ok")
finally:
    cmd("daemon", "stop")
    if p.poll() is None:
        p.terminate()
