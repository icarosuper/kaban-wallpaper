# Kaban

Rust CLI that converts videos and GIFs into colored ASCII and shows them as animated wallpapers on Wayland.
Repository `kaban-wallpaper`, command `kaban` (a Kemono Friends character).

- **How to use the program:** run `kaban guide` (text in `src/guide.md`). Do not repeat that content here.
- **Why things are the way they are:** `docs/decisions.md`. Read it before changing the format, drawing or Wayland code.
- **What has been measured to use fewer resources:** `docs/optimization.md`. Read it before trying to optimize; write down
  every new test, even the ones that did not work.
- **What is left to do:** `TODO.md`.

## Commands

```sh
cargo test                # fast, needs neither Wayland nor ffmpeg
cargo build --release     # only measure performance with --release
cargo fmt                 # before committing (needs `rustup component add rustfmt`)
cargo install --path .    # updates the system's `kaban`
```

## Release

Bump the version in `Cargo.toml`, commit and push the matching `vX.Y.Z` tag. `.github/workflows/release.yml` tests,
builds with musl (static binary) and publishes. `scripts/package.sh` builds the package. `install.sh` depends on the names
`kaban-linux-ARCH.tar.gz` and `.sha256`: do not change one without the other.

## Map

| File | Responsibility |
|---|---|
| `src/main.rs` | CLI: commands, library, text and JSON output |
| `src/convert.rs` | Reads the video through ffmpeg, computes the grid from the screen, `convert` and `compare` |
| `src/style.rs` | The styles (`--style`): pick the character and color of each cell |
| `src/format.rs` | Reading and writing `.asciiw` (format described at the top) |
| `src/render.rs` | Draws characters into pixels, on the CPU |
| `src/effect.rs` | Screen effects (`--effect`), applied to the drawn pixels |
| `src/bloom.rs` | The `bloom` effect, computed on the character grid |
| `src/color.rs` | Effects that swap colors: `pc98`, `gameboy`, `green`, `amber`, `dim` |
| `src/usage.rs` | `usage`: measures playback and estimates the cost of each effect |
| `src/wallpaper.rs` | Wayland: monitors, surfaces, frame pacing |
| `src/control.rs` | Background: `start`, `stop`, `status` |
| `src/memory.rs` | What `start` and `stop` left on each monitor, for `restore` |
| `src/autostart.rs` | `autostart`: systemd service or XDG autostart |
| `src/completions.rs` | Tab completion: what to suggest and the script for each shell |
| `src/image.rs` | Images for `compare` and `snapshot` |
| `src/guide.md` | Text of `kaban guide` |

Flow: video → ffmpeg → `style` → `format` (file) → `render` → `wallpaper`.

## Rules

- **Everything in English:** code, comments, test names, `--help`, messages, docs (including this file), scripts, CI and
  commits. This applies even when the conversation with the user is in another language.
- **Using few resources is the reason this project exists.** Playback must not open a GPU context, decode
  video or keep the whole file in memory. Changed `wallpaper.rs`, `render.rs` or `format.rs`? Measure before and
  after (see below).
- **The main user is an AI agent.** No command asks questions. Every error says what to do. A new command
  has `--json`, an example in `--help` and an entry in `src/guide.md`. Changed an option? Update the guide and the README too.
- **CLI only.** No graphical interface.
- **`.asciiw` files come from third parties:** everything read from the header or the body must be validated.
- Incompatible format change: bump `VERSION` in `format.rs`.
- Commits follow `type: description` (`feat`, `fix`, `docs`, `chore`...).
- Do not commit videos or converted wallpapers: they are copyrighted. The exception is the short README samples in
  `docs/images/`, credited in the README. Use at most 320 columns: at 480, braille shows bands when GitHub shrinks them.

## Checking a change

Visual change: generate an image and **look** at it. A passing test does not reveal an ugly image.

```sh
kaban compare VIDEO --at 5 -s contour,braille --cols 320,480 -o /tmp/c.png
kaban snapshot NAME /tmp/q.png --frame 60
```

Performance, with the wallpaper running:

```sh
nvidia-smi                                          # kaban must not be in the list
awk '/^Pss:/' /proc/$(pgrep -f 'kaban play')/smaps_rollup
WAYLAND_DEBUG=1 timeout 6 kaban play NAME -o MONITOR 2>&1 | grep -c 'commit'   # ~ fps × 6
```

Reference (Nozomi, 1080p, 30 fps, 2026-12-23): 0 MB of VRAM in the process, ~10 MB more in niri, ~17 MB of RAM
and 1 to 3% of one core.

`start` replaces the wallpaper the user is using: when a test is done, leave it as it was (`kaban status`).
