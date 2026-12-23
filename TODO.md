# TODO

- [ ] Publish: make the repository public and push the `v0.1.0` tag. `install.sh` only works after that.
- [ ] `kaban-wallpaper-bin` on the AUR, with the release binary.
- [ ] Screenshot of a real desktop, with windows open, for the README gallery.
- [ ] Test on other compositors (Hyprland, Sway, KDE). So far, only niri.
- [ ] Compare with [mojie](https://github.com/notwld/mojie), which has a similar goal.
- [ ] Check whether the `kaban` command conflicts with [kaban-board](https://github.com/kaban-board/kaban).
- [ ] Braille at 480 columns and 1080p shows horizontal lines: the cell has 5 pixels for 4 rows of dots.
- [ ] Rotated monitors and fractional scaling. Do it after publishing, along with the tests on other compositors. mojie uses
  `wp_viewporter`, which lets the compositor adjust the size but may blur the characters.

## To consider

- [ ] Interpolate frames to go beyond the original fps, useful only for low-fps videos and GIFs (10 to 15). ffmpeg's
  `minterpolate` works, but took 1min11 for 6 s at 1080p, from 30 to 60 fps, and may distort lines (quality not evaluated).
  It can be done today without changing kaban, by interpolating in ffmpeg before `convert`.
- [ ] Draw on the GPU as an option, off by default. First step: measure the current kaban at 4K and 60 fps, because at 1080p
  it uses only 1.4 to 2% of one core. It would only pay off for 4K, many monitors at 60 fps or full-screen effects (glow,
  transitions). Costs: VRAM in the process (76 MB in asciimural, with three screens), two renderers that must produce the same
  image, and drivers loaded from the system, which complicates the static binary.
- [ ] Remove isolated outlines: keep only strokes with at least two aligned neighbors, like glyphcast. It is cheap, but only
  affects `contour` and `lines`. Do it if noise shows up in those styles.
- [ ] Playlist with automatic switching. Today a timer calling `kaban start` can do it; only add it to the program if people ask.
- [ ] Theme colors: map each color to the closest one in the system palette (DMS's, for example). The color is baked in during
  conversion, so changing themes requires converting again.
- [ ] Pick the character by shape (`--style shape`), comparing regions of the cell with the drawing of each character
  ([explanation](https://alexharri.com/blog/ascii-rendering)). Laborious, and braille already handles fine detail well.
- [ ] Transition between wallpapers, with the characters scrambling until they form the new image. Pretty, but it lasts one second and
  complicates switching, which today is just closing one process and opening another.
