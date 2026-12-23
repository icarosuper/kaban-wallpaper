#!/usr/bin/env bash
# Instala ou atualiza o kaban em ~/.local/bin, a partir da última release:
#
#   curl -fsSL https://raw.githubusercontent.com/icarosuper/kaban-wallpaper/master/install.sh | bash
#
# Não usa sudo e não ativa o início com a sessão (`kaban autostart enable`).
set -euo pipefail

URL="https://github.com/icarosuper/kaban-wallpaper/releases/latest/download"
DEST="$HOME/.local/bin"

die() {
	echo "erro: $*" >&2
	exit 1
}

# Dentro de uma função para um download interrompido do script não executar pela metade.
main() {
	[ "$(uname -s)" = Linux ] || die "o kaban só funciona no Linux"
	for bin in curl tar gzip sha256sum install; do
		command -v "$bin" >/dev/null || die "falta o programa '$bin'"
	done

	local arch name
	case "$(uname -m)" in
	x86_64 | amd64) arch=x86_64 ;;
	aarch64 | arm64) arch=aarch64 ;;
	*) die "não há binário para $(uname -m); compile com cargo (veja o README)" ;;
	esac
	name="kaban-linux-$arch"

	tmp=$(mktemp -d)
	trap 'rm -rf "$tmp"' EXIT

	echo "Baixando $name..."
	curl -fsSL -o "$tmp/$name.tar.gz" "$URL/$name.tar.gz" || die "não foi possível baixar $URL/$name.tar.gz"
	curl -fsSL -o "$tmp/$name.tar.gz.sha256" "$URL/$name.tar.gz.sha256" || die "não foi possível baixar o checksum"
	(cd "$tmp" && sha256sum -c "$name.tar.gz.sha256" >/dev/null) || die "o checksum não confere; nada foi instalado"
	tar -C "$tmp" -xzf "$tmp/$name.tar.gz"
	"$tmp/$name/kaban" --version >/dev/null || die "o binário baixado não funciona aqui; nada foi instalado"

	# Copia ao lado e renomeia: dá para atualizar com um wallpaper na tela.
	mkdir -p "$DEST"
	install -m755 "$tmp/$name/kaban" "$DEST/.kaban.new"
	mv -f "$DEST/.kaban.new" "$DEST/kaban"
	echo "Instalado: $("$DEST/kaban" --version) em $DEST/kaban"

	local found
	found=$(command -v kaban || true)
	if [ -z "$found" ]; then
		echo "aviso: $DEST não está no PATH; adicione-o para usar o comando kaban"
	elif [ "$found" != "$DEST/kaban" ]; then
		echo "aviso: o comando kaban ainda abre outra instalação, em $found; remova-a"
	fi
	if ! command -v ffmpeg >/dev/null || ! command -v ffprobe >/dev/null; then
		echo "aviso: instale o ffmpeg para converter vídeos"
	fi
	echo "Para começar: kaban --help"
}

main
