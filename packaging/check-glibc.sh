#!/bin/sh
# Name the newest C library that a program asks for and stop if older systems lack it.
# Usage: check-glibc.sh PROGRAM [--local]
set -eu
limit=2.28
# Programs name the versions as plain text. The app reads its own need the same way, see flatpak.rs.
need=$(LC_ALL=C grep -aoE 'GLIBC_2\.[0-9]+' "$1" | cut -d_ -f2 | sort -Vu | tail -1)
test -n "$need" || { echo "Keine Angabe zur glibc gefunden: $1" >&2; exit 1; }
echo "Benötigt glibc $need, erlaubt ist höchstens $limit."
test "$(printf '%s\n' "$need" "$limit" | sort -V | tail -1)" != "$limit" || exit 0
if test "${2:-}" = --local; then
    echo "Nur für Systeme mit glibc $need oder neuer. Nicht weitergeben." >&2
    exit 0
fi
echo "Das Programm läuft auf älteren Systemen nicht. Zum Weitergeben mit dem GitHub-Ablauf „Package“ bauen," \
    "nur für diesen Rechner mit --local." >&2
exit 1
