---
name: render-check
description: Use when kiri's output needs a look in a real kitty window and nobody can watch one — after changing rendering of headings, images, tables, colours or anything else visual, before asking the maintainer for a visual check, or when asked to "render-check" a fixture. Renders Markdown documents in kitty, Ghostty, xterm, GNOME Terminal, Konsole, Alacritty, WezTerm or mlterm, on a virtual X display (Xvfb) and saves screenshots to read and describe.
---

# render-check

Renders documents with kiri inside kitty, Ghostty, xterm, GNOME Terminal, Konsole, Alacritty, WezTerm or mlterm, on a virtual X
display of its own and saves a screenshot of each. The agent's own
terminal and the maintainer's desktop are never touched, so it works
unattended, also under Wayland where screenshots of other windows need the
user's consent.

## Running

From the repository root:

```sh
.agents/skills/render-check/render-check.sh tests/fixtures/images.md
.agents/skills/render-check/render-check.sh --out DIR a.md b.md -- --mode ansi
```

- It builds `target/debug/kiri` first, unless `--kiri PATH` is given.
- kiri may take 120 seconds per document (`--timeout SECONDS`). A debug
  build needs about 13 seconds for `examples/S06a-images.md` on an
  idle machine and 30 on a busy one.
- Screenshots go to `.local/render-check/BRANCH/` by default (`--out DIR`),
  one `DATE-NAME.png` per document, such as `2026-10-18-tables.png`,
  cropped below the last drawn row. Taller screenshots are also sliced into
  `DATE-NAME-p01.png`, `DATE-NAME-p02.png`, … of 1600 pixels
  (`--page-height`), small enough to read one at a time. `.local` is shared
  with jailbee containers, so screenshots taken in one show up on the host.
- Arguments after `--` go to kiri. Without them kiri runs in `auto` mode
  and detects kitty the way it does for the user. kiri starts only when
  the terminal answers a query, so its probe does not time out while
  kitty is still starting, which would show images as alt text.
- The window is 1280 × 16000 pixels (`--size WxH`): wide enough for the
  default text width and tall enough that most documents fit without
  scrolling. A narrower width checks wrapping and image shrinking. If a
  document is taller than the window, the script says so; the screen
  cannot be taller than about 16384 pixels.
- kiri prints the document instead of paging it (`KIRI_PAGING=never`),
  whatever the configuration file says, unless `--key` is given.
- `--key TEXT` opens the pager instead, in kitty and xterm, and types TEXT
  into it: through kitty's remote control (`kitty @ send-text`, which takes
  Python's escapes, such as `\x1b[C` for →), or in xterm through the relay's
  FIFO, which takes the escapes `printf %b` does (`\x1b[C` gives the same
  key). Each `--key` is one step:
  `DATE-NAME-k00.png` is the first frame, `-k01.png` the frame after the
  first key, and so on, each a whole window of 1280 × 800 unless `--size`
  says otherwise; `q` then ends the pager. The first frame is taken once
  the pager's status line shows on kitty's screen (`kitty @ get-text`),
  up to `--timeout`, as a slow first layout can take many seconds; a
  later frame counts as drawn once three screenshots half a second apart
  are the same. For example:
  `render-check.sh --key j --key '\t' doc.md -- --reading`.
- The screenshot is taken once kitty shows the cursor where kiri's output
  ended and two screenshots in a row are equal. kitty's software renderer
  can take seconds to draw large images, and until then shows its last
  frame, which may look finished. A document that fills the screen
  scrolls, which weakens that check.
- `--terminal xterm` renders in xterm started with `-ti vt340`, which has
  sixel (plain xterm has none). kiri runs on a pseudo-terminal of its own,
  through `xterm-relay.py` beside the script, so the window's size, in
  pixels too, and xterm's answers reach it as from a real terminal; the
  keys of `--key` go through the same relay. The window is a whole number
  of cells that fits `--size`, with xterm's 2-pixel border. The font is
  `Monospace` at 11 pt, so cells differ between xterm builds and hosts.
  `--redraw` (xterm only) covers the window with another window and
  removes it before each screenshot, so xterm draws the window again from
  its own memory, as after a restore from minimised. The screenshot then
  shows what xterm kept, which can differ from what kiri drew once xterm
  has more graphics than it keeps (sixel); without `--redraw` it shows
  what xterm drew last.
- `--key @redraw` (xterm only) is a step that makes xterm draw the window
  again, once, and takes the screenshot after it, instead of typing a key.
  With `--key '\x1b[I'` after it, kiri gets the focus-in that tells it to
  draw its screen again.
- `xterm-points.sh [--kiri PATH] [--out DIR] [FILE.md]` is the test points
  of a terminal that draws sixel, run in xterm with `--mode sixel`: the first
  screen of a document compared by pixels with the screen after a page down
  and a page up, after the help opened and closed, and after xterm drew its
  window again and the focus came back. It prints the number of differing
  pixels for each and exits with 1 if a point that must look alike does not,
  so no picture has to be read unless a point fails. Another terminal that
  draws sixel gets the same points. Alone, xterm's own redraw leaves only 16
  graphics, which the script also reports.
