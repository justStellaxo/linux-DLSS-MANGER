#!/bin/sh
# Build the package below dist/. With --local it may need the C library of this computer.
set -eu
case "$*" in "" | --local) ;; *) echo "Usage: package.sh [--local]" >&2; exit 1 ;; esac
cd "$(dirname "$0")/.."
notices=$(mktemp)
trap 'rm -f -- "$notices"' EXIT
packaging/third-party-notices.py "$notices"
cargo build --locked --release -j "${JOBS:-2}"
program=${CARGO_TARGET_DIR:-target}/release/dlss-manager
packaging/check-glibc.sh "$program" "$@"
version=$("$program" --version | cut -d' ' -f3)
name=dlss-manager-"$version"-linux-$(uname -m)
stage=$(mktemp -d)
trap 'rm -rf -- "$stage" "$notices"' EXIT
mkdir -p "$stage/$name/docs" dist
install -m 755 "$program" packaging/install.sh packaging/uninstall.sh "$stage/$name/"
install -m 644 packaging/dlss-manager.svg README.md LICENSE "$stage/$name/"
install -m 644 "$notices" "$stage/$name/THIRD-PARTY-NOTICES.txt"
install -m 644 docs/uebersicht.png docs/handbuch.md docs/testanleitung.md docs/abnahme.md docs/status.md docs/arbeitsplan.md docs/linux-rtx-recherche.de.md "$stage/$name/docs/"
# The historical sources are only present in the repository.
sed -i 's|](../legacy/|](https://github.com/justStellaxo/linux-DLSS-MANGER/blob/6f2639c/|g;s|](../.github/|](https://github.com/justStellaxo/linux-DLSS-MANGER/blob/6f2639c/.github/|g' "$stage/$name/docs/linux-rtx-recherche.de.md"
tar -C "$stage" -czf "dist/$name.tar.gz" "$name"
cd dist
sha256sum "$name.tar.gz" > "$name.tar.gz.sha256"
cat "$name.tar.gz.sha256"
