#!/usr/bin/env bash
set -eu
cd "$(dirname "$0")"
mkdir -p build/classes
javac --release 11 -classpath "$ANDROID_HOME/platforms/android-35/android.jar" -d build/classes MingVpn.java
jar cf build/ming.jar -C build/classes .
