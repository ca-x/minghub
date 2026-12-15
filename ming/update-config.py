"""Enable the NSH runtime feed only for builds with a pinned signing key."""

import json
import os
from pathlib import Path

path = Path(__file__).with_name("nsh.json")
data = json.loads(path.read_text(encoding="utf-8"))
key = os.environ.get("MING_UPDATE_PUBLIC_KEY", "").strip()
if key:
    data["updater"] = {"source": "runtime", "publicKey": key}
    path.write_text(json.dumps(data, indent=2) + "\n", encoding="utf-8")
