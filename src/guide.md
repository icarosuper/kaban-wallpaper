# kaban: guide for AI agents

The program converts a video, GIF or image into colored ASCII (an .asciiw file) and shows it as an
animated wallpaper on Wayland. No command asks questions. Only `play` stays running; use `start`.

## Step by step

1. List the monitors:             kaban monitors --json
2. Compare the styles:            kaban compare VIDEO --at 5 -o /tmp/comparison.png
   Open the image and choose with the user. Pick a representative moment of the video (--at).
3. Test settings on an excerpt:   kaban convert VIDEO -n test --start 5 --duration 2 --style contour
   and check it:                  kaban snapshot test /tmp/frame.png
4. Convert the whole video:       kaban convert VIDEO -n NAME --style contour
5. Show it:                       kaban start NAME -o DP-3
6. Confirm:                       kaban status --json

## Styles (--style)

- brightness  Classic, fuller characters where the image is brighter. Good for dark backgrounds.
- contour     Outlines over a darkened fill. Good for anime and cartoons. In bright videos, try --outline dark.
- lines       Outlines only, minimalist. Almost all of the background is empty.
- blocks      Solid blocks, pixel art look. The brightest and most faithful to the colors.
- braille     Dots, the style that shows the most detail.

## Screen effects (--effect)

- crt         Old tube monitor: the same as scanlines,vignette. The image gets a bit darker.
- scanlines   Dark horizontal lines.
- vignette    Darker edges and corners.
- mask        Vertical red, green and blue stripes, one pixel wide. With scanlines, it looks like a grid.
- curve       Curved glass of a tube, with black corners. It cuts nothing off: the image shrinks towards the corners.

- bloom       Bright areas glow over what is around them. Good for skies, lights and night scenes.

- pc98        16 colors taken from the video, mixed in a dot pattern, like games of old Japanese computers. Great for anime.
- gameboy     Four shades of green, in a dot pattern.
- green       Single color, like an old terminal. Try `crt,curve,bloom,green`.
- amber       The same, in amber.
- dim         Darker image, so windows and icons stand out.

Combine them with commas and adjust each with an amount from 0 to 100: `--effect crt,curve=40,bloom=60`.
Defaults: scanlines=55, mask=20, vignette=35, curve=25, bloom=40, dim=30 and 100 for
the colors (less mixes them with the original: `pc98=60`). `crt` has no amount; adjust its parts,
as in `crt,scanlines=30`.

Effects are applied while playing, so there is nothing to convert again:

    kaban snapshot NAME /tmp/frame.png --effect crt    (look at it first, at full size: shrinking it creates false patterns)
    kaban start NAME -o DP-3 --effect crt

`start` without --effect turns it off. `status` shows the `effect` in use and `restore` brings it back.

## Cost (CPU and memory)

- Before applying:  kaban usage NAME -o DP-3 --effect crt,curve,bloom --json
- On screen now:    kaban usage --json   (measured, plus an estimate split by effect)

`cpu_percent` is of one core. `adds_cpu_percent` is what each effect adds on top of the ones before it. The compositor's own
cost is not included. An estimate takes about 4 s (`--seconds`) and may differ from the real cost by about 1/4.

## If the result looks bad

- Too dark                        --gain 1.5 (applied on top of the automatic tone)
- Bright, lacking detail          --contrast 2.2
- Dark, lacking detail            --contrast 0.5
- Washed-out colors               --bg 0.5 (more color behind the characters)
- Not enough of a terminal look   --bg 0 (characters over a plain background)
- Little detail, face has no mouth --style braille, or --cols 480 (smaller characters)
- Characters too small            --cols 200
- Too few / too many outlines     --edge 0.05 / --edge 0.2
- `contour` too gray              --outline dark (dark lines over a bright fill, like ink; bad for night scenes)
- Subject small in the frame      --crop WIDTHxHEIGHT+X+Y (pixels of the original video)
- Flicker                         --smooth 16
- Video with another aspect ratio --fit cover (default) crops the excess; --fit contain leaves margins
- Screen is not the largest monitor --size 2560x1440

The tone is automatic: the program measures the whole video and brightens dark ones. The output of `convert`
includes the `contrast` it used; pass another value to --contrast to adjust from there. --contrast turns the
measurement off.

`--bg` is 0.3 by default, but 0 in `lines` and with --mono. `--background` is something else: the plain
background color.

`--ramp "CHARACTERS"` replaces the characters of brightness, contour and blocks. The order does not matter.
Include a space so that dark areas stay empty.

`--cols` is approximate: the program adjusts it so that whole-pixel cells fill the screen.
On 1920x1080, 320, 384, 480 and 640 are exact. `compare --cols 320,480,640` is a good way to choose.

Converting takes from seconds to a few minutes, depending on duration and resolution.

## Output and errors

- `--json` works with every command except `guide` and `play`: one object or list on stdout.
- Error: exit code 1 (2 for an invalid argument) and a message on stderr. With --json, errors
  with code 1 are written to stderr as {"error": "..."}.
- Converting with a name that already exists replaces the file.
- The library is in ~/.local/share/kaban. To delete a wallpaper, delete its file.
- `start` replaces the previous wallpaper on the same monitor. If one `start` used several monitors
  (-o A -o B), replacing or removing one of them releases all of them.

## Starting with the session

- Enable once:     kaban autostart enable
- Check:           kaban autostart status --json   ("restores" = what will be reopened)
- Disable:         kaban autostart disable

It brings back what was in the last `start` of each monitor; `stop` makes it forget, `play` does not count.
The default is a systemd user service; where systemd does not manage the graphical session, a file
in ~/.config/autostart (`--provider xdg`). On a compositor with neither, put `kaban restore` in
its own autostart. Run `enable` again if the executable moves to another folder.

## Tab completion

For the user's terminal; it also suggests wallpapers and monitors. `install.sh` already does it for fish.

- fish:  kaban completions fish > ~/.config/fish/completions/kaban.fish   (create the folder if needed)
- bash:  kaban completions bash >> ~/.bashrc
- zsh:   kaban completions zsh >> ~/.zshrc   (must come after `compinit`)

Run it only once: updating kaban updates the suggestions.

## niri overview

By default, the wallpaper shows up as a thumbnail in each workspace. To keep it still and whole
behind all of them, the user can put this in the niri config (25.05 or newer; check with `niri validate`):

    layer-rule {
        match namespace="^kaban$"
        place-within-backdrop true
    }
    layout {
        background-color "transparent"
    }

If there is already a `layout` block, add only the `background-color` line to it.
