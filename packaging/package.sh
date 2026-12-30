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
# The historical sources are only present in the repository.
sed -i 's|](../legacy/|](https://github.com/justStellaxo/linux-DLSS-MANGER/blob/6f2639c/|g;s|](../.github/|](https://github.com/justStellaxo/linux-DLSS-MANGER/blob/6f2639c/.github/|g' "$stage/$name/docs/linux-rtx-recherche.de.md"
tar -C "$stage" -czf "dist/$name.tar.gz" "$name"
cd dist
sha256sum "$name.tar.gz" > "$name.tar.gz.sha256"
cat "$name.tar.gz.sha256"
