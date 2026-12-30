#!/bin/sh
# Exercise the packaged application without touching an existing installation.
set -eu
cd "$(dirname "$0")/../dist"
test "$#" -eq 1 || { echo "Usage: check-install.sh archive-name.tar.gz" >&2; exit 1; }
file=$(basename "$1")
sha256sum -c "$file.sha256"
testdir=$(mktemp -d)
trap 'rm -rf -- "$testdir"' EXIT
tar -xzf "$file" -C "$testdir"
cd "$testdir/${file%.tar.gz}"
export HOME="$testdir/Test User"
export XDG_DATA_HOME="$HOME/.local/share"
mkdir -p "$HOME"
./install.sh
app="$HOME/.local/bin/dlss-manager"
cmp ./dlss-manager "$app"
test -x "$app"
grep -Fx "Exec=\"$app\"" "$XDG_DATA_HOME/applications/dlss-manager.desktop"
test -r "$XDG_DATA_HOME/icons/hicolor/scalable/apps/dlss-manager.svg"
for text in LICENSE THIRD-PARTY-NOTICES.txt; do
    test -s "$text"
    cmp "$text" "$XDG_DATA_HOME/doc/dlss-manager/$text"
done
grep -Fq 'epaint_default_fonts' "$XDG_DATA_HOME/doc/dlss-manager/THIRD-PARTY-NOTICES.txt"
"$app" --version
"$app" --diagnose > "$testdir/report"
grep -q 'Vulkan' "$testdir/report"
game="$HOME/Test Game"
mkdir -p "$game" "$XDG_DATA_HOME/dlss-manager/backups" "$XDG_DATA_HOME/dlss-manager/profiles"
key=$(printf %s "$game" | sha256sum | cut -d' ' -f1)
printf '{"root":"%s","selected":"Example","profiles":{"Example":{"fps":77}}}\n' "$game" > "$XDG_DATA_HOME/dlss-manager/profiles/$key.json"
printf 'unverändert\n' > "$XDG_DATA_HOME/dlss-manager/backups/sentinel"
./install.sh
grep -Fx 'unverändert' "$XDG_DATA_HOME/dlss-manager/backups/sentinel"
test "$("$app" --run "$key" /usr/bin/printenv DXVK_FRAME_RATE)" = 77
if test -n "${WAYLAND_DISPLAY:-}${DISPLAY:-}"; then
    timeout 25 "$app" --smoke-test
fi
printf 'Installation und Update geprüft.\n'
