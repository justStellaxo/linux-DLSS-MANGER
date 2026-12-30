#!/bin/sh
# Install only in this user's home. Leave profiles and backups intact.
set -eu
unset CDPATH
fail() {
    printf '%s\n' "$@" >&2
    exit 1
}
test "$(id -u)" -ne 0 || fail "Bitte ohne sudo starten. DLSS Manager wird nur für den eigenen Benutzer installiert."
case "${HOME:-}" in /*) ;; *) fail "HOME nennt kein Benutzerverzeichnis." ;; esac
cd "$(dirname "$0")"
bin="$HOME/.local/bin"
# Relative paths are invalid here and the program ignores them too.
case "${XDG_DATA_HOME:-}" in /*) data=$XDG_DATA_HOME ;; *) data="$HOME/.local/share" ;; esac
case "$bin" in
    *[!A-Za-z0-9_./\ -]*) fail "Nicht unterstütztes Zeichen im Installationspfad $bin" ;;
esac
test -x ./dlss-manager && test -s ./uninstall.sh && test -s ./dlss-manager.svg && test -s ./LICENSE && test -s ./THIRD-PARTY-NOTICES.txt ||
    fail "Das Archiv ist unvollständig. Bitte neu entpacken."
./dlss-manager --version > /dev/null ||
    fail "Das Programm startet auf diesem System nicht. Es braucht Linux x86-64 mit glibc 2.28 oder neuer." "Es wurde nichts geändert."

apps="$data/applications"
icons="$data/icons/hicolor/scalable/apps"
doc="$data/doc/dlss-manager"
for dir in "$bin" "$apps" "$icons" "$doc"; do
    found=$dir
    while ! test -e "$found"; do found=$(dirname "$found"); done
    if ! test -d "$found" || ! test -w "$found" || ! test -x "$found"; then
        fail "Keine Schreibrechte für $found. Es wurde nichts geändert." \
            "Der Ordner muss dem eigenen Benutzer gehören. sudo hilft hier nicht."
    fi
done
mkdir -p "$bin" "$apps" "$icons" "$doc"

temp=
trap 'test -z "$temp" || rm -f -- "$temp"' EXIT
# Replaces the target in one step. A running program keeps its old file.
put() {
    temp=$(mktemp "$(dirname "$3")/.dlss-manager.XXXXXX")
    cat > "$temp" < "$2"
    chmod "$1" "$temp"
    mv -fT "$temp" "$3"
    temp=
}
program="$(cd -P "$bin" && pwd -P)/dlss-manager"
running=false
if ls -l /proc/[0-9]*/exe 2>/dev/null | sed -n 's/.* -> //p' | grep -Fx -e "$program" -e "$program (deleted)" >/dev/null; then
    running=true
fi
put 755 uninstall.sh "$bin/dlss-manager-uninstall"
put 644 LICENSE "$doc/LICENSE"
put 644 THIRD-PARTY-NOTICES.txt "$doc/THIRD-PARTY-NOTICES.txt"
put 644 dlss-manager.svg "$icons/dlss-manager.svg"
put 755 dlss-manager "$bin/dlss-manager"
put 644 /dev/stdin "$apps/dlss-manager.desktop" <<DESKTOP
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
if $running; then
    printf 'DLSS Manager läuft noch in der alten Version. Fenster schließen und neu starten.\n'
fi
case ":${PATH:-}:" in
    *":$bin:"*) ;;
    *)
        printf '%s steht nicht im Suchpfad (PATH). Der Menüeintrag funktioniert trotzdem.\n' "$bin"
        printf 'Im Terminal den vollständigen Pfad verwenden: "%s/dlss-manager"\n' "$bin"
        ;;
esac
printf 'Entfernen mit: "%s/dlss-manager-uninstall"\n' "$bin"
