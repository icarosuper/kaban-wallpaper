# Optimizations tested

Read this before trying to make playback lighter: it covers what has already been measured, including what did **not** work.
Tested something new? Write it down here, even if the result is bad.

Measurements from 2026-12-23 on niri, at 30 fps, with the Nozomi and Hikari videos. Another compositor may give different results.

| Idea | Result | Status |
|---|---|---|
| Do not leave the font taking up memory | 5 to 6.5 MB less per process | **Done** |
| Store only the cells that changed | File 25 to 31% smaller, ~8% less kaban CPU | **Done** (format v2) |
| Merge neighboring rows in the damage | Gain on niri close to the noise | Do not do it without better measurements |
| Split the damage into smaller rectangles | niri uses more | Rejected |
| Stronger compression | Only 3 to 8% smaller, at a cost in playback or conversion | Rejected |
| A single buffer | The animation stops | Rejected |
| Draw on the GPU | Brings back the VRAM usage | Rejected (see `decisions.md`) |

## Done: do not leave the font taking up memory

Opening the font reads all of its characters and uses about 6 MB. The memory was freed, but glibc held on to it for as long as the
wallpaper ran. Now (`atlas`, in `render.rs`):

- the font is only opened if some character needs it; space, braille and blocks do not;
- after the font is used, `malloc_trim` returns the memory. It only exists in glibc.

| Pss at 1080p | Before | After |
|---|---|---|
| Nozomi, 320 columns, `brightness` | 21.7 MB | 16.8 MB |
| Nozomi, 480 columns, `braille` | 23.5 MB | 17.0 MB |

The musl binary in the releases has no `malloc_trim` and does not need it: its memory was equal to or lower than glibc's in
both cases. The `snapshot` images are identical to the earlier ones.

Of what remains, about 8 MB are the two screen buffers (16 MB, shared with niri in the Pss count) and some 4 MB
appear as the file is read, probably the zstd window (`WINDOW_LOG`). We have not tested a smaller window.

## Done: store only the cells that changed

