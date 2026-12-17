#!/bin/sh
# packaging/deb.sh <vicerpf binary> <version> <deb arch: amd64 or arm64>: vicerpf_<version>_<arch>.deb in this folder
set -eu
bin=$1; ver=$2; arch=$3
root=$(mktemp -d)
chmod 755 "$root"
install -Dm755 "$bin" "$root/usr/bin/vicerpf"
mkdir -p "$root/DEBIAN"
cat > "$root/DEBIAN/control" <<CTL
Package: vicerpf
Version: $ver
Architecture: $arch
Maintainer: vicerpf <https://github.com/0x000NULL/vicerpf>
Section: utils
Priority: optional
Homepage: https://github.com/0x000NULL/vicerpf
Description: GTA VI RPF9 archive tool
 List, extract, convert, verify and rebuild GTA VI's archives, and make mods for them.
CTL
dpkg-deb --build --root-owner-group "$root" "vicerpf_${ver}_${arch}.deb"
rm -rf "$root"
