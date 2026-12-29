# Configuration

kiri takes its settings from the command line, from environment variables
and from a configuration file. The command line is the strongest, then the
environment, then the file.

A setting that matters without the pager too, such as the width or
whether images show, can be given at all three: as a flag, as a variable
and as a key in the file. A setting about how the pager works, such as
`search_case`, is a key in the file only. The sections below give each
setting's flag, variable and key, and [Options](options.md) lists the
flags.

## Configuration file

kiri reads `$XDG_CONFIG_HOME/kiri/config.toml`, or
`~/.config/kiri/config.toml` when `XDG_CONFIG_HOME` is unset, empty or
not an absolute path. The
file is optional. `KIRI_CONFIG` names another file instead, and that file
must exist. A mistake in the file, an unknown key among them, is an error,
not silently ignored.

Every key is optional:

```toml
# Which terminal features to use: "auto", "plain", "ansi", "kitty", "sixel"
# or "blocks"; see Mode below.
mode = "auto"

# Width in cells, instead of the terminal's; see Width below.
width = 100

# A theme file, or a theme's name: "dark", or "mine" for mine.toml in
# the themes directory; see Theme below. A relative path is relative to
# the directory of this file, and a leading ~/ is your home directory.
theme = "themes/mine.toml"

# false leaves out the margins, indents and padding, for copying text.
margins = true

# The largest image file to read, in whole megabytes, from 1 to 100.
max_image_size = 10

# The most image memory the pager keeps in the terminal, in whole megabytes,
# from 16 to 4000; see Image memory below.
image_memory = 128

# The most decoded pictures the pager keeps in kiri's own memory, in whole
# megabytes, from 16 to 4000; see Image budget below.
image_budget = 256

# The most heap the worker that draws a PDF's pages may take, in whole
# MB of 1 000 000 bytes, from 64 to 65536; see Worker heap below.
max_worker_heap = 2048

# false shows every image as its alt text, without reading it; true shows
# them wherever the terminal draws them; "auto", the default, is true except
# where kiri has no keys to read behind tmux with sixel (see Images below).
images = "auto"

# When to show the document in the pager: "always", "auto" or "never".
paging = "auto"

# How a search in the pager treats case: "smart" or "literal".
search_case = "smart"

# Whether B in the pager paints the terminal's background one shade off;
# see Background offset below.
background_offset = true

# Whether the pager follows a lone file, reading it again whenever it
# changes: "on", "off" or "auto", which also moves the view to a change.
follow = "off"

# Which change auto-follow moves the view to: "first", "last" or "most".
follow_jump = "first"

# Whether the contents bar shows in the pager at the start: "auto", "on"
# or "off"; see Contents bar below.
toc = "auto"

# Whether moving the selection in the contents bar moves the document to
# the heading selected: true or false; see Contents bar below.
toc_preview = false

# Whether the pager waits for the images before it shows the document:
# "wait", or "background" to show the text at once.
initial_load = "wait"

# Whether images pass through tmux: "detect", "none" or "tmux";
# see Passthrough below.
passthrough = "detect"

# The colours the terminal shows: "16", "256", "gray", "mono" or "truecolor";
# left out, the terminal's own answers decide. See Colours below.
# colors = "256"

# false leaves the mouse to the terminal in the pager; see Mouse below.
mouse = true

# false turns reading mode off, which draws the text as images on a
# terminal that can; see Reading below.
reading = true

# How many times an animation plays at most once you start it; 0 is
# without limit; see Animations below.
animation_plays = 3

# How wide code and tables show in reading mode: "wrap" or "scroll"; see
# Wide below.
wide = "wrap"

# How large reading mode shows text and pictures, and a PDF its pages, from
# 0.5 to 2; see Zoom below.
zoom = 1

# Experimental: whether reading mode starts headings on whole terminal
# rows; see Snap to rows below.
snap_to_rows = false

# With several files in the pager, whether the current file's name stays on
# the top row as you scroll; see Sticky header below.
sticky_header = false

# Front matter render style: "table", "code", "hide" or "off".
front_matter = "table"

# How headings show: "auto", "sized", "images" or "plain"; see Headings
# below.
headings = "auto"

# Table row style: "zebra", "lines", "indent", "underline" or "off".
table_rows = "zebra"

# Where kiri shows why a diagram could not be drawn: "inline", "stderr"
# or "both"; see Render errors below.
render_errors = "both"

# How hidden characters show: "mark" or "keep"; see Hidden characters below.
hidden_characters = "mark"

# Whether direction controls reorder the text: "on" or "off"; see Bidi below.
bidi = "on"

# How the HTML in Markdown is read; see HTML in Markdown below.
[markdown]
# Which HTML to read: "github" (what GitHub shows) or "all" (`<u>`,
# `<center>` and task boxes as well).
html = "github"
# What becomes of a tag that has no effect, such as an unknown or a broken
# one: "dim" shows it dim, "hide" leaves it out.
html_tags = "dim"

# How the pages of a PDF are shown; see PDF links below.
[pdf]
# How the links of a PDF are marked: "off", "document" or "all".
links = "document"

# Diagrams in code blocks, such as Mermaid, and formulas; see Diagrams
# below.
[diagrams]
# false shows them as code.
enabled = true
# How long a program may take to draw one diagram, in seconds.
timeout = 20
# false draws no panel under a diagram in colours for the other page.
background_panel = true

# A program that draws Mermaid diagrams instead of kiri; see
# Diagram commands in diagrams.md.
[diagrams.mermaid]
command = ["mmdc", "-i", "{input}", "-o", "{output}", "-t", "{theme}", "-b", "transparent", "-c", "{config}", "-s", "{scale}"]
# false: a build without default features does not look for mmdc.
auto_detect = true
```

`diagrams = false` on its own, among the keys above the tables, is short
for `enabled = false` in the `[diagrams]` table. A file that has it
cannot have the `[diagrams]` table or a table under it, such as
`[diagrams.mermaid]`.

### Changing the file or the theme while the pager is open

The pager looks at the file once a second. When you save it, kiri does not
apply the change yet: the line above the status line names the keys that now
differ from the ones kiri started with, such as `settings: toc changed; it
takes effect when kiri is started again`. A save that changes no key shows
nothing, and removes the earlier message: fix a typo, or put the file back as
it was, and the line disappears. A file that no longer reads, say a typo in a
key, is reported the way it is at the start, and the settings kiri started
with stay. A file that you remove counts as a change to the defaults, and when
`KIRI_CONFIG` names it, as an error. An editor that saves by removing the file
and writing it anew is waited for: kiri reads what a second look finds the
same. Only a file that kiri read from the disk is watched, not one that
`KIRI_CONFIG` names as standard input or a pipe, and the pager of `--doctor`
and the `--list-` options do not watch it.

The theme's file is watched the same way, and a change in it is reported as
the key `theme`, though the configuration file stays as it is: edit
`mine.toml` while `theme = "mine"` is in use, and `settings: theme changed; it
takes effect when kiri is started again` shows. The file watched is the one
the theme resolved to when the settings were last resolved, so it follows the
`theme` key when you change it. `theme.toml` in the configuration directory is
watched too, also when it is not there yet, since making it can change the
theme. What is not watched is a `themes/NAME.toml` made later: with `theme =
"mine"` and no `mine.toml`, the file is an error reported once, and making
`mine.toml` afterwards shows nothing until the configuration file or another
theme file changes, or you start kiri again. Neither the configuration file
nor the theme's files are watched when either was read from standard input or
a pipe, such as `kiri --theme /dev/stdin` or `--theme <(...)`: a second read
would find it empty or wait, so the settings are not resolved again.

## Mode

The first of these that is given decides which terminal features kiri
uses:

1. `--mode auto|plain|ansi|kitty|sixel|blocks`
2. `KIRI_MODE` with the same values; an empty value counts as unset, and
   any other value is left out with a warning
3. `mode` in the configuration file, such as `mode = "ansi"`
4. `auto`, which asks the terminal, and gives plain text in a pipe

