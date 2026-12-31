#!/bin/sh
# packaging/dmg.sh <vicerpf binary> <vicerpf-app binary> <version>: vicerpf-<version>-macos.dmg in this folder (open it, drag both programs to /usr/local/bin)
set -eu
bin=$1; app=$2; ver=$3
dir=$(mktemp -d)/vicerpf
mkdir -p "$dir"
cp "$bin" "$dir/vicerpf"
cp "$app" "$dir/vicerpf-app"
cp README.md LICENSE "$dir/" 2>/dev/null || true
hdiutil create -volname "vicerpf $ver" -srcfolder "$dir" -ov -format UDZO "vicerpf-$ver-macos.dmg"
