"""Package the signed Wintun distribution with its license."""

import hashlib
import io
import sys
import urllib.request
import zipfile
from pathlib import Path

dest, arch = Path(sys.argv[1]), sys.argv[2]
with urllib.request.urlopen(
    "https://www.wintun.net/builds/wintun-0.14.1.zip", timeout=90
) as response:
    data = response.read()
if (
    hashlib.sha256(data).hexdigest()
    != "07c256185d6ee3652e09fa55c0b673e2624b565e02c4b9091c79ca7d2f24ef51"
):
    raise ValueError("Invalid Wintun checksum")
with zipfile.ZipFile(io.BytesIO(data)) as archive:
    (dest / "wintun.dll").write_bytes(archive.read(f"wintun/bin/{arch}/wintun.dll"))
    (dest / "Wintun-LICENSE.txt").write_bytes(archive.read("wintun/LICENSE.txt"))
