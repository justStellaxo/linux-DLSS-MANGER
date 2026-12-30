#!/bin/sh
# Exercise the packaged application without touching an existing installation.
set -eu
packaging=$(cd "$(dirname "$0")" && pwd)
cd "$packaging/../dist"
case "$#${2:-}" in 1 | 2--local) ;; *) echo "Usage: check-install.sh archive-name.tar.gz [--local]" >&2; exit 1 ;; esac
file=$(basename "$1")
sha256sum -c "$file.sha256"
testdir=$(mktemp -d)
old=
trap 'test -z "$old" || kill "$old" 2>/dev/null || true; chmod -R u+w "$testdir"; rm -rf -- "$testdir"' EXIT
tar -xzf "$file" -C "$testdir"
cd "$testdir/${file%.tar.gz}"
archive=$PWD
"$packaging/check-glibc.sh" ./dlss-manager ${2:+"$2"}
export HOME="$testdir/Test User"
export XDG_DATA_HOME="$HOME/.local/share" XDG_CONFIG_HOME="$HOME/.config"
app="$HOME/.local/bin/dlss-manager"
data="$XDG_DATA_HOME/dlss-manager"
log="$testdir/log"
mkdir -p "$HOME"

# Runs a command that has to fail and keeps its output.
refused() {
    if "$@" > "$log" 2>&1; then
        echo "Nicht abgelehnt: $*" >&2
        exit 1
    fi
}
says() { grep -Fq -e "$1" "$log" || { cat "$log"; echo "Fehlt in der Ausgabe: $1" >&2; exit 1; }; }
# Graphics drivers keep caches of their own once a window was open.
listing() { find "$HOME" \( -path "$data" -o -path "$HOME/.cache" \) -prune -o -print | sort; }

# Files as version 1.0.0-alpha.1 left them, with a program that is still running.
printf 'fremd\n' > "$testdir/foreign"
mkdir -p "$HOME/.local/bin" "$XDG_DATA_HOME/applications" "$XDG_DATA_HOME/doc/other"
mkdir -p "$XDG_DATA_HOME/icons/hicolor/scalable/apps" "$XDG_CONFIG_HOME"
cp "$testdir/foreign" "$HOME/.local/bin/dlss-manager-other"
cp "$testdir/foreign" "$XDG_DATA_HOME/applications/other.desktop"
listing > "$testdir/before"
cp "$(readlink -f /bin/sh)" "$app"
printf 'alt\n' > "$XDG_DATA_HOME/applications/dlss-manager.desktop"
"$app" -c 'while :; do sleep 1; done' &
old=$!
chmod 555 "$HOME/.local/bin"
refused ./install.sh
says 'Keine Schreibrechte'
chmod 755 "$HOME/.local/bin"
./install.sh > "$log"
says 'läuft noch in der alten Version'
says 'steht nicht im Suchpfad'
kill "$old"
wait "$old" 2>/dev/null || true
old=
PATH="$HOME/.local/bin:$PATH" ./install.sh > "$log"
if grep -e 'Suchpfad' -e 'alten Version' "$log"; then exit 1; fi

cmp ./dlss-manager "$app"
test -x "$app"
cmp ./uninstall.sh "$app-uninstall"
test -x "$app-uninstall"
grep -Fx "Exec=\"$app\"" "$XDG_DATA_HOME/applications/dlss-manager.desktop"
test -r "$XDG_DATA_HOME/icons/hicolor/scalable/apps/dlss-manager.svg"
for text in LICENSE THIRD-PARTY-NOTICES.txt; do
    test -s "$text"
    cmp "$text" "$XDG_DATA_HOME/doc/dlss-manager/$text"
done
for part in epaint_default_fonts anticheat-steam-apps.json anticheat-rules.json; do
    grep -Fq "$part" "$XDG_DATA_HOME/doc/dlss-manager/THIRD-PARTY-NOTICES.txt"
done
"$app" --version
"$app" --diagnose > "$testdir/report"
grep -q 'Vulkan' "$testdir/report"
game="$HOME/Test Game"
mkdir -p "$game" "$data/backups" "$data/profiles"
key=$(printf %s "$game" | sha256sum | cut -d' ' -f1)
printf '{"root":"%s","selected":"Example","profiles":{"Example":{"fps":77}}}\n' "$game" > "$data/profiles/$key.json"
printf 'unverändert\n' > "$data/backups/sentinel"
./install.sh > "$log"
grep -Fx 'unverändert' "$data/backups/sentinel"
test "$("$app" --run "$key" /usr/bin/printenv VKD3D_FRAME_RATE)" = 77
if test -n "${WAYLAND_DISPLAY:-}${DISPLAY:-}"; then
    timeout 25 "$app" --smoke-test
fi
printf 'Installation und Update geprüft.\n'

# Uninstalling. A fake `id` stands in for root.
mkdir "$testdir/root"
printf '#!/bin/sh\necho 0\n' > "$testdir/root/id"
chmod 755 "$testdir/root/id"
for script in ./install.sh ./uninstall.sh; do
    PATH="$testdir/root:$PATH" refused "$script"
    says 'ohne sudo'
