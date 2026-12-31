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
the gradient products (tensor) does not cancel out.

The gradient is computed on each color channel, not on the luma: gold over a pale yellow wall has almost the same brightness, and
its outline used to vanish. The rest follows Canny, on the samples and not on the cells: a small blur joins the two sides of a line,
only the strongest sample across it remains, and a weak stroke stays only if it continues a strong one. Thinning by cell, as
before, left gaps in curves and hair. Strokes shorter than about two characters are dropped as noise.

## Light or dark outlines in `contour`

A light line only shows over a darkened fill, which turns bright videos gray. `--outline dark` does the opposite: bright fill and
dark lines, like the ink of the original drawing. It is not the default because in dark scenes, or without drawn outlines (a sunset),
the lines vanish or become black blotches.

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

## Effects do not depend on time or on neighboring pixels

`--effect` is applied while drawing, not during conversion: it can be turned on and off without converting, and scanlines
need real pixels, which the file does not have. Because no pixel depends on its neighbors or on time, a cell that did not
change is still not redrawn. That rules out flicker and a moving band, which would redraw more
or all of the screen on every frame.

`curve` fits because the distortion is fixed: each pixel of the screen always shows the same cell. The
program knows which lines of pixels each cell takes and draws only the pixels that belong to it. There is no smoothing between
cells, which would make a pixel depend on its neighbors. The scanlines follow the curve.

`bloom` is the exception, since light does reach the neighbors, but it works on the character grid: the light of the cells is summed
in blocks, blurred there and spread over the cells as one color each. A block only changes its glow when the difference is visible
(3 in 255), so small movements do not redraw what is around them.

The effects that swap colors work on the color of the cell, before drawing, so they cost almost nothing. The dot pattern depends
only on the position of the cell; if it depended on the neighbors, as in error diffusion, one change would redraw the rest of the row.
`pc98` takes its colors from the whole video when it opens (~0.2 s for 3500 frames): a fixed palette would suit few videos,
and one per scene would make the colors jump. `dim` comes last, or the scanlines would give the light back.

Amounts go from 0 to 100 in every effect, instead of each having its own unit. `crt` is only a shortcut, so it has none.

In `crt`, each cell has a whole number of scanlines; any other distance would beat against the characters. The brightness
given back for the scanlines is limited by the strongest channel of each cell: clipping only the red turned orange skies yellow.

The first version also had the RGB phosphor stripes of a real tube. On a 1080p LCD each stripe takes a whole pixel, and together
with the scanlines they looked like a grid. They became a separate effect, `mask`, off by default.

## The cost estimate draws at the pace of playback

`kaban usage NAME` draws excerpts of the video in memory, every version (no effects, the first, the first two...) over the same
frames. It waits between frames as playback does: in a hurry, the processor would run at a higher clock and with a warm cache,
and the result would be too low.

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
