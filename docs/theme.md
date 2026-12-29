# Theme

kiri takes its colours and heading sizes from a theme: a file given with
`--theme`, `KIRI_THEME` or the [configuration file](config.md), or a name
for one: `--theme mine` is `~/.config/kiri/themes/mine.toml` (or under
`$XDG_CONFIG_HOME`), and `--theme light` and `--theme dark`, also written
`--light` and `--dark`, are the built-in [paper themes](#paper-themes) unless
a `light.toml` or `dark.toml` is in that directory. With
none given, it is `~/.config/kiri/theme.toml` (or
`$XDG_CONFIG_HOME/kiri/theme.toml`) when it exists.
[Configuration](config.md#theme) gives the order. Every key is
optional; the ones you leave out keep the defaults below. If the file has
a mistake, kiri stops and shows which key is wrong, for example `unknown
colour "pink" for h2.background`.

## All headings at once

A `[headings]` table sets keys for every level; `[h1]` to `[h6]` then
change single levels:

```toml
[headings]
indent = 1
rule = false
underline = "single"

[h3]
underline = "dotted"
```

## Colours

A colour is one of:

- a name from the terminal's palette: `black`, `red`, `green`, `yellow`,
  `blue`, `magenta`, `cyan`, `white`, or the same with `bright-` in front;
- a palette number from `0` to `255`;
- `#rrggbb`;
- `none` for the terminal's default colour.

Palette colours follow your terminal's colour scheme, which is why the
defaults use them. With `NO_COLOR` set, kiri ignores every colour in the
theme.

Some colour schemes make `bright-black` the background colour, such as
Solarized Dark and Ghostty's Bright Lights, and the built-in theme draws
quote bars, rules, list markers and table borders in it, and mixes the
pager's status line from it. When you use no theme file and no paper
theme, kiri then lightens that grey until it shows, when
the terminal reports its colours. A theme file keeps the colours it gives,
even the same `bright-black`.

## Defaults

```toml
# Maximum text width in cells; 0 means the full terminal width.
max_width = 100

# Cells kept free on both sides of paragraphs, lists, quotes, tables and
# code blocks. Headings have an indent of their own; rules, under a heading
# or as a thematic break (---), span the text.
text_margin = 2

# A colour painted behind the whole document, or none to let the
# terminal's own (possibly transparent) background show.
background = "none"
# The colour of text that has no colour of its own, or none for the
# terminal's.
foreground = "none"
# The colour of text kiri plays down: image alt text, raw HTML and link
# targets written out. none dims it instead.
muted = "none"

link = "blue"
inline_code = "magenta"
# A colour, none, or code-block for the code block theme's background.
inline_code_background = "code-block"
# A space of background colour on each side of inline code.
inline_code_padding = true
# Inline code may wrap at its spaces; false moves it to the next line
# instead, unless it is longer than a line. In a table, false keeps it
# whole while the other columns keep room for their text. A heading drawn
# as an image wraps it at its spaces either way.
inline_code_wrap = true
quote_bar = "bright-black"
rule = "bright-black"
list_marker = "bright-black"
# Also the colour of the underline between rows with --table-rows underline.
table_border = "bright-black"
# How reading mode draws tables and front matter, nested tables included;
# only reading mode reads it, as the text layout draws its own frame.
# "frame": a rounded frame, lines between the columns and under the header
# row, none between the rows, which the shading separates.
# "grid": a line round every cell and square corners, as GitHub draws it.
table_style = "frame"
# Messages kiri writes into the document, such as why a diagram could
# not be drawn, below its code.
error = "red"

# The colour of the pager's status line and of the header above each of
# several files, unless they have one of their own: a colour, none, or
# auto. Auto is the page mixed halfway with bright-black, where kiri
# knows both as RGB, so a grey on most pages; where it does not, the
# status line is in reverse video and the header has no band. Without
# colours, as with NO_COLOR, the same. For example, "#303030" gives both
# a dark grey.
bar_background = "auto"

# A box round code blocks, one cell and one line wide: a box of background
# colour, or without a background a frame of rules. Without it, code starts
# at the margin and copies cleanly.
code_padding = true

# Code block colours, chosen by the terminal's background, or by a paper
# theme. A token whose colour is hard to read on the code background
# is made darker or lighter, in its own hue, to WCAG's 4.5:1 contrast.
# The names are those of `kiri --list-code-themes`.
code_theme_dark = "OneHalfDark"
code_theme_light = "OneHalfLight"

# The language of a code block, named at the right end of its top row: the
# padding line above the code, or the top line of a frame. In the pager,
# with the mouse on, the copy icon follows it. It needs code_padding.
show_language_label = true
# A colour, none, or code-block for halfway between the code block
# theme's text and background.
language_label = "code-block"

# scale: size as a multiple of the normal font, from 0.5 to 7, such as 3
#   or 1.5. kiri draws the nearest size it can; kiri --doctor shows it.
#   A size above a whole number takes the rows of the next one: 1.01
#   takes two rows, as 2 does.
#   It needs kitty's text sizing protocol; other terminals show headings
#   at normal size.
# rule: draw a line under the heading, as wide as the text and starting in
#   its column.
# underline: none, single, double, curly, dotted or dashed. Styles other
#   than single need a kitty-compatible terminal.
# background: a colour filled across the whole width, or none.
# indent: in normal-size cells, whatever the heading's scale.
[h1]
scale = 2
color = "blue"
bold = true
italic = false
rule = true
underline = "none"
background = "none"
indent = 2

[h2]
scale = 1.5
color = "blue"
bold = true
italic = false
rule = true
underline = "none"
background = "none"
indent = 2

[h3]
scale = 1.25
color = "blue"
bold = true
italic = false
rule = false
underline = "none"
background = "none"
indent = 2

[h4]
scale = 1
color = "none"
bold = true
italic = false
rule = false
underline = "none"
background = "none"
indent = 2

[h5]
scale = 1
color = "none"
bold = true
italic = false
rule = false
underline = "none"
background = "none"
indent = 2

[h6]
scale = 1
color = "bright-black"
bold = true
italic = false
rule = false
underline = "none"
background = "none"
indent = 2

# Alert blocks: quotes that start with [!NOTE], [!TIP], [!IMPORTANT],
# [!WARNING] or [!CAUTION].
[alerts]
# github: GitHub's colours for a dark or light background. terminal: the
# terminal's blue, green, magenta, yellow and red.
colors = "github"
# tint: a background mixed from the page and the kind's colour, where
# kiri knows both as RGB. none: only the bar and the title are coloured.
background = "tint"
# A colour for one kind, or auto for the one colors gives it.
note = "auto"
tip = "auto"
important = "auto"
warning = "auto"
caution = "auto"

# The pager's status line: a bar with a badge at its start. A colour, none,
# or auto. An auto background is bar_background, which is the page mixed
# with bright-black, where kiri knows both as RGB, unless you set it. With
# every colour auto, the badge is in reverse video; where kiri does not
# know the page, the bar is in reverse video and the badge in bold. An auto
# foreground is the page's.
[status_line]
background = "auto"
foreground = "auto"
badge_background = "auto"
badge_foreground = "auto"

# Search matches in the pager: every match shown, and the current one, the
# match the reader is at, in bold. A colour, none, or auto. With both
# colours of a kind auto, the text layout shows its matches in reverse
# video, and reading mode, where the text is a picture, in a browser's
# find colours: the other matches black on yellow (#ffff00) and the
# current match black on orange (#ff9632). Otherwise auto and none keep
# the text's own colour, and a colour set here is used in both modes.
# Without colours, as with NO_COLOR, matches are in reverse video in both
# whatever the theme sets.
# On a page of a PDF, which is a picture, the background of a match, or
# else its foreground, is laid over the text see-through, and the current
# match has a frame of its colour. Where the theme gives neither, and
# without colours, those are the browser's.
[search]
match_foreground = "auto"
match_background = "auto"
current_foreground = "auto"
current_background = "auto"
# After each jump to a match, the current match fades in three quarters
# of a second from the text's own colours into the current match's; when
# the search goes around an end, the match number on the status line
# fades too, from the reverse of the bar's colours back into them. The
# fade needs both ends as RGB, from the theme or from the colours the
# terminal reports; without them, the current match is marked at once and
# the match number stands apart from the bar, bold and reversed, for half
# a second.

# Marked text, HTML's <mark>: a colour or none. Without colours, as with
# NO_COLOR, marked text is in reverse video whatever the theme sets.
# With colours, setting both to none draws no mark at all.
[mark]
foreground = "black"
background = "yellow"

# The header above each of several files: a band across the window, a row
# above and below the name, with a bar down its left edge. background is
# a colour, none, or auto: bar_background, the status line's colour. Where
# bar_background has no colour, because kiri does not know the page and
# bright-black as RGB, the header has no band. Without colours, as with
# NO_COLOR, the bar is in the text colour and there is no band. Plain
# text, as in a pipe, gets the name between arrows instead, such as
# ==> docs/spec.md <==.
[file_header]
background = "auto"
bar = "blue"

# The contents bar at the window's left. A colour, none, or auto; auto
# derives the colour from the rest of the theme, as
# [the contents bar](#the-contents-bar) tells. Without colours, as with
# NO_COLOR, the bar is plain: the current row in bold, the selected row in
# reverse video, and no border.
[contents]
background = "auto"
title = "auto"
text = "auto"
glyph = "auto"
current = "auto"
current_background = "auto"
selected = "auto"
border = "auto"

# Formulas drawn as images: text is their letters and lines, none for
# the colour of the text around them; background is behind them, none
# for the page. A palette colour needs a terminal that reports its
# palette; otherwise text is the text's colour and background is none.
[formula]
text = "none"
background = "none"
```

## The contents bar

The [contents bar](config.md#contents-bar) at the window's left has a
`[contents]` table of its own. You rarely need it: every key you leave out,
or set to `auto`, is made from the colours the rest of the theme has, so any
theme gets a bar that matches it. A key can be a colour (as above), `none`
for the terminal's own colour, or `auto`.

| Key | What it colours | When it is `auto` |
| --- | --- | --- |
| `background` | the whole bar | the page's background moved a little towards the text's colour, so the bar is a shade apart from the page |
| `title` | headings of levels 1 and 2, in bold | the colour of the headings |
| `text` | the deeper headings | the text's colour halfway to the muted one |
| `glyph` | the fold glyphs `▾` and `▸` | the muted colour |
| `current` | the bar down the left edge of the row of the heading you are reading | the colour of inline code |
| `current_background` | that row's background | the bar's background 15 % of the way to `current` |
| `selected` | the selected row while the bar has the focus, in reverse | the colour of links |
| `border` | the line between the bar and the document; it takes the `selected` colour while the bar has the focus | the colour of rules |

With several files open the bar lists each file with its headings under it,
and sets a file apart from the headings: a blank row before it, and its row
underlined in the colour of `title`, from the left edge to the end of the row.
Without colours the underline is the same.

The scroll bar that shows when the list is longer than the bar has no key: its
track and thumb are the bar's background moved towards the text's colour, as
the help's scroll bar is from the page's. Without colours (`NO_COLOR`, plain
mode) the thumb is drawn in blocks and the track is left blank, as in the
help.

Where the theme has no page background of its own, the bar takes the
terminal's, which kiri asks it for; where the terminal does not report it
either, the bar has none and the rows are drawn on the terminal's own
background. A theme with no colour for inline code gets the background of
`[mark]` for `current` instead. When `current` or `border` come from the theme
this way and would hardly show on the bar, as a rule in the page's own grey
does on Solarized Dark, kiri makes them darker or lighter until they do; a
colour you write in `[contents]` is used as you wrote it. The row's background
follows `current`: set `current` alone and the row is tinted with it. Without
colours, as with `NO_COLOR`, the bar is plain: the heading you are reading is
in bold, the selected row in reverse video, and there is no line at its edge.

For example, this theme gives the bar a blue current row and leaves
everything else to the derivation:

```toml
[contents]
current = "#5fa8ff"
current_background = "#1c2840"
```

## Paper themes

`--light` and `--dark`, or `--theme light` and `--theme dark`, choose a
built-in theme that draws the document on a page of fixed colours, as a browser does, whatever your terminal's colour
scheme. The page is in greys only: headings, links, quotes, rules, tables,
inline code, marked text and the headers of several files differ in shade,
weight and underline, not in colour. Code blocks keep their colours, from a
code theme that matches the page, and a message kiri writes into the document,
such as why a diagram could not be drawn, is red so that it stands out. Muted
text, such as image alt text, is a grey that keeps a contrast of at least
4.5:1 against the page, instead of the terminal's dim text.

The paper themes are the defaults above with these changes. To change one,
start a theme file of your own from its keys.

### Light paper

```toml
background = "#ffffff"
foreground = "#1f1f1f"
muted = "#6e6e6e"
link = "#000000"
inline_code = "#1f1f1f"
inline_code_background = "#ebebeb"
quote_bar = "#c8c8c8"
rule = "#c8c8c8"
list_marker = "#707070"
table_border = "#b4b4b4"
error = "#b3261e"
bar_background = "#e0e0e0"
code_theme_dark = "base16-ocean.light"
code_theme_light = "base16-ocean.light"

[headings]
color = "#000000"

[h6]
color = "#555555"

[status_line]
foreground = "#1f1f1f"
badge_background = "#1f1f1f"
badge_foreground = "#ffffff"

[search]
match_foreground = "#000000"
match_background = "#cccccc"
current_foreground = "#ffffff"
current_background = "#1f1f1f"

[mark]
foreground = "#000000"
background = "#dcdcdc"

[file_header]
bar = "#1f1f1f"
```

### Dark paper

```toml
background = "#1e1e1e"
foreground = "#d4d4d4"
muted = "#8e8e8e"
link = "#ffffff"
inline_code = "#d4d4d4"
inline_code_background = "#353535"
quote_bar = "#505050"
rule = "#505050"
list_marker = "#9a9a9a"
table_border = "#5a5a5a"
error = "#ff786e"
bar_background = "#3a3a3a"
code_theme_dark = "base16-eighties.dark"
code_theme_light = "base16-eighties.dark"

[headings]
color = "#ffffff"

[h6]
color = "#a0a0a0"

[status_line]
foreground = "#e0e0e0"
badge_background = "#d4d4d4"
badge_foreground = "#1e1e1e"

[search]
match_foreground = "#ffffff"
match_background = "#606060"
current_foreground = "#1e1e1e"
current_background = "#d4d4d4"

[mark]
foreground = "#ffffff"
background = "#4a4a4a"

[file_header]
bar = "#d4d4d4"
```

The [example themes](../examples/themes/README.md) try out variations of the
heading and code styles.
