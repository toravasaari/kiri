# Architecture

## Goal

Show Markdown in a terminal as close to a browser rendering as the terminal
allows, without giving up what makes a terminal good: text stays text, so it
can be selected, searched and copied, and it uses the user's own font and
colours. Pictures are used only where text cannot do the job.

## Pipeline

```
Markdown ──parse──▶ document model ──▶ backend ──▶ output
                                         ├─ terminal  plain, ANSI or kitty
                                         ├─ HTML      (later)
                                         └─ pixels    (later)
```

- **Parse:** [comrak](https://crates.io/crates/comrak) turns the source into
  a CommonMark + GitHub Flavored Markdown syntax tree. kiri reads the HTML
  in it itself, in `src/typeset/parse/html/`: the tags of each HTML block
  become tokens (`html.rs`), and the tokens and the Markdown blocks between
  them make one tree of block elements (`tree.rs`), so an element is read
  whole whatever blank lines cut it. `blocks.rs` turns that tree into blocks
  of the model, and `inline.rs` joins the tags of running text into inlines.
  Both decide by the table of elements (`elements.rs`, one row for each
  element) and by the setting `html`: GitHub's level, the default, or `all`,
  which also reads `<u>`, `<center>` and task boxes. An `<img>` in HTML is the
  same image as one in Markdown. A tag with no effect at the level, one kiri
  does not know, or a broken one is drawn dim, or left out with
  `html_tags = "hide"`, and what it holds is read as it would be without it.
  Front matter at the start of a Markdown file is split off in
  `src/typeset/parse/front_matter.rs` before comrak sees the text and read
  as YAML, TOML or JSON into the model's own value tree;
  `--front-matter off` leaves it to comrak. A formula in `$$…$$` becomes a
  code block in `math`, as a ` ```math ` block is, so that a backend that
  cannot draw it shows its source.
- **Document model:** kiri's own tree of blocks and inline spans. It holds
  what the document means (heading level 2, emphasis, image with alt text),
  not how any terminal draws it. Other input formats only need a converter
  into this model.
- **Backend:** turns the model into output for one target, given the target's
  capabilities and width. Backends never look at Markdown syntax.

Keeping the document model between the parser and the backends is the main
design decision. It is what lets a browser view, pixel rendering or other
terminals arrive later as new backends instead of rewrites.

A file given on the command line need not be Markdown: `src/typeset/input.rs`
distinguishes an image from a document by its extension and first bytes, and
an image skips the parser and is drawn on its own, as large as fits the
window. Only a Markdown extension makes a file Markdown; any other text is
shown as it is, as `--format text` shows it (below). A CSV or TSV file,
recognised by its extension or by `--format csv` or `--format tsv`, goes
through a parser of its own, `src/typeset/parse/csv.rs`, into a document of
one table, so the backends draw it as any other table. That table keeps the
file's text and where each row starts in it, and makes the cells of rows only
when they are asked for; the document's text reads a cell from the same text
by its number, so a search in a large file makes no cells. The table holds
every row. The pager's cell layout lays a table of more rows than a stretch
out a stretch of rows at a time (`src/typeset/layout/rows.rs`), with the
widths of its columns chosen at its first stretch from what they ask for over
all its rows: a CSV's as its parse found them in its one pass (`ColumnTexts`),
a Markdown table's when it has at most 20 000 cells, and otherwise its first
stretch's until `:w`. It only measures the stretches far from the view; print
mode and reading mode lay a table out whole, and show a large one capped, its
first 100 000 cells and a note of the rows left out (`Table::capped`). A
Mermaid file becomes a document of one Mermaid code block, whose diagram is
drawn as in any document and then shown on its own as an image file is, or the
document is shown when it is not drawn. Text that is not Markdown, which is
any other text file and what `--format text` names, skips the parser too: the
file becomes a document of one code block, in the language its name or
extension names when the highlighter has a grammar for it (`Makefile`,
`.gitignore`, `config.yaml`), so it is highlighted, wrapped and paged as any
code block is, and without highlighting otherwise (`notes.txt`, `LICENSE`).
The block is marked as a whole file, so that it is drawn bare, without the
background band, padding and language label that set a code block off in a
Markdown document. Plain output, without styling, gets the file as it is
instead, from `src/frontend/print.rs`. A file whose name does not show its
language is looked at by `sniff` in `src/typeset/input.rs`, which knows the
formats whose first characters Markdown cannot reasonably have (JSON, JSON
Lines, a unified diff, a shebang, XML and HTML), for highlighting only.

The document can also come from standard input, which errors call
`<stdin>`, or from a directory, which stands for its README. Both are
resolved in `src/frontend/open.rs`, before `src/typeset/input.rs` looks at
the bytes, so an image piped in is shown on its own as well. Neither has a
name that shows what it is, so they stay Markdown unless `--format` sets
another format: a README without an extension always, and standard input
unless `sniff` finds one of the formats above in it. A pipe given by its path,
as `kiri <(git diff)` gives one, is not a regular file and is read as standard
input is.

Several files on the command line are shown one after another, each under
a header that names it. Each is read as it would be on its own, and a file
that cannot be read or shown is reported while the others are still shown. In
the document model they are `File`s, each a name and a document; an image
file, or a diagram file that is drawn, is a document of one
`Block::ImageFile`, whose pixels kiri reads itself and keys by the file's
name. A PDF is a document of one `Block::PdfPage` per page, which the worker
draws ([PDF pages](pdf.md)). The layout gives each file its header, and marks
each line with the block it comes from;
the header has a block of its own. The documents' images load together, each
document's relative to its own directory, under keys that carry the document's
number among the files. With paging `auto`, the files go to the pager when
their rows together are longer than the window, whatever they are, as one
document does; images and diagrams are no exception. The pager then shows them
as one stream, headers and all, so a search finds a term in any of them.
Whether it opens is decided from the image files' sizes, which are read from
their headers without decoding a pixel (an SVG is parsed instead) and laid out
as the pixels would be. Reading a size still reads the whole file, up to the
size limit, before its header is parsed, though one file at a time
(`read_size_as` in `src/typeset/images/decode.rs`). A file whose body is
broken is counted at its header's size, and the pager shows it as an error
once kiri reads it, near the view or sooner when the budget has room, and its
load fails; the frontend reports the reason once the pager has quit, with a
failure status. An image file among several is a job of the pager's loads,
read near the view and let go of by the budget like a picture of a document
(`Fetch::Path` in `src/load/jobs.rs`, `Wanted::File` in
`src/typeset/images/plan.rs`). When the files are printed, including when no
screen can open, an image file is read only as it is shown, so that no more
than one is held, about 150 MB for 24 photos of 4845 by 2980 pixels. An image
file or a diagram file given alone is one file among one: the pager shows it
as a document on its own, without a header, and has nothing to reload. A
document given alone goes the same way, with a few differences from several
files: the pager reads it again when it changes, if it is a regular file, and
the warnings about it are shown without its name.

Among several files, the opens of the PDFs are asked side by side before the
other files are parsed (`src/frontend/given.rs`), and the frontend waits for
them 100 ms in all (`src/frontend/pdf/late.rs`). A PDF that has not opened then
is a note at its place. When it opens, the pager takes its pages in as other
documents for that file (`src/session/arrivals.rs`, `src/session/replaced.rs`),
and only that file is laid out again (`src/typeset/in_place.rs`): the lines of
the others stay. Printed, a PDF is opened when its turn comes. The workers of a
run's PDFs share a pool (`src/load/worker/pool.rs`) in which at most four live
at once.

There is one terminal backend, not one per terminal. It lays the model out
as styled lines of a fixed width, then writes those as bytes. What it may
use comes from the capabilities it is given: plain text for pipes, colours
and attributes for any modern terminal, and kitty's protocols on top where
they work.

Each styled line also records which block of the document it comes from. The
layout keeps a table of the blocks, and a line holds only a small number that
points into it. The table records which file a block is in and where in its
document it is, as a path: its number among the top-level blocks, then one
number into a `<details>`, quote or alert (the number of the block inside it),
or two numbers into a list (the item, then the block in the item). So the
second block inside the first `<details>` has the place 0, 1, and the first
block of the second item of a list that is the third block of the document has
2, 1, 0. A list item is not a block and has no place of its own. This is
defined in one place in the model: `Block::contents` names the blocks that
hold other blocks, `Block::children` gives each block inside one with its
steps, and `Document::blocks` lists every block with its place. New code that
walks the blocks of a document uses them, not a match of its own. Two places
still have one: the image plan (`src/typeset/images/plan.rs`) and the layout's
marks. The summary of a `<details>` block belongs to that block. A file's
header has a block of its own with no place in the document. The blank lines
between blocks, and between two files, belong to none. A number means
something only for the layout it came from, so a caller that keeps a place
across a new layout, as the pager does when the window is resized, compares
the blocks themselves.

A block's path, its hash and where it was written are three different
things. The path is worked out by walking the document and is not stored.
The hash comes from `Hash`, derived for the model, and is not stored either:
the id of a reading page is a hash of its blocks. A CSV's table writes its
own: the bytes of its rows' source and the separator, not its cells, so the
same cells written with other bytes, such as `\r\n` line breaks, are
another table. Where a block was written
is the only thing that is stored. A document keeps it in a `SourceMap`,
looked up by the block's path: the line the block starts on, the bytes of
the source it was read from, and whether those bytes are exactly the block
or the larger piece of source it was read from, such as one HTML block that
holds several blocks. A note that kiri adds, an error and the header of a
file have none. The layout's table of blocks does not copy it; a caller that
needs it asks the document, by file and path. The map takes no part when
two documents are compared for equality or hashed, because it records where a
block was written and not what the document is, so a block that only moves
down the file stays the same block. `src/typeset/compare.rs` compares an old
document with a new one by the hash of each block (`Document::hashes`, made
once for each version): it finds the blocks that stayed as they were, then
pairs the blocks of the same kind that stand in the gaps between them as
changed, and calls the rest removed or added. A block with the hash it had has
stayed with everything inside it, and the comparison does not look inside it.
When a block that changed holds other blocks, such as a quote or a list, the
blocks inside are compared the same way. The result is given by place, so that
a caller can ask what became of a block of the new document or which blocks
are gone; for a block inside one that stayed, the answer comes from the outer
block. The layout's table has to use the same places for the blocks inside
quotes, alerts and lists too once it marks them.

A place in the shown documents is a `Pos` (`src/typeset/position.rs`): the
file, the block's path and where in the block, such as byte 12 of its second
text. It is never a line number or the address of a page, which belong to one
layout. A stretch of a document is a `Range<Pos>`, and the order of places is
the order of the document, with the end of a quote or a list after everything
inside it. The text of a document comes from the model, not from a layout:
`src/typeset/text.rs` gives the texts of each block and their numbers (a
layout asks it which text it is laying out, and counts none itself), a term
found in them and the text between two places, and `src/typeset/targets.rs`
the links and embeds as ranges, with where each link goes by its address
(`Goes`), and the named places a link can go to: each heading, with its id
made as GitHub makes it (`src/typeset/anchors.rs`), and each `<h1>` to `<h6>`
inside a block of HTML (by its `id`, else as a Markdown heading), and each `<a
id>` and `<a name>` of HTML. The contents, the headings as a flat list of
level, text and where Enter goes (and, when several files are shown, each file
above its headings), are made from those named places in
`src/typeset/contents.rs`, which also finds which entry a line of a layout is
in; it also lists entries given to it, each with a level, a page and whether
it starts folded. That is how the bookmarks of a PDF are listed: the pager
reads them a slice at a time while the bar shows them
(`src/session/outline.rs`), and among several files each PDF's bookmarks are
under its file's entry. The contents bar at the window's left
(`src/session/sidebar.rs`) draws that list as a second area of lines, one row
for each heading. With the focus in the bar (`t`), the arrow keys, `j` `k` `h`
`l`, `g` `G` and Enter move the selection, fold and open entries and jump to
the heading, as a link to it does, so Backspace comes back. A click in the
document and a search give the focus back to the document, as a view opened
over the window does. `Document::hashes()` gives the hash of every block and
list item by path, for finding out what changed between two versions. The
search looks in this text, and `Laid` (`src/typeset/laid.rs`, from
`src/typeset/locate.rs`) finds where a range of it is shown, or why it is not.

The pager shows the same styled lines on the terminal's alternate screen.
`src/session/view.rs` chooses the lines that fit in the window, a scaled
line whole, or one size smaller to fit the rows left at the bottom, and
moves them, and when the window changes size
it keeps the same block at the top; `src/present/keys.rs` turns the bytes
the terminal sends into keys; `src/session/commands.rs` holds the
commands, each with its topic, keys, help text and action, and the keys
are looked up there, and `src/session/panels/help.rs` lays out the help
from them, by topic, in rows of keys and what they do, which
`src/session/frame.rs` shows in a frame over the screen;
`src/session/deck.rs` keeps the help, the search prompt, the colon, the
number typed after it and any document opened over the first as cards on a
deck over the document, `src/session/prompt.rs` keeps the search term or the
number as it is typed, `src/session/go_to.rs` goes to the page or line of
the number, and
`src/session/search.rs` finds it in the document's text and asks the layout
which of the matches are shown and on which lines (a match in a part that is
not laid out yet is kept without a line, and gets it when the layout reaches
it), with the pages of PDFs, whose text `src/session/page_texts.rs` has read a
slice at a time while the search looks in them, and
`src/session/layers.rs` lists what is highlighted as ranges of the document
(the matches, the selected link or code block, the tint of a change), each
with a meaning and a `z`, which the engines paint: the text layout splits a
line where a match starts and ends, lightens the box of a selected code
block and writes `✓` in the place of its copy icon after a copy
(`src/typeset/layout/layers.rs`), and reading mode lays an overlay over a
page (`src/typeset/reading/layers.rs`), so the matches can be highlighted
without a change to the writer;
`src/session/fade.rs` mixes the colours a match fades through after a jump,
those of the status line's `reloaded` as it fades out, and those of the
warning line;
`src/session/files.rs` finds where each of several files starts from the
places the lines show, which it asks the layout's map, so the status line
names the file at the top of the view and `:n` and `:p` move from one
file's start to another's, and finds where each file's header is, which the
layout recorded with a one-row form of it (the sticky row the frame puts over
the top row once the name is scrolled past, when the `sticky_header` setting
is on; `src/session/view.rs` gives how many top rows that covers, so that
jumps land below it); the names and the count are those of the sources in the
session (`src/session/sources.rs`), which `src/frontend/pager.rs` makes from
the files given and the pager's loop owns, and a reload brings the source's
version forward; `src/session/status.rs` makes the status line as styled spans
(a line of its own, a badge and the keys of the bar, while the contents bar
has the focus), and `src/session/warnings.rs` the line of text above the
status line that shows the first warning; the session makes each frame a scene
(`src/session/frame.rs`) and the terminal layer's presenter
(`src/present/presenter.rs`) writes it; `src/pager/mod.rs` lays the document
out again when the window changes size or when `r` reloads it. For that the
pager is given `SourceFiles`, as it is given a `Terminal` for keys: the loop
builds the job of reading the source again from the session
(`Session::reread`: the file's path and how to read it, `Reread`), and
`SourceFiles` runs it, which gives the document and the images again. The
pager keeps its place as a place of the document: it compares the old document
with the new one, and `Align` (`src/typeset/align.rs`) takes the place at the
top of the view to the new version, so a block added above the view does not
move it. A block that changed keeps the same text and offset as far as the new
block has them, and when the block at the top is gone, the view goes to the
next block that is still there. The current match of a search moves the same
way, and so do the scroll and the selection of the bands of reading mode, each
identified by the block it shows. A new layout of the same document, after a
resize or `M`, puts the view at the reader's place, which is kept from one
layout to the next until the reader moves (`src/session/reader_place.rs`): in
text mode the top line is the one that shows the first character of the line
the reader came to; in reading mode it is the same paragraph and as many lines
into it. A blank line at the top stays there. A layout of the same content, as
when an image came, keeps the row on the screen instead, so that nothing moves
under the reader, and a later one goes back to the place. A place at the end of
the document goes to the new end, so a document that grew shows what was added.
Following on auto then moves the view to a change: `src/session/changes.rs`
finds the runs of blocks that changed or were added, as ranges of the new
version, and the place of a removal with neither beside it, as an empty range.
A change is of the innermost block: a paragraph that changed in a list is the
change, not the whole list. It chooses one by
the follow jump setting, and the lines of that change get a lighter background
for a moment (`Paint::Tint`, painted for both layouts in
`src/typeset/layers.rs`), fading out through `src/session/fade.rs`. The tint
is of the range, so a resize, `M` or `W` does not take it off, and a change in
a part of the layout that is not laid out yet keeps its tint until it has
lines. While the pager follows the document, the session lists what is watched
(`Session::watches`: the file, every 100 ms, a poll's time, since how it
looked when it was read), and the loop's `Watcher` looks at it through
`SourceFiles` once a poll's time is over since the last look, not on every
turn: a key that comes before the poll's time is over, or a step of a fade,
does not look at the file again. It reads the document again once a change
still looks the same a poll's time after it was first seen, so that a file
caught half written is not shown. A document that does not stop changing, such
as a log, is read a second after the first change that was not read
(`LONGEST_WAIT`, `src/session/polls.rs`), but for a PDF, which cannot be opened
half written, and an empty file. The local image files of a followed document
are watched the same way, without that second: the pager's loop lists them
beside the session's watches (`src/pager/watching.rs`, from the stamps the reload keeps), and a
changed or removed one starts the same reload, which loads that image again.
The configuration file is watched whether or not anything is followed, once a
second (`Watched::Settings`, from the path and look that the frontend gives
the session when the file was a regular file or not there at the start). A
change that a second look finds the same, a file that was not there and now
is, or one that was there and is gone (an editor that saves by removing it and
writing it anew is waited for, as a half-written file is), asks the loop to
resolve the settings again with the resolver that the frontend keeps
(`Effect::CheckSettings`); the frontend compares them key by key with the
settings in effect, which are those the run started with, and
`src/session/settings_change.rs` handles what differs by the class of each
change: for now every class is shown in the warning line, which names the keys
and adds that they take effect when kiri is started again. The theme's files
are watched the same way (`Watched::Theme`), listed by the pager's loop as the
images are: the path the latest resolving gave the theme
(`Resolved::theme_path`) and `theme.toml` of the configuration directory, each
only when it is a regular file or not there. The resolver's answer carries the
new list, so the watch follows the `theme` key; the theme loaded is compared
with the one in effect, which is how a change in the file shows as the key
`theme`. The terminal itself, the alternate screen, raw mode and reading keys
from the controlling terminal, belong to `Screen` in `src/term/screen.rs`,
which opens them and gives them back when it is dropped. `Screen::lend` gives
the terminal away for one piece of work, an editor or a stop: it leaves the
screen, runs the work and enters the screen again, then gives back what the
work returned. The pager asks for it with `Effect::Lend`.

A reload shows the new text at once. `SourceFiles` looks at the file, which is
before it reads it, so that a change made meanwhile counts, then reads and
parses it, keeps the images the document still shows and sets the others
aside; the session then takes the look and the next version of the source,
or, when it could not be read or shown, only the look, so that following does
not read it again until it changes again; `r` still does. A lone file shown as
text, or a CSV or TSV, that only grew at its end, the same as before byte for
byte (`compare::grown`), is not laid out from its start again on an automatic
reload: the layout keeps its stretches and checkpoints, highlighting included,
and goes on from the start of its last stretch (`Laid::grow`, with the map
cut back there and going on), and a CSV's parse goes on after its last row
when that row reads as it did (`csv::parse_grown`). The result is that of a
fresh layout of the grown file; `r`, a change elsewhere in the file, or other
widths of a long table's columns lay it out afresh. The pager loads what
the new document wants and does not hold in the background, in its
`Loads`, which it polls beside the follow poll. What a document wants is
asked of the frontend's planner (`Planner`, in `src/pager/options.rs`), which is
given the content of a view, the number the keys of its first document's
images carry, and the file each document was read from (`Planned`): the
jobs of its images, diagrams and headings, in the order of the document,
with the pictures in the middle of text, which both layouts draw. The
pager asks again only when the document is read again, when `M` turns
reading mode on or off, or when the cells change; scrolling and the like
leave the plan as it is.
Meanwhile `src/session/loading.rs` chooses what stands in for each image
from the comparison: a block that changed shows its old image dimmed,
and any other block, a new one or one that stayed while its image file
changed, shows as it does without its image, code or alt text. Below
each goes a thin band whose light part keeps running across it: in the
blank line after the block, or over the bottom of the block's last line
where none follows, so that it takes no row, and an image as large as
its placeholder moves nothing when it comes. The band is an image of its
own placed over the text; clearing the screen frees it, so each frame
sends it anew, as it is then, and the pager draws a frame each 50 ms
while a band shows, so that it moves. Whether a band is drawn is decided
once, by `Capabilities::places_bands` (kitty's graphics, not through tmux), in
the function `loading` in `src/typeset/layout/mod.rs`, which the text layout
and reading mode both call: on a terminal that places none, the lines hold no
band, and so the writer, the presenter and the test model `Seen` have nothing
to draw or to ask. The status line shows `[rendering: 1/3]` in place of the
name meanwhile. The images in view load first, then the nearest: the line that
carries a band knows its image and the lines that show it (a `Loading`, which
holds the band's drawing apart: the drawing is there only where the terminal
places bands, but the image and the lines are always there), and
`src/session/loading.rs` orders the images by how far those lines are from the
view, a line below before a line above, and the images no line shows, such as
a heading's or a picture in the text, after them in the order of the document.
The loop gives `Loads` the wanted images in that order after each layout, and
gives it the order again at each poll, as the view may have moved; `Loads`
hands the waiting jobs out in it. Say the reader is at the end when a reload
adds three diagrams: the last one starts first. An image that comes is laid
out as after a resize, with only the files whose images came when there are
several, but the top line stays the same line, so the view does not move (the
pager keeps the image aside, as the layout uses the images, and puts it in as
the next layout starts), and the tint of auto-follow's change
stays on its blocks; auto-follow jumped already when the text came. A load
stops when its image is no longer wanted: a newer reload drops it, `M` turns
off the reading mode that wanted it, or the cells changed and the heading
images of the old ones are not wanted any more. A diagram that failed is drawn
again only when the document is read again, not at each layout. `q`, or a
signal, stops the programs that draw. `close_programs` in
`src/frontend/loads.rs` waits for them to end once the pager has left its
screen, with `kiri: closing background programs…` on standard error while that
takes more than a second, but not for merman, which cannot stop. `Images`
notes which outcomes came in the background; once the pager has left its
screen, `src/frontend/pager.rs` writes the warnings of those that failed and
are still shown, as it does before the pager opens for images loaded first.

With `initial_load = "background"`, the initial load goes the same way when
the pager surely opens. With paging on `auto`, `src/frontend/loads.rs` finds
that out by laying the documents out, as far as the window is high, with a box
of three rows, `Placeholder::Rows`, for each image not loaded yet; a document
that fits loads its images first, as with `wait`. Otherwise it opens the
screen and then starts every image of the documents loading in the pager's
`Loads`, each shown as a new image of a reload is; the image and diagram files
among several files load before, as they have nothing else to show. Should the
screen not open, the images load before the documents are printed.

The pager keeps one image encoder, `src/present/encoder.rs`, for as long
as it runs, and the encoder keeps a ledger, `src/present/ledger.rs`, of
what the terminal holds of the images it sent. An image the terminal
holds is not sent again: after a resize that leaves it at the same
size, or a reload that leaves its pixels as they were. An image that the
lines of a new layout no longer place, or that changed, is deleted from the terminal, and when the
pager quits, every image it sent is.

The ledger also counts the bytes each image the terminal holds takes, as
sent: four a pixel, or three for a still with no transparent pixel, which
kiri sends as RGB. The pager gives the encoder a budget for them,
`image_memory`, 128 MB unless set. Past it, before each frame, the encoder
deletes the images that are not near the view, the ones asked for longest
ago first; only when the near images alone are over the budget does it
delete those too, the oldest first. Near is one screen above the view and
two below (`KEPT_BEHIND` and `KEPT_AHEAD` in `src/pager/animate.rs`). An
image in view, or one the last frame asked for, is never deleted, and one
that was deleted is sent again under the same id when a row asks for it.
The budget is soft: a frame's own sends come after its deletes, so the
terminal can hold more than the budget until the next frame, and a screen
that is over the budget alone is kept. kitty and Ghostty keep about 320 MB
of images for a screen and drop images past that without reporting it, which
is why the budget is there: kitty drops every image without a placement at
once, and then the oldest placed ones; Ghostty drops the oldest, those without
a placement first, until the rest fit. Print mode has no budget, and sixel
images are not counted. On the placed way the budget is the same setting, but
never more than 200 MB (`STORES` in `src/present/kitty/placed.rs`) where the
table of facts records that the terminal stops storing images, as it does for
zellij, which stops storing new images without an error past about 251 MB.
zellij also lets go of every image it stores when the pane is resized or
split, so after a resize the encoder forgets what it sent, and the page drawn
whole sends the images again; a terminal the table does not name is taken as
kitty is, with no limit and its images kept.

kiri has a budget of its own for the pictures it holds decoded, 256 MB, apart
from the terminal's. At the end of each round a view is on top, it notes the
pictures its lines place, nearest the view first, by the same walk as the
encoder (`src/typeset/placements.rs`), going out from the view only until the
pictures past it take more than the budget; at the start of the next round, when
the store holds more than the budget, the pager lets go of the pixels of
those the notes do not protect (`src/session/eviction.rs`): the pictures in
view are always kept, then the screen the view under the top shows when one
goes back to it, then the nearest while they fit. Before any of those go the
pages of a PDF at a width that nothing plans, as after a zoom, but for the one
that stands in for a page in view; they are forgotten, and no stand-in keeps
their pixels. The headings drawn as pictures at a font size that nothing plans,
as after a font-size change, go the same way, with no stand-in. Those of covered
views go next, then the top's, each shown longest ago first. When nothing arrives to end a round, as when every picture was read
before the pager opened, the pager ends it once a frame finds the store over the
budget with pictures to let go of. Any other picture let go of keeps its size,
so it is laid out as a box of the same rows, and the layouts kept with its
pixels are dropped; it is read again when it is protected again, also while the
view scrolls. Only image files decoded, the pages of a PDF, and headings at an
old font size go: not diagrams, headings at the font size the plan shows, nor a
picture shown in the middle of text. An image file that may go
and was never read is measured first, by a load that reads its size with no
pixel decoded: it then lays out as one let go of, and is decoded only once it is
protected. The status line's `[rendering: n/m]` counts the decodes, not the
measures.

The presenter (`src/present/presenter.rs`) keeps what the screen shows, so
a pager frame writes only the rows that changed since the last one, such as
the status line after a key or the picture of one animation. A line taller
than one row is written whole, and the rows it covered before are erased
along with the rows it covers now. A frame is drawn whole, with the screen
cleared first, when the presenter cannot know what the screen shows: the first
frame, a new window size, a new page background or cell size, a redraw the
reader asked for with Ctrl-L, a frame with a loading band placed in it and the
one after it, and the next frame after the terminal has lost its images, as
tmux makes it do when it shows the pane again.

A scene may hold several lists of lines side by side, each in an `Area`, a
rectangle of the window. Each is written from its area's column, a row is
dirty in its own area alone, and a row of an area that is not the whole
width of the window is erased with ECH over its own cells (in zellij with
spaces between `ESC 7` and `ESC 8`) and ended with the same over the cells
it has left, never with `2K` or, short of the window's right edge,
`ESC [ K`, which would take what is beside it: a heading's lower row or a
sixel. A sixel that reaches its area's last column is treated as
reaching the window's. A bar belongs to its row of the window, not to an
area: it is written after the lines of that row whenever a row of any area
there is written, and a bar on a row no area has is written in every frame
(and is not erased when it goes). A scene with more than one area, or with
one that is not the whole window, is not written as a scroll. One area over
the whole window is written as before. Which areas the window has is defined
by one map in `src/session/areas.rs`, a function of the window's size, the
bar's width and whether the last row is the status line's, which the session's
state decides, that drawing and the mouse both ask: the document over the
whole window, or, when the contents bar shows, the bar's columns (30, or a
third of a narrower window, or what the reader dragged it to) at the left and
the document in the rest; the status line's row, when the window has one, is
an area of its own across the bar's columns too. The reader can drag the bar's
width, between 16 columns and half the window, with 40 columns left for the
document. The document is laid out as wide as its area (the window less the
bar, and no wider than `--width`), so opening or closing the bar is a new
layout, as a window's resize is, and the place is kept with an `Anchor`. A
click, the wheel and the sideways wheel go to the area under the pointer: over
the contents bar the wheel scrolls its list, on the status line's row a click
is the status line's, and anywhere else it is the document's, which gets the
column in its own area; the help's frame is answered first, by
`panel_pointer`.

On the terminals that were measured to scroll right (Ghostty, foot and
xterm, found by name in the table of facts `src/typeset/facts.rs` and passed
on in `Capabilities::scroll`), a frame that is the last one shifted, as one
scroll of the pager makes it, is written as a scroll of the whole screen (`CSI
n S` up, `CSI n T` down, no scroll region) and then the rows that are new, the
status line and whatever else differs. The page's background is set for the
scroll, so that the rows that come in are blank in it and not in the
terminal's own. It does not scroll while a shade shows or when the frame is
drawn whole, nor on xterm's sixel: xterm keeps only 16 sixel graphics when it
draws its window again, and kiri is not notified when it does. foot keeps
every sixel image in its grid, so it scrolls with sixel too. kitty is left out
while it shows a row of a page's picture in the status row after a scroll (see
`ScrollsRight` in `src/typeset/facts.rs`). Any other terminal is written every
row that moved, as before.

The row writer (`Writer::row` in `src/present/output.rs`) gives a row's two
kinds of output apart. The sends are what the terminal keeps from frame to
frame: the data of the images the row shows if the terminal does not hold
them yet, and the delete of an image they replace. The cells are what is
drawn on the screen and goes with the next clear: text, placeholders, sixels
and a loading band, which stays whole among the cells as it is sent anew
after each clear. Each caller decides where the sends go. Printing writes a
row's sends right before its cells. The presenter writes a frame in this
order: the delete of images no longer used, the data of every image the
rows show, the clear (or, for a frame that changes some rows, the erases),
and then the cells and the bars, all inside one synchronized update. A
terminal that does not hold a synchronized update, such as kitty behind
tmux 3.6, which may draw what has come so far, then never shows a row erased
and waiting for its image. The order needs no switch. One thing in the
presenter knows of the carrier: tmux 3.6 drops the update itself, so a
frame that writes the cells of a picture kiri redraws also opens and closes
it through tmux's passthrough, where the carrier's
`passes_synchronized_output` is `Some(false)`. The close is the plain end,
then `ESC [ r`, which makes tmux 3.6 send the cells it collected, then the
wrapped end; without it a Ghostty behind tmux 3.6 shows the picture half
redrawn. The rows' bytes it keeps to find what changed are the cells, so a row
that sent its image compares the same as before.

On a terminal that draws sixel the presenter works on the same rows, but an
image row is a row of its own: its bytes are blank cells and the sixel of the
row's part of the image, one cell high, drawn from a cursor saved before the
cells and moved right of them, never written after, so that no character
removes its pixels (`src/present/sixel/row.rs`). The row's bytes are the
data, so a row that is the same is left alone and one that differs is
erased and written again, each row before the next, since no row has scaled
text. Sixel's adapter (`src/present/sixel/adapter.rs`), which the encoder
owns, keeps the sixels it encoded by image, row, columns and the colour
under the image, in a cache of 64 MB, and the pictures they are cut from in
one of 128 MB; the encoder's ledger of placements to ids shows whether an
image's pixels are the ones scaled (`src/present/encoder/inline.rs`). A
picture that plays in a part of a page (reading mode) is an inset over the
part in the held model; here a row it lies on is three sixels side by side,
the part's cells left of the picture, the frame's slice and the part's cells
right of it, so that only the frame's slice is encoded anew for each frame.
Which of these ways a terminal has is a fact of its adapter
(`src/present/adapter.rs`, `Facts`): the pixels over blank cells, the row by
row writing, the scroll before a printed row and the redraw on focus below are
sixel's facts, and the writer, the presenter and the pager ask the adapter,
not whether the terminal is sixel. Nothing is sent, so nothing is deleted or
sent again when the terminal may have lost something. xterm keeps only 16 of
the sixels it drew, and when it draws its window anew, as after it was
minimised, only those come back; the pager draws the whole screen again when
the focus comes back, as it does for Ctrl-L and a new window size. The
hyperlinks of a page are on the blank cells under its sixels. A loading band
is not drawn on sixel (`places_bands` is false there): each frame of a band
would be a new sixel that takes one of those 16 places, and the status line
shows the progress.

Printed output has the same rows, written one after another. A sixel drawn on
the last row of the screen scrolls it, and the saved cursor of its row then
lies on the row below, so a row with a sixel is written after a newline and a
step up (`\n ESC M`), which leave the cursor on its row and the sixel clear
of the bottom. What is printed is not drawn again: xterm keeps only 16 of its
sixels when it redraws its window, so a long printed document loses the images
above the last 16 slices then.

## Reading mode

Reading mode, experimental and on by default where the terminal draws
images (`--no-reading` turns it off), shows the text as a browser does: in a
proportional font, drawn as images. `src/typeset/reading/` knows nothing about
terminals. It lays blocks of text (headings, paragraphs, lists,
quotes, thematic breaks, code blocks, highlighted as the text layout
highlights them, and tables, whose columns share the room as a browser
shares it) out with parley, in the fonts of the fontdb
database that SVG text uses, and draws them with tiny-skia, colour emoji
included. GitHub's sizes and spacing are its measure: 16 pixels of text in
rows of 20, a column of 42 times that, margins that collapse between
blocks. The driver (`src/typeset/driver.rs`) walks the pieces of a document
(a block, a `<details>` summary, a file's header) and gives each to the pen of
the engine: the cell layout's, or reading mode's (`src/typeset/reading/pen.rs`),
which holds the pieces it lays out as one stream until a piece it does not
lay out (an image file, an error, hidden front matter) or a file's header
cuts it. So a heading, the paragraphs after it and a `<details>` with its
blocks are one page, and an error between two documents is cells with a page
on each side. A page also ends after the block that passes 3000 rows, and
the next one starts with the rest: where it ends depends on the blocks
alone, so an edit in the last block of a long document renames only the
last page's images. A code block of more lines than a page takes is cut
too: the pen holds it a stretch at a time, a stretch to a page, and each
stretch goes on from the one before it, the highlighting from the state
that one left (`Open` in `src/typeset/reading/page/code.rs`). The stretches
are one band of one width, found by counting the columns of the lines
without shaping them, and one scroll bar, on the last. Other blocks, and a
code block in a list or a quote, are still laid out whole. The next page
starts with the margin the last one ended with and the stack adds no blank row
between them, so the gap is the one inside a page, plus the rounding of the
page above to whole rows, under a row. The same holds where two stretches of a
long code block meet: the first line of the stretch below is a little further
from the last line above than one line is from the next, by less than a row.
`src/typeset/reading/engine.rs` turns what the pen holds into a page: its rows
are image rows, as a large image's are, of parts 30 rows tall that the encoder
draws when a line first shows them, so the pager draws only the parts in view.
A part is only as wide as what it draws, plus a font size, so a short
paragraph is a few cells wide and not the whole page (`page/reach.rs`). The
cells right of a narrower part are the page's background where the theme has
one, and the terminal's own where it has none. A tint
colours the page's cells, which shows behind the page without sending it again,
where the terminal makes images of cells (`shows_cells_behind_images` in
`src/typeset/caps.rs`) and the page is transparent; otherwise it colours only
the margins beside the page. A band keeps
the page's width, and so does a part that a table as wide as the page reaches.
Where the page is drawn opaque, a part narrows only if the writer paints the
page's colour exactly, or a seam would show. The rows keep their blocks, so
the pager keeps its place across a resize.
In the pager a page far from the view is let go: its rows give way to blank
lines that stand in their place, as many, and share a record of what they
showed (`src/typeset/locate/page.rs`), which the map answers from to the row.
A page near the view is laid out again from the checkpoint before it, as a
stretch of a large block is (`src/typeset/near.rs`), and its bands come back
scrolled as they were. The pager does not wait for the whole layout of a long
document: it lays out the page at the view and a little beyond, goes on in the
idle time while no key waits, and lays out as far as a motion, a jump or a
resize needs (`src/pager/extend.rs`); the view grows with the lines
(`src/session/view.rs`). In reading mode the layout made before the screen
opens, which decides whether the document is paged, stops as soon as it is
longer than the window, and the pager goes on from it
(`src/frontend/pager.rs`), image files among several included, which are only
measured until the view gets near them. A `G` or a jump to a place
not laid out yet waits for the layout a few pages at a time: between two
pieces the terminal is read, so
that `q` and Ctrl-C end the wait, and the layout is drawn with
`[laying out: 40%]` in place of the name; the jump is placed as it would be if
the place were laid out.
Images, diagrams and formulas are in the page at their natural
size in CSS pixels, shrunk to the column, a formula in the middle of it;
the page gets them through `Pictures`, which `src/typeset/reading/engine.rs`
writes over the loaded images, as it gets code's colours through
`Highlight`, so `src/typeset/reading/` knows nothing of the loader. A picture
that has not come reserves room, with a loading band over the last row of
it as in the text layout, and one a reload replaces shows the old
pixels dimmed; the page's id covers the pixels of its pictures, so a
picture that came is a new page. An image in the middle of text, which
the loader wants whichever layout is shown, is a box in its line, which
parley places on the baseline and moves to the next line whole. (The
text layout draws it as a span that is the cells of an image,
`src/typeset/layout/embed.rs`.) So is a formula in the middle of text,
`Inline::Formula`, drawn by the formula renderer as a diagram in text
style at the text's size, which also gives how far below its baseline it
reaches, so that the box sits on the line's baseline; until it has come it is
shown as its source, as the other layouts show it. An alert is a tint, a bar,
a title after the kind's icon, which is drawn from an embedded Octicon outline
(`src/typeset/reading/octicons.rs`), and the blocks inside it in the room
left. Front matter is a table of its keys and values in the column, with a
table in a cell for a value that has keys, or a code block when the front
matter shows as code. A `<details>` block is its summary after a triangle and
its blocks, each with a place of its own for the pager; raw HTML that is not
read is its source, and a note of kiri's own is muted text. What is left as
text between the pages, a file's header, a file's error message and an image
file shown on its own, starts at the area's left edge and is as wide as the
text's column: only code blocks and tables reach into the area. A code block
or table wider than the area wraps to fit it, or, with `--wide scroll` in the
pager, or after `W` there, becomes a band on whole rows of its own, which
keeps its lines and words whole and scrolls sideways under a thin scroll bar,
faded on each edge with more beyond it; a code band's language stays in its
top right corner. Its rows show an image of their own, cut into slices of at
most 30 rows as pages are, keyed by its slice, its offset and whether it is
selected. The pager keeps those by the band's block, which the layout's map
gives, in `src/session/bands.rs`: the topmost band on the screen is selected
until a click, or a search that finds something in another, selects it, ← and
→ or `H` and `L` scroll it, and so does a sideways wheel, or the wheel with
Shift, over a band, and the pager then shows the same lines with the band's
rows keyed anew, without laying the document out again. Where the terminal
draws no images, kiri warns and shows the text as usual. In the pager, `M`
turns reading mode on and off and lays the document out again, keeping the
block at the top as a resize does.

A page is drawn opaque when the theme gives it a background whose colour
is known. Then all of its text is blended by kiri over the same ground,
shaded rows or not. Otherwise the page stays transparent, so that the
terminal's background, also a translucent one or an image, shows through
it as it does around it, and the terminal blends the text. `B` in the
pager gives the theme the background the terminal reported, one shade off
unless `background_offset` is false, as kitty shows its own background
through a cell of exactly that colour; or it takes the theme's away. Either
lasts as long as the pager runs.

Links in a page work from the positions the layout knows: it records, in
pixels and a piece for each line, where each link is, in the page's or a
band's own coordinates. A search term is found in the document's text, and
the page records on which rows each match is shown, and where across a band,
so a match is on the row of its line of text, and a match in a band scrolls
the band to it and selects it. The marks are drawn into the page's image, a
box in the theme's match colours with the text drawn over it, and so is a box
round the selected link, or a frame of the same thickness and colour round the
selected block of code, which in a block that scrolls sideways is round what
shows, and after a copy a check mark is drawn in the place of the block's copy
icon. What is drawn over a part is an overlay, named by a hash of the marks
and the selection in that part alone, in the key of the rows it is on, and
kept by the encoder under its page and that hash, so that the
terminal keeps the part with it and the part without and moving the current
match draws only the parts it leaves and enters. A link is an OSC 8 hyperlink
round the placeholders it covers (written by `src/present/cells.rs`), which
kitty opens as it does a link in text; in a band the cells move with the
scrolling. `src/session/links.rs` makes the stops of Tab and Shift+Tab: the
links of the document and its blocks of code, listed as ranges of its text
(`src/typeset/targets.rs`), and the animated pictures that are in no link, in
the order of the document, and the status line shows where a link goes; a
selected block of code has its highlight alone. A block of code is a stop
whether or not the terminal shows links, its lines are the rows of its box
(`Map::code_box`), so one that a picture stands in the place of is none, and a
frame finds them without walking its code. Two rules are kept there, as they
are how a terminal shows links: a link without an address is no stop, and links
of one address that touch are one stop. The links
of a PDF's pages are stops too: they are taken from the layout's `Map`, as they
come with the pages' pictures, and one inside the PDF goes to the top of its
page. The store keeps 64 MB of them (`src/typeset/images/store/links.rs`):
past it, those of the pages that have no picture and no stand-in of one are
dropped, the least recently drawn first, and come again when the page is
drawn; a page with a picture keeps them even past it. A reload clears the
selection there. Links of a page that follow one
another in the file and go to the same destination, by its name or by its page
and where on it, are one stop while each goes on from the one before, as an
address broken over several lines does: next to it on the same line, or on the
next line back at the margin, and once it has wrapped, at that margin however
far the line reaches (`src/typeset/images/page_links.rs`). The frames of a
page's links are in the placement of its picture, in pixels, and the encoder
paints them as it makes the picture, so the kept picture stays without them.
The box of the selected one is not painted into the page, and nor are those
of a search's matches: `src/session/frame.rs` puts them on the rows they touch
(`ImageRow::boxes`), in bands of four rows
(`src/typeset/layout/page_boxes.rs`), and the encoder cuts the cells of each
band that has some from the picture, draws the boxes on them
(`src/present/encoder/boxes.rs`) and lays them over the page as an inset, as it
does a picture that plays. So moving the selection, or `n`, sends the bands that
change and not the page. The boxes of the matches are see-through, in the
theme's search colours, as the text under them is in the picture. A stop is shown where the layout places it
(`Map::drawn`), which is the same for a link that wraps, so there is no `Rc` to
identify it by, and a stop no line shows, such as a link in a heading drawn as
an image, is not there to select. A link in a part the layout has not laid out
yet is a stop without a line, in its place in the order, until it is laid out
(an animation there is not, as it takes its key from its lines). The selected
stop is a range kept with its version, so it stays the same after a reload, a
resize or `M`; it is drawn in reverse video in text and with a frame in a page
by the layout, as a highlight. Tab also reaches a stop in a band scrolled out
of view, and scrolls the band to it as a search match does (`Reveal`,
`src/session/reveal.rs`). Enter on a link that goes to a place in a file
shown, a heading or a marked place in the same file or a file given too, jumps
there with the place on the top line (`src/session/follow.rs` works out where
from the link and the paths of the files, and asks no file system), and
Backspace goes back to the place the jump left. Enter on a link to a Markdown
file that is not shown opens it over the view, a new view with its own state,
at the anchor of the link; Backspace goes back to the view below, to the place
the link was followed from, and a link to a file that cannot be read shows the
reason on the status line and opens nothing. While more than one view is open
the status line shows their names as a path (bare file names, the base's by
the file the link was followed in), and a click on a name below the last goes
back to that view, to the place Backspace pressed again and again would come
to; the status line gives the cells of each name, and the `…` of a cut path
stands for the topmost view it hides. Those places are in the history
(`src/session/history.rs`), each the view's own `Anchor` and the view it is
of, moved over a reload by `Align`; on a page of a PDF it is the reader's
place in its pages instead, which survives a zoom. Enter on any other link
copies its URL, and `c`, Enter or a click copies a code block's text
(`src/session/copy_code.rs`), with OSC 52 (`src/present/clipboard.rs`),
wrapped in tmux's passthrough where the images are. While the status line shows
that the selected block was copied, the block is painted as copied. A click's
selection of a block lasts as long as that message (`StopSelection`).
`Reading` also holds a cache of the pictures scaled for the
layout, by image, its pixels and size, so that a layout scales only what is
new. It holds what the pages laid out use; a page let go as the layout goes on
frees what no other page uses, and the end of the layout lets go of the rest.
It holds, too, a cache of the glyphs drawn
(`src/typeset/reading/glyph_cache.rs`): the coverage of each monochrome glyph
by font, glyph, size, slant, variation and place rounded to a sixteenth of a
pixel, which every part drawn lays on its canvas in the colour of the text; it
is bounded by bytes and starts over when full.

## Diagrams

A diagram stays a code block in the document model, `Block::CodeBlock` with
its language, so the parser knows nothing about renderers and a diagram that
cannot be drawn is shown as the code it already is. Whether it is drawn is
decided when images are loaded. `src/typeset/images/key.rs` keys each image by
an `ImageKey`, a URL or a block (its language, in lower case, its source, and
a fingerprint of how it is drawn: the page it is for, the formula colours,
the panel and the fonts of its text, so that a diagram drawn for a dark page is not the one a light page
asks for), with the number of the document it is in, so that documents shown
together keep their own images, and `src/typeset/images/plan.rs` collects the
code blocks whose language a renderer draws besides the lone images.
A placement names an image key or a part of a page of reading mode
(`ReadingKey`), which never enters `Images`.

An animation that a document shows more than once plays at one place at a
time. The parser numbers the places of each address (`Image::copy`), a
placement carries that number, and the animation at a later place goes by a
key of its own (`ImageKey::Copy`), under which the animator, the encoder and
the terminal keep its state and its frames. The pixels stay under the image's
one key.
Each diagram is a job of its own (`src/load/jobs.rs`) in the queue of `src/load/runner.rs`, drawn by
its renderer, then `src/typeset/images/drawn.rs` decodes each image it gets
back by its content, as it decodes an image file, so sizing, the width limit and redrawing
after a window resize work as for any image. An SVG is decoded as an SVG file
is; a raster image, such as the PNG of a browser's drawing, becomes
`Source::Dense`, pixels with their size in CSS pixels, so that it is sized in
CSS pixels as an SVG is. Its pixels are reduced there to the most an image can
be shown at, as many cells as one image covers each way, so that a large
diagram holds no more memory than showing it needs; its size in CSS pixels
stays. That size is not in the key, on purpose: only a font change moves it,
and a new key would draw every diagram again, running its program, with
the diagram showing as code until then. The gain would be sharper raster
diagrams after a larger font; a dimmed old drawing standing in meanwhile
would make it worth doing. There it also grows
an SVG diagram whose text runs past its edges, and lays one drawn in colours
for the other page, light or dark, on a panel of its own background, after the
reduction, so the panel's copy is small too.

A heading is drawn as an image the same way, where the terminal draws images
but not large text, as kitty inside tmux: `ImageKey::Heading` holds its level,
its words, each marked with the inline code or key it is in and whether it is
emphasised, the cell size it is drawn for and a fingerprint of the look of its
level and of the fonts its text is drawn in, and `src/typeset/images/heading.rs` draws the text through the SVG
renderer in the system's sans-serif font, emphasis in italics, and inline code
and keys in its monospace font on the background of inline code, at the size
and in the colours that `typeset::inputs::heading_look` takes from the one look
(`src/typeset/theme/look.rs`), which is resolved from the theme and the
terminal, as the text layout's inline code takes them, so
`src/typeset/images/` knows nothing of themes. Other inline styles are drawn
as the heading's text. Each word starts on a whole cell, and `Source::Text`
gives the columns each word covers, so layout wraps a heading too long for the
window as the sized one wraps: each line writes the placeholders of the
image's columns its words cover, which kitty's placeholders allow from any
column, and the image stays one whatever the width. A heading whose image did
not come is laid out as text, without a warning.

Renderers live in `src/typeset/diagrams/` (the trait and those built in) and
`src/diagrams/` (the programs that draw: `external.rs` and `find.rs`). The
choice between them, `Renderers`, is in `src/load/renderers.rs`. None of them
is under `src/present/kitty/` or in the parser.
A renderer implements the `Renderer` trait: whether it draws a language,
and a diagram's source and a `Paper`, a light or a dark page, with
the colour of the page's text for a formula, turned into an image file, SVG or raster, and the page its colours are for. It
knows nothing about terminals, so an HTML backend could use the same
image.

`src/diagrams/external.rs` leans on the image engine
(`src/typeset/images/`). `External` takes its pixel limit `MAX_PIXELS`, its
unit `MB`, its `png_size`, `read_at_most` and the wording of a size
limit, `size`, and merman's tests decode its SVG with the loader. These
move to a module of their own when a second language, in
4.3.2, shows what the two share.

What kiri knows about each language is one entry of `LANGUAGES`, a
`Language` in `src/typeset/diagrams/language.rs`: plain data, such as its name,
its display name, the extensions of its files, its theme names and the
command kiri looks for, with functions where languages differ, such as
reading the page a diagram chooses from its source, finding its first
line for a warning, writing a configuration file for its program, and
its built-in renderer. Mermaid's entry and what it needs, its directives,
the settings kiri gives a diagram and mermaid-cli's command line, are in
`src/typeset/diagrams/mermaid/mod.rs`, compiled in every build; only the part
that runs merman is behind the `mermaid` feature. The rest of kiri asks
the table: input detection for diagram files, the configuration file's
`[diagrams.<language>]` tables, `--doctor`'s rows and the image loader's
panel colour.

- **Built-in:** `BuiltIn` draws a language with the renderer its entry
  has in this build: Mermaid through merman, in a build with the
  `mermaid` feature, and formulas through RaTeX, in every build
  (`src/typeset/diagrams/math.rs`). `src/typeset/diagrams/mermaid/merman.rs` fixes merman's SVG
  where resvg would lose part of it, and tests the fixes through merman
  itself. A fault that kiri works around elsewhere, such as text past a
  diagram's edge, has a test that fails once merman no longer has it.
- **External:** `External`, in `src/diagrams/external.rs`, runs the
  command the configuration file gives for a language, without a shell
  and with a time limit, several at once, with its files in a directory
  of its own in kiri's cache directory, which is also the program's
  `TMPDIR`. A command that takes `{scale}` writes a raster image, such
  as `mmdc`'s PNG, at that many pixels to the CSS pixel, and gets a
  Mermaid configuration that leaves labels in HTML, as a browser draws
  them; another is taken to write SVG, with labels as SVG text, which
  resvg draws. A PNG with more pixels than kiri loads, as its header shows
  before it is decoded, is drawn once more at the largest whole scale that
  fits. `src/diagrams/find.rs` finds a default command, `mmdc` for Mermaid,
  when nothing is configured, the configuration file does not turn the search
  off and the build has no renderer of its own for the language; `--doctor`
  reports the same choice.
- **Together:** `Renderers`, in `src/load/renderers.rs`, draws each
  language with its external command when it has one and with the
  built-in renderer otherwise. An external command that fails does not
  fall back to the built-in one.

A reload, `r` in the pager, loads only the images the document does not
have yet: a diagram is kept by its key, which holds its source, so one
that did not change is not drawn again, unless it failed to draw, such as
for a time limit; and an image from a local file is loaded again when its
modification time or length, which `src/images/stamps.rs` keeps, is not
the one it was loaded at. Other images are kept as they are. What is loaded
loads in the background, `src/load/loads.rs`, on threads of their own
(`src/load/runner.rs`), with at most four programs drawing at once, also
when reloads overlap; while four draw, an image file loads before the
diagrams waiting for a program. Each load has a stop flag of its own, which `External` looks at;
a signal or `q` sets them all.

`src/images/pipeline.rs` builds the renderers from the settings and the
environment, given as values, and the jobs that load a document's images
with them; it starts none. The images that load before the pager, which
print and the pager's first load wait for, go through the same queue:
`src/frontend/loads.rs` gives the jobs to `Loads::want`, waits in one loop
that also serves the wait below, and puts the images in the order of the
document, not the order they came in, so that the warnings come in the
document's order. The loop reports to `src/term/progress.rs`, which shows on
the terminal how far loading has got when it takes long, and another caller
may show it elsewhere; the line counts the diagrams for the load first, and
every load for the wait. Where the pager surely opens and standard error is a
terminal, the wait loads in the background instead, while `src/term/keys.rs`
reads keys with the terminal in a mode that keeps Ctrl-C a signal; Space or
Enter hands the loads still under way to the pager, and the mode, with any key
typed meanwhile, is gone before the pager or the shell takes the terminal.
That wait only measures a picture the pager may let go of
(`load_in_background`), which the pager decodes when the view comes near it;
should the document be printed after all, the pictures only measured are
decoded then (`decode_noted`).

The programs run in process groups of their own, which Ctrl-C from the
terminal does not reach, nor a signal sent to kiri alone. So one value,
`Guard` in `src/frontend/loads.rs`, decides who catches SIGINT, SIGQUIT,
SIGTERM and SIGHUP before the pager's screen does, for the whole run, and
nothing else in the frontends asks for `Platform::interrupt`, whose
default calls `Interrupt::catch` from `src/term/interrupt.rs`. Without a program drawing and without keys read,
nobody does and the signals end kiri at once. While kiri waits for loads
that a program draws, or reads Space and Enter with Ctrl-C still a
signal, the guard catches them: the loads stop, SIGINT first so that
`mmdc` can close its browser, their files are removed, and kiri then ends
by the signal that came. Once the loads have come, the guard is released,
so a signal ends kiri at once again, though it keeps its handlers, without
which the signals would do nothing while the documents are printed. It is
held while the loads the reader skipped go on into the pager, and gone
when the pager's screen catches the signals, from before its terminal is
raw until it has been restored and the programs it stopped have
closed, or until the screen fails to open, when
they end kiri again while the document is printed. In raw mode Ctrl-C is
the key `^C`, which quits. A signal that was ignored when kiri started, as
under `nohup`, stays ignored in all of it. When a diagram file drawn by a
program and documents waited for load together, there is still one
guard, so Ctrl-C stops the programs of both. A new diagram language is a
new entry in `LANGUAGES` in `src/typeset/diagrams/language.rs`, in a
module of its own as Mermaid's is, with a default command, a built-in
renderer or both; the rest follows from the entry.

## Terminal capabilities

What kiri knows of the terminal comes in on two planes, and the two are kept
apart. The **setup plane** runs once at the start. `src/term/` is the only place that talks to the terminal to
find out what it can do: size in cells and pixels (`TIOCGWINSZ`, or the cell
size from `CSI 16 t` where that has no pixels or inside tmux), whether the
text sizing and graphics protocols work, the background and palette colours,
and the terminal's name and version (XTVERSION). 24-bit colour, hyperlinks and
underline styles follow from either protocol working. Images need the graphics
protocol and a way to show them. kitty's way is Unicode placeholders, where
the terminal draws each picture at the placeholder cells. kiri assumes
placeholders when the graphics protocol works and the terminal is kitty 0.28
or later or Ghostty 1.0 or later, or when both protocols work, since text
sizing came to kitty long after placeholders. A query for the placeholders
shows only when a terminal rejects them, as zellij does; kitty and Ghostty
answer `OK`, and a terminal without the graphics protocol does not answer. The
probe asks it outside tmux, and the answer decides only the placed way: a
terminal that answers the graphics query and rejects the placeholders gets
images placed row by row, where no carrier wraps graphics. Any other terminal
that answers the graphics query gets alt text. Without the answers, 24-bit
colour can still come from `COLORTERM`, or from a DECRQSS answer that keeps a
colour set in 24 bits, and hyperlinks from `TERM_PROGRAM` or `VTE_VERSION`,
but inside tmux from tmux, below; underline styles come only from the probe.
`NO_COLOR` turns colours off in every mode. These variables come in as part of
`config::Environment`, read once at start-up with kiri's own, so the rules are
tested without the process environment. kiri asks nothing when it runs in the
background of its terminal, where raw mode would get it stopped.

**The profile** is what the setup plane makes. `profile` in
`src/present/profile.rs` is the only place that puts together what the terminal
answered, what carries it (tmux, from `tmux::Pane`) and the settings of the
run. It is a pair of halves:

- The **layout half** is `Capabilities` in `src/typeset/caps.rs`: the cell
  size, text sizing, whether images are drawn and how large, the graphics
  protocol's name, and who plays an animated image (the field `playback`).
  Layout and loads read it. Layout may not ask the terminal layer, so it gets
  plain data.
- The **sending half** is `Sending` in `src/present/adapter.rs` (the run's
  tag for its images, the compression effort, and the facts of the terminal
  that only sending needs, which the table of facts holds by its name: that
  zellij erases with spaces and pads a sixel to bands of six pixels, stops
  storing images past a limit and loses them on a resize). The adapter,
  chosen from the layout half by `src/present/chosen.rs`, has the facts of
  its sending: its model, how it knows a frame is drawn, its limits, how it
  draws, and how many bytes of images the terminal stores where it stops
  taking them past that, which the encoder's budget stays under. The encoder
  and the writer read them, and so do two readers outside the sending half:
  the state engine reads `redraws_on_focus` and `loses_on_resize`
  (`src/session/step.rs`), and the presenter reads `draws_by_row`.

Facts that depend on a terminal's name and version, or a carrier's name, are
rules in the table `src/typeset/facts.rs`, and `profile` reads them there. The
table is the one place that defines which terminal and which carrier a fact
holds for; `playback()` in `src/present/profile.rs` reads it and decides the
rest. A fact about tmux alone is matched by tmux's name, and `tmux 3.8a`
counts as 3.8. Each row records why it holds and whether it was measured.

`playback()` decides who plays an animated image. Where no image is drawn it
is `None`. A sixel terminal gets each frame from kiri (`Playback::Redraw`)
unless a carrier wraps graphics, as tmux does, and then none. A kitty
terminal plays its own (`Playback::Terminal`), unless its images are placed
row by row (zellij, which answers no animation command): then kiri draws each
frame (`Playback::Redraw`). A terminal that shows only the first frame, which
the table names as Ghostty, gets each frame from kiri
(`Playback::Redraw`), behind tmux too: a frame that redraws a picture's
cells is also bracketed through tmux's passthrough, unless the table shows
that the carrier buffers the update itself (`BuffersSynchronizedOutput`, which
holds for tmux from 3.7 on; the part on the presenter above tells how). tmux
3.8 was measured and 3.7 was not, as the row's `why` records.

The field is `None` wherever no image is drawn, and `profile` sets it so.

**The carrier** is what sits between kiri and the terminal, a `Carrier` in
`src/typeset/caps.rs`: its name (with the version, `tmux 3.8`), whether
graphics pass wrapped in its passthrough, whether text sizing, links and
synchronized output pass, how much it takes before it drops output, and whether
it drops what is sent while the pane is hidden. A carrier wraps an adapter's
bytes; it is not an adapter, so kitty behind tmux is kitty's adapter with a
carrier. `present/tmux.rs` does the wrapping, and only kitty's bytes are
wrapped.

**The contract** is in `src/present/adapter.rs`, and each adapter implements
it. Every adapter writes a row of an image (or of one frame of an animation),
releases what it caches, and defines how it knows a frame is drawn. A held
adapter, kitty's, is also a `Held` part: it sends an image, deletes it, checks
it, places it and plays its animation, and the terminal keeps the image under
an id that the cells point at. An inline adapter, sixel's, holds nothing and
writes each row with its pixels. The placed way is held too: a row is written
as blank cells, and each image in it is kept back as a piece (`Kept`), which
holds what places it and what takes it away. The presenter places the pieces
inside the update, right after their row (sixel's tiles behind tmux after it),
each under a number from its cell, and deletes a row's placements before the
row is written again. A sixel's piece is its tile's bytes, with nothing to
take it away (`away` is empty, as text written over a sixel removes it). A
placed piece has no bytes: it shows a crop of a held image, which the
presenter places through `Held::place_crop` and takes away through
`Held::unplace`. Sending an image again or deleting it takes all its
placements away, so the adapter reports which images that happened to
(`Held::take_unplaced`), and the presenter writes again every row that shows
one of them, not only the row that sent it. The writer asks once whether the
adapter holds images and reaches the held part only then. The contract also
names two kinds of traffic: a still image must arrive, and a frame of a stream
may be dropped for a newer one (`Traffic`). On sixel the writer asks for the
cursor's position after a frame of an animation, and until the terminal
answers, or for a second at most, the next frame waits: the frames that fall
due meanwhile are dropped, and the newest is drawn when the answer comes.

An inline adapter may also have a **preparing part**: what it makes of an
animation's rows can be made ahead, off the loop. The adapter hands out a
`Prepare`, plain data that the thread building the frames holds, and takes
what it made (`Slices`) into its own cache, pinning the frames of the
animation that plays. Sixel does this (`src/present/sixel/prepare.rs`), and
blocks prepare the cells of a picture (`src/present/blocks/prepare.rs`), so
that a frame is not encoded in the frame it is shown in; an adapter that
prepares nothing leaves the methods as they are. Preparing is not sending.
kitty prepares the still pictures near the view with a preparing part of
its own (`PrepareStill`), on the lane of the loads (`src/load/stills.rs`),
and the encoder keeps each prepared still until its placement is drawn. A
picture the terminal holds nothing of waits for its still, as empty cells,
and the frame is drawn again when it comes. A still that is not under way
(the share is full, or it failed) is drawn on the loop.

The **data plane** is the other one, while kiri sends. The encoder scales
the images and talks to the adapter, which talks to the terminal, through the
carrier. The terminal's answers (an image held, lost or drawn) go to the
encoder's ledger, which decides what to send again; the state engine decides
only what concerns the view, such as drawing again when the pane comes back.
No answer goes to layout.

Only the pager's loop changes the profile while kiri runs. When the window
changes size, it reads the new size (`fit` in `src/pager/mod.rs`) and asks the
cell size again through `present::cell_query`, which sets it with
`Effect::SetCells`; a changed window then lays out again. Detection does not
run again. The encoder never
changes the profile. This is a rule of review, not a test: a new change to
the profile while kiri runs goes through the loop too.

The device attributes answer, `CSI c`, shows whether the terminal draws sixel:
attribute 4 in it. The probe reads the first answer, the one from the terminal
kiri writes to. Inside tmux the first two count, tmux's own answer and the
wrapped one of the terminal outside, and sixel is named only when both list 4,
since tmux answers for itself whatever terminal shows its panes. Where the
wrapped query is skipped, no second answer comes and sixel is not named. The
protocol is then chosen in this order: kitty with placeholders where the
terminal has them, sixel where it lists 4, kitty placed where the graphics
query works, the placeholder query is rejected and no carrier wraps graphics,
and alt text for any other terminal that answers the graphics query. Sixel is
drawn wherever it is chosen, on any terminal whose attributes list 4, and with
`--mode sixel` where they do not. Behind tmux it is drawn where tmux reported
where kiri's pane is, each tile put at its cell through the passthrough
(below); without the place, as in a popup, its images stay alt text
(`Capabilities::draws_sixel`). `--doctor` lists the protocols found, the
adapter that sends the images and the carrier.

The placed way is kitty's graphics with each row of an image laid over blank
cells, for a terminal that answers the graphics query and draws no placeholders.
zellij is the first terminal measured to take it. The image is then a pixel
overlay: the cells under it are written blank, so the terminal's own selection
and search see no text there, and the links of the row stay over those cells.
The terminal never scrolls the screen on this way (`Capabilities::scroll` is
false): a terminal scroll would move the placements with the text, and a piece
placed again under the number its cell gave it would meet another one. It
answers no animation command either, so kiri redraws the frames of an animation
(`playback` is `Redraw`), each as a piece of its rows.

The limits of sixel, XTSMGRAPHICS, are asked in a second round, only when the
first answer names sixel in this way or `--mode sixel` forces sixel: kitty and
Ghostty do not take the queries, and kitty logs a parse error for each, so
with `--mode sixel` kitty logs them too. The second round ends on another
device attributes query and waits for it as long as the first. Behind tmux it
is wrapped in the passthrough, like the first round's graphics query.

Whether an image block, a paragraph of only an image, shows its picture or
its alt text is chosen from these capabilities by `resolve` in
`src/typeset/rendition.rs`. The block offers the ways it can be shown, its
renditions, in the order it prefers them: its picture, then its alt text.
`resolve` takes the first that the terminal shows and that is loaded, or has
something to stand in for it while it loads, such as the old picture dimmed;
the text layout lays the block out as that one
(`src/typeset/layout/image_block.rs`), and `Layout::placed` sizes the picture
from the same images. A rendition is something the layout lays out in its own
way, not an image protocol: which protocol carries a picture's bytes is the
terminal layer's choice. Images and formulas in a line, diagrams and reading
mode still choose as before.

Inside tmux, the probe's graphics query goes wrapped in tmux's
passthrough, and only kitty's answer to it comes from kitty; tmux answers
the rest itself. The limits of sixel go through the passthrough too, when
the terminal outside answered the first round, so they are the terminal's
and never tmux's own. Detection first asks tmux, with `tmux display-message`,
for the terminal outside, the pane's `allow-passthrough`, whether
tmux passes OSC 8 links on (the `hyperlinks` terminal feature) and where the
pane starts on the client's screen (`Carrier::place`; none in a popup,
which has no `TMUX_PANE`), and turns
`allow-passthrough` on when it is `off`, as `kitten icat` does. In ansi mode
detection asks tmux nothing, and the pager readies it for a copy alone
(`term::ready_copy`). Links
are then drawn exactly when tmux passes them, whatever the terminal
answers: `TERM_PROGRAM` and `VTE_VERSION` inherited from outside tmux show
nothing about tmux. The capabilities then carry a `Carrier` for tmux, which
records that its graphics are wrapped, and the writer the output goes through
(`term::wrapped`, and the pager's screen) wraps each graphics sequence on its
way out, and consecutive ones that come in one write, as a frame of the
pager's does, share a passthrough, so the renderers write the same bytes
inside tmux as outside it.

Sixel is the exception: tmux writes a passthrough wherever it left the
terminal's cursor, and keeps the plain cells until the end of its read, so a
sixel among the cells would land in the wrong place or be erased by them.
Behind tmux the sixel adapter writes a row's blank cells and keeps its tiles
back (`Adapter::take_kept`; a kept piece may also carry the bytes that take
it away, which a sixel does not need, as text written over it removes it, or
instead of bytes hold what it shows, a `Crop` of a held image that the
presenter places itself, under a number from its cell); the presenter ends the
frame's update, resets the scroll region, which makes tmux 3.6 send the cells
it holds, and sends the tiles of every window row the frame wrote, each in a
passthrough of its own with a move to its cell: the pane's place, the row and
the column added up (`present/presenter/placed.rs`,
`present::tmux::place_sixel`). tmux 3.8 redraws each row an update touched,
whole (3.7 is not measured), so a row's tiles go again whenever any of it is
written; the bars on those rows are written again after them. Where the pane
moves without an event (a swap with a pane of its size, `rotate-window`), or
tmux erases the pictures without moving it (the end of copy mode), tmux hooks
set by `term::tmux::Hooks` run `kill -USR1`, the screen's handler sets a flag,
and the pager treats it as Ctrl+L: the pictures are lost, the place is asked
once and the page is drawn whole there. The hooks go when the screen drops; a
hook signals only a process that `ps` names as it names kiri's own. A pane
that tmux reports as hidden behind a zoomed pane (`PaneView::hidden`) gets no
frame, so no picture lands on the pane in front, and the next signal draws the
page whole. The terminal does not scroll the screen there. Print mode has no
frame to place tiles in, so a run that surely prints draws no sixel behind
tmux and shows alt text (`plan::for_printing`). The route reads the same
predicate (`Capabilities::sixel_through_carrier`) to page:
`plan::for_placed_sixel` turns `auto` into `always` for every route but
standard input, once the capabilities exist, so the pager opens for every
document there; `never` and `-P` still print. `--mode sixel` finds tmux as
`auto` and `kitty` do.

tmux drops output for a client that cannot keep up, and the images in it
with it. Through tmux the encoder therefore notes the images it sends in its
ledger, and after printing, `src/term/check.rs` asks the terminal about them
with a virtual placement each, which kitty and Ghostty answer with
`ENOENT` for an image they do not hold; the encoder sends those again, a
few times at most, as its ledger counts. The pager writes the same
checks once the reader has rested for 300 ms after a frame that sent images,
and the terminal's answers come among the keys. tmux also drops what goes to
a pane it does not show, so the ledger keeps which of the images sent kitty
has not answered for: those cut when the pane went, and those sent while it
was gone. And it types an answer into the pane that is active when the answer
comes, so kiri asks tmux first whether that is its own pane
(`src/pager/away.rs`). What may not be asked, and what is not answered within
5 s, waits for a later rest. The size of the cells goes the same way when tmux
does not know it.
When focus reporting shows that the pane is back, the images kitty has not
answered for are sent again as they are next shown, and the frame is drawn
whole; when kitty answered for all, nothing is sent again (`src/pager/away.rs`). The state engine decides only when
to ask, and names no image.

Terminals also drop images on their own when they hold too many, with or
without tmux, so the pager asks again when the reader stops: 300 ms after
the last key that moved the view, when a layout is shown anew, or when the
focus comes back. Then it checks the images in view that the ledger holds as
sent, and sends again those the terminal answers it lacks. Nothing is asked
on sixel. kitty 0.48.2 showed such an image only after more output,
so the pager then writes a cursor move in a write of its own, a turn later.

tmux passes kitty's graphics on as they come, but draws the cells of a
synchronized update only once the update has ended. An image that replaces
another, such as each step of the turning mark while an animation's frames are
made, would leave its cells blank for that while if the old image were deleted
in the same frame, as it is outside tmux. Through tmux, for every terminal
behind it, Ghostty included, the old image is therefore deleted later: after
the update kiri asks tmux where the cursor is, which tmux answers itself, to
the pane that asked, whichever pane is active. Its answer means that it has
taken in the new cells. In copy mode, or with its window not shown, tmux
answers but drops the delete, so the delete is written once more when tmux next
says that kiri's pane is the active one. Should no answer come, the old image
goes with the next frame after a new layout, a redraw or the pane coming back,
and at the latest when the pager quits.

`kiri --doctor` reports what detection found, the profile's adapter and
carrier, and where each setting came from. `src/term/` and `src/config/` hand it the detection, the
settings and the file paths; `src/doctor.rs` checks which files exist and
writes it all as a Markdown document, which kiri renders like any other or
writes as it is into a pipe.

## Terminal features used

| Feature | Escape sequence | Written by | Used for |
|---|---|---|---|
| Text sizing | OSC 66 (kitty 0.40+) | `src/present/kitty/text.rs` | Headings in a larger font; without it, headings as images |
| Graphics | APC `_G` | `src/present/kitty/graphics.rs` | Images and diagrams, later formulas |
| Unicode placeholders | U+10EEEE with graphics | `src/present/kitty/graphics.rs` | Images that scroll with text, work in pagers and tmux |
| Protocol queries | OSC 66 tests, APC `_G` queries (the graphics query, and one with `U=1` for placeholders) | `src/present/kitty/query.rs` | Finding out whether kitty's protocols work, and whether the terminal rejects placeholders |
| Sixel | DCS `P1;P2;P3 q` … ST; ESC 7, ESC 8; ESC M | `src/present/sixel/` | Images on terminals that draw sixel and not kitty's placeholders: one slice of cell height for each image row, so the presenter's row-by-row rewriting works on them; the encoder is pure, and sixel's adapter, `src/present/sixel/adapter.rs`, puts each slice over blank cells between a saved cursor and its restoring; printed rows with a sixel are written after `\n ESC M` (in zellij `\n\n ESC M ESC M`) |
| Block characters | SGR colours with Unicode block characters; no escape sequence of their own beyond them | `src/present/blocks/` | Pictures on terminals that draw no image protocol: each cell of a picture is a character of a set and two colours, found by `src/present/blocks/encode.rs`; the set depends on the terminal (`Fact`s in `src/typeset/facts.rs`) and links go through `src/present/cells.rs`. See [block-images.md](block-images.md) |
| Hyperlinks | OSC 8 | `src/present/cells.rs` | Clickable links, also over the cells of an image |
| Clipboard | OSC 52 | `src/present/clipboard.rs` | Copying a link's URL and a code block's text, at most 512 KiB of it |
| Text attributes and colours | SGR | `src/present/output.rs`, `src/present/kitty/graphics.rs` | Bold, italic, colours; the id of the image a placeholder shows, as its foreground colour |
| Styled underlines | SGR 4:x, SGR 58 | `src/present/output.rs` | Heading underline styles; the curly underline of reordered text in reverse video; the dashed underline between table rows in the border colour |
| Cursor movement, erase | CSI C, CSI K, CSI H, CSI 2J, CSI X | `src/present/output.rs` | Backgrounds beside scaled headings and across the width; the pager's rows; erasing what a panel or the warning line covers below the top row of a large heading; a pager frame drawn whole |
| Line erase | CR, CSI 2K; CSI B, ESC 7, ESC 8 | `src/term/progress.rs`, `src/present/kitty/query.rs`, `src/present/output.rs` | Wiping the progress line; erasing the rows the text sizing tests drew; the rows a pager frame rewrites |
| Alternate screen, cursor | CSI ?1049h/l, CSI ?25l/h | `src/term/screen.rs` | The pager's screen of its own |
| Focus reporting | CSI ?1004h/l; CSI I, CSI O | `src/term/screen.rs`, `src/present/keys.rs` | Notifying the pager that its tmux pane is shown again, and, with sixel, that the terminal may have drawn its window anew and lost some of what kiri drew |
| Mouse reporting | CSI ?1000h/l, CSI ?1002h/l (motion while a button is held, which drags the help's bar and the contents bar's border), CSI ?1006h/l; CSI < … M/m, CSI M | `src/term/screen.rs`, `src/present/keys.rs` | The wheel scrolling the pager, also inside tmux; a click following the link under it or copying the code block; in reading mode, a click selecting a band and the sideways wheel scrolling it |
| Synchronized output | CSI ?2026h/l; CSI r (behind tmux, the reset that makes tmux 3.6 send the cells it collected, before a wrapped end of the update or the placed sixel tiles; in zellij it also ends the region set for a picture row near the bottom); CSI 1;2 r (in zellij, a region of the first two rows, set above a picture row near the bottom, so that the two-row move after it does not scroll) | `src/present/output.rs`, `src/present/presenter.rs`, `src/present/tmux.rs` | Pager frames without flicker; behind tmux before 3.7, the frames that redraw a playing picture's cells, bracketed through tmux's passthrough as well |
| Cell size query | CSI 16 t; the answer CSI 6 ; height ; width t | `src/present/kitty/query.rs`, `src/present/cell_query.rs`, `src/present/keys.rs` | The cell size in pixels where the window size has none, and inside tmux, where the window's may be tmux's guess: asked at start, and by the pager when the window changes size, so that it follows a new font size. The pager behind tmux asks tmux first (`client_cell_width`), and the terminal only when tmux does not know and the answer reaches kiri's pane |
| Cursor position report | CSI 6n; CSI row;col R | `src/present/answers.rs` (the query), `src/present/output.rs` (after a frame), `src/present/keys.rs`, `src/term/probe.rs` | The probe's tests, and pacing a sixel animation: the query goes after each frame, and the next frame waits for the report. Behind tmux the query also follows a frame that replaced images: tmux answers it once it has taken in the cells, and the images they replaced are then deleted. No frame waits for that report |
| Generic queries | OSC 10, OSC 11, OSC 4, CSI > q, CSI ? 2;4;0 S, CSI ? 1;1;0 S, DECRQSS after SGR 38;2, CSI c | `src/term/probe.rs` | Foreground, background and palette colours, terminal version, the widest sixel and the number of its colour registers, whether a colour set in 24 bits is kept, end of the answers; sixel support, read from the attributes in the answer to CSI c |
| tmux passthrough | DCS `tmux;` … ST, with each ESC doubled; inside it, CSI H before a sixel tile | `src/present/tmux.rs` | kitty's graphics, sixel tiles at their cells of the client's screen, the probe's graphics query, and the probe's and the pager's cell size queries, through tmux to the terminal outside |
| Animation | APC `_G` `a=f` (a frame and its gap), `a=a,r=1,z=` (the first frame's gap) and `a=a,c=1,s=3,v=` (play from the first frame), `s=1`, `c=` (stop, show a frame) | `src/present/kitty/graphics.rs` | Animated GIF, WebP and APNG, which kitty plays itself after it has every frame and the reader has started it; Ghostty ignores them, so kiri sends each frame as an image of its own |
| Shade behind the help | APC `_G` `a=t` (one black, partly transparent square), `a=p` with columns, rows and a negative `z`, and `a=d,d=I`; only where `places_bands` is true | `src/present/kitty/graphics.rs` | The pictures and reading-mode pages round the help's frame darken; text in the text layout is dimmed with SGR 2 as before |
| Image checks | APC `_G` `a=p,U=1` and `a=d,d=i` with a placement id | `src/present/kitty/graphics.rs` | Whether kitty behind tmux holds the images kiri sent |

Sequences that only kitty's protocols define live under `src/present/kitty/`: text
sizing, graphics, Unicode placeholders and the queries that detect them.
Sixel's live under `src/present/sixel/` and tmux's passthrough in
`src/present/tmux.rs`; `tests/it/guard_sequences.rs` keeps each protocol's
in its place. `src/term/probe.rs` sends kitty's queries along with the
generic queries it spells out itself, except the cursor position's, whose
query it takes from `src/present/answers.rs`. OSC 8 hyperlinks, SGR
attributes, underline styles and cursor movement are general terminal features that `src/present/output.rs` writes
itself (links through `src/present/cells.rs`); for scaled text it calls `src/present/kitty/text.rs`, and for images
`src/present/encoder.rs`, which sends and deletes them (with the ledger in
`src/present/ledger.rs` of what the terminal holds). Both reach kitty
through the contract of `src/present/adapter.rs`, by one adapter that
`src/present/chosen.rs` chooses by the terminal's graphics, that the
encoder owns and that it lends to the writer and, for the help's shade,
to the presenter: kitty's adapter,
`src/present/kitty/adapter.rs`, writes the rows of placeholders, places the
bands and the shade, and sends, deletes and checks the images with the
sequences of `src/present/kitty/graphics.rs`; sixel's adapter,
`src/present/sixel/adapter.rs`, holds nothing and writes each row's sixels
over blank cells with `src/present/sixel/row.rs`. The contract names how an
adapter knows a frame is drawn (`FrameSignal`: kitty's answer, and for
sixel the answer to a query for the cursor's position, which the writer asks
after a frame of an animation) and distinguishes a still image from a frame of
a stream (`Traffic`), so that the frames that fall behind are dropped.
Underline styles began in kitty but are now common; kiri uses them only when
the probe finds kitty's protocols or `--mode kitty` asks for them.

## Modules

kiri is one crate. Its code is in five parts, and every part is a module
of the crate, not a crate of its own. Each of the three engine parts is
one top-level module, `src/typeset/`, `src/present/` and `src/session/`,
whose public surface is exported from its root and whose inside is
private. Below them is the base, `src/base/`, and above them the platform,
`src/main.rs`, the frontends in `src/frontend/` and the rest of `src/`
outside those four directories.

### The five parts

- **The base, `src/base/`:** pieces of code about nothing of kiri's own,
  such as the rule that picks what a cache lets go of. It uses no other
  part and does no I/O, and every part may use it.
- **The typesetting engine, `src/typeset/`:** pure given its resources;
  the fonts, for one, are passed in. It owns the document model, parsing
  and the input formats, the themes and the look, both layout engines (the
  cells and reading mode), and the images and diagrams that it draws from
  data it is given.
- **The terminal layer, `src/present/`:** pure and sans-IO. It turns what
  is shown into bytes for an `impl Write` (`kitty/` and the encoders) and
  decodes keys and the terminal's answers to the probe. It makes no system
  calls.
- **The state engine, `src/session/`:** pure. It holds the pager's state
  and its decisions, and the components and panels that the pager is made
  of.
- **The platform:** `src/main.rs`, `src/frontend/` and the rest of `src/`
  outside the three part directories. It owns all the I/O: the command line
  and the settings files, the frontends (interactive and print), the work
  runner (threads, programs, watchers) and `term/`, where kiri talks to the
  terminal. `main.rs` reads the command line and starts the frontends,
  which wire the parts together. [The pager's loop](pager-loop.md) shows how
  the keys, the background work and the drawing meet.

Each part uses only the parts above it in this list: the base uses none,
the typesetting engine uses only the base, the terminal layer uses the base and
the typesetting engine, the state engine uses those two and the terminal layer,
and the platform uses all four. A
mixed module (`images`, `diagrams`, `pager`, `config`, `term`) has code in
two parts, so its pieces follow this rule one by one. The guard test allows
no exceptions to the rule today, and none remain inside a mixed module
that it cannot see.

### Every module

[docs/module-map.md](module-map.md) lists every file of `src/` with one sentence on what it
is, under its part and its directory. It is made from the `//!` documents of
the files (`make module-map`), so it cannot differ from them, and the whole
description of a module is the document at the top of its file. A file that
is only test code has no row; it is named as "Tests:" on the row of the file
that declares it.

### Exceptions to the direction

The guard test allows no exceptions. `tests/it/guard_direction.rs` fails on
any crossing between files: non-test code uses only its own part and the
parts above it in the list of parts, and `make check` fails on every
crossing. A file's part is its directory's, and a reference into a mixed
platform module (`images`, `diagrams`, `pager`, `config`, `term`) from a
part above the platform is a crossing too. The rules cover non-test code
only: test modules may use any part.
`tests/it/guard_lines.rs` keeps the state engine from finding places in the
lines of a layout. It holds the list of the files of the state engine that
still read the spans of a line, each with its reason: `animation.rs` and
`frame.rs` read them to draw, and no file asks a span for a place of the
document. A file that reads them and is not on the list fails `make check`,
and so does a listed one that no longer reads them. No file of the state
engine reads the block of a line or takes reading mode's bands or pages
from the lines; it asks the map.

The test reads files by directory, so it would not see a crossing inside a
mixed module, the pieces of a file that reach another part. There is none
now: the profile, which was one, moved to `src/present/profile.rs` with the
run id and the `Passthrough` value passed in.

### Where a new thing goes

New code goes where `docs/module-map.md` and this table put it. When they
have no place for it, it goes in the module closest to what it does, with a
ledger entry (AGENTS.md, "Ledger"). A hub file, one of those that `CAPS`
in `tests/it/guard_line_caps.rs` lists, takes it only when nothing else
fits, and its cap rises in the same commit.
**No path yet** means that the work named creates the place; until then,
the same holds.

| A new… | Goes in |
|---|---|
| command-line option | `src/cli.rs`, and the setting it sets in the registry in `src/config/` |
| startup decision, such as whether a run pages | `src/session/plan.rs`, made by the startup plan; take what it needs from the terminal as values |
| key or action | an entry in `COMMANDS` in `src/session/commands.rs`, and the pager's answer to its action |
| what `c` and Enter copy, and the message after it | `src/session/copy_code.rs`, the methods of `State` that answer `Action::Copy`; what the screen shows while the message is up is in `Told` |
| limit or change of what goes on the clipboard | `src/present/clipboard.rs` |
| what of a block can be copied | a method of `Block` in `src/typeset/model.rs` (`code_to_copy`, `copyable`), which the stops, the icon and the box ask |
| stop of Tab | a `Kind` in `src/session/links.rs`, made from `src/typeset/targets.rs` or the layout |
| modal, or anything else over the document that takes keys before it | a `Card` in the deck in `src/session/deck.rs`, with its answers to keys, the pointer and Escape; never a field of `State` |
| setting | its entry in `src/config/registry.rs`, which names its key, its effect and its medium |
| what the pager does when a setting changes while it runs | `src/session/settings_change.rs`, by the effect class of the setting |
| use of a file, the network or a program | for an image or a drawn diagram, a `Job` (`src/load/jobs.rs`) that `Loads` starts through the `Runner` of `src/load/runner.rs`; for work whose result is not an image, such as the reopen of a PDF when its file changes (its first open is asked for and waited for in `src/frontend/pdf/opens.rs`, and among several files, one that comes after the pager has opened is received by `src/frontend/pdf/late.rs` and taken in by `src/session/arrivals.rs`), a `Job::asking` that `Loads::ask` starts under an `ImageKey::Answer`, which `Loads::poll_answers` gives back and `Loads::forget` and `Loads::halt` stop; no path yet for the trust policy, a `Policy`; until then `src/load/`, `src/frontend/loads.rs`, `src/images/pipeline.rs`, `src/diagrams/external.rs` or, for watching a program, `src/child.rs` |
| block type or input format | the methods of `Block` in `src/typeset/model.rs` (`contents`, `own`, `is_of_document`, `kind`), with one `match` for each layout, in `src/typeset/layout/mod.rs` and `src/typeset/reading/page.rs`, and one in the image plan (`src/typeset/images/plan.rs`) when the block has an image to load, as `PdfPage` does, with a job kind in `src/load/jobs.rs`; an input format: a row of `INPUT_NAMES` in `src/typeset/input.rs`, an arm in each method of `Input` and in `Input::parse`, and its parser, when it is new, in `src/typeset/parse/`; in reading mode a module per block type in `src/typeset/reading/page/`, made by reading mode's block modules; the blocks without one yet, such as paragraphs, stay in `page.rs` |
| diagram language | `src/typeset/diagrams/`: a file and one entry in `language.rs`; a program that draws it is run by the platform |
| image format | the decoder in `src/typeset/images/decode.rs` |
| theme or look setting | `src/typeset/theme/` |
| warning | a `Diagnostic` in `src/typeset/diagnostic.rs`, with a code of its own: where it came from, its kind and its text; one about an image or diagram is made in `src/typeset/images/warnings.rs` |
| mark on a laid line or span that a painter or the map reads, such as the row of a code box or the copy icon | a field in `src/typeset/style.rs`; a `Line` stays within the size its test pins |
| thing drawn over a reading-mode page without laying it out again | `Overlay` in `src/typeset/reading/page/overlay.rs`, with the place the page keeps for it, such as `CodePlace` in `page/code.rs` |
| icon drawn in reading mode | its outline in the table of `src/typeset/reading/octicons.rs`, and in `notices/extra.md` |
| thing a layout shows only where the pager turns it on | a field of `Inputs` in `src/typeset/inputs.rs`, set in `src/frontend/pager.rs` |
| highlight, or anything else that changes from frame to frame | a `Highlight` (`src/typeset/layers.rs`): a range of the document, what it means and a `z`, which the state engine puts in the list that `stack` makes in `src/session/layers.rs` and the engines paint (`src/typeset/layout/layers.rs`, `src/typeset/reading/layers.rs`); nothing new in `marked` |
| bringing something into view | `reveal` in `src/session/reveal.rs`, with a `Show` for how it is to be shown |
| work that goes on in the background while the pager is open, or draws all the time, such as video | first its answers to the questions in [Adding a video](pager-loop.md#adding-a-video); the work itself goes where the row on files, the network and programs says |
| state that each view has of its own, such as its search, selected link, edition or the contents bar's place | a field of `DocumentState` in `src/session/document.rs` (`BarPlace` for the bar's); what the views share stays in `State` |
| state that has to survive a reload | a place that `Align` (`src/typeset/align.rs`) aligns, kept with its version in a `Held` (`src/session/edition.rs`), and moved in `State::realign` |
| panel, such as help or a file list | a `PanelKind` variant in `src/session/panels/mod.rs`, with its title, its width and its text in `panels::lines` (the help's is `panels/help.rs`), and its key answer in `src/session/deck.rs`; the loop lays it out through `panels::lines` in `src/pager/layouts.rs` |
| feature of the pager | a file of its own in `src/session/`, never a new branch in `src/pager/mod.rs` |
| reading the settings or the theme at run time, or another file of the settings to watch | `src/frontend/resolve.rs`, through `Platform`; what they resolve to is in `src/config/` |
| way to show the files given, such as a server | a file of its own in `src/frontend/`, as `pager.rs` and `print.rs` are, reaching the files, streams and terminal through `Platform`; never in `frontend/mod.rs` |
| way to show an image block that the layout lays out in its own way | a kind of rendition in `src/typeset/rendition.rs`, with the terminals that show it and its place in an image's offers, and its branch in `src/typeset/layout/image_block.rs`; an image protocol is not one: its bytes go where a terminal feature's do |
| terminal or image protocol, such as sixel, blocks of characters or iTerm2's | an adapter in `src/present/` that implements the contract of `src/present/adapter.rs` (`Adapter`, and `Held` when the terminal stores the images it is sent), with its escape sequences in the protocol's folder (`src/present/kitty/`, `src/present/sixel/`) and a row in `PROTOCOLS` of `tests/it/guard_sequences.rs`; never a branch in the writer or the encoder |
| grid of cells, as a table or front matter has it | `src/typeset/grid.rs`, built there from the document model for both layouts, never in one layout alone |
| place in a document (never a line number or the address of a page) | `Pos` in `src/typeset/position.rs` |
| where something is shown on the screen, or what is at a cell of it, or how tall a layout is | `locate`, `hit` and the other queries of `Laid` in `src/typeset/laid.rs`, answered by the `Map` of `src/typeset/locate.rs`; a line, a column or a pixel never leaves the engines |
| link that can be followed | its kind in `Goes` in `src/typeset/targets.rs`, and what following it does in `src/session/follow.rs` |
| the headings of a document as a list, or the heading a line is under | `src/typeset/contents.rs`, made from `targets.named`, never by parsing again; the level and text come from the block at the place, and for a heading in a block of HTML from `Named::inner`, which `targets()` reads |
| something to search or select in a document, such as its text, its links, its code blocks or its embeds | `src/typeset/text.rs`, or `src/typeset/targets.rs` for links, code blocks and embeds, made from the model and not from a layout |
| terminal feature | the I/O in `src/term/`, the bytes in the terminal layer (`src/present/`), and kitty's own sequences in `src/present/kitty/`; what concerns how images are shown is a fact or an operation of the contract in `src/present/adapter.rs`, not a branch on the terminal's name |
| piece of code that a second module needs | a module of its own, named for what it does, in the lowest part that every user may use ("The five parts", above); it moves there when the second user comes, never before. Not a `utils`, `common` or `helpers` module: its first sentence in the module map could not describe what it is for |
| piece of code about nothing of kiri's own, such as a cache that drops the least used entry | `src/base/`, below the typesetting engine: every part may use it, it uses no part and does no I/O, and each file holds one such piece; the folder is made, with `budget.rs`, the rule that picks what a budget of bytes lets go of |

### What `main.rs` is

`src/main.rs` is the binary's entry point: some 200 lines, with the
command line in `src/cli.rs`. It implements `Platform` for the process
(`Real`), reads the command line and hands its options to the frontends in
`src/frontend/`, which resolve the settings through the platform
(`resolve.rs`), at the start and again when the configuration file changes
while the pager is open, open files and standard input, have one route in which a
single file is the special case of several, print documents, start the
pager, and load the images and diagrams and reload files for the pager; and
it calls `src/reports.rs` for `--doctor` and the `--list-` options. It also makes
the run's one `Fonts` with `load::fonts::system`, and the frontends reach it
through `Platform::fonts`. The decisions made at start need no I/O, and
they are in `src/session/plan.rs`. It is meant to stay as little as this.
The settings, and so the configuration file, are read before the files are
opened. Before the frontends moved, the files, and all of standard input,
were read first; the order shows only when `KIRI_CONFIG` names standard
input.

## Builds

The default build, `full`, has every Cargo feature; a build without
default features (`--no-default-features`) is the minimal one. `full`
adds the image formats the `image` crate decodes cheaply (BMP, ICO,
TIFF, QOI, PNM and TGA), the `mermaid` feature, which draws Mermaid
diagrams with merman inside kiri, and the `pdf` feature, which brings in
hayro to draw PDF pages. The minimal build shows PNG, JPEG,
GIF, WebP and SVG, draws formulas, and draws Mermaid only through an
external command: one the configuration file gives, or `mmdc` when kiri
finds it. Both
builds take the same options and settings.

## Choices

- **Rust:** one fast binary with no runtime, and mature crates for each part:
  comrak (Markdown), syntect and two-face (syntax highlighting: syntect's
  engine, two-face's grammars and themes), image and resvg (raster and SVG
  images), csv (CSV and TSV files), rustix (terminal modes and pager
  input), merman (Mermaid diagrams), RaTeX (formulas).
- **RaTeX for formulas:** a Rust port of KaTeX that merman already
  brings for its math. It draws a formula in milliseconds, with KaTeX's
  fonts built in as paths, so it needs no fonts or network. The minimal
  build has it too, for formulas: it adds about 3 MB to its stripped
  binary (14.3 to 17.2 MB), and next to nothing to the full build, which
  had it for merman's math already.
- **merman for Mermaid:** a Rust implementation of Mermaid that checks
  its parsing, layout and SVG against Mermaid's own, so diagrams look as
  GitHub draws them. It draws a diagram in milliseconds, needs no fonts,
  files or network, and its SVG goes through the resvg kiri already has.
  It adds about 24 MB to a stripped binary. Its ELK layout is EPL-2.0,
  its math may bundle OFL-1.1 font data, and the CSS crates it brings
  (cssparser, cssparser-macros, selectors, dtoa-short) are MPL-2.0, all
  accepted; their notices must go with distributed binaries, MPL-2.0's
  with where to get the source. mermaid-cli (`mmdc`), Mermaid itself
  in a headless Chrome, takes about a second a diagram and about 1.1 GB
  with Node and Chrome, so it is the minimal build's renderer and a
  configured choice rather than the default. mermaid-rs-renderer was
  left out: its layout has visible errors, and it keeps process-wide
  mutable state and writes a font copy to the user's cache directory.
- **Text first:** the alternatives were rendering the whole document as an
  image, through a headless browser or a custom layout engine. Both look
  closer to a browser but lose text selection, search and the terminal font,
  and the browser route adds a heavy dependency and seconds of start-up. They
  remain possible later as backends.
