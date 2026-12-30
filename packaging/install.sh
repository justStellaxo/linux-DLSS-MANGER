#!/bin/sh
# Install only in this user's home. Leave profiles and backups intact.
set -eu
cd "$(dirname "$0")"
bin="$HOME/.local/bin"
data="${XDG_DATA_HOME:-$HOME/.local/share}"
case "$bin" in
    *[!A-Za-z0-9_./\ -]*) echo "Nicht unterstütztes Zeichen im Installationspfad" >&2; exit 1 ;;
esac
test -x ./dlss-manager
test -s ./LICENSE
test -s ./THIRD-PARTY-NOTICES.txt
mkdir -p "$bin" "$data/applications" "$data/icons/hicolor/scalable/apps" "$data/doc/dlss-manager"
temp=$(mktemp "$bin/.dlss-manager.XXXXXX")
trap 'rm -f -- "$temp"' EXIT
install -m 755 ./dlss-manager "$temp"
mv -T "$temp" "$bin/dlss-manager"
install -m 644 dlss-manager.svg "$data/icons/hicolor/scalable/apps/dlss-manager.svg"
install -m 644 LICENSE THIRD-PARTY-NOTICES.txt "$data/doc/dlss-manager/"
cat > "$data/applications/dlss-manager.desktop" <<DESKTOP
[Desktop Entry]
Type=Application
Name=DLSS Manager
Comment=DLSS-Versionen und Spieleprofile verwalten
Exec="$bin/dlss-manager"
Icon=dlss-manager
Categories=Game;Utility;
Terminal=false
StartupWMClass=dlss-manager
DESKTOP
printf 'Installiert unter %s/dlss-manager\n' "$bin"
