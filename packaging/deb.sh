#!/bin/sh
# packaging/deb.sh <vicerpf binary> <vicerpf-app binary> <version> <deb arch: amd64 or arm64>: vicerpf_<version>_<arch>.deb in this folder
set -eu
bin=$1; app=$2; ver=$3; arch=$4
root=$(mktemp -d)
chmod 755 "$root"
install -Dm755 "$bin" "$root/usr/bin/vicerpf"
install -Dm755 "$app" "$root/usr/bin/vicerpf-app"
install -Dm644 assets/icon-256.png "$root/usr/share/icons/hicolor/256x256/apps/vicerpf.png"
mkdir -p "$root/usr/share/applications"
cat > "$root/usr/share/applications/vicerpf.desktop" <<DESK
[Desktop Entry]
Type=Application
Name=vicerpf
Exec=vicerpf-app
Icon=vicerpf
Categories=Utility;
DESK
mkdir -p "$root/DEBIAN"
cat > "$root/DEBIAN/control" <<CTL
Package: vicerpf
Version: $ver
Architecture: $arch
Maintainer: vicerpf <https://github.com/0x000NULL/vicerpf>
Section: utils
Priority: optional
Depends: libasound2t64 | libasound2
Homepage: https://github.com/0x000NULL/vicerpf
Description: GTA VI RPF9 archive tool
 List, extract, convert, verify and rebuild GTA VI's archives, and make mods for them.
CTL
dpkg-deb --build --root-owner-group "$root" "vicerpf_${ver}_${arch}.deb"
rm -rf "$root"
