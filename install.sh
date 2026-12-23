#!/usr/bin/env bash
# Installs or updates kaban in ~/.local/bin, from the latest release:
#
#   curl -fsSL https://raw.githubusercontent.com/icarosuper/kaban-wallpaper/master/install.sh | bash
#
# Does not use sudo and does not enable starting with the session (`kaban autostart enable`).
set -euo pipefail

URL="https://github.com/icarosuper/kaban-wallpaper/releases/latest/download"
DEST="$HOME/.local/bin"

die() {
	echo "error: $*" >&2
	exit 1
}

# Inside a function so that an interrupted download of the script does not run halfway.
main() {
	[ "$(uname -s)" = Linux ] || die "kaban only works on Linux"
	for bin in curl tar gzip sha256sum install; do
		command -v "$bin" >/dev/null || die "missing program '$bin'"
	done

	local arch name
	case "$(uname -m)" in
	x86_64 | amd64) arch=x86_64 ;;
	aarch64 | arm64) arch=aarch64 ;;
	*) die "there is no binary for $(uname -m); build it with cargo (see the README)" ;;
	esac
	name="kaban-linux-$arch"

	tmp=$(mktemp -d)
	trap 'rm -rf "$tmp"' EXIT

	echo "Downloading $name..."
	curl -fsSL -o "$tmp/$name.tar.gz" "$URL/$name.tar.gz" || die "could not download $URL/$name.tar.gz"
	curl -fsSL -o "$tmp/$name.tar.gz.sha256" "$URL/$name.tar.gz.sha256" || die "could not download the checksum"
	(cd "$tmp" && sha256sum -c "$name.tar.gz.sha256" >/dev/null) || die "the checksum does not match; nothing was installed"
	tar -C "$tmp" -xzf "$tmp/$name.tar.gz"
	"$tmp/$name/kaban" --version >/dev/null || die "the downloaded binary does not work here; nothing was installed"

	# Copy alongside and rename: this allows updating with a wallpaper on screen.
	mkdir -p "$DEST"
	install -m755 "$tmp/$name/kaban" "$DEST/.kaban.new"
	mv -f "$DEST/.kaban.new" "$DEST/kaban"
	echo "Installed: $("$DEST/kaban" --version) at $DEST/kaban"

	# A failure here does not undo the installation, and an existing file may be the user's own.
	local completions="${XDG_CONFIG_HOME:-$HOME/.config}/fish/completions"
	if command -v fish >/dev/null && [ ! -e "$completions/kaban.fish" ]; then
		if mkdir -p "$completions" && "$DEST/kaban" completions fish >"$tmp/kaban.fish" && install -m644 "$tmp/kaban.fish" "$completions/kaban.fish"; then
			echo "Tab completion turned on for fish"
		else
			echo "warning: could not turn on Tab completion for fish; see kaban completions --help"
		fi
	fi

	local found
	found=$(command -v kaban || true)
	if [ -z "$found" ]; then
		echo "warning: $DEST is not in PATH; add it to use the kaban command"
	elif [ "$found" != "$DEST/kaban" ]; then
		echo "warning: the kaban command still opens another installation, at $found; remove it"
	fi
	if ! command -v ffmpeg >/dev/null || ! command -v ffprobe >/dev/null; then
		echo "warning: install ffmpeg to convert videos"
	fi
	echo "To get started: kaban --help"
}

main
