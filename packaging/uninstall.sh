#!/bin/sh
# Remove what install.sh installed. Profiles and backups stay unless asked otherwise.
set -eu
unset CDPATH

usage() {
    cat <<'TEXT'
Entfernt DLSS Manager für den eigenen Benutzer.

  --yes          ohne Rückfrage entfernen, die eigenen Daten bleiben
  --delete-data  auch Profile, Sicherungen, Katalog und Messungen löschen
                 (fragt immer nach und lehnt ab, solange Spieldateien getauscht sind)
TEXT
}
fail() {
    printf '%s\n' "$@" >&2
    exit 1
}
say() { printf '%s\n' "$@"; }
present() { test -e "$1" || test -L "$1"; }

# Whether a program was started from the given file, even if that was replaced since.
running() {
    ls -l /proc/[0-9]*/exe 2>/dev/null | sed -n 's/.* -> //p' |
        grep -Fx -e "$1" -e "$1 (deleted)" >/dev/null
}

# Sets `swaps` to none, some or unclear and `details` to what the program said.
check_swaps() {
    details=
    if test -n "$tool"; then
        code=0
        details=$("$tool" --swapped 2>&1) || code=$?
        case $code in
            0) swaps=none ;;
            3) swaps=some ;;
            *) swaps=unclear ;;
        esac
    elif present "$own/backups"; then
        swaps=unclear
        details="Das Programm dlss-manager fehlt, das die Sicherungen prüft. Dieses Skript aus dem entpackten Archiv starten."
    else
        swaps=none
    fi
}
refuse_with_swaps() {
    test "$swaps" != none || return 0
    if test "$swaps" = some; then
        say "" "Die Daten werden nicht gelöscht. In diesen Spielen liegen noch getauschte Dateien:" "$details" "" \
            "Nur die Sicherungen im Datenordner führen zu den Originalen zurück." \
            "Zuerst in DLSS Manager unter „Sicherungen“ jeden Wechsel wiederherstellen. Gibt es das Spiel" \
            "nicht mehr, dort „Aktuellen Stand übernehmen“ wählen. Danach dieses Skript erneut starten."
    else
        say "" "Die Daten werden nicht gelöscht. Es ist unklar, ob noch Spieldateien getauscht sind:" "$details" "" \
            "Ohne die Sicherungen im Datenordner ließen sich die Originale nicht zurückholen."
    fi >&2
    fail "Es wurde nichts entfernt."
}

# Sets `starters` to what the program said and `listed` to whether that is all there is.
check_starters() {
    listed=true
    starters=
    if test -n "$tool"; then
        starters=$("$tool" --starters 2>&1) || listed=false
    fi
}
refuse_with_damage() {
    if $listed; then return; fi
    say "" "Die Daten werden nicht gelöscht. Es ist unklar, welche Spiele sie noch brauchen:" "$starters" "" \
        "DLSS Manager öffnen und eine beschädigte Datei dort beiseitelegen. Danach dieses Skript erneut starten." >&2
    fail "Es wurde nichts entfernt."
}

# remove BASE FOLDER NAME: only a regular file that really lies in that folder.
remove() {
    file="$1/$2$3"
    present "$file" || return 0
    folder="$1/$2"
    folder=${folder%/}
    base=$(cd -P "$1" && pwd -P) || base=
    place=$(cd -P "$folder" && pwd -P) || place=
    wanted="$base/$2"
    if test -z "$base" || test "$place" != "${wanted%/}"; then
        say "Bleibt: $file (der Ordner ist eine Verknüpfung an einen anderen Ort)"
        left=1
    elif test -L "$file" || ! test -f "$file"; then
        say "Bleibt: $file (keine Datei aus der Installation)"
        left=1
    elif rm -f -- "$file"; then
        say "Entfernt: $file"
    else
        say "Bleibt: $file (ließ sich nicht entfernen)"
        left=1
    fi
}

