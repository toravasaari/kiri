# The doctor report

`kiri --doctor` shows what kiri found out about the terminal, which
settings it uses and where each came from. This page tells how to read the
report when something looks wrong, such as images that show their alt
text or headings at normal size.

The report has these sections, in this order:

- **Problems**, only when there are any: a configuration or theme file
  that could not be read, or an environment variable with a value kiri
  does not know, which it leaves out.
- **Terminal**: what kiri found out about the terminal.
- **Settings**: the value of each setting and where it came from.
- **Files**: where kiri looks for its configuration file, its theme file
  and the work files of programs that draw diagrams, and whether they are
  there.
- **Image formats**: the image formats kiri reads.
- **Diagrams**: what draws each diagram language, and formulas (`math`).
- A sample of headings, a table and an image, in a terminal only. It shows
  how they look in this terminal; `--raw` leaves it out.
- **Probe answers**, only when the terminal was asked: what the terminal
  answered, byte for byte.

## Terminal

Most rows come from the probe: in `--mode auto`, kiri sends the terminal
a few questions and reads its answers. The [Probe answers](#probe-answers)
section below tells which answer leads to which row.

The **Terminal** row shows whether the probe ran:

| Terminal row | Meaning |
|---|---|
| A name, such as `kitty(0.47.1)` | The terminal answered and named itself |
| `unknown` | The terminal answered but did not name itself |
| `Alacritty`, from the environment | The terminal answered but did not name itself, and its environment does: Alacritty (`TERM=alacritty` or `ALACRITTY_WINDOW_ID`), VTE terminals such as GNOME Terminal (`VTE_VERSION`) and Konsole (`KONSOLE_VERSION`). Only these are named so, and not inside tmux |
| `did not answer` | No answer within half a second; kiri uses colours and text styles only |
| `not asked: kiri runs in the background` | A program in the background must not read the terminal |
| `not asked in mode kitty`, or another mode | A `--mode` other than `auto`, `sixel` or `blocks` decides without asking |
| `none` | The output is not a terminal |

`TERM=` after it is the `TERM` environment variable, for reference; kiri
takes the colour depth from it (the Colours row) and Alacritty's name.

Inside tmux, tmux answers most questions itself, so the Terminal row shows
`tmux 3.8` or so. When kiri wraps kitty's images for tmux, as
[Passthrough](config.md#passthrough) describes, a **tmux** row follows: the
terminal outside tmux, as tmux names it, and the pane's `allow-passthrough`
and tmux's `focus-events`, and the pane's place on the screen, such as
``passthrough for `kitty(0.47.1)`, allow-passthrough `on`, turned on by kiri,
focus-events `on`, pane at row 2, column 1 ``. In a tmux popup there is no
pane of its own, and the row shows that the place is unknown. With
`allow-passthrough off: images cannot pass`, kiri could not turn the option
on; `tmux set -p allow-passthrough on` in the pane does it. With `focus-events
off`, tmux does not notify the pager when its window is shown again, so images
sent while it was hidden, as when following a file, stay away until Ctrl+L.
`set -g focus-events on` in tmux.conf turns it on; kiri leaves it alone, as it
is an option for every pane. tmux passes links on only when its terminal
features for the terminal outside include `hyperlinks`; when they do not, the
Hyperlinks row shows it and names the line for tmux.conf, such as `set -as
terminal-features ',xterm-kitty:hyperlinks'`, which kiri also leaves to you.
tmux gives a terminal its features when it attaches, so after adding the line,
reload tmux.conf (`tmux source-file` with its path, such as `~/.tmux.conf`),
detach and attach again; a new tmux server is not needed. With `passthrough =
"tmux"` kiri does not ask tmux at all.

What each other row means, and where it comes from:

| Row | Meaning | From |
|---|---|---|
| Window | The window size in cells and pixels | The kernel's window size |
| Cell size | One cell in pixels, which sets the size of images. Sixel images need it | The window size; or else the terminal's answer; or else a default. Inside tmux the terminal's answer comes first |
| Graphics | Whether images can be drawn | The probe: an answer to the graphics query, and Unicode placeholders, below; or sixel in the device attributes. A terminal that rejected the placeholder query shows that images are placed row by row, as zellij does. A terminal with sixel and kitty's protocol but no Unicode placeholders shows `sixel`, and, when sixel is drawn, the row adds that it also has kitty's protocol without placeholders |
| Sixel limits | The widest sixel in pixels and the number of colour registers; shown for sixel | The probe: the answers to the two sixel questions, else 1000 pixels and 256 colours |
| Graphics protocol | The image protocol and the terminal's name and version, as `kitty, from kitty(0.47.1)` or `sixel, from foot`; shown when there is graphics | The probe: the version answer |
| Image protocols found | Which image protocols the terminal answered to: `kitty`, `sixel`, both, or `none`. `not asked` when kiri asked nothing, as with `--mode kitty` or a pipe; `did not answer` when it asked and the terminal stayed silent | The probe: the graphics answer and the device attributes |
| Plays animations | Whether the terminal plays an animated image itself (kitty), or kiri redraws its frames in the pager (Ghostty, also behind tmux, sixel terminals such as foot, and a terminal where images are placed row by row, as zellij), or only the first frame shows (a sixel terminal behind tmux). Block characters are redrawn frame by frame behind tmux too | The terminal's name and version; and whether tmux is between kiri and the terminal |
| Text sizing | Whether headings can be drawn large | The probe: whether the cursor moved for the text sizing tests |
| Colours | 24-bit colour, 256 or 16 colours, `grey` or `black and white` (only when you set `--colors gray` or `mono`), or none | The probe; or else `COLORTERM`, tmux's `RGB` feature behind tmux, and `TERM` (16 for `linux`, `vt` and a number (`vt100`) and `ansi`, else 256) |
| `colors` | 16, 256, gray, mono or truecolor, or the terminal | `--colors`, `KIRI_COLORS` or `colors` in the configuration file; see [Colours](config.md#colours) |
| Background | Dark or light, which picks the code colours | The probe: the background colour |
| Hyperlinks | Whether links can be clicked | The probe; or else `TERM_PROGRAM` or `VTE_VERSION`; inside tmux, tmux's terminal features alone |
| Underline styles | Whether a curly or dotted underline can be drawn | The probe |
| Adapter | The adapter that sends the images: kitty's graphics protocol, where the terminal holds each image, shown through Unicode placeholders or, as in zellij, placed row by row; sixel, where each row is written with its pixels; block characters, where each row is characters in two colours; or `none`, with the reason when no image is drawn | The graphics the probe found, and whether images are drawn |
| Blocks chosen | With block characters only: `automatically: no image protocol draws here`, or `by --mode blocks` | Where nothing else draws images, and the output has colour and is not the Linux console (`TERM=linux`), kiri draws blocks by itself |
| Block characters | With block characters only: the groups of characters pictures are made of, such as `half blocks, quadrants` | The terminal's name, as the Terminal row shows it: kitty, Ghostty and VTE terminals such as GNOME Terminal draw every group; Konsole and foot no octants; Alacritty and WezTerm sextants but no wedges; any other terminal, and tmux when it does not report the terminal outside, half blocks and quadrants |
| Block characters, why | With block characters only: the terminal's name and the measurement behind its set: the first group it lacks, or the last when it has all | The same |
| Block colours | With block characters only: the colours the pictures are made in: `24-bit`, `256 colours`, `16 colours` (the terminal's own, or Tango's when it did not report its own), `grey` (the 256 palette's greys) or `black and white` (the terminal's own colours, or assumed ones when it did not report them) | The Colours row above |
| Carrier | What sits between kiri and the terminal: `none`, or tmux with its version, where graphics are wrapped in its passthrough | The tmux pane, and the version tmux answers to the version query |

A terminal that answers the graphics query or draws the text sizing tests
supports kitty's protocols. kiri then takes it to have 24-bit colour,
clickable links and underline styles too, without asking for them.

**Graphics** has eleven values. `yes, with Unicode placeholders` means
images are drawn. `yes, without Unicode placeholders: images show their
alt text` means the terminal answered the graphics query, but kiri cannot
determine whether it also has the Unicode placeholders through which kiri
places every image; in automatic mode such a terminal gets block characters
instead, and alt text stays only under `NO_COLOR` and on the Linux console. No
query shows that, so kiri trusts a terminal that names itself kitty 0.28 or
later or Ghostty 1.0 or later, or one that also passed the text sizing tests,
which only kitty from 0.40 on does. A terminal that answers the graphics query
but rejects the placeholder query, as zellij does, gets the next value, `yes,
kitty's protocol: every image row is placed directly over blank cells, without
Unicode placeholders`: kiri places each row of an image at its cells instead.
A terminal that draws none of these gets block characters, the last value
below. The next value, `yes, sixel: every image row is drawn as a slice one
cell high`, means the terminal's device attributes list sixel, or `--mode
sixel` asked for it, and no placeholders were found; it adds that the terminal
also has kitty's graphics protocol when that answered. The next, `sixel, but
the size of a cell is unknown: images show their alt text`, is sixel when
neither the window size nor the terminal reports the size of a cell. The next,
`yes, sixel, drawn through tmux, in the pager`, is sixel found inside tmux:
kiri places each picture at the pane's place, which only the pager's frames
can do. The next, `sixel behind tmux, but the pane's place is unknown`, is
`--mode sixel` inside tmux in a popup, or where tmux did not report the place:
images show their alt text; without `--mode sixel` block characters draw
there. The last is `yes, block characters: every picture is drawn in coloured
characters, not as an image`: nothing else draws images, as in GNOME Terminal,
Alacritty, tmux in them, and a terminal that answers kitty's query but has no
placeholders, or `--mode blocks` asked for it. Under `NO_COLOR`, which leaves
the characters no colour to show a picture by, it is `block characters, but
colour is off (`NO_COLOR`): images show their alt text`. [Pictures in block
characters](block-images.md) tells how they are made and which characters each
terminal gets.

## Settings

The **From** column shows where each value came from: a command-line option,
an environment variable, the configuration file, or the default. Each setting
is named by its key in the configuration file, with its unit after it in
parentheses, such as `max_image_size` (MB). Its value is written as the flag
and the variable take it, in plain numbers: `10` for the largest image in MB,
`1` for a zoom of 100 % (a scale, from 0.5 to 2). When a value is not what you
expect, this is the column to read: an environment variable set in a shell
start-up file overrides the configuration file, for example.
[Configuration](config.md) lists the order.

**Heading sizes** lists h1 to h6 as times the normal size, from the
theme. A size kiri had to round to draw it shows both:
`1.3 (drawn 1.27 = 2 · 7/11)` is 7/11 of a font two rows high.

## Probe answers

The answers are shown as the terminal sent them, with the bytes that do
not print written out:

| Written | Byte |
|---|---|
| `\e` | ESC, which starts every answer |
| `\\` | A backslash; `\e\\` ends many answers |
| `\x60` | A backtick |
| `\x07` and other `\x..` | Any other byte, by its hex value |

The answers come in the order of the questions. A terminal leaves out the
answers to questions it does not know; only the last one, the device
attributes, comes from every terminal. The answers from kitty 0.47.1 on a
dark background start like this, with the colours shortened:

```text
\e[5;1R\e[5;3R\e[5;5R\e_Gi=31;OK\e\\\e_Gi=32;OK\e\\\e]10;rgb:dddd/dddd/dddd\e\\\e]11;rgb:0000/0000/0000\e\\\e]4;0;rgb:0000/0000/0000\e\\ … \eP>|kitty(0.47.1)\e\\\e[?62;c
```

Each answer, what it looks like and what kiri takes from it:

| Answer | Looks like | What kiri takes from it |
|---|---|---|
| Cursor position, three times | `\e[5;1R` | The row and the column of the cursor before and after two text sizing tests, which draw a space two cells wide and a space at twice the size. When the columns grow by two each time, such as 1, 3 and 5, the terminal has text sizing: **Text sizing** is `yes`. The same column three times, such as 1, 1 and 1, means it has not |
| Graphics | `\e_Gi=31;OK\e\\` | The terminal supports kitty's graphics protocol: **Graphics** is at least `yes, without Unicode placeholders`. No such answer means no images |
| Placeholders | `\e_Gi=32;OK\e\\` | The answer to a second graphics query, which asks for an image shown through Unicode placeholders. kitty and Ghostty answer `OK`; zellij, which draws kitty's images itself, answers `\e_Gi=32;ENOTSUPPORTED:unicode placeholders are not supported\e\\`. Not asked behind tmux. An error answer, where the graphics query was answered `OK` and sixel is not listed, makes **Graphics** `yes, kitty's protocol: every image row is placed directly over blank cells, without Unicode placeholders`. An `OK`, or no answer, changes nothing |
| Foreground colour | `\e]10;rgb:dddd/dddd/dddd\e\\` | The text colour, which kiri mixes with the background for shaded table rows and other muted colours |
| Background colour | `\e]11;rgb:0000/0000/0000\e\\` | The page colour. A dark one makes **Background** `dark`, a light one `light` |
| Palette, up to 16 | `\e]4;1;rgb:cccc/0000/0000\e\\` | The terminal's 16 colours, by number |
| Name and version | `\eP>\|kitty(0.47.1)\e\\` | The **Terminal** row. A kitty from 0.28 on, or a Ghostty from 1.0 on, has Unicode placeholders, so with the graphics answer **Graphics** is `yes, with Unicode placeholders` |
| Sixel limits | `\e[?2;0;1000;1000S`, `\e[?1;0;256S` | The widest sixel and the number of colour registers, asked with `\e[?2;4;0S` and `\e[?1;1;0S` in a second round that is sent when the device attributes list sixel, and always with `--mode sixel`, which forces sixel; otherwise a terminal without sixel is not asked. Behind tmux this round goes through the passthrough, so the limits are the terminal's, not tmux's. Without an answer kiri takes 1000 pixels and 256 registers |
| 24-bit colour | `\eP1$r0;38:2::1:2:3m\e\\` | kiri sets a colour in 24 bits and asks for the terminal's rendition (DECRQSS). A terminal that gives the colour back has 24-bit colour, as xterm does without setting `COLORTERM`: **Colours** is `24-bit` |
| Cell size | `\e[6;20;10t` | The height and the width of a cell in pixels. Asked when the window size has no pixels, as over some SSH connections and in containers, and always inside tmux, through tmux to the terminal outside: tmux gives a pane 16 × 32 pixels a cell when its own terminal does not report the pixels |
| Device attributes | `\e[?62;4;c` | Attribute 4 means sixel: **Image protocols found** lists `sixel`, and **Graphics** is `sixel` when there is no kitty graphics answer. Behind tmux, both tmux's own answer and the wrapped answer from the outer terminal must list 4. Every terminal answers it, so it also marks the end of the answers. Inside tmux, tmux answers it at once, and kitty's answer to the same question sent through tmux comes after kitty's graphics answer and ends the answers there |

## When something looks wrong

**Images show their alt text.** Read the **Graphics** row. With `sixel`, the
terminal has sixel, which kiri does not draw without the size of a cell, nor
behind tmux where tmux did not report where the pane is, as in a popup. Behind
tmux, pictures that went after something kiri is not notified of come back
with Ctrl+L; [tmux](tmux.md) lists what. With `no`, look for `\e_G` in the
probe answers: without it, the terminal did not answer the graphics query.
Inside screen, the questions may not reach the terminal at all; inside tmux,
they reach it only when kiri wraps them and the pane's `allow-passthrough` is
on: read the **tmux** row. With `without Unicode placeholders`, the
placeholder query was answered `OK` or not answered at all (behind tmux it is
not sent). Look at the name and version answer: kiri trusts the placeholders
only for kitty 0.28 or later, Ghostty 1.0 or later, or a terminal that passed
the text sizing tests. A terminal that rejected the placeholder query gets the
placed value instead, and images are placed row by row. Any other terminal
gets block characters. Also check that the `images` row under Settings is
`auto` or `on`; with `off`, and with `NO_COLOR`, `--mode plain` or `--mode
ansi`, and `TERM=linux`, images show their alt text.

**Headings are at normal size.** Read **Text sizing**. With `no`, look at
the three cursor columns at the start of the answers. The same column
three times means the terminal ignored the tests, which happens in
terminals other than kitty and in kitty before 0.40.

**Code colours are hard to read.** Read **Background**. With `unknown`,
the terminal did not answer `\e]11;`, and kiri does not know whether the
page is light or dark; a paper theme (`--light` or `--dark`) decides. With the wrong
value, compare the `rgb:` value in the answer with the terminal's
background.

**Nothing is drawn, only plain text.** With `did not answer` or `none` in
the **Terminal** row, kiri fell back to colours and text styles, or to
plain text. `--mode kitty` forces all of kitty's features without asking,
to distinguish a detection problem from a drawing problem.
