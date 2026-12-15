#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
out=ios/build/MingTunnel.appex
mkdir -p "$out"
export IPHONEOS_DEPLOYMENT_TARGET=15.0
cargo rustc --lib --locked --release --no-default-features --target aarch64-apple-ios \
    --manifest-path ext/ming-native/Cargo.toml --crate-type staticlib --target-dir ios/build/target
xcrun --sdk iphoneos clang -target arm64-apple-ios15.0 -fobjc-arc -fblocks -Os \
    -fapplication-extension -Wl,-e,_NSExtensionMain -Wl,-dead_strip \
    ios/Provider.m ios/build/target/aarch64-apple-ios/release/libming_native.a \
    -framework Foundation -framework NetworkExtension -framework Security \
    -framework CoreFoundation -framework SystemConfiguration -framework Network \
    -framework UIKit -lc++ -lz -liconv -lresolv -o "$out/MingTunnel"
python3 - "$out" <<'PY'
import plistlib, sys, json
from pathlib import Path
app = json.loads(Path('nsh.json').read_text())
info = dict(CFBundleName="MingTunnel", CFBundleIdentifier=app['id']+".tunnel",
    CFBundleExecutable="MingTunnel", CFBundlePackageType="XPC!",
    CFBundleShortVersionString=app["version"], CFBundleVersion=str(app["build"]),
    MinimumOSVersion="15.0", CFBundleSupportedPlatforms=["iPhoneOS"],
    NSExtension=dict(NSExtensionPointIdentifier="com.apple.networkextension.packet-tunnel",
                     NSExtensionPrincipalClass="MingProvider"))
(Path(sys.argv[1]) / 'Info.plist').write_bytes(plistlib.dumps(info))
PY