done
steam="$HOME/.local/share/Steam/userdata/1/config"
mkdir -p "$steam"
printf '"UserLocalConfigStore" { "Software" { "Valve" { "Steam" { "apps" { "42" { "LaunchOptions" "'"'%s'"' --run %s %%command%%" } } } } } }\n' \
    "$app" "$key" > "$steam/localconfig.vdf"
swap="$data/backups/2026-01-01_00-00-00_000000000"
mkdir "$swap"
printf '{"game":"%s","state":"Angewendet","rows":[{"relative":"nvngx_dlss.dll","old":"a","new":"b"}]}\n' "$game" > "$swap/journal.json"
printf 'Original\n' > "$swap/0.bak"
listing > "$testdir/installed"

refused "$app" --swapped
says 'nvngx_dlss.dll'
refused "$app-uninstall" --delete-data --yes < /dev/null
says 'Die Daten werden nicht gelöscht'
says "$game"
printf '{' > "$swap/broken"
mv "$swap/broken" "$swap/journal.json"
refused "$app-uninstall" --delete-data < /dev/null
says 'Es ist unklar'
refused "$app-uninstall" < /dev/null
says 'Abgebrochen'
"$app" --run "$key" /usr/bin/true
cp "$app" "$testdir/dlss-manager"
cp "$(readlink -f /bin/sh)" "$app"
"$app" -c 'while :; do sleep 1; done' &
old=$!
refused ./uninstall.sh --yes
says 'läuft noch'
kill "$old"
wait "$old" 2>/dev/null || true
old=
cp "$testdir/dlss-manager" "$app"
listing | cmp - "$testdir/installed"
test -s "$swap/0.bak"

# Folders that lead somewhere else are left alone.
mv "$XDG_DATA_HOME/applications" "$testdir/applications"
ln -s "$testdir/applications" "$XDG_DATA_HOME/applications"
refused "$app-uninstall" --yes
says "Bleibt: $XDG_DATA_HOME/applications/dlss-manager.desktop"
test -s "$testdir/applications/dlss-manager.desktop"
rm "$XDG_DATA_HOME/applications"
mv "$testdir/applications" "$XDG_DATA_HOME/applications"
./install.sh > "$log"

# The installed copy works without the archive and keeps the data.
mv "$archive" "$testdir/away"
cd "$testdir"
echo j | "$app-uninstall" > "$log"
says 'Profilstarter in den Steam-Startoptionen:'
says '  Test Game'
says "Die eigenen Daten liegen weiter unter $data"
rm -r "$HOME/.local/share/Steam"
rmdir "$game"
listing | cmp - "$testdir/before"
test -s "$swap/0.bak"
test -s "$data/profiles/$key.json"
mv "$testdir/away" "$archive"
cd "$archive"
./uninstall.sh > "$log"
says 'nichts zu entfernen'

# The archive can still delete the data later, but not while a backup counts.
refused ./uninstall.sh --delete-data < /dev/null
says 'Es ist unklar'
printf '{"game":"%s","state":"Wiederhergestellt","rows":[{"relative":"nvngx_dlss.dll","old":"a","new":"b"}]}\n' "$game" > "$swap/journal.json"
printf '["/spiele' > "$data/folders.json"
refused ./uninstall.sh --delete-data < /dev/null
says 'Die Daten werden nicht gelöscht'
says "$data/folders.json"
mv "$data/folders.json" "$data/folders.bad"
mkdir "$testdir/outside"
cp "$testdir/foreign" "$testdir/outside/file"
ln -s "$testdir/outside" "$data/link"
./install.sh > "$log"
echo ja > "$testdir/answer"
refused ./uninstall.sh --delete-data --yes < "$testdir/answer"
says 'Abgebrochen'
test -s "$swap/0.bak"
echo LOESCHEN | ./uninstall.sh --delete-data > "$log"
says "Gelöscht: $data"
test ! -e "$data"
cmp "$testdir/foreign" "$testdir/outside/file"
listing | cmp - "$testdir/before"
./uninstall.sh --delete-data > "$log"
says 'nichts zu entfernen'
printf 'Deinstallation geprüft.\n'

# Another data folder, and a relative one that has to be ignored.
export XDG_DATA_HOME="$HOME/Andere Daten/für mich"
PATH="$HOME/.local/bin:$PATH" ./install.sh > "$log"
test -s "$XDG_DATA_HOME/applications/dlss-manager.desktop"
"$app-uninstall" --yes > "$log"
test -z "$(find "$XDG_DATA_HOME" -type f)"
rm -r "$HOME/Andere Daten"
XDG_DATA_HOME=relative ./install.sh > "$log"
test ! -e relative
XDG_DATA_HOME=relative "$app-uninstall" --yes > "$log"
listing | cmp - "$testdir/before"
printf 'Pfade geprüft.\n'