- kitty starts with its built-in defaults (`--config NONE`, 11 pt
  `monospace` font, 96 dpi, so a cell is about 9 × 20 pixels). Pass
  `--kitty-config FILE` to see the document with another configuration.
- `--terminal ghostty` renders in Ghostty instead, with a configuration
  of the script's own (11 pt, Ghostty's built-in font and colours), never
  the maintainer's. Ghostty fails on windows taller than about 6000
  pixels, so its window is 1280 × 5900 unless `--size` says otherwise,
  and a longer document fills the screen and scrolls. Ghostty answers at
  a smaller window size for its first second or two, so kiri starts once
  the size stays the same, about three seconds after Ghostty does.
- `--terminal gnome`, `konsole`, `alacritty`, `wezterm` and `mlterm` render
  in those terminals, to see what kiri does where no image protocol draws.
  Each runs 120 columns wide and as tall as `--size` allows (default
  1280x6000, in rows of 20 pixels), in the terminal's default font at the
  size that makes a cell about 10 x 20 pixels (13 pt, GNOME `--zoom=1.1`,
  mlterm `-w 17`), without menu, tab or scroll bar where the terminal lets
  one off. They take no `--key` and no `--kitty-config`. Notes:
  - Each uses its own configuration, never the user's: Konsole and
    WezTerm get a profile or `wezterm.lua` written in the run's temporary
    folder; Alacritty gets its options on the command line; GNOME Terminal
    runs in a D-Bus session of its own (`dbus-run-session`).
  - Alacritty runs with `LIBGL_ALWAYS_SOFTWARE=1`; WezTerm draws on Xvfb
    without extra options (Mesa's software OpenGL), so its `front_end`
    stays at the default.
  - Konsole opens a window of 200 x 100 pixels on a screen this tall and
    ignores sizes in its profile, so `xresize.py` (beside the script)
    resizes the window from outside, and the shell waits for that. Konsole
    caps its window at about 2960 pixels, so a longer document scrolls; its
    tool bar stays on top of the screenshot.
  - The cell size, which the script needs, comes from `CSI 16 t` (Konsole,
    WezTerm, mlterm), from `CSI 14 t` and `CSI 18 t` (GNOME Terminal's VTE
    does not answer 16 t), or from the pty's size in pixels (Alacritty,
    which answers no window operation either).
  - The cursor's cell cannot be found from the cell size, as these have
    margins and bars of their own, so the shot is taken when two
    screenshots in a row are equal. A blinking cursor can delay that.
  - GNOME Terminal and mlterm have a white background, so the crop below
    the last row ends at the bottom of their window, not of the text.
  - Use `--kiri` with a script of your own to show something else in them
    (the last argument, the document, can be ignored): the experiment of
    `.local/experiments/blocks/step0/` does so for a chart of block
    characters, `--doctor` and the terminal's answers.
- foot, a second terminal that draws sixel, is Wayland only, so
  `render-check.sh` does not run it yet. `foot-session.sh` beside it is the
  building block: `start DIR [WxH]` starts sway with its headless backend
  (no GPU), `run DIR CMD...` opens foot full screen running CMD, `shot DIR
  FILE` takes a screenshot with grim, `type DIR TEXT` types with wtype,
  `env DIR` prints the variables for a shell of the session, and `stop DIR`
  ends it. Only the jailbee golden image has these tools; the host has foot
  but not sway, grim or wtype.

## Reviewing

Read every screenshot and say what is on it, element by element: sizes and
positions of images, wrapping, indentation, colours, anything cut off or
overlapping. Compare with what a browser would show; that is kiri's goal.
kiri's warnings on stderr appear at the top of the screenshot.

If kiri exits with an error or crashes, the script says so, still saves
that document's screenshot with the error on it, goes on with the other
documents and then exits with kiri's status, 128 plus the signal number
for a crash. Treat that as a failed check. When kitty does not answer its
first query within 60 s, or a screenshot cannot be compared, the script
stops at once with status 1 and starts no more documents. It stops the same
way when kiri leaves kitty's answers unread: kiri's probe timed out, which
happens on a busy machine, such as a new jailbee container still running
its background `make build`. Run it again once the machine is idle.

Report what you could not judge. The screenshots come from kitty's software
renderer (Mesa llvmpipe) with default fonts, so font rendering, colours of
the maintainer's theme and HiDPI scaling still need a look in the real
window.

## Requirements and safety

- `Xvfb` (Fedora: `xorg-x11-server-Xvfb`), `kitty`, ImageMagick (`import`,
  `magick`) and Mesa's llvmpipe for OpenGL; for Ghostty also `ghostty`
  and `dbus-run-session`, which only the host has; for xterm also `xterm`,
  `xwininfo` (in `x11-utils` on Ubuntu) and `python3`; for the five above also the terminal itself (`gnome-terminal` with `dbus-run-session`, `konsole` with `xwininfo`, `alacritty`, `wezterm`, `mlterm`) and `python3`. The script names what is
  missing; run it where they are installed: the host, or a jailbee
  container, whose golden image has them.
- Never copy over or edit font files, kitty's configuration or anything else
  a running kitty may have open; the maintainer's session lives in kitty.
  The script only reads them.
- The script stops its Xvfb and terminal on exit and removes its temporary
  directory.
