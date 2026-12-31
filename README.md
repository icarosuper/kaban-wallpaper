# Kaban

![Rust](https://img.shields.io/badge/Rust-000000?logo=rust&logoColor=white)
![Wayland](https://img.shields.io/badge/Wayland-wlr--layer--shell-ffbc00)
![License](https://img.shields.io/badge/license-GPL--3.0-blue)

**Your favorite video as a living ASCII wallpaper.** No GPU context, no video decoding, about 17 MB of RAM.

![Kaban watching the sunset, drawn in braille characters](docs/images/hero.webp)

Kaban converts a video or GIF once into characters and colors, then draws only the characters that change.
Named after Kaban, from *Kemono Friends*.

## Gallery

The sunset above, from *Kemono Friends*, is `braille`. The ones below use the other styles.

**`blocks`** · *Seitokai ni mo Ana wa Aru!*

![Three girls dancing in a karaoke room under falling confetti](docs/images/seitokai.webp)

**`brightness`** · *Blue Archive*

![Hikari in an elevator](docs/images/blue-archive.webp)

**`contour`** with dark lines, `--outline dark` · *Monogatari*

![Nadeko winking in a red cap](docs/images/monogatari.webp)

**`brightness`** in a single color, with `--mono "#40e0ff"` · *Houseki no Kuni*

![Phos floating underwater, drawn only in cyan](docs/images/houseki.webp)

The same frame in every style, straight from `kaban compare --cols 120` · *Sound! Euphonium*

![The original frame and the five styles side by side](docs/images/styles.webp)

Up close, it is all characters (`brightness`):

![Close-up of the hat, showing the individual characters](docs/images/closeup.webp)

| Style | Look |
|---|---|
| `brightness` | Classic ASCII: the brighter the area, the fuller the character |
| `contour` | Outlines over the fill: light ones by default, or dark like ink with `--outline dark` |
| `lines` | Outlines only, on an empty background |
| `blocks` | Solid blocks, pixel art look |
| `braille` | Dots, the most detailed |

## Effects

They go on top of any style while it plays, so there is nothing to convert again · *Sound! Euphonium*

![The same scene with no effect and with five combinations of effects](docs/images/effects.webp)

```sh
kaban start name --effect crt,curve=40,bloom           # combine them and adjust each from 0 to 100
kaban usage name --effect crt,curve=40,bloom           # how much CPU each one adds, before applying
```

| Effect | Look |
|---|---|
| `crt` | Old tube monitor: the same as `scanlines,vignette` |
| `scanlines` | Dark horizontal lines |
| `vignette` | Darker edges and corners |
| `mask` | Vertical red, green and blue stripes |
| `curve` | Curved glass, with black corners |
| `bloom` | Bright areas glow over what is around them |
| `pc98` | 16 colors taken from the video, in a dot pattern |
| `gameboy` | Four shades of green, in a dot pattern |
| `green`, `amber` | A single color, like an old terminal |
| `dim` | Darker image, so windows stand out |

## Why I made this

I made this because Wallpaper Engine was using like 2gb of VRAM, which made Path of Exile 2 crash, lmao. Then a friend dared me to make an ASCII version of wallpaper engine and I did.

## Why Kaban

- **Five styles, compared before you convert.** `kaban compare` puts the same frame in every style in a single image.
- **It looks after the picture.** The tone is measured over the whole video, so dark ones are brightened without drifting
  between scenes, and a hint of color behind the characters keeps them vivid.
- **It leaves the GPU to your games.** The process uses no VRAM and sleeps when the compositor stops asking for frames.
- **Made for AI agents too.** No command asks questions, errors say what to do, there is `--json`, and `kaban guide`
  teaches an agent the whole workflow.
- **Set and forget.** One wallpaper per monitor, restored at login with `kaban autostart enable`.

## Requirements

- A Wayland compositor with `wlr-layer-shell`. X11 and GNOME do not work
- `ffmpeg` and `ffprobe`, only for converting and for `snapshot`

## Install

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

## Quick start

```sh
kaban compare video.mp4 --at 5                          # an image with every style
kaban convert video.mp4 -n name -s braille --cols 480   # saves to ~/.local/share/kaban
kaban start name                                        # -o DP-3 picks a monitor
```

More columns mean more detail and smaller characters. `kaban convert --help` lists every setting (crop, excerpt, tone,
colors, characters...), and `kaban guide` says which one to change when the result looks off.

## The numbers

Kaban was born because two Wallpaper Engine wallpapers were taking about 2 GB of VRAM, leaving too little for gaming.

| Playing at 1080p, 30 fps | Kaban |
|---|---|
| VRAM in the process | 0 MB |
| VRAM added to the compositor | ~10 MB |
| RAM (Pss) | ~17 MB |
| CPU time per frame | ~0.5 ms, out of the 33 ms each frame lasts |

CPU percentages depend on the machine, so here is the same video on the same one (Ryzen 7 7800X3D):

| CPU time per second of video | | |
|---|---|---|
| **Kaban, everything included** | **16 ms** | **1x** |
| Only decoding it, 1080p at 30 fps (H.264, in software) | 94 ms | 6x |
| Only decoding the original, 4K at 60 fps (H.264, in software) | 527 ms | 33x |

A video player can move that decoding to the GPU, but then it takes up VRAM. Measured on niri; the method and every
result are in [docs/optimization.md](docs/optimization.md).

## Under the hood

Written in **Rust**. The release is a single static binary, with the font embedded.

- **No GPU, on purpose.** Finished pixels go to the compositor through shared memory (`wl_shm`), without OpenGL or Vulkan.
- **Its own file format.** `.asciiw` stores only the cells that changed, XORed with the previous frame and compressed with
  zstd. That made files 25 to 31% smaller than storing whole grids. It is read as a stream, one frame in memory at a time.
- **Outlines that survive anime.** A thin line has two edges in opposite directions, which cancel out in an average
  gradient. Kaban uses a structure tensor, where they do not.
- **Characters measured by ink.** Each tone uses the character whose drawn area, at that size, comes closest to it.
- **What did not work is written down too.** Redrawing a smaller area made niri use *more* CPU, because the number of
  rectangles weighs more than their size.

The reasons behind the design are in [docs/decisions.md](docs/decisions.md).

## Limitations

- Fractional scaling works, but may be slightly blurry.
- On rotated monitors, pass the size with `--size`.
- Without systemd or XDG autostart, put `kaban restore` in your compositor's own autostart.

## Credits

Blue Archive belongs to NEXON Games and Yostar, Kemono Friends to the Kemono Friends Project, *Houseki no Kuni* to
Haruko Ichikawa, Kodansha and Orange, *Monogatari* to Nisio Isin, Kodansha, Aniplex and Shaft, *Seitokai ni mo Ana wa Aru!*
to Muchimaro, Kodansha and Aniplex, and *Sound! Euphonium* to Ayano Takeda, Takarajimasha and Kyoto Animation. The images
here only demonstrate the program, which is not affiliated with any of them.

## License

[GPL-3.0](LICENSE). The Liberation Mono font, embedded in the program, has its own license (SIL OFL 1.1, in `assets/`).
