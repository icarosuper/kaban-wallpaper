# Decisions

## Draw on the CPU, with shared memory

The project was born because two Wallpaper Engine wallpapers took up about 2 GB of VRAM, leaving too little memory
for gaming. Measured with a 4K video at 60 fps: 992 MB decoding on the GPU and 299 MB on the CPU. The rest was the
graphics context and the player. That is why Kaban uses neither OpenGL nor Vulkan: it delivers finished pixels through `wl_shm`.

## Store characters, not images

A GIF or MP4 with the characters drawn on it would bring back the player and the decoding. The `.asciiw` stores, per cell, one
character (1 byte) and one color (RGB565, 2 bytes). Each frame stores only the cells that changed, XORed with
the previous one, all in a single zstd stream (measurements in `optimization.md`).
Streaming keeps a single frame in memory; the price is not being able to seek to a point in the video.

## Redraw only what changed

There are two buffers, and each one remembers what is drawn on it. `--smooth` ignores small color changes during conversion,
which reduces flicker, file size and CPU usage.

## Pause along with the compositor

A frame is only produced after the compositor requests the next one (`wl_surface.frame`). If it stops requesting,
the program sleeps. When it resumes, it does not try to catch up.

## Grid computed from the screen, with whole-pixel cells

Characters with a fractional size would create irregular patterns, visible in braille and blocks. So `--cols` is
approximate: the cell width is rounded, and columns and rows are recomputed to cover the screen. Whatever goes past
the edge (less than one cell) is clipped. On another screen, the file is fitted and may have margins.

## Outlines by structure tensor

Anime lines are thin and have two edges in opposite directions, which would cancel out in an average of the gradient. The sum of
the gradient products (tensor) does not cancel out. Then only the strongest cell along the gradient direction becomes an outline.

## Automatic tone only brightens

The program measures the brightness of the whole video once, so the tone does not drift between scenes and a test with `--start`
matches the final result. It measures keyframes, which are cheap to read; GIFs and short videos have few of them, so in that
case it reads the first 2 minutes at 2 frames per second.

The first version also stretched the contrast of bright videos, as other programs do. In Nozomi that wiped out the
cap and the clothes. That is why bright videos use a fixed contrast of 1.6.

## Color behind the characters

Characters cover only part of the cell, and leaving the rest black darkens and dulls the colors. The background of each cell gets 30%
of the character's color (`--bg`). It is computed while drawing: the file stores only the proportion, in the header. In `lines` and
with `--mono` the default is 0, because the empty background is the style of the former and the latter would get a uniform background.

## Characters measured by ink

Each tone uses the character whose drawn area, at that cell size, is closest to it. The steps are even and
`--ramp` accepts any order; before, an out-of-order list swapped light and dark.

## Braille and blocks drawn by the program

They do not depend on the font and they fill the whole cell.

## Locks instead of PID files

Each `play` keeps one file per monitor locked (`flock`) in `$XDG_RUNTIME_DIR/kaban`. The lock goes away with the process,
even if it crashes, so `status` never shows something that is already dead.

## Starting with the session through `restore`

The service knows no wallpaper or monitor names: it only runs `kaban restore`, which reads what the last `start` left in
`~/.local/state/kaban/wallpapers.json`. Changing the wallpaper does not require touching the service. The program itself generates
the service file, so it works the same however it was installed.

The service is `oneshot` with `RemainAfterExit`: without it, systemd would kill the `play` processes as soon as `restore` finished.
For the same reason, `restore` only returns an error if no wallpaper opened.

## Tab completion answered by the program

The shell calls `kaban` on every Tab, instead of loading a generated list. Only this way can it suggest wallpapers and
monitors, and the installed script does not age. The cost is depending on `unstable-dynamic` in `clap_complete`, whose API may
change: check it when updating the crate.

## No X11

It would be a whole second backend, with no direct equivalent to Wayland's frame request, which is what makes it possible to sleep
while the screen is hidden.
