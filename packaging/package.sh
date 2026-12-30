#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
cargo build --locked --release -j 3
program=target/release/dlss-manager
version=$("$program" --version | cut -d' ' -f3)
name=dlss-manager-"$version"-linux-$(uname -m)
stage=$(mktemp -d)
trap 'rm -rf -- "$stage"' EXIT
mkdir -p "$stage/$name/docs" dist
install -m 755 "$program" packaging/install.sh "$stage/$name/"
install -m 644 packaging/dlss-manager.svg README.md "$stage/$name/"
install -m 644 docs/uebersicht.png docs/handbuch.md docs/abnahme.md docs/status.md docs/arbeitsplan.md docs/linux-rtx-recherche.de.md "$stage/$name/docs/"
tar -C "$stage" -czf "dist/$name.tar.gz" "$name"
cd dist
sha256sum "$name.tar.gz" > "$name.tar.gz.sha256"
cat "$name.tar.gz.sha256"
