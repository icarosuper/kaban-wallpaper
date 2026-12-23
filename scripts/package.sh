#!/usr/bin/env bash
# Monta dist/NOME.tar.gz e o .sha256, no formato que o install.sh e o AUR esperam.
# Uso: scripts/package.sh BINÁRIO NOME
set -euo pipefail

bin=$1 name=$2
headers=$(readelf -lW "$bin")
if [[ $headers == *INTERP* ]]; then
	echo "erro: $bin não é estático" >&2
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
