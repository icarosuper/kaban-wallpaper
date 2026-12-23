# Kaban

Converts videos and GIFs into colored ASCII and shows them as animated wallpapers on Wayland.

The video is converted once into an `.asciiw` file, which stores only characters and colors.
Playback has no video to decode: the program draws the characters on the CPU, only the ones that
changed, and never opens a GPU context.

## Requirements

- Wayland, on a compositor with `wlr-layer-shell` (tested only on niri). X11 and GNOME do not work
- `ffmpeg` and `ffprobe`, only for converting and for `snapshot`

## Installation

```sh
curl -fsSL https://raw.githubusercontent.com/icarosuper/kaban-wallpaper/master/install.sh | bash
```

Downloads the latest release (x86_64 or aarch64), verifies the checksum and installs to `~/.local/bin`. Run it again to update.
To build it yourself, with Rust: `cargo install --path .`

### Tab completion

Suggests commands, options, wallpapers and monitors. The installer turns it on for fish. In other cases, run once:

```sh
mkdir -p ~/.config/fish/completions && kaban completions fish > ~/.config/fish/completions/kaban.fish
kaban completions bash >> ~/.bashrc
kaban completions zsh >> ~/.zshrc    # must come after compinit
```

## Usage

```sh
kaban compare video.mp4 --at 5                  # image with every style
kaban convert video.mp4 -n name --style contour # saves to ~/.local/share/kaban
kaban start name -o DP-3                        # without -o, uses every monitor
kaban status
kaban stop
kaban autostart enable                          # comes back automatically at login
```

Every command has `--help`. For AI agents there are `kaban guide` and the `--json` option.

Styles (`--style`): `brightness`, `contour`, `lines`, `blocks` and `braille`.

The tone is measured over the whole video, and dark ones are brightened. Useful `convert` settings (all of them in `convert --help`):

| Option | Effect |
|---|---|
| `--cols 480` | More columns = more detail, smaller characters. Rows follow from the monitor size |
| `--fit contain` | Shows the whole video, with margins, instead of cropping to fill |
| `--start 10 --duration 5` | Uses only an excerpt |
| `--crop 1100x618+158+80` | Crops the original |
| `--gain 1.5` | Brightens, on top of the automatic tone |
| `--contrast 1.6` | Manual tone: lower brightens, higher darkens |
| `--bg 0` | Characters over a plain background, without the color behind them (default: 0.3) |
| `--ramp " .oO@"` | Chooses the characters, in any order |
| `--sharpen 1` | Sharpens the lines |
| `--edge 0.1` | Lower = more outlines |
| `--mono "#33ff66"` | A single color |

## Code

- `src/format.rs`: the `.asciiw` format (described at the top of the file)
- `src/convert.rs`: video → `.asciiw`
- `src/style.rs`: the conversion styles
- `src/control.rs`: background playback (`start`, `stop`, `status`)
- `src/memory.rs`: what `restore` should reopen
- `src/autostart.rs`: starting with the session (systemd or XDG)
- `src/completions.rs`: Tab completion
- `src/guide.md`: text of the `guide` command
- `src/render.rs`: character drawing
- `src/wallpaper.rs`: Wayland

## Limitations

- Fractional scaling: works, but may be slightly blurry.
- Rotated monitors: pass the size with `--size`.
- On a compositor with neither systemd nor XDG autostart, put `kaban restore` in its own autostart.
- The font is fixed (Liberation Mono Bold, embedded; license in `assets/`).

## License

[GPL-3.0](LICENSE). The Liberation Mono font, embedded in the program, has its own license (SIL OFL 1.1, in `assets/`).