`kitty` forces all of kitty's features without asking the terminal.
`sixel` draws images as sixel whether or not the terminal's device
attributes list it, which helps with a terminal that has sixel and does not
report it. It still asks for the size of a cell and for the limits of sixel,
and without a size for a cell images stay alt text. `auto` draws sixel in a
terminal whose device attributes list it, such as xterm started with `-ti
vt340`, unless the terminal has kitty's Unicode placeholders; behind tmux it
does too, as [tmux](tmux.md) describes, and `--mode sixel` finds tmux as
`auto` does. Where the terminal draws no image protocol, as in GNOME Terminal
and Alacritty, and tmux in them, `auto` draws pictures in block characters
too, as `blocks` does; not under `NO_COLOR`, on the Linux console
(`TERM=linux`), with `--no-images`, or in the modes `plain` and `ansi`.
`blocks` draws pictures in block characters, such as `▀` and `▚`, each cell in
two colours, in any terminal that has colour: `kiri --mode blocks photo.png`
shows a photo as coloured characters. It asks the terminal for its size of a
cell and its 16 colours, and uses the colour depth the terminal has, or the
one [Colours](#colours) sets. The characters it uses depend on the terminal's
name: kitty, Ghostty and VTE terminals such as GNOME Terminal draw every
group, Konsole and foot all but the octants, Alacritty and WezTerm the
sextants but not the wedges, and any other terminal half blocks and quadrants;
`--doctor` shows which and why. Pictures in text that the layout shows in one
row (up to about three rows high) keep their alt text, as do reading mode,
headings, formulas and diagrams, which would be unreadable in blocks. Under
`NO_COLOR` blocks draw nothing.

## Colours

kiri colours text and pictures for the number of colours the terminal shows.
Text takes 24-bit colour or 256 colours; 16 colours, `gray` and `mono` change
only pictures in block characters. They are drawn in the terminal's 16, in
greys, or in the terminal's own foreground and background alone, black and
white on most screens (`grey` is accepted for `gray`). Text stays in 256
colours at these. kiri never picks `gray` or `mono` by itself. The first of
these that is given decides it:

1. `--colors 16|256|gray|mono|truecolor`
2. `KIRI_COLORS` with the same values; an empty value counts as unset, and
   any other value is left out with a warning
3. `colors` in the configuration file, such as `colors = "256"`
4. the terminal's own answers: `truecolor` when it reports 24-bit colour, `16`
   for `TERM` `linux`, `vt` and a number (`vt100`) and `ansi`, and `256`
   otherwise (never `gray` or `mono`)

Behind tmux, a terminal that tmux lists with the `RGB` feature counts as
`truecolor` too. `--doctor` gives the depth kiri uses under "Colours", and the
setting under `colors`.

## Width

kiri renders for the width of the terminal. The first of these that is
given decides instead:

1. `--width 80`
2. `KIRI_WIDTH`, a whole number of cells: `KIRI_WIDTH=80 kiri doc.md`; an
   empty value counts as unset, and any other value is left out with a
   warning
3. `width` in the configuration file, such as `width = 80`
4. the terminal's width

A width of 0 means the terminal's own width, as `max_width = 0` does in a
theme. It is a choice like any other, so `width = 0` in the file beats
nothing but a flag or a variable, and `KIRI_WIDTH=0 kiri doc.md` uses the
terminal's width whatever the file sets.

## Margins

The theme's margins, heading indents and code block padding are kept
unless one of these, the first that is given, leaves them out:

1. `--no-margins` or `-M` leaves them out, `--margins` keeps them; the two
   cannot be given together
2. `KIRI_MARGINS`: `on` or `off`, `1` or `0`; an empty value counts as
   unset, and any other value is left out with a warning
3. `margins` in the configuration file, such as `margins = false`
4. on

## Largest image

kiri reads image files up to 10 MB. The first of these that is given
decides the limit, in whole megabytes from 1 to 100; larger images show
their alt text:

1. `--max-image-size 20`
2. `KIRI_MAX_IMAGE_SIZE`, such as `KIRI_MAX_IMAGE_SIZE=20`; an empty
   value counts as unset, and any other value is left out with a warning
3. `max_image_size` in the configuration file, such as
   `max_image_size = 20`
4. 10

## Image memory

The pager keeps the images it has sent to the terminal within a budget.
Past it, it lets go of the images far from the view, before the terminal
drops images without reporting it: kitty and Ghostty keep about 320 MB of
images for a screen, and past that kitty drops at once every image it is not
showing. The pictures on the screen are always kept, even when they alone take
more than the budget. The budget is whole megabytes of 1 000 000 bytes, from
16 to 4000. The first of these that is given decides:

1. `--image-memory 256`
2. `KIRI_IMAGE_MEMORY`, such as `KIRI_IMAGE_MEMORY=256`; an empty value
   counts as unset, and any other value is left out with a warning
3. `image_memory` in the configuration file, such as `image_memory = 256`
4. 128

Several kiri in one kitty or Ghostty under tmux share its 320 MB, so three
at the default are over it; two are not. Printing has no budget: what kiri
prints stays in the terminal's scrollback, which kiri does not manage.
The images kiri holds in its own memory have a budget of their own, [Image
budget](#image-budget).

## Image budget

The pager keeps the decoded pictures of the documents it shows within a
budget of its own, apart from [Image memory](#image-memory), which is the
terminal's. The pictures on the screen are always kept, even when they
alone take more. Past the budget the pager lets go of the others, those
shown longest ago first, and reads them again when they come near; a
picture let go of keeps its place in the text as a box of the same size. In
reading mode a picture whose scaled copy is still held, at the size it is
shown at, is drawn from the copy and not read again. A
picture counts once it is read; reading it takes more for a moment. The
budget is whole megabytes of 1 000 000 bytes, from 16 to 4000. The first of
these that is given decides:

1. `--image-budget 512`
2. `KIRI_IMAGE_BUDGET`, such as `KIRI_IMAGE_BUDGET=512`; an empty value
   counts as unset, and any other value is left out with a warning
3. `image_budget` in the configuration file, such as `image_budget = 512`
4. 256

What it counts and what it does not:

- It counts decoded pictures: image files, those given as arguments among
  several too, and `data:` URLs read for the pager. Diagrams and pictures in
  the middle of a line of text are small and stay. Headings drawn as pictures
  stay too, except those at an old font size, which go first, as the pages of
  a PDF at an old width do.
- It counts the pictures made ready to be sent to the terminal that are
  waiting to be sent, up to 32 MB of them together, and never more than an
  eighth of the budget. They are let go of when sent, the farthest from the
  view first when they are over that.
- It counts the scaled copies reading mode draws its pages with, in both
  modes, so a little less room is left for decoded pictures: a copy is the
  size a picture is shown at, often a fifth of a photo's decoded size or
  less, while a small raster or an SVG scaled up can weigh more than its
  source. The copies go with the pictures, the one shown longest ago first.
  A copy that any layout holds, such as a kept layout or a page near the
  view, counts against the budget but is never let go of, so kiri's memory
  can be more than the budget by these. With reading mode off no copy is
  drawn, so the copies go before any decoded picture. A copy goes with its
  document when its view closes.
- It does not count the terminal's copies of the pictures
  ([Image memory](#image-memory)). kiri's memory is therefore more than the
  budget by these, and by the pictures being read, which take their size for
  a moment.
- A picture is read when the view comes near it: before the pager opens,
  the wait only measures it, so that its box has the right size. A document
  that is not surely paged (`paging = auto`, when the document is shorter
  than the window until its pictures are counted) is read whole before kiri
  decides: its pictures are all decoded then, held for the first screen, and
  let go of past the budget once the pager is open.
- The file of a picture is read twice: once for its size, and again when the
  picture is read for the view. Reading only the size of a picture reads its
  whole file but decodes nothing, so it holds no pixels.
- Until it is read, an animation counts as one frame, so a long one takes
  more than the budget allows for as long as it is held; once it is read, the
  count is exact.
- A picture that comes back takes a moment, and while it does the picture's
  place shows as a loading band, unless reading mode draws it from a copy
  (cells mode, animations and a picture shown at another size show the band
  and read it again); the `[rendering: n/m]` in the status line
  is counted once for each layout, so it does not show one that started
  while the view scrolled.

An image file given as an argument among several, as `kiri *.jpg`, is
measured before the pager opens and read when the view comes near it, like
a picture of a document; that is why 24 large photos do not all sit in
memory. A file whose body is broken is found when kiri reads it: near the
view, or sooner when the budget has room, as it does for small photos. A file
with a good header and a cut-short body then fails kiri once the pager has
shown its error; with a tight budget, one the view never reached does not.

Printing has no budget.

## Worker heap

kiri draws the pages of a PDF in a worker, a process of its own (see
[the PDF page](pdf.md)), which stops when its heap would pass a limit:
2048 MB, or `max_worker_heap` in the configuration file, in whole MB of
1 000 000 bytes from 64 to 65536, such as `max_worker_heap = 4096`. A page
that needs more is reported as too big. A PDF from standard input counts in it
as well, so its size is added to the limit.

## Theme

The first of these that is given chooses the [theme](theme.md):

1. `--theme FILE-OR-NAME`; `--light` and `--dark` are short for `--theme
   light` and `--theme dark`, the [paper themes](theme.md#paper-themes)
2. `KIRI_THEME`, when it is not empty
3. `theme` in the configuration file
4. `theme.toml` in the configuration directory
   (`$XDG_CONFIG_HOME/kiri/theme.toml` or `~/.config/kiri/theme.toml`),
   when it exists
5. the built-in theme

`--theme`, `KIRI_THEME` and `theme` take a path or a name. A value with no
path separator and no `.toml` ending is a name: `mine` is `mine.toml` in
the themes directory (`$XDG_CONFIG_HOME/kiri/themes/` or
`~/.config/kiri/themes/`), and `light` and `dark` are the built-in paper
themes unless a `light.toml` or `dark.toml` is in that directory. Anything else is a path, as
`~/themes/mine.toml` or `./mine`. An unknown name is an error that lists
the names kiri knows, and shows how to write a file:

```sh
kiri --theme mine doc.md        # ~/.config/kiri/themes/mine.toml
KIRI_THEME=dark kiri doc.md     # the dark paper theme
kiri --theme mien doc.md
# kiri: theme `mien` is not one of the themes: dark, light, mine
# (for a file in this directory, write ./mien)
```

A name in the configuration file is not relative to the file; a path is,
as before: `theme = "dark"` against `theme = "themes/mine.toml"`.

A file named by `--theme`, `KIRI_THEME` or the configuration file must
exist. `--light`, `--dark` and `--theme` cannot be given together. The
paper themes choose the code colours for a light or a dark background
instead of the terminal's background.

## Images

Images are shown by default (`auto`). The first of these that is given decides
instead:

1. `--images` turns them on, `-I` or `--no-images` off; the two cannot be
   given together
2. `KIRI_NO_IMAGES`, a switch like `KIRI_MOUSE`, but for the thing turned
   off: `1` (or `on`) turns images off, and `0` (or `off`) turns them on
   whatever the configuration file sets; an empty value counts as unset, and
   any other value, such as `yes`, is left out with a warning:
   `KIRI_NO_IMAGES=yes kiri doc.md` shows ``KIRI_NO_IMAGES: `yes` is not auto,
   on, off, 1 or 0; left out``
3. `images` in the configuration file: `"auto"`, `true` or `false`

`auto` is the same as `true` (images on) except in one place: behind tmux
with a sixel terminal, where kiri draws pictures only in the pager, when
there is no terminal to read keys from (no controlling terminal, or a
background job such as `kiri doc.md &`), the document is printed with the
pictures in block characters, not as blank cells, with `-p` too, which warns
that there is no terminal to read keys from. `--images` and `images = true`
keep the pictures, blank cells included. Other terminals are not affected.

With images off, kiri reads no image files and shows every image as its
alt text, without warnings about images that would not have loaded, and
[diagrams](diagrams.md) in code blocks stay code. These settings are about
images inside documents: an image or Mermaid file given on the command
line, `kiri photo.jpg` or `kiri plan.mmd`, is shown whatever they are set to.
A PDF is the exception: with images off it is not shown.

## Paging

The first of these that is given decides when a document is shown in the
pager:

1. `--paging always|auto|never`, `-p` for `always` or `-P` for `never`;
   only one of them can be given
2. `KIRI_PAGING`: `always`, `auto` or `never`, `1` for `always` and `0` for
   `never`; an empty value counts as unset, and any other value is left
   out with a warning
3. `paging` in the configuration file
4. `auto`

`auto` follows one rule for everything kiri shows: when what the run would
print is longer than the window, the pager opens, and a shorter output is
printed. It does not matter what the files are: Markdown, code or text,
CSV, images, diagrams, or any mix of them, whose rows count together, each
file with its header. So `kiri *.png` opens the pager when the images
together take more than a screen, and prints them when they fit; one image
on its own is scaled to fit the window, so it is printed. A lone document that
is [followed](#follow) is paged however short.

A raster image file whose picture cannot be read counts as a picture of
the size its header gives, so the pager may open for a list of broken
images, although the error messages that stand in for them would fit the
window. A broken SVG has no header size, and is shown as an error.

Behind tmux, where sixel is drawn (see [tmux](tmux.md)), `auto` pages
every document but standard input, however short, as printed rows have
nowhere to put the pictures: `-P` and `--paging never` still print, with
the pictures in block characters and without reading mode. With `--no-images` there is
no picture to place, and `auto` pages as it does elsewhere.

Two things are paged only with `always`: a document from standard input,
often another command's output, and the `--doctor` report. `never` pages
nothing. Whatever the setting, kiri prints the document when its output is
not a terminal or `--mode plain` asks for text without escape sequences.

## Follow

The first of these that is given decides whether the pager follows a lone
file: `on` reads it again whenever it changes, with the view kept at the
same block, as `r` reads it again; `auto` also moves the view to a change;
`off` does not follow it:

1. `--follow on|off|auto`, `-f` for `on`, `--fa` for `auto` or `-F` for
   `off`; only one of them can be given
2. `KIRI_FOLLOW`: `on`, `off` or `auto`, `1` for `on` and `0` for `off`;
   an empty value counts as unset, and any other value is left out with a
   warning
3. `follow` in the configuration file
4. `off`

Following pages a lone file as `-p` does, also when it is shorter than
the window, unless paging is `never`: `kiri -f -P notes.md` prints it.
A reload of a followed file keeps the widths that `r` or `:w` fitted the
columns of a long table to, so the view stays calm: a wider cell that comes
wraps in its column.
With `auto`, a reload that changed the document moves the view to a
change, which [Follow jump](#follow-jump) chooses. A change is a run of
blocks that changed or were added, one after another; blocks removed with
neither beside them are a change where they were. The view stays when it
shows the start of the change, or is inside it already, as in a long
change you scrolled into. Otherwise the start goes near the top, below
three rows of what comes before it (fewer in a window of fewer than
twelve rows), or the last page shows it. A change in a list, a quote or
an alert moves the view to the start of that list, quote or alert. `r`
moves to a change too while following is `auto`. A PDF is the exception:
with `auto` it keeps your place, as with `on`, also when `r` is pressed.

`F` in the pager goes from `off` to `on` to `auto` and back to `off`, and
the status line shows `F follow` after the position while following is on and
`F auto` while it is auto. Following notices a change by the file's
modification time and length, so on a filesystem that keeps the time only to
the second, an edit within the same second that keeps the length waits for the
next change. The pictures the document shows from files on your disk are
watched the same way: when one changes or is removed, the document is read
again and the picture shown anew. Pictures from the web and diagrams are not
watched. A document from standard input, or several files, cannot be followed
yet: with `-f`, `--fa`, `--follow on` or `--follow auto` the pager shows
`nothing to follow`, and with `KIRI_FOLLOW` or `follow` in the configuration
file it shows nothing.

## Follow jump

When a reload changed the document in more than one place, auto-follow
moves the view to one of the changes, which the first of these that is
given chooses:

1. `--follow-jump first|last|most`
2. `KIRI_FOLLOW_JUMP`: `first`, `last` or `most`; an empty value counts
   as unset, and any other value is left out with a warning
3. `follow_jump` in the configuration file
4. `first`

`first` is the change nearest the start of the document, `last` the one
nearest its end, and `most` the one that takes the most rows on the
screen, so a new image counts by its height; of two that take as many,
the first.

After the jump, the lines of the change the view went to get a lighter
background, so that the reader sees why the view moved: the page colour
mixed 15 % toward the text colour, across the width of the text. It stays
for 1 second and then fades out over 2 seconds. This happens whether or
not the view had to move, for `r` as well, and only while following is
`auto`; a removal has no lines to show, so it gets no highlight. A line
that has a background of its own, such as a code block's, gets the same
mix over it. Scrolling does not move the highlight away from its lines,
nor does an image that comes after the reload, and a new reload replaces
it. On a terminal where the page colours are
not known as RGB, or without 24-bit colour, there is no highlight.

In reading mode the text is a picture, and the highlight shows behind it in
kitty and Ghostty, unless the page has a background of its own, as with
`--light` and `--dark` or after `B`. There, and in other terminals, only the
margins beside the page get it.

## Initial load

When the pager surely opens, the first of these that is given decides
whether it waits for the document's images and diagrams before it shows
the document, or shows the text at once and each image as it comes. With
`wait` it waits for the sizes of the pictures, for the diagrams and the
headings, and for the pictures in the middle of a line of text. It reads
only the size of a picture from a file or a `data:` URL, so that its box
has its rows: the picture comes once the pager is open and the view is
near it (see [Image budget](#image-budget)), a moment after the first
screen is shown.

1. `--initial-load wait|background`
2. `KIRI_INITIAL_LOAD`: `wait` or `background`; an empty value counts as
   unset, and any other value is left out with a warning
3. `initial_load` in the configuration file
4. `wait`

With `background`, each image and diagram shows as it does without its
image until it comes, a diagram as its code and an image as its alt
text, with a thin moving band below it, and the status line shows `[rendering:
1/3]` in place of the name meanwhile, as after a [reload](#follow); it counts
the pictures being read, not the sizes being measured, so it shows nothing
while only sizes are read. The view keeps its top line as the images come, so
the text below an image moves down when it arrives; that is why `wait` is the
default. The warnings about images and diagrams that failed, which `wait`
writes on standard error before the pager opens, come once the pager has
closed, for what still fails then.

This holds where the pager surely opens: when paging is `always`, as with
`-p`, or when it follows a lone document, as with `-f`, and with paging on
`auto` when the document is longer than the window with each image and
diagram that has not loaded counted at three rows. A shorter document
waits for its images, and is then paged or printed depending on their real
height. So, with `wait`, a document that shows the hint below can still be
printed once its images turn out smaller than three rows each. A printed
document always waits: in a window of 40 rows, `kiri --initial-load background
notes.md` shows a document of 50 rows of text at once, and waits for one of 30
rows of text and two diagrams. With several files, the images of the documents
among them load in the background too, and an image or diagram file waits for
its image, among others or on its own.

With `wait`, in those same places Space or Enter cuts the wait short:
while standard error shows `kiri: loading images 1/3… (space: open now)`,
either key opens the pager at once, with the images that have come, and the
rest load in the background as with `background`. Other keys do nothing
meanwhile and are not kept for the pager, and Ctrl-C ends kiri as it does
whenever it waits. Where the pager may not open, such as in print mode or with
paging on `auto` for a document that fits, there is no hint and the keys do
nothing, and so it is when standard error is not a terminal, as in `kiri -p
notes.md 2>log`, where the line cannot show.

## Passthrough

Inside tmux, images reach the terminal only when kiri wraps them in
tmux's passthrough. The first of these that is given decides whether it
does:

1. `--passthrough detect|none|tmux`
2. `KIRI_PASSTHROUGH`: `detect`, `none` or `tmux`; an empty value counts
   as unset, and any other value is left out with a warning
3. `passthrough` in the configuration file
4. `detect`

With `detect`, kiri wraps the images when it runs inside tmux, that is
when `TMUX` is set and not empty, and turns on the pane's
`allow-passthrough` when it is `off`, as `kitten icat` does; a pane
with `on` or `all` is left as it is. With `tmux`, kiri wraps them
always and runs no tmux command, and with `none` it never wraps them.
Everything else that is particular to tmux (the pictures behind it, the
hooks that notify kiri when the pane moved, zoom, what Ctrl+L still fixes and
what was measured) is on [its own page](tmux.md).

## Mouse

The pager takes the mouse, so that the wheel scrolls it three lines a
notch, inside tmux too. The first of these that is given decides
instead:

1. `--mouse` turns it on, `--no-mouse` off; the two cannot be given
   together
2. `KIRI_MOUSE`: `on` or `off`, `1` or `0`; an empty value counts as
   unset, and any other value is left out with a warning
3. `mouse` in the configuration file, `true` or `false`
4. on

While the pager has the mouse, a click on a link follows it at once, as
a browser does and as Enter does on a selected link: a link to a place in
the document jumps there (Backspace comes back), a link to a Markdown file
opens it, and any other address is copied. A click on a picture that is in
a link follows the link. A click on a picture that plays starts it, a click
on a code block copies it, and a click on other text with no link does
nothing. Kitty selects text when you
hold Shift as you drag, and a click with Shift is kitty's, not the
pager's. With more than one view open, the status line shows the path of their
file names, without directories (`start.md › other.md`), and a click on a name
before the last goes back to that view. The path takes at most half of the
status line, whatever link or picture is selected, so it does not change as
Tab moves between them. When it does not fit in that, the start of the path is
cut to `…`, and a click on it goes back to the nearest view it stands for. The
mouse's back button goes back, as Backspace and Alt+Left do, and its forward
button goes forward, as Alt+Right does: to the file that going back left, at
the place it was left. A new link that opens a view forgets what was to go
forward to. Alt+Left and Alt+Right need a terminal that sends Alt with the
arrow as a modified key (`CSI 1;3D`), as kitty, Ghostty, xterm and tmux do;
one that sends Alt as an Escape prefix does not get them. With the help open,
the wheel scrolls it, also outside its frame, and the document under it stays
where it is. When the help has more rows than show, a bar by its right edge
shows where you are: a click on the track above or below the bar moves a page
that way, and you can drag the bar. A click elsewhere in the frame does
nothing, and a click outside it closes the help and does nothing else, so a
link under the click is not followed. For the drag the pager asks the terminal
for the motion of the mouse while a button is held, and not otherwise. With
the mouse off, kitty turns the wheel into arrow keys in the pager, and inside
tmux with `mouse on` the wheel does not scroll the pager: tmux 3.6 drops it,
and older tmux may go into its copy mode. A printed document leaves the mouse
alone either way.

## Copying

In the pager, `c` copies what is selected: the code of a code block, or the
address of a link as it is written. Enter copies a selected code block too, and
a click anywhere in a block's box copies the block and selects it. A click's
selection lasts as long as the `copied` message does: it goes when the message
fades or with the next key or turn of the wheel, unless that key is Tab or
Shift+Tab, or Enter or `c` while the block is on the screen: these act on the
block and leave it selected until Esc. With nothing selected on the screen, `c`
takes the first code block on the screen. A file shown as code, such as `kiri
main.rs`, is not selected and a click does not copy it, but `c` does. A selected
animation and a link to a page of a PDF have no text to copy.

With the mouse on, the top row of a box ends in a copy icon: `⧉` as text, and
GitHub's icon in reading mode. In a narrow block the language's name goes
first, then the icon. It is a check mark for as long as the status line shows
`copied`. There is no icon with `--no-mouse`, with the margins left out (see
[Margins](#margins)), on a file shown as code or on front matter, nor in
print.

The code is copied as it is in the document, without the wrapping, the frame,
the name or the warning lines, and without the last line break, so that a
one-line command waits for Enter where you paste it. Hidden characters and
direction controls are copied too, and a `\r\n` or a lone `\r` becomes a line
break. A text over 512 KiB is not copied, and the status line shows
`too long to copy (over 512 KiB)`.

kiri puts the text on the clipboard with the terminal's OSC 52 sequence, so it
works over SSH too. A terminal gives no answer to it, so kiri shows `copied`
also where the terminal ignores it. kitty, Ghostty and foot take it by
default; xterm does not. zellij copies the text itself.

Inside tmux, kiri wraps the sequence in tmux's passthrough as it does the images
(see [Passthrough](#passthrough)). The terminal then gets it however tmux's
`set-clipboard` option is set, if the pane's `allow-passthrough` is `on` or `all`;
if it is `off`, tmux drops it, so the pager turns it on, in `--mode ansi` too.
kiri does not wrap the sequence with `--passthrough none`: tmux then gets the
sequence itself, and passes it on only when `set-clipboard` is `on`, not with
`external` or `off`.

## Contents bar

In the pager, a bar at the left lists the headings of the document, with
the one you are reading marked. The first of these that is given decides
whether the bar shows when the pager opens:

1. `--toc auto|on|off`
2. `KIRI_TOC`: `auto`, `on` or `off`; an empty value counts as unset, and
   any other value is left out with a warning
3. `toc` in the configuration file
4. `auto`

With `auto`, the bar shows when the document keeps 80 columns beside it,
which a window of 110 columns or more does. With `on`, it shows when the
document keeps 40 columns, so a narrower window shows it too. With `off`,
it stays hidden, however wide the window, until `T` or `t` shows it:

```sh
kiri --toc off README.md
```

`T` shows and hides the bar for the rest of the run, whatever the setting is
at the start. While the focus is in the bar (`t`), the status line shows it,
with a "contents" badge and the keys of the bar, as many as fit. The setting
is only about the pager. When the document is printed rather than shown in the
pager, no contents are printed, whatever `toc` is set to.

The bar's list stays where it is while you read, and moves only as far as it
must to keep the heading you are reading in view: down a row when you scroll
past its last row, not at all when you click a heading that shows. When the
list is longer than the bar, a scroll bar at its right edge shows where you
are in it.

For a PDF the bar lists its bookmarks, and marks the last one at or before the
page the status line shows, or the one you jumped to until you move. The
bookmarks that the PDF keeps closed start folded. A PDF without bookmarks that
is the only file has no bar. A long list comes a part at a time while the bar
shows, with `…` after the last row of a PDF's bookmarks until they are all
there. If the bookmarks take long to read,
`auto` leaves the bar closed, and `T` or `t` opens it when some of them are
read; `T` again takes that back.

The mouse works on the bar when the pager has it (see `mouse` above). The
wheel over the bar scrolls its list without moving the selection or the
document, and so do a click on the scroll bar's track, which pages, and a drag
of its thumb. The heading you are reading comes back into view, by the
smallest move, as soon as the document moves or you jump or click. A click on
a heading goes there, as Enter does, and a click on the triangle at its left
folds or opens it. Dragging the line at the
bar's right edge changes its width, for the rest of the run: at least 16
columns, at most half the window, and never so wide that the document keeps
fewer than 40. In the bar `PgUp` and `PgDn` move the selection a page, as
many headings as the bar has rows, and `Home` and `End` go to the first and
the last. A document opened from a link has a bar of its own, which `t`
reaches too.

With the focus in the bar (`t`), moving the selection can move the document
too, if the configuration file sets `toc_preview = true`; it is off unless
set, and there is no flag or variable for it. The document then shows the
heading selected, and Esc, `0` or `T` puts it back where it was when the focus
came to the bar, also when the window gets too narrow for the bar. A click in
the text or a search keeps the place the preview reached, as the reader chose
it. Folding a heading with `h` and opening it with `l` does not scroll the
document, but `h` on a heading with nothing under it selects its parent, which
is a move of the selection, so it does. Enter keeps the place the document
has, and Backspace goes back to where it was before the visit:

```toml
toc_preview = true
```

## Reading

Reading mode is experimental. It draws headings, paragraphs, lists and
quotes as images, in the system's fonts, so the text looks as a browser
shows it, and it is on unless you turn it off. It needs a terminal that
draws images, such as kitty; elsewhere the document is shown as text, and no
message is shown about it, since you did not ask for reading mode. With
`--reading`, `KIRI_READING=1` or `reading = true` in the configuration file
you did ask, and kiri then warns that it is showing the text. The text cannot
be selected or copied, as it is drawn as images. For that reason `kiri
--doctor` and the `--list-` options, such as `kiri --list-emojis`, show as text
unless you asked for reading mode by name; `M` in the pager turns it on for them. The same goes for a CSV
or TSV file, or any file shown with `--format text`, when it is the only kind
of file you give: `kiri data.csv` shows the table as text. Next to a Markdown
file they share its reading mode, as it is one choice for the whole run.

The first of these that is given decides whether it is on:

1. `--reading` turns it on, `--no-reading` turns it off; they cannot be
   given together
2. `KIRI_READING`, `1` or `on` to turn it on, `0` or `off` to turn it off
3. `reading` in the configuration file, `true` or `false`
4. on

A configuration file with `reading = false` shows every document as text,
and `--reading` turns reading mode on again for one run:

```sh
kiri --reading notes.md   # reading mode, whatever the file sets
```

## Animations

An animated GIF, WebP or APNG shows its first frame in the pager, with a
play button in the middle (a picture under 48 pixels on a side has none), in
a document (`![](demo.gif)`) and on its own (`kiri demo.gif`), and plays when
you start it: a click on it, or `p` or Enter on the one Tab has selected.
Between the start and the first frame of the play the frames are built, which
takes a moment for a large picture; the picture shows a turning half circle
in a dark disc then, turning eight steps a second, for half a second at least
(the frames are built in a few milliseconds, which is too quick to see), and
plays when the frames are ready. Where kiri draws the frames itself (Ghostty,
zellij, and a sixel terminal such as foot) it plays as soon as the first frame is
built, and a frame that is not built when it is due shows the one before it
until it comes. xterm keeps only some of its sixel pictures when its window
is drawn again, so after the window was covered and uncovered the pictures
of the page are gone, with or without an animation; the animation itself
plays.
One animation plays at a time, so starting one stops the one that plays or
waits, and a stopped animation is back on its first frame. A picture in a link
follows the link on a click and on Enter, and `p` starts it.

An animation plays as many times as its file specifies, but at most
`animation_plays` times, 3 unless the configuration file sets another limit; 0
is without limit. So a GIF that loops without end plays 3 times and then rests
on its last frame, and one that plays twice plays twice. An animation that has
played its plays stays on its last frame, with a replay icon in its bottom
right corner, until you read the file again with `r`; a click anywhere on it
plays it again.

The status line shows the animation that plays, or played last, in a pill at
its right edge: a mark (▶ playing, ■ stopped or ended), the picture's alt text
(or its file's name), a bar of one play and the time, `3.2 / 8.0 s` for an
animation under a minute and `1:03 / 2:10` from a minute on. It appears with
the first start, stays when its picture is off the screen, and is drawn four
times a second while the animation plays, its time moving in quarter-second
steps. The animation, link or code block Tab selected is shown after the
file's name, an animation in the yellow of its frame and a link or a code block
in blue, whole when the line has room and cut with `…` when it has not; it stays
there while its frame is shown, also for the animation in the pill. While the pill is on the line the
key hints (`? help`, `q quit`) are not shown; they return when the pill goes.
When the window narrows, the file's name goes first, then the pill's time,
then half its bar, then the words and the position, the selected animation or
link, and last the pill. The search stays, with the position it goes with, and
a selected link or animation stays longer than the pill's time; with a search,
a long selected piece is cut to the room that is left beside the search and
the pill.

Tab selects the first animation, link or code block on the screen, and goes on
to the next in the whole document, round at the end; Shift+Tab goes back. A code
block is one that is fenced, indented or written as `<pre>`, or a diagram or
formula block shown as its source; a file shown as code, front matter and a
block of blank lines are not selected. A selected block has its highlight alone,
with nothing about it on the status line, and `c` or Enter copies it (see
[Copying](#copying)). The view
scrolls to show the selected piece whole, a code block with its top row, and a
block that scrolls sideways is not scrolled. A piece cut at an edge of the window
moves as little as it takes: a picture that is partly below the window comes up
until its bottom edge is at the bottom, and one partly above goes down until
its top edge is at the top. A piece that is wholly out of the window is shown
in the middle of it, as near as the ends of the document allow. A picture
taller than the window has its top at the top of it, unless the window's top
is already inside the picture: then the view stays. A piece that is wholly in
the window does not move it, and a click on a picture does not scroll.

The status line shows a selected animation in the yellow of its frame and a
selected link in the blue of its own. Esc lets the selection go, and a second
Esc takes the pill off the status line. A click on the status line scrolls to
the pill's picture and selects it (any click on the line does, whatever its
column, except one on a name of the path of views or on its `…`). `p` with
nothing selected starts the first animation on the screen, or when there is
none, scrolls to the pill's picture and starts it.

Scrolling, resizing, searching and opening the help or the prompt stop the
animation that plays. Printing shows the first frame, since kiri is gone
when an animation plays.

## Wide

In reading mode, a code block or table wider than the area it is drawn in
either wraps to fit it, or keeps its lines and words whole and scrolls
sideways in the pager. The first of these that is given decides:

1. `--wide wrap|scroll`
2. `KIRI_WIDE` with the same values
3. `wide` in the configuration file
4. `wrap`

Printing always wraps, since a printed page cannot scroll. In the pager,
`W` switches between the two. A configuration file with both of these
shows a wide code block as a band that scrolls sideways:

```toml
reading = true
wide = "scroll"
```

## Zoom

In reading mode, `zoom` sets how large the text and the pictures are, as a
browser's zoom does: one factor for both, so a page keeps its proportions.
The factor is a number from 0.5 to 2, such as `1.25`, and it is rounded to
a whole percent. The first of these that is given decides:

1. `--zoom FACTOR`
2. `KIRI_ZOOM` with the same values
3. `zoom` in the configuration file, a number such as `1.25` or `2`
4. `1`

The column of text is 42 times the text's size wide, so it widens with the
zoom until the window is full, and then wide content scrolls or wraps as
[Wide](#wide) describes. Printing zooms too. The text layout does not zoom: it
follows the terminal's font, which is changed in the terminal.

A PDF is zoomed too, in reading mode and without it, in the pager and when
printing. At `1` a page is its natural size at 96 dpi in CSS pixels, so an A4
page is 794 of them wide and its text the size of reading mode's. A page is
never wider than the window: in a narrower window it is as wide as the window,
and a page narrower than the window stands in its middle.

In the pager, `z` makes the text and the pictures one step larger and `Z`
one step smaller: 50, 67, 80, 90, 100, 110, 125, 150, 175 and 200 %. A zoom
between two steps moves to the next step in the direction pressed. The
change lasts until kiri exits and is not saved; to keep a zoom, set
`zoom`. The key works in text mode too, and the zoom is there when `M`
turns reading mode on. On a PDF the status line shows how large the page at
the top of the view is shown, with a star when the window holds it below the
zoom, as `zoom: 80 %*`. `z` goes no further once the page is held, and `Z`
goes to the first step that makes it smaller.

In reading mode and on a PDF Ctrl with the mouse wheel zooms the same way: a
notch up is `z`, a notch down is `Z`. In the text layout Ctrl with the wheel
only scrolls a Markdown document, as the wheel does, and the zoom stays as it
is. Whether the terminal passes Ctrl with the wheel on to kiri is the terminal's
choice.

On a PDF shown alone `v` zooms once so that one page fills the window and puts
it at the top, and the status line shows the zoom it came to, which may be under
50 % or over 200 %. `z` and `Z` go on from there, and `V` goes back to 100 %,
wherever `z` works.

On a PDF shown alone Space and `b` stop at the tops of the pages, taking a
window at a time through a page taller than the window, and `PgDn` and `PgUp`
move a window. The top of a last page that fits in the window is as far as the
view goes: `G` and `End` put it at the top of the window.

Blocks that reading mode lays out as cells do not zoom: an image file shown
alone, an error and the header of a file. They stay as the text layout draws
them, in the column of the zoomed text.

```toml
reading = true
zoom = 1.25
```

## Snap to rows

Experimental. In reading mode, `snap_to_rows = true` starts the headings
of levels 1 to 4 on whole terminal rows, so that a jump to a heading shows
it from the top row of the screen, with nothing of the paragraph above.
The gap above a heading then grows or shrinks by less than a row, and it
is never smaller than the gap between two paragraphs. Printing leaves the
headings where they are, since nothing jumps to them there. It is off
unless set, and it may become a lasting setting later.

`KIRI_SNAP_TO_ROWS`, `1` or `on` and `0` or `off`, overrides the
configuration file, and `:s` in the pager turns it on or off for the run.

## Sticky header

With several files, `sticky_header = true` keeps the current file's name on
the top row of the pager once its header has scrolled past, in text and in
reading mode. The row looks as the header's name row does, with a long path
cut from the left by `…`, and the next file's header replaces it one row
before the header reaches the top, so that the blank line between the files
shows as it is. A heading, a line gone to by its number, a search match or a
Tab stop that a jump shows near the top lands on the row below it, and a click
on the row does nothing. `:n` and `:p` still go to the header's top row. One
file, a lone document and printing have no such row. It is off unless set, and
then the pager acts as it did without the setting.

`KIRI_STICKY_HEADER`, `1` or `on` and `0` or `off`, overrides the
configuration file. There is no flag and no key for it in the pager.

## Search case

A search in the pager ignores case when its term has no upper-case letter,
and matches case exactly when it has one: `kiri` finds `Kiri` too, but
`Kiri` finds only `Kiri`. `search_case = "literal"` in the configuration
file makes every search match case exactly. Only the configuration file
sets this; there is no flag or environment variable for it.

## Background offset

`B` in the pager paints the page in the terminal's background colour when
the theme has none. kitty shows its own background, which may be
translucent or an image, through a cell painted in exactly that colour,
so kiri paints it one shade off, such as `#010101` for black, which looks
the same. `background_offset = false` in the configuration file paints
the exact colour. Only the configuration file sets this.

## Front matter

The first of these that is given decides the front matter render style,
for the metadata block at the very start of a Markdown file:

1. `--front-matter table|code|hide|off`
2. `KIRI_FRONT_MATTER` with the same values; an empty value counts as
   unset, and any other value is left out with a warning
3. `front_matter` in the configuration file
4. `table`

`table` shows its keys and values as a table, `code` as a code block in
its language, `hide` not at all, and `off` treats the block as Markdown.
A block with nothing in it, such as `---` and then `---`, shows nothing in
`table` and `code`.
YAML, TOML or JSON that does not parse shows as a code block in the
table style, with a warning naming the line of the file, such as
`kiri: front matter, line 4: …`. CSV and TSV files have no front matter.

In the pager, a reload whose document has such a warning shows `reloaded` as
any reload does, and the warning twice, as below. A document that has the
warning when it is first opened gets the same, after kiri has printed the
warning on standard error as it always does.

- The status line gets `⚠ 1` before the position, the number being how many
  warnings the document shown has. The mark stays until a reload brings a
  document without warnings, and its number flashes when it changes, as the
  match number does when a search goes around an end. In a narrow window
  the mark is left out right after the word that shows that kiri follows the
  file.
- The row just above the status line gets a line of text at the right edge,
  over whatever the document has there, in the theme's `error` colour on the
  page colour: `⚠ [:3] front matter: …`, where `[:3]` is the line of the file
  the parser stopped at, left out when it does not report it. With more than
  one warning the first is shown, followed by `and 2 more warnings…` in
  italics and a dimmer colour. A line too long for the window is cut with `…`.
  It stays for 5 seconds and then fades out over 0.75 seconds into the page
  colour, or goes at once when the colours are not known as RGB. A key does
  not remove it; a new reload replaces it, or removes it when the new document
  has no warnings. A window with no row for it above the status line does not
  show it.

## Headings

The first of these that is given decides how the headings of the document
show, those not inside a quote, a list or an alert, which are always one
row:

1. `--headings auto|sized|images|plain`
2. `KIRI_HEADINGS` with the same values, as for `KIRI_FRONT_MATTER`
3. `headings` in the configuration file
4. `auto`

`auto` draws headings large with kitty's text sizing, or, in a terminal
without it that draws images, such as kitty inside tmux, as images of their
text at the same sizes. `sized` draws them large only with text sizing.
`images` draws them as images wherever images are drawn, even with text
sizing, and otherwise as `auto` does. `plain` keeps every heading in one
row, bold and in its colour. Where a heading is not drawn large, it is one
row as with `plain`; `--no-images` also turns heading images off.

A heading too long for the window wraps at its spaces into several lines,
drawn as an image or with text sizing alike. Only a single word wider than
the window, with any text right against it such as a comma after inline
code, makes a heading image smaller, to fit on one line.

In a heading drawn as an image, inline code and keys (`<kbd>`) look as
they do in a sized heading: in a monospace font, in the colour of inline
code, on its background, and emphasis is in italics. Links, strikethrough,
`<mark>` and other inline styles are drawn as the heading's own text, and a
link in a heading image cannot be clicked. The image's font is the
system's sans-serif one, not the terminal's, and a colour of the
terminal's palette that the terminal does not report is drawn as xterm's
default for it. The theme's `inline_code_wrap` does not apply there: a heading
image wraps at every space, also inside inline code, and text right against
inline code or emphasis, such as a comma after it, stays on its line.

## Table rows

The first of these that is given decides the table row style of tables
drawn with borders:

1. `--table-rows zebra|lines|indent|underline|off`
2. `KIRI_TABLE_ROWS` with the same values, as for `KIRI_FRONT_MATTER`
3. `table_rows` in the configuration file
4. `zebra`

`zebra` shades every second row with the page colour mixed a little
towards the text colour. It needs 24-bit colour and the terminal's own
colours, which kitty and most modern terminals report, or a page colour from
the theme, and draws nothing where it cannot have them. `lines` draws a rule
between the rows. `indent` starts the lines after the first of a wrapped value
two cells in. `underline` underlines each row's last line, dashed, in the
table border colour; it needs underline styles, as kitty has them, and draws
nothing elsewhere. `off` marks nothing. A table too narrow for its columns is
stacked as `Header: value` lines and keeps that layout whatever this is set
to. In plain output only `lines` and `indent` mark the rows.

## Diagrams

Which diagrams kiri draws, and with what, is in [Diagrams](diagrams.md),
and how it draws formulas in [Formulas](formulas.md).

Two more settings of the `[diagrams]` table can also be given as a flag
and a variable, the flag first:

| Key | Flag | Variable | Example |
|---|---|---|---|
| `timeout` | `--diagram-timeout SECS` | `KIRI_DIAGRAM_TIMEOUT` | `KIRI_DIAGRAM_TIMEOUT=60 kiri doc.md` |
| `background_panel` | `--diagram-panel on\|off` | `KIRI_DIAGRAM_BACKGROUND_PANEL` | `kiri --diagram-panel off doc.md` |

The flags take the names, `on` or `off` for the panel; the variables
also take `1` and `0`. An empty variable counts as unset, and any other
value is left out with a warning. `diagrams.mermaid.command` and
`auto_detect` are tables per language and stay in the file.

## Render errors

The first of these that is given decides where kiri shows why a diagram could
not be drawn:

1. `--render-errors inline|stderr|both`
2. `KIRI_RENDER_ERRORS` with the same values, as for `KIRI_FRONT_MATTER`
3. `render_errors` in the configuration file
4. `both`

`inline` shows it only in the document, below the diagram's code, in the
theme's `error` colour, or without colour where there are none; `stderr` only
in a warning on standard error; `both` in both. Warnings about images that do
not load go to standard error whatever this is set to. What failed while the
pager showed the document, loading in the background after a reload or with
the [initial load](#initial-load) in the background, is reported on standard
error once the pager has closed: the images and diagrams that still fail in
the document as it is then, each once.

## Hidden characters

Some characters take no room on the screen, or change the direction the text
after them runs in, such as a zero-width space or a tag character. The first of
these that is given decides what kiri does with them:

1. `--hidden-characters mark|keep`
2. `KIRI_HIDDEN_CHARACTERS` with the same values, as for `KIRI_FRONT_MATTER`
3. `hidden_characters` in the configuration file
4. `mark`

`mark` marks direction controls, tag characters and stray variation selectors.
With `bidi = "on"`, the default, a direction control is written as it is, so
the text is reordered, and the reordered stretch is highlighted: on a background with a
little of the warning colour, or, where that cannot be drawn, as with
`NO_COLOR` or without a warning colour, in reverse video with a curly
underline. In text mode a terminal without curly underlines gets a straight one,
which looks like the line of a link or of `<ins>`. Tag characters and stray
selectors, and with `bidi = "off"` direction controls too, show as a
highlighted `▯` in their place, one for a run of them. A variation selector
(U+FE00 to U+FE0F) is stray when it follows another selector, at the start of a
line, or after a character below U+1000, such as a letter of the Latin, Greek
or Cyrillic script, a space or a punctuation mark, but not after `0` to `9`,
`#`, `*`, `©` and `®`. An ideographic selector (U+E0100 to U+E01EF) is stray
when it does not follow a CJK ideograph. What a selector follows is looked for
past these characters: the direction controls, the tag characters, U+00AD,
U+061C, U+115F, U+1160, U+200B to U+200F, U+2060 to U+2064, U+3164, U+FEFF and
U+FFA0. A selector right after a picture, a formula or the number of a footnote
is stray. The tags of a flag emoji are not marked. A blank of no width, such as
a zero-width space, is marked only in code, inline code too. The joiners and
marks that emoji and writing need are never marked. A code block that holds a
mark gets a line below it, such as `⚠ line 5: 14 hidden characters`. `keep`
writes them as they are, with no highlight and no line (see [Bidi](#bidi) for
`bidi = "off"`). Output without styling (a pipe, `--mode plain`) is written as
it is, whatever this is set to. On a terminal `-P` is styled, so its marks
show.

The name in a file's header is marked like running text. The status line, the
contents bar and messages on standard error are kiri's own, so they show a
direction control or a tag character as `�` whatever this is set to, such as a
file named `a<U+202E>b.md`.

## Bidi

Direction controls, such as U+202E, reorder the text after them, up to the end of
the paragraph or line or the control that ends them. `on`, the default, lets them
reorder it and highlights the reordered part; with `hidden_characters = "keep"` the
text is reordered with no highlight. `off` does not reorder the text: the control
is then shown as `hidden_characters` says, a `▯` with `mark` and nothing with
`keep`. Hebrew and Arabic run from right to left either way, as their letters do.

```toml
hidden_characters = "keep"
bidi = "off"
```

## HTML in Markdown

Markdown may hold HTML, and kiri reads the tags it knows: `<div>` and `<p>` that
centre, `<center>`, `<details>` and `<summary>`, `<h1>` to `<h6>`, `<ul>` and
`<ol>` with their `<li>`, drawn as lists, `<table>` with its rows and cells,
drawn as a table, `<pre>`, `<img>`, `<picture>`, `<a>`, `<br>` and the tags of
text such as `<b>`, `<kbd>`, `<ins>` and `<strike>`. A `<span>` draws nothing of
its own, so what is in it is read as if its tags were not there. A table with a
`colspan` or `rowspan`, or with a table, a code block, a quote, a rule, a
`<details>`, or a block tag that has no effect in a cell while `html_tags` is
`dim`, stays as source for now. An inline tag with no effect is shown dim in its
cell, or left out under `hide`. Which of the tags kiri reads is the key `html`
in the `[markdown]` table of the configuration file, with no flag and no
environment variable:

- `github`, the default, reads what GitHub shows of HTML. `<u>` and
  `<center>` are not among them.
- `all` reads `<u>` (underlined), `<center>` (centred) and the `<input>` task
  box that starts a list item, as well.

A tag that has no effect is one outside the level (`<center>` at `github`),
one that kiri does not know (`<video>`), and one that is broken: never
closed, or an end tag that ends nothing. It is shown dim, in the muted
colour, and what it holds is read as it would be without it:
`<center>Text</center>` at `github` is the text, with its two tags dim, each
on a line of its own. The key `html_tags` chooses what becomes of them:

- `dim`, the default, shows them where they are.
- `hide` leaves them out: the text is as it would be without the tags, and
  a comment in text goes too. A paragraph, heading, list item, quote or
  alert in which nothing draws anything once the tags are gone goes with
  them: it held only line breaks, or bold or a link with nothing in it (a
  list of such items goes as a whole); a table cell stays, empty. What was
  empty as written stays: a bare `-` is still a bullet.

`hide` never hides source that kiri shows as written: a block that is not
read yet, such as a `<figure>`, a `<hr>`, a comment alone in its block and
a `<script>` block. A value that a key does not take is an error, as for any
other key: `unknown variant`, with the values it takes.

```toml
[markdown]
html = "all"
html_tags = "hide"
```

## PDF links

How the links of a PDF are marked is the key `links` in the `[pdf]` table of
the configuration file, `pdf.links`. It has a flag and a variable too, the
flag first:

| Key | Flag | Variable | Example |
|---|---|---|---|
| `links` | `--pdf-links off\|document\|all` | `KIRI_PDF_LINKS` | `kiri --pdf-links all doc.pdf` |

- `off` draws no frame on a link.
- `document`, the default, draws the frame that the PDF asks for, in its
  colour and width, on the links where the PDF asks for one.
- `all` draws a thin frame on every link: blue for a web address, magenta for
  a page of the document.

A link that the PDF draws from its own appearance stream keeps the look that
the PDF gives it: with `off` and `document` kiri draws no frame of its own over
it, and with `all` kiri's frame is drawn over it too.

In the pager, `A` goes from `off` to `document` to `all` and back, for this
run only, and shows the new value on the status line for a moment. With no PDF
in the run, it shows `no PDF here`. Printed pages have the frames of the
setting too. In the minimal build, which refuses every PDF, the setting does
nothing.

```toml
[pdf]
links = "all"
```

## Editor

`E` in the pager opens the file that the status line names in your editor,
at the line where the block at the top of the view starts: in a Markdown
document, the first line of a paragraph or a code block, for example. A file
shown whole, such as a source file or a CSV table, gets the exact line of the
text at the top. The editor comes from two
environment variables: `VISUAL`, or `EDITOR` when `VISUAL` is not set. A
value that is empty or only spaces counts as not set. When neither is set,
the status line shows `set EDITOR to open an editor`.

```sh
EDITOR=nvim kiri notes.md
EDITOR="code --wait" kiri notes.md
```

The value may have arguments, as `"code --wait"` has. kiri waits until the
editor closes. With one file on the command line, it then reads the file
again and shows it at the same place, also when the editor ended with an
error. With several files, it does not read them again while it runs: the
status line shows `restart kiri to see the changes`, and `F` shows
`nothing to follow`. A graphical editor that opens a window of its own
returns at once, so give it its wait flag, such as `--wait`, or, with one
file, follow it in the pager with `F`, which shows each change as it is
saved. The editor gets the terminal as its input, so kiri's own input may be
`/dev/null` or a pipe.

kiri gives the editor the line in the form that its name takes:

| Editors | The line is given as |
|---|---|
| `vi`, `vim`, `nvim`, `nano`, `emacs`, `emacsclient`, `micro`, `kak`, `joe`, `ne` | `+12 file` |
| `hx`, `zed` | `file:12` |
| `code` | `--goto file:12` |
| Any other | the file alone |

The value is given to the shell as git does it: `sh` runs it with the file
after it, so quotes, variables, redirections, `&&` and `;` work as they do
there. The file is added after the last command of the value. A value that the
shell runs without a command of its own, such as `FOO=1` alone, leaves the
file as the command, and it is run. White space at the end of the value is
left out.

To find the name for the table, kiri takes the first word that sets no
variable, without its quotes and directories: `FOO=1 /usr/bin/vim -n` is
`vim`. A name that is not in the table is given the file alone. So is an
editor started through a script or another program: `~/bin/edit`, whose name
is `edit`, is given only the file. A script named for an editor in the table,
such as `vi`, is given that editor's arguments, so it must take them.

## Environment variables

| Variable | Meaning |
|---|---|
| `KIRI_CONFIG` | The configuration file to read instead of the default |
| `KIRI_THEME` | A theme file; see [Theme](#theme) |
| `KIRI_NO_IMAGES` | `1` turns images off, `0` on; see [Images](#images) |
| `KIRI_PAGING` | When to page; see [Paging](#paging) |
| `KIRI_FOLLOW` | Whether the pager follows a file; see [Follow](#follow) |
| `KIRI_FOLLOW_JUMP` | Which change auto-follow moves the view to; see [Follow jump](#follow-jump) |
| `KIRI_TOC` | Whether the contents bar shows when the pager opens; see [Contents bar](#contents-bar) |
| `KIRI_INITIAL_LOAD` | Whether the pager waits for the images; see [Initial load](#initial-load) |
| `KIRI_PASSTHROUGH` | Whether images pass through tmux; see [Passthrough](#passthrough) |
| `KIRI_MOUSE` | Whether the pager takes the mouse; see [Mouse](#mouse) |
| `KIRI_READING` | Whether reading mode is on; see [Reading](#reading) |
| `KIRI_WIDE` | How wide code and tables show in reading mode: `wrap` or `scroll`; see [Wide](#wide) |
| `KIRI_ZOOM` | How large reading mode shows text and pictures, and a PDF its pages, from 0.5 to 2; see [Zoom](#zoom) |
| `KIRI_SNAP_TO_ROWS` | Whether reading mode starts headings on whole rows; see [Snap to rows](#snap-to-rows) |
| `KIRI_STICKY_HEADER` | Whether, with several files, the file's name stays on the top row of the pager; see [Sticky header](#sticky-header) |
| `KIRI_MODE` | Which terminal features to use; see [Mode](#mode) |
| `KIRI_COLORS` | The number of colours the terminal shows: `16`, `256` or `truecolor`; see [Colours](#colours) |
| `KIRI_WIDTH` | Width in cells; see [Width](#width) |
| `KIRI_MARGINS` | Whether the theme keeps its margins; see [Margins](#margins) |
| `KIRI_MAX_IMAGE_SIZE` | The largest image file to read, in MB; see [Largest image](#largest-image) |
| `KIRI_IMAGE_MEMORY` | The most image memory the pager keeps in the terminal, in MB; see [Image memory](#image-memory) |
| `KIRI_IMAGE_BUDGET` | The most decoded pictures the pager keeps in kiri's memory, in MB; see [Image budget](#image-budget) |
| `KIRI_IMAGE_COMPRESSION` | The zlib level, 0 to 9, for the images kiri sends through kitty's graphics protocol, instead of the default, 2, which is the same on this machine, behind tmux and over ssh; 0 does not compress them. A higher level takes longer and sends fewer bytes. Only the variable sets it, with no flag or key in the file; a value that is not 0 to 9 is ignored |
| `KIRI_DIAGRAM_TIMEOUT` | How long a program may take to draw one diagram; see [Diagrams](#diagrams) |
| `KIRI_DIAGRAM_BACKGROUND_PANEL` | Whether a diagram in the other page's colours lies on a panel; see [Diagrams](#diagrams) |
| `KIRI_PDF_LINKS` | How the links of a PDF are marked: `off`, `document` or `all`; see [PDF links](#pdf-links) |
| `KIRI_FRONT_MATTER` | Front matter render style; see [Front matter](#front-matter) |
| `KIRI_HEADINGS` | How headings show; see [Headings](#headings) |
| `KIRI_TABLE_ROWS` | Table row style; see [Table rows](#table-rows) |
| `KIRI_DIAGRAMS` | Diagrams drawn or shown as code; see [Diagrams](diagrams.md) |
| `KIRI_RENDER_ERRORS` | Where kiri shows why a diagram was not drawn; see [Render errors](#render-errors) |
| `KIRI_HIDDEN_CHARACTERS` | How hidden characters show, `mark` or `keep`; see [Hidden characters](#hidden-characters) |
| `KIRI_BIDI` | Whether direction controls reorder the text, `on` or `off`, `1` or `0`; see [Bidi](#bidi) |
| `NO_COLOR` | No colours, when set and not empty; see [no-color.org](https://no-color.org) |
| `HOME` | Your home directory, `~`, for the default configuration and cache directories, a theme under `~/` and programs found under it; ignored when empty or not an absolute path |
| `XDG_CONFIG_HOME` | Where the configuration directory is; `~/.config` when unset or not an absolute path |
| `XDG_CACHE_HOME` | Where kiri's cache directory is, for the files of [diagram commands](diagrams.md#diagram-commands); `~/.cache` when unset or not an absolute path |
| `VISUAL` | The editor that `E` starts in the pager, with its arguments if it has any; see [Editor](#editor) |
| `EDITOR` | The editor that `E` starts when `VISUAL` is not set; see [Editor](#editor) |
| `TMUX` | Set and not empty inside tmux; see [Passthrough](#passthrough) |
| `TMUX_PANE` | The tmux pane whose `allow-passthrough` kiri turns on; see [Passthrough](#passthrough) |
| `TMPDIR` | The temporary directory, for the files of [diagram commands](diagrams.md#diagram-commands) when the cache directory cannot be used; `/tmp` when unset or empty |