In format v1, each frame stored the entire XORed grid, almost all zeros, because only 3 to 6% of the cells change. The idea came from
[mojie](https://github.com/notwld/mojie), which stores only the changed runs, without zstd. We tested four layouts, all with
the same zstd (level 15) and the full videos:

| File | v1 | By run | Planes | **Planes + XOR** | Planes without merging |
|---|---|---|---|---|---|
| nozomi (320) | 19.8 MB | -19% | -17% | **-31%** | -21% |
| nozomi-contour-480 | 39.9 MB | -23% | -20% | **-25%** | -23% |
| nozomi-braille-320 | 20.0 MB | -16% | -13% | **-29%** | -16% |
| nozomi-braille-480 | 50.4 MB | -13% | -12% | **-27%** | -15% |
| nozomi-braille-640 | 85.5 MB | -13% | -12% | **-26%** | -15% |
| hikari (320) | 32.3 MB | -16% | -13% | **-30%** | -18% |
| hikari-braille-480 | 77.9 MB | -16% | -11% | **-27%** | -14% |

We adopted "planes + XOR", described at the top of `format.rs`. In 8 files, every frame came out identical to v1's,
including on the loop:

- **Reading:** from 0.088 to 0.052 ms per frame (nozomi-braille-480).
- **kaban CPU, during playback:** from 1.49% to 1.37% of one core (average of 3 alternating 7 s runs; the ranges nearly
  touch), measured on the prototype.
- **Memory:** the same (+0.2 MB).

The gain that matters is the file size. The program does not read v1: the switch came before the first release, and the
existing files were rewritten losslessly.

## Rejected: stronger compression

The `.asciiw` is already compressed with zstd level 15 and a 4 MB window. Recompressing the body of the file:

| Compression | nozomi (320) | hikari-braille-480 | Cost |
|---|---|---|---|
| Uncompressed | 25.1 MB | 90.8 MB | |
| **Current: zstd 15, 4 MB window** | **13.8 MB** | **57.1 MB** | |
| zstd 19, same window | -3% | -3% | slower conversion |
| zstd 22, same window | -3% | -3% | even slower conversion |
| zstd 22, 128 MB window | -4% | -6% | up to 128 MB of RAM during playback |
| xz 6 | -7% | -8% | ~11 times more CPU to read |

What still helps a lot is having less data: fewer columns, fewer fps or a higher `--smooth`, all with visual loss.
Hikari takes 23 MB with 320 columns in `brightness` and 57 MB with 480 in `braille`.

## Rejected: a single buffer

It would save 8 MB per monitor, and niri seemed to release the buffer within 1 to 2 ms. But it releases the **previous** one, and only
after receiving the next. With just one, kaban waits forever and the animation stops (0% CPU, which is misleading when measuring).
It would only work for a still image, creating the second buffer only when there is animation. Not done.

## Damage: one rectangle per row is a good middle ground

Only 3 to 6% of the cells change, but the declared damage covers 54 to 65% of the screen, because each row spans from the first to
the last changed cell. The alternatives, on Nozomi braille 480:

| Damage | Rectangles per frame | Area | niri CPU |
|---|---|---|---|
| Current: one per row | up to 1 per row | 65% | ~10.9% |
| Split where there are more than 32 unchanged cells | ~810 | 16% | ~14% |
| Merge neighboring rows (like mojie) | ~2 | not measured | ~9.8% |

The whole of niri, without the test kaban, used ~8%. The smaller area does not pay off: the number of rectangles weighs more. Merging
gave ~1 point less on average over 5 runs of 7 to 8 s, but they ranged from 9.0 to 11.6%, against 10.0 to 12.3% for the current one.
Deciding would take longer runs with an idle desktop.

## Cost of the color behind the characters

Nozomi braille 480, 30 fps, 1280x768, CPU of one core (averages of 2 to 3 measurements of 8 to 10 s, with ~0.1 point of noise):

| Program | No color behind | With `--bg 0.3` |
|---|---|---|
| Before the option | 1.26% and 1.37% | did not exist |
| First version: four multiplications per pixel | 1.50% | 1.47% |
| Current: two, with the rest computed per cell | 1.44% | 1.44% |

In other words, ~0.1 point more, with or without the color. The image is identical in both versions, and the file size is the same.

## Cost of `--effect crt`

2026-12-30, 30 fps, 1280x768, CPU of one core. Two 6 s runs of each, in the order without, with, with, without:

| Wallpaper | Without | With `crt` |
|---|---|---|
| Hikari, `braille`, 384 columns | 1.06% and 1.21% | 1.65% and 1.73% |
| Kei, `blocks`, 480 columns | 1.57% and 1.55% | 2.10% and 1.92% |

About 0.5 point more. Adding `mask` costs another 0.2 (Kei, `crt,mask`: 2.29% and 2.22%). At 1080p, Kei went from 1.97% to 3.19% (a single 8 s run of each). Memory is the same. niri's own CPU was
not measured; the declared damage does not change.

The table is from the first version; see below for the current one.

### Making the effects cheaper

Estimates from `kaban usage` at 1080p with `crt,curve=30,bloom=25` (2 to 3 runs each, which differ by up to 0.3):

| Kei | First version | Current |
|---|---|---|
| No effects | 1.6% | 1.7% |
| `crt` | +1.3% | +0.6% |
| `curve=30` | +4.5% | +1.9% |
| `bloom=25` | +2.3% | +1.4% |
| **Total** | **9.8%** | **5.6%** |

What helped:

- **`crt`: one brightness limit per cell**, not per pixel. Without a table lookup per pixel, the compiler can handle several at once.
- **`curve`: know in advance which lines each cell takes** (0.4 MB at 480 columns). Finding them for each cell took longer than drawing it.
  Whole numbers instead of `f32`, and drawing only between the exact start and end of each line, helped less.
- **`bloom`: only visit the cells near blocks that changed**, and no division per block.

Bloom redraws only ~10% more cells (14.4 to 15.9 thousand per frame, on Kei): its cost is computing the glow. A larger `STEP` would
gain little (14.6 thousand with 6 instead of 3) and make the changes visible. Memory goes from 13.1 to 15.3 MB at 1280x768, because
the glow of each cell is kept four times (the state, the two buffers and what is on screen).

Not done: keeping the source of each pixel of the curved screen in a table. It would take about 8 MB at 1080p, almost half of what
the whole process uses.

The effects that swap colors, on top of these: `pc98` adds ~0.3 point and `dim`, nothing measurable.

### Is the estimate right?

It tends to be low. With the first version, at 1080p: 7.6% against 8.3 to 8.6% on screen (`crt,curve=40`) and 9.8% against 11.4%
(`crt,curve=30,bloom=25`). With the current one, 5.6% against 6.6% for the latter. It goes through the whole video, while a measurement covers a few seconds, and it does not include
talking to the compositor.

## Compared with decoding the video

CPU time per second of video, on a Ryzen 7 7800X3D, with Nozomi. A percentage of one core only means something on the machine
where it was measured; the ratio travels better, although it also varies between processors.

| Work | CPU time | Ratio |
|---|---|---|
| kaban, `braille` with 480 columns, 1080p at 30 fps (whole process) | ~16 ms | 1x |
| Decoding the video at 1080p and 30 fps (H.264, CRF 18) | ~94 ms | 6x |
| Decoding the original, 4K at 60 fps (H.264) | ~527 ms | 33x |

kaban: `schedstat`, three 8 s runs (15.7 to 16.2 ms). Decoding: user + system time of `ffmpeg -re -i VIDEO -f null -`, in software,
at playback speed; two 15 s runs at 1080p (with `-threads 1`) and one 10 s run at 4K. It does not include showing the video. The
compositor's cost is not in any of the rows.

## Cost of the outline detection by color

Conversion of 3 s of the *Sound! Euphonium* opening at 1080p and 320 columns, one run each, before and after moving from luma by
cell to color by sample. It only affects `contour` and `lines`; playback code did not change, but more outlines mean more bytes.

| Style | Time | File |
|---|---|---|
| `contour` | 2.3 → 3.2 s | 1.51 → 1.61 MB (+6%) |
| `lines` | 2.2 → 3.1 s | 0.46 → 0.69 MB (+48%) |

## How to measure

- **Memory:** `Pss` and `Pss_Anon` in `/proc/PID/smaps_rollup`. Compare on the same monitor: the buffers depend on its size.
- **kaban CPU:** first field of `/proc/PID/schedstat` (nanoseconds). `/proc/PID/stat` counts in 10 ms steps, too
  imprecise for a 1% load.
- **niri CPU:** also measure without the test, alternate the versions (A B B A) and repeat. The noise exceeds 1 point.
- **Confirm that it is animating** by counting the `commit`s (command in `CLAUDE.md`): standing still is cheap too.
- `kaban play FILE -o MONITOR` on a monitor without kaban does not touch what `restore` keeps.
