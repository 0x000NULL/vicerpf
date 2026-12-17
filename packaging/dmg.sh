#!/bin/sh
# packaging/dmg.sh <vicerpf binary> <version>: vicerpf-<version>-macos.dmg in this folder (open it, drag vicerpf to /usr/local/bin)
set -eu
bin=$1; ver=$2
dir=$(mktemp -d)/vicerpf
mkdir -p "$dir"
cp "$bin" "$dir/vicerpf"
cp README.md LICENSE "$dir/" 2>/dev/null || true
hdiutil create -volname "vicerpf $ver" -srcfolder "$dir" -ov -format UDZO "vicerpf-$ver-macos.dmg"
