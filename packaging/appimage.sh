#!/bin/sh
# packaging/appimage.sh <vicerpf binary> <version> <appimagetool>: vicerpf-<version>-<arch>.AppImage in this folder
set -eu
bin=$1; ver=$2; tool=$3
dir=$(mktemp -d)/vicerpf.AppDir
install -Dm755 "$bin" "$dir/usr/bin/vicerpf"
cat > "$dir/AppRun" <<'RUN'
#!/bin/sh
exec "$(dirname "$(readlink -f "$0")")/usr/bin/vicerpf" "$@"
RUN
chmod +x "$dir/AppRun"
cat > "$dir/vicerpf.desktop" <<DESK
[Desktop Entry]
Type=Application
Name=vicerpf
Exec=vicerpf
Icon=vicerpf
Terminal=true
Categories=Utility;
DESK
# a plain 1x1 icon: AppImage needs one, vicerpf has no artwork
printf '\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x01\0\0\0\x01\x08\x06\0\0\0\x1f\x15\xc4\x89\0\0\0\rIDATx\x9cc\xf8\x0f\0\0\x01\x01\0\x05\x18\xd8N\0\0\0\0IEND\xaeB`\x82' > "$dir/vicerpf.png"
ARCH=$(uname -m) "$tool" --appimage-extract-and-run "$dir" "vicerpf-$ver-$(uname -m).AppImage"
