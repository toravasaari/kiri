# Changelog

The notable changes of each release of kiri. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the version
numbers follow [Semantic Versioning](https://semver.org/spec/v2.0.0.html):
kiri stays at 0.x until its command line settles.

## [Unreleased]

### Fixed

- Playing an animation in block characters no longer slows the pager's keys.
- In kitty, an image that had to be sent again no longer stays blank.
- In tmux, the pager no longer causes stray characters in the pane next to it.
- A picture that changed while you follow a document shows sooner.

## [0.5.1] - 2026-12-30

In this release, we focus on smaller &mdash; but rather usefull &mdash;
improvements and security. Notable ones are: search in a PDF, copying code
blocks, changing the code block default theme to _One Half Light/Dark_ for a
better contrast, and marking bidirectional characters (bidi).

### Added

- Copy a code block with a click, or with Tab and `c`.
- Go to a line by its number, or to a page of a PDF: `:12` and Enter.
- Open the document in your editor at the line you are reading, with `E`.
- Ctrl+Z puts kiri in the background.
- Links in a PDF: click them or choose them with Tab, and `A` changes how they
  are marked.
- The bookmarks of a PDF in the contents bar.
- A PDF can be opened together with other files.
- Search in the text of a PDF.
- Options that list what a value can be: `--list-code-themes` for the code
  block themes, `--list-formats` for `--format` and `--list-languages` for the
  languages of code blocks.
- Twenty-one more code block themes, such as Dracula, Nord and GitHub.

### Changed

- `pdf` is in the list of formats of `--format`.
- With several files, the number of a file is shown in brackets, as in `[2/3]`.
- The default code block themes are One Half Dark and One Half Light, instead of
  Base16 Ocean and InspiredGitHub.
- A code block without a background colour, such as under `NO_COLOR` or in
  piped output, has a frame that shows its language.
- Long documents open faster in text mode.
- Reading mode uses less memory.
- With `--fa`, a change is highlighted behind the text in reading mode too, not
  only beside it.

### Fixed

- Pressing `:n` early in reading mode with a long file no longer crashes kiri.
- Links and inline code inside marked text are readable without colours.
- Reading mode no longer colours code under `NO_COLOR`.
- Long paragraphs with marked text, inline code or highlights are drawn faster
  in reading mode.
- Code blocks marked `caddy` or `gradle-kotlin-dsl` are highlighted.
- A search no longer crashes kiri on a line with a control character, such as
  a form feed.
- A search finds a word on a highlighted line that ends in a stray carriage
  return.
- PgUp in a PDF now moves a full window also past short pages in a tall window.
- A page of a PDF that crashes its drawing no longer holds kiri up while the
  system saves a crash report.
- Follow reloads a file also while it keeps being written.
- The same animation twice in a document plays at one place at a time.
- A very long list, table or paragraph is no longer cut off in reading mode.
- The message about changed settings also shows in a file opened after the
  change.
- The percent no longer drops to 0 at the footnotes while a long document is
  still being laid out.
- Deeply nested Markdown or front matter, a GIF frame or formula of a huge
  size, and a named pipe that takes the place of a file no longer crash or
  freeze kiri.
- Jumping around many files with large pictures is faster in reading mode.
- The text you are reading stays in place when you resize the window, zoom or
  change the mode.
- Paging up in a PDF no longer skips a row at a page that cannot be drawn.

### Security

- Characters that hide or reorder text, such as those of the Trojan Source
  attack, are marked on the screen.

## [0.5.0] - 2026-12-25

For kiri's PDF support, great effort has been put forth so that the files
open swiftly, the reading is smooth and badly formatted PDFs do not crash
kiri. A PDF can have up to 100,000 pages.

### Added

- kiri can read PDF files.

## [0.4.1] - 2026-12-17

### Added

- An installer, `install.sh`, attached to each release: it checks the
  archive and puts `kiri` in `~/.local/bin`.

### Changed

- `kiri --doctor` lists every setting by its key in the configuration file.
- Long documents and code blocks open at once in reading mode, and take much
  less memory.
- Many large photos open at once too: kiri reads each one as you reach it.

### Fixed

- A message about a changed configuration file no longer goes away when a
  followed file is reloaded.
- Dragging the help's scroll bar no longer shifts the help by a line when the
  bar's top is halfway down the row you grab.

## [0.4.0] - 2026-12-08

This release focuses on terminal support:
* kiri works in **zellij** in kitty, Ghostty, sixel and other terminals
* images via block characters for limited image support on other terminals
* a few smaller improvements for e.g. sixel (animations and tmux)

### Added

- Pictures in block characters in terminals that draw no images, such as
  GNOME Terminal, also inside tmux. The pictures can be set to fewer colours,
  grey or black and white.
- Pictures and reading mode in xterm, foot and other sixel terminals inside
  tmux.
- Animated images that play on sixel terminals such as foot, also in
  reading mode.
- `kiri --doctor` shows the adapter that sends the images and what carries
  them, such as tmux.
- Images, reading mode, large headings and animated images in zellij under
  kitty and Ghostty.
- Images, animations and reading mode in zellij under xterm and foot.

### Changed

- Animations in Ghostty start as soon as their first frame is ready, not
  when all of them are.
- Animated images play in Ghostty inside tmux too.

## [0.3.3] - 2026-12-02

### Added

- Release binaries for macOS on Apple silicon (arm64).
- Definition lists: a term with its definitions below it, as in Markdown
  Extra and Pandoc, and from HTML `<dl>`.
- A followed document shows a picture again at once when its file changes
  or goes.
- A changed configuration file or theme is told while the pager is open,
  with the settings it changes; they take effect when kiri starts again.

### Fixed

- Long headings and paragraphs at a fractional size wrap much faster.
- Files that end their lines with a lone `\r` show their front matter.
- Reloading shows a picture whose size changed but whose time did not.

## [0.3.2] - 2026-11-29

kiri now supports HTML tables and lists with some special cases left out:
* joining cells with colspan and rowspan
* elements inside the cell:
  * code blocks (`<pre>`)
  * quotes
  * horizontal lines
  * `<details>`
  * another table
  * and tags without effect

kiri shows them as muted source if setting `markdown.html_tags` is `dim`, and
hidden if it is `hide`.

With setting `markdown.html = all` some extra tags are supported, like `<u>`,
`<center>` and `<input type="checkbox">` on html-lists. Default setting is `github` where these tags are shown as muted source or hidden.

### Added

- The HTML heads of README files: centred titles, logos and link rows, `<a>`
  links, and `<u>`, `<span>`, `<ins>` and `<strike>` in text. Two settings
  choose how much HTML is read and whether unread tags show.
- HTML lists, `<ul>`, `<ol>` and `<li>`, drawn as Markdown lists, also inside
  `<details>`, quotes and list items; a checkbox that starts an item can be a
  task box.
- HTML tables, `<table>` with its rows and cells, drawn as Markdown tables,
  with pictures, lists and headings in the cells and the caption above.
- Footnotes, shown at the end of the document with links in both directions.
- Ctrl with the mouse wheel zooms in reading mode.
- With several files, a setting keeps the current file's name at the top of
  the pager as you scroll.

### Changed

- Headings in text mode are a little larger with the default themes.
- Horizontal rules are narrowed to the width of the text.
- The header above each of several files spans the whole window and has the
  status line's colour; the theme key `bar_background` sets both.
- HTML in Markdown is read more as a browser reads it: a plain `<div>` or `<p>`
  is its text, not source, and a heading inside a `<summary>` is read.

### Fixed

- Nested or stray tags in a paragraph no longer crash kiri or slow it down.
- In reading mode a click follows a link narrower than a cell, such as a
  footnote number.

## [0.3.1] - 2026-11-23

This release is about speed: reading mode prepares the page far quicker and
eliminates any stutter almost completely. This is accomplished by a few small
improvements:

| Area | Old time (ms) | New time (ms)  | Method  |
|---|---|---|---|
| Rendering  | 27.6  | 7.0  | glyph cache and in-place conversion of the canvas  |
| Image id  | 6.1  | 2.4  | Id is computed 8 bytes at a time  |
| Compression and base64  | 32.1  | ~4  | changed to zlib-rs library, compression level 2 |
| **Total**  | **65.6**  | **~14**  |   |

Times are for one part of a page (about 1480 x 1290 px), numbers are measured
on a few-years-old laptop.

### Changed

- Images are prepared faster for a terminal. The environment variable
  `KIRI_IMAGE_COMPRESSION` can be used to tweak the compression level (0-9):
  1 is fast but sends more data, while 9 is slow but sends less data. The
  default is 2. And 0 does not compress at all.
- Image compression uses `zlib-rs` instead of `miniz_oxide`.
- Updated dependencies, among them comrak for Markdown parsing and parley and
  resvg for text and SVG.

## [0.3.0] - 2026-11-21

This release adds a table of contents, zoom in reading mode and support for
large files, tested up to 1 million lines.

### Changed

- Headings in the text layout are smaller and line up with the text. A theme
  can bring the old sizes back.
- Opaque images take a quarter less memory in the terminal.

### Added

- Table of contents in the pager, shown in a window of 110 columns or more:
  - `T` shows and hides it, and `t` moves the focus to it. The keyboard then
    moves through the headings, folds them and jumps to one.
  - The mouse works on it: click a heading, scroll, and drag the edge to
    change the width.
  - It is drawn in the theme's colours, and shows when it has the focus.
  - `--toc` sets whether it starts shown or hidden, and a setting can make it
    move the document along with its selection.
  - With several files open, it sets each file apart.
- Zoom in reading mode: its text and pictures larger or smaller, as a
  browser zooms a page, with `z` and `Z` in the pager or `--zoom` for good.
- Experimental: headings can start on whole terminal rows in reading mode, so
  that a jump to a heading lands on it exactly.
- Scrolling a page in Ghostty, foot and xterm moves the screen instead of
  drawing it again.
- A large heading that does not fit the rows left at the bottom of the screen
  is drawn smaller there, and grows as it scrolls up.
- A large log or text file opens quickly, highlighted too, and its colours
  come where you read, a moment after the text. Searching a large file is
  faster and takes less memory.
- The pager shows every row of a CSV or TSV file. A very long Markdown table
  is laid out with the widths its first rows ask for, until `:w` fits it to
  all of them.
- A followed log or CSV that grows reloads faster, and the colours of a
  followed log stay.
- `image_memory` sets how much image memory the pager keeps in the terminal,
  128 MB by default.

### Fixed

- Reading mode keeps the text at the top of the screen when the page is laid
  out again, as after a change of the window's size, instead of moving to
  other text in the same paragraph.
- A very tall image no longer takes more rows than the window leaves for it.
- Reading mode no longer crashes on a large highlighted file, such as a log
  of many thousand lines.
- Reading mode no longer cuts a long Markdown document off.
- With `--width`, the help panel is no longer narrowed to the text column.
- Reading mode no longer leaves parts blank after a long scroll, when the
  terminal has dropped their images.

## [0.2.2] - 2026-11-16

This release adds following links and small fixes.
Focus has been to refactor and improve the pager and the session.

### Added

- Navigation for links within the document and to other documents, also
  between several files opened at once:
  - Enter or a mouse click follows a link.
  - Backspace, Alt+← or a click on the status line's breadcrumbs goes back.
  - Alt+→ goes forward.
  - The mouse's back and forward buttons work too, if the terminal sends them.

### Changed

- The status line shows the title of the selected link when it has one.
- Search looks in the document's text, so it finds a term in a table cell, in
  the front matter and across the end of a line, with the same matches in both
  layouts, and does not find what kiri adds, such as list numbers, the kind of
  an alert, or the alt text of a picture that is drawn.
- Following on auto tints only the block that changed in a list, a quote or an
  alert, not the whole of it.
- The help is a document with a heading for each topic, which opens at the
  topic for what you are doing, scrolls in a small window, and closes with
  Esc, `?` or `q`; `q` no longer quits while it is open.

### Fixed

- A very long document opens in reading mode in a fraction of the time: 400 000
  lines in 15 seconds, not two minutes.
- kiri no longer hangs as it ends when the terminal has stopped reading, such
  as after Ctrl-S.
- An animation in reading mode plays in a large font or a wide window too.
- A code block that only moves down the page no longer makes reading mode draw
  it again, and a reload keeps its scroll and the selected link when something
  is added above them.
- A reload keeps the current search match when a match is added above it.
- A reload keeps the selected link selected, also when a block is added above
  it.
- The tint of a change stays when the window is resized or the layout changes
  with `M`, `W` or `B`, and a resize keeps the line at the top of the window.

## [0.2.1] - 2026-11-10

This fix release focuses on fixing small quirks and speeding up tmux
usage.

No macOS binaries in this release, but a few fixes for macOS users to allow experimentation. Installation via `cargo install --path .`.
Cargo can be installed e.g. via https://rustup.rs, linker via Xcode Command Line Tools (`xcode-select --install`).

### Changed

- Animation support for tmux w/ kitty.

### Fixed

- Scrolling in reading mode inside tmux no longer stutters or loses images.
- Ghostty on Wayland no longer closes while kiri sends images through tmux.
- An animated image with many frames or a broken one no longer hangs kiri.
- A table with superscript or subscript text no longer crashes in a narrow
  window.
- Ctrl-C works while kiri closes background programs after the pager.
- Starting a second animation no longer makes the play button of the first one
  flicker.
- An animation that plays again no longer shows the pictures beside it as they
  were when it first played.
- `p` starts the animation of the pill again after the window has been
  resized.
- On macOS, kiri no longer waits for a key press before it shows the page.

### Security

- Warnings no longer pass control characters from a document on to the
  terminal.
- YAML front matter whose aliases multiply no longer takes all the memory.

## [0.2.0] - 2026-11-08

### Added

- `--doctor` tells which image protocols the terminal answered to, sixel among them.
- Sixel terminal support for images, formulas and diagrams, with up to 24-bit
  colours, in the pager and in printed output. Tested with foot and xterm
  (`-ti vt340`).
- HTML tags: `<b>`, `<i>`, `<s>` and `<code>` in text, `<h1>`-`<h6>` and `<pre>` code blocks.

### Changed

- When only part of the screen changes, such as the status line or an
  animation, the pager rewrites only those rows.
- Kitty image ids are 32 bits instead of 24, so two images in one window
  rarely share an id.

### Fixed

- The help panel and the warning line no longer break apart over the lower
  half of a large heading.

## [0.1.0] - 2026-11-06

The first public release.

### Added

- Most of the Markdown features implemented for the kitty and Ghostty terminals,
  also inside tmux.
- Images through the kitty graphics protocol: PNG, JPEG, GIF, WebP and SVG,
  and in the default build also BMP, ICO, TIFF, QOI, PNM and TGA.
- Animated GIF, WebP and APNG images that play when you start them, with a
  click or with Tab and `p`. Tab and Shift+Tab move between animations and
  links.
- Mermaid diagrams and LaTeX formulas.
- CSV and TSV files as tables, and other files as text, highlighted when kiri
  knows the language.
- Reading mode, a browser-like view.
- A pager for long documents, with search, several files and following a file
  as it changes.
- Themes with `--theme`, `--light` and `--dark`, and `NO_COLOR`.
- A configuration file, environment variables, `--doctor` for a report on the
  terminal and the settings kiri uses, and shell completions for bash, zsh,
  fish, elvish, PowerShell and nushell.
- Plain text instead of escape sequences when the output is a pipe.

[Unreleased]: https://github.com/toravasaari/kiri/compare/v0.5.1...HEAD
[0.5.1]: https://github.com/toravasaari/kiri/compare/v0.5.0...v0.5.1
[0.5.0]: https://github.com/toravasaari/kiri/compare/v0.4.1...v0.5.0
[0.4.1]: https://github.com/toravasaari/kiri/compare/v0.4.0...v0.4.1
[0.4.0]: https://github.com/toravasaari/kiri/compare/v0.3.3...v0.4.0
[0.3.3]: https://github.com/toravasaari/kiri/compare/v0.3.2...v0.3.3
[0.3.2]: https://github.com/toravasaari/kiri/compare/v0.3.1...v0.3.2
[0.3.1]: https://github.com/toravasaari/kiri/compare/v0.3.0...v0.3.1
[0.3.0]: https://github.com/toravasaari/kiri/compare/v0.2.2...v0.3.0
[0.2.2]: https://github.com/toravasaari/kiri/compare/v0.2.1...v0.2.2
[0.2.1]: https://github.com/toravasaari/kiri/compare/v0.2.0...v0.2.1
[0.2.0]: https://github.com/toravasaari/kiri/compare/v0.1.0...v0.2.0
[0.1.0]: https://github.com/toravasaari/kiri/releases/tag/v0.1.0
