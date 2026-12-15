"""Attach the app's multi-size icon and process manifest to an unsigned Windows binary."""

import ctypes as c
import struct
import sys
from ctypes import wintypes as w
from pathlib import Path

root = Path(__file__).parent
exe = Path(sys.argv[1]).resolve(strict=True)
kernel = c.WinDLL("kernel32", use_last_error=True)


def api(name, result, *types):
    fn = getattr(kernel, name)
    fn.argtypes, fn.restype = types, result
    return fn


def checked(result):
    if not result:
        raise c.WinError(c.get_last_error())
    return result


begin = api("BeginUpdateResourceW", w.HANDLE, w.LPCWSTR, w.BOOL)
put = api(
    "UpdateResourceW", w.BOOL, w.HANDLE, w.LPVOID, w.LPVOID, w.WORD, w.LPVOID, w.DWORD
)
finish = api("EndUpdateResourceW", w.BOOL, w.HANDLE, w.BOOL)
icon = (root / "ming.ico").read_bytes()
count = struct.unpack_from("<H", icon, 4)[0]
group = bytearray(icon[:6])
resources = [(24, 1, (root / "ming.manifest").read_bytes())]
for i in range(count):
    pos = 6 + 16 * i
    size, offset = struct.unpack_from("<II", icon, pos + 8)
    resources.append((3, i + 1, icon[offset : offset + size]))
    group.extend(icon[pos : pos + 12] + struct.pack("<H", i + 1))
resources.append((14, 1, bytes(group)))
handle = checked(begin(str(exe), False))
try:
    for kind, rid, data in resources:
        checked(put(handle, kind, rid, 0, data, len(data)))
except BaseException:
    finish(handle, True)
    raise
checked(finish(handle, False))

load = api("LoadLibraryExW", w.HANDLE, w.LPCWSTR, w.HANDLE, w.DWORD)
find = api("FindResourceExW", w.HANDLE, w.HANDLE, w.LPVOID, w.LPVOID, w.WORD)
get = api("LoadResource", w.HANDLE, w.HANDLE, w.HANDLE)
size_of = api("SizeofResource", w.DWORD, w.HANDLE, w.HANDLE)
lock = api("LockResource", w.LPVOID, w.HANDLE)
module = checked(load(str(exe), None, 2))
for kind, rid, data in resources:
    resource = checked(find(module, kind, rid, 0))
    ptr = checked(lock(checked(get(module, resource))))
    if c.string_at(ptr, size_of(module, resource)) != data:
        raise ValueError(f"PE resource mismatch {kind} {rid}")