main() {
    yes=false
    delete=false
    for option; do
        case $option in
            --yes) yes=true ;;
            --delete-data) delete=true ;;
            --help | -h) usage && return ;;
            *) usage >&2 && fail "" "Unbekannte Option: $option" ;;
        esac
    done
    test "$(id -u)" -ne 0 || fail "Bitte ohne sudo starten. DLSS Manager ist nur für den eigenen Benutzer installiert."
    case "${HOME:-}" in /*) ;; *) fail "HOME nennt kein Benutzerverzeichnis." ;; esac
    bin="$HOME/.local/bin"
    case "${XDG_DATA_HOME:-}" in /*) data=$XDG_DATA_HOME ;; *) data="$HOME/.local/share" ;; esac
    own="$data/dlss-manager"

    # The copy next to this script knows the options used here, an older installed one may not.
    tool="$(cd "$(dirname "$0")" && pwd)/dlss-manager"
    test -x "$tool" || tool="$bin/dlss-manager"
    test -x "$tool" || tool=

    installed=false
    for file in "$bin/dlss-manager" "$bin/dlss-manager-uninstall" "$data/applications/dlss-manager.desktop" \
        "$data/icons/hicolor/scalable/apps/dlss-manager.svg" "$data/doc/dlss-manager/LICENSE" \
        "$data/doc/dlss-manager/THIRD-PARTY-NOTICES.txt"; do
        if present "$file"; then installed=true; fi
    done
    if $delete && ! present "$own"; then
        say "Kein Datenordner vorhanden: $own"
        delete=false
    fi
    if ! $installed && ! $delete; then
        say "DLSS Manager ist nicht installiert, es gibt nichts zu entfernen."
        if present "$own"; then say "Die eigenen Daten liegen weiter unter $own"; fi
        return
    fi
    program=$(cd -P "$bin" 2>/dev/null && pwd -P) || program=$bin
    if running "$program/dlss-manager" || { test -n "$tool" && running "$tool"; }; then
        fail "DLSS Manager läuft noch. Erst das Fenster schließen, dann erneut starten." "Es wurde nichts entfernt."
    fi

    check_swaps
    if $delete; then
        if test -L "$own" || ! test -d "$own"; then
            fail "$own ist kein normaler Ordner, sondern zum Beispiel eine Verknüpfung." \
                "Diese Daten bitte selbst löschen. Es wurde nichts entfernt."
        fi
        refuse_with_swaps
    fi
    check_starters
    if $delete; then refuse_with_damage; fi

    if $installed; then
        say "WICHTIG: Steam-Spiele mit Profilstarter starten ohne DLSS Manager nicht mehr." \
            "Der Starter ist der Eintrag „… dlss-manager … --run … %command%“ in Steam unter" \
            "Eigenschaften → Allgemein → Startoptionen. Dieses Skript ändert Steam nicht." \
            "Den Eintrag bei jedem betroffenen Spiel selbst löschen." ""
        if test -n "$starters"; then say "$starters"; fi
        if test -z "$tool" || ! $listed; then
            say "Welche Spiele betroffen sind, ließ sich nicht vollständig ermitteln. Bitte in Steam nachsehen."
        fi
        say "" "Läuft Steam gerade, kann die Liste veraltet sein. Bei anderen Launchern ebenfalls nachsehen."
        if ! $delete && test "$swaps" = some; then
            say "" "In diesen Spielen liegen noch getauschte Dateien. Sie bleiben getauscht:" "$details" \
                "Besser zuerst in DLSS Manager unter „Sicherungen“ wiederherstellen. Die Sicherungen bleiben erhalten."
        elif ! $delete && test "$swaps" = unclear; then
            say "" "Ob noch Spieldateien getauscht sind, ist unklar:" "$details"
        fi
        say "" "Eingerichtete Unlock-Module bleiben im System. Am einfachsten vorher zurücknehmen," \
            "in DLSS Manager auf der Seite „Unlocks“."
    fi

    say ""
    if $delete; then
        say "Gelöscht werden das Programm und alle eigenen Daten unter" "  $own" \
            "Dazu gehören Profile, Sicherungen, DLL-Katalog, Messungen, Startberichte und Unlock-Skripte" \
            "samt Rückweg. Das lässt sich nicht rückgängig machen."
        printf 'Zum Bestätigen LOESCHEN eingeben: '
        read -r answer || answer=
        say ""
        test "$answer" = LOESCHEN || fail "Abgebrochen. Es wurde nichts entfernt."
        # Some time has passed since the first look.
        if running "$program/dlss-manager"; then fail "DLSS Manager wurde gestartet. Es wurde nichts entfernt."; fi
        check_swaps
        refuse_with_swaps
        rm -rf --one-file-system -- "$own" ||
            fail "Der Datenordner ließ sich nicht vollständig löschen: $own" "Sonst wurde nichts entfernt."
        say "Gelöscht: $own"
    elif ! $yes; then
        say "Profile, Sicherungen und die übrigen eigenen Daten bleiben unter" "  $own"
        printf 'DLSS Manager jetzt entfernen? [j/N] '
        read -r answer || answer=
        say ""
        case $answer in j | J | ja | Ja) ;; *) fail "Abgebrochen. Es wurde nichts entfernt." ;; esac
    fi

    left=0
    remove "$bin" "" dlss-manager
    remove "$data" applications/ dlss-manager.desktop
    remove "$data" icons/hicolor/scalable/apps/ dlss-manager.svg
    remove "$data" doc/dlss-manager/ LICENSE
    remove "$data" doc/dlss-manager/ THIRD-PARTY-NOTICES.txt
    # Only if it is empty now.
    if ! test -L "$data/doc/dlss-manager"; then rmdir -- "$data/doc/dlss-manager" 2>/dev/null || true; fi
    remove "$bin" "" dlss-manager-uninstall
    if present "$own"; then say "Die eigenen Daten liegen weiter unter $own"; fi
    if test "$left" -ne 0; then
        fail "Nicht alles wurde entfernt, siehe oben."
    fi
    say "DLSS Manager ist entfernt."
}
# The script removes itself, so all of it is read before it starts.
main "$@"
exit
