#!/usr/bin/env bash
# Builds dist/NAME.tar.gz and its .sha256, in the format install.sh and the AUR expect.
# Usage: scripts/package.sh BINARY NAME
set -euo pipefail

bin=$1 name=$2
headers=$(readelf -lW "$bin")
if [[ $headers == *INTERP* ]]; then
	echo "error: $bin is not static" >&2
	exit 1
fi

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
install -Dm755 "$bin" "$tmp/$name/kaban"
install -Dm644 -t "$tmp/$name" README.md LICENSE assets/LiberationMono-LICENSE

mkdir -p dist
tar -C "$tmp" --owner=0 --group=0 -czf "dist/$name.tar.gz" "$name"
cd dist
sha256sum "$name.tar.gz" >"$name.tar.gz.sha256"
