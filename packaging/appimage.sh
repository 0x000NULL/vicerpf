#!/bin/sh
# packaging/appimage.sh <vicerpf binary> <vicerpf-app binary> <version> <appimagetool>: vicerpf-<version>-<arch>.AppImage in this folder
set -eu
bin=$1; app=$2; ver=$3; tool=$4
dir=$(mktemp -d)/vicerpf.AppDir
install -Dm755 "$bin" "$dir/usr/bin/vicerpf"
install -Dm755 "$app" "$dir/usr/bin/vicerpf-app"
cat > "$dir/AppRun" <<'RUN'
#!/bin/sh
bin=$(dirname "$(readlink -f "$0")")/usr/bin
# opened from the desktop: the window
[ $# -gt 0 ] || [ -t 1 ] || exec "$bin/vicerpf-app"
exec "$bin/vicerpf" "$@"
RUN
chmod +x "$dir/AppRun"
cat > "$dir/vicerpf.desktop" <<DESK
[Desktop Entry]
Type=Application
Name=vicerpf
Exec=vicerpf
Icon=vicerpf
Terminal=false
Categories=Utility;
DESK
cp assets/icon-256.png "$dir/vicerpf.png"
ARCH=$(uname -m) "$tool" --appimage-extract-and-run "$dir" "vicerpf-$ver-$(uname -m).AppImage"
