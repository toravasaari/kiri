# PDF pages

`kiri file.pdf` shows the pages of a PDF as pictures in the terminal, one
under the other in a column that scrolls.

![The second page of kiri's example PDF in kitty](assets/pdf-example-page.png)

It is a quick look that saves opening a PDF reader, not a replacement for
one: you can search the text with `/`, but not select it. A link can be
clicked, or chosen with Tab and followed with Enter. `A` changes how the links
are marked; see [PDF links](config.md#pdf-links).

To try it, open [the example PDF](../examples/S11a-pdf.pdf). Its first page
lists what to try:

```sh
kiri examples/S11a-pdf.pdf
```

The first half of this page is for reading a PDF. The second half tells why
kiri starts a second kiri to draw the pages: a PDF of a few kilobytes can keep
the drawing busy for over a minute, and another can ask for 13 GB of memory.

## Reading a PDF

A PDF needs a terminal that draws pictures. These are the keys of a PDF given
alone; [among other files](#a-pdf-among-other-files) some differ.

| Key | What it does |
|---|---|
| `z`, `Z` | Zoom in and out. At 100 % a page is its natural size, and never wider than the window |
| `v` | Zoom once so that one page fills the window |
| `V` | Back to 100 % |
| Space, `b` | From the top of a page to the top of the next or the previous one. A page taller than the window takes several presses, so nothing of it is skipped |
| `PgDn`, `PgUp` | A window down or up |
| `:12` and Enter | Go to the top of page 12. Backspace goes back to where the reader was |
| `/`, `n`, `N` | [Search the text](#searching), and go to the next or the previous match |
| `r` | Read the PDF again |

[Zoom](config.md#zoom) tells the steps of the zoom and its setting.

The status line shows the page and the number of pages, such as `7/10`. With
parts of two pages in view, it counts the one with the larger share of itself
visible, and the upper one when they are even. `v` zooms to that same page.

A page that is not drawn yet is an empty box of the right size.

The PDF's bookmarks are listed in the [contents bar](config.md#contents-bar),
which a PDF without bookmarks does not have.

When the file changes, `r` reads it again, and so does kiri by itself with
`--follow` ([Follow](config.md#follow)). The status line shows `reloading…`
until the new version is open, and the old pages stay until then. If the new
version cannot be opened, the status line shows why and the old pages stay.

While the status line shows `reloading…`, a page that is not drawn yet stays an
empty box. After a reload that failed, such a page is still drawn if the file
is still the one whose pages are shown; if it is another one, the page shows
`the file changed, reload`.

### Searching

`/`, a word and Enter goes to the first match from the top of the view on. Each
match on a page has a see-through box, and the one you are at a frame as well.
Esc takes the boxes away. Page 12 of the example PDF is made for trying this.

The text is read only when you search, so a long PDF takes a moment. The status
line shows `searching… 120/1000`, the pages read so far, until there is a match
to go to, and then `/word 3/12+`: the `+` means that there may be more matches
than the 12 found, and it goes when all pages are read. You can go on reading
meanwhile. Esc stops the search, and `n` goes on with it.

- **Case** is treated as [in any document](config.md#search-case).
- **Words broken over lines** are found: `classification` also where the page
  has "classi-" and "fication" on two lines, and `reading room` where the line
  ends between the words. Each line has its own box. A match does not go on
  from one page to the next.
- **The order** of the matches on a page is the order in which the file draws
  its text. Most files draw a column to its end before the next one, and so
  `n` goes. In a file that draws two columns a row at a time, or has them very
  close to each other, a phrase that is broken over two lines of a column is
  not found. A phrase on one line is.
- **What is not found:** text that is rotated or in a vertical writing mode, text
  read from right to left, such as Arabic and Hebrew, text that is only a
  picture, as on a scanned page without a text layer, and letters for which the
  file does not give the characters.
- **A page that cannot be drawn** may still have matches. They are counted and
  `n` goes to them, but there is no page to draw a box on.

kiri keeps at most 100,000 matches, all PDFs together. The `+` then stays, and
the pages after that are not searched. It keeps 64 MB of the text it has read;
beyond that, the pages farthest from the view are read again for the next word.
Each band of four rows of a page, counted from its top, shows at most 8,000 boxes
of matches, and 100 of the match you are at. The fullest page measured, of dotted
lines, had 6,438 matches of one character in all, so only a page made to be slow
should lose any boxes.

`kiri --paging never file.pdf` prints the pages into the terminal instead of
opening the pager, and by default so does a PDF short enough to fit in the
window. Ctrl-C stops the printing. A page that cannot be drawn is reported on
standard error as well as in its place.

If opening takes more than a moment, kiri shows `kiri: opening the PDF…`, and
Ctrl-C stops the wait.

A PDF can also come through a pipe, as in `curl … | kiri`. It is printed, and
opens in the pager with `--paging always`, as
[Paging](config.md#paging) tells. kiri holds all of it in memory, up to 1 GB,
and cannot read it again with `r`.

## A PDF among other files

```sh
kiri notes.md report.pdf
```

PDFs can be given with other files, and each has its pages under its header.

**Opening.** The PDFs are opened side by side. The pager waits for them 100 ms
at most, all together. A PDF that has not opened by then has `opening the PDF…`
at its place, and its pages, or why there are none, take that place when they
come. What is at the top of the view stays there. With `--paging auto`, a PDF
still opening counts as longer than the window. Printed, each PDF is opened
when its turn comes.

**In the pager:**

- The status line has the file's number in brackets, `report.pdf [2/3]`. While
  the page that shows most is of the file named there, its number, such as
  `7/10`, is in place of the percent.
- `:12` goes to page 12 when the status line names a PDF, and to line 12 of
  any other file. On a PDF that has not opened it shows
  `the PDF is still opening`.
- Space, `b`, `PgDn` and `PgUp` scroll a window, and `v` does nothing. `z`,
  `Z` and `V` zoom, in reading mode the text too.
- Links and `A` work as in a PDF alone. A link to a page goes to a page of the
  same PDF.
- The contents bar lists each PDF's bookmarks under its file. They are read
  only while the bar is shown, first those of the file at the top of the view.
- Nothing is read again, so `r` and `--follow` do nothing. A page drawn after
  its file has changed can show `the file changed`, and stays so until kiri
  is run again.

**Workers and memory.** Each PDF has its own
[worker](#why-the-pages-are-drawn-in-a-process-of-their-own), and at most four
live at once. When another PDF needs one, the worker that has been idle the
longest ends, and a new one is started when its PDF needs it again. So with
more than four PDFs, a file rebuilt while you read may show `the file changed`
for good. The memory limit is for each worker: four hostile PDFs may take four
times [`max_worker_heap`](config.md#worker-heap), 8 GB by default.

**What fails.** A PDF that cannot be opened has the reason at its place, and the
other files are shown. The reason also goes to standard error, and kiri ends
with a failure. If you quit before such a PDF has finished opening, kiri has not
seen it fail and ends with success. When printing, a warning about a [missing
font](#fonts-a-pdf-does-not-carry) names its file; the pager's warning line does
not.

## When something is not shown

When a page fails, kiri shows the reason in its place, and the other pages are
usually still shown. Here page 11 of the example PDF is broken on purpose:

![Between pages 10 and 12 of the example PDF, a red line shows why page 11 could not be drawn](assets/pdf-failed-page.png)

When kiri cannot show a PDF at all, it prints the reason on the command line
and ends with a failure. The worker in the messages is [the process that draws
the pages](#why-the-pages-are-drawn-in-a-process-of-their-own).

| Message | What happened | What helps |
|---|---|---|
| `the terminal cannot show images` | The terminal draws no pictures, or the output is not a terminal, as in `kiri a.pdf \| less` | A terminal with colours, where kiri can use [block characters](block-images.md); no pipe after kiri |
| `PDF pages are pictures, and images are off` | Images are turned off | [`images`](config.md#images) |
| `opening the PDF…` | Among several files, at the place of a PDF that has not opened yet | Waiting |
| `the PDF is still opening` | `:12` on such a PDF | Waiting |
| `this PDF has no text to search` | No page has text, as in a scan without a text layer. Among several files it is `not found: …` | A program that adds a text layer (OCR) |
| `some pages could not be read`, also with a reason | A search could not read the text of some pages, so it may have missed matches. When it could read none of them, the message stays in place of `not found: …` | `r`, when the file changed |
| `this kiri was built without PDF` | It is the minimal build | The default build |
| `the PDF is encrypted` | It needs a password, which kiri cannot ask for yet | |
| `the PDF is damaged`, `the PDF has no pages` | There is nothing to draw | |
| `the PDF is too slow to open`, also with `(CPU limit)` | Opening took more than its [time](#the-limits) | |
| `the PDF is too big to open (memory limit)` | Opening needs more memory than kiri gives it | [`max_worker_heap`](config.md#worker-heap) |
| `the PDF has 250000 pages, more than the 100000 kiri opens` | It has too many pages | |
| `the file changed while it was opened` | Another program was writing it | Opening it again |
| `too slow (CPU limit)`, `too slow` | The page took more than its time | |
| `too big (memory limit)` | The page needs more memory than kiri gives it | [`max_worker_heap`](config.md#worker-heap) |
| `the file changed, reload` | The file changed after kiri opened it | `r` |
| `the file changed` | The same among several files, which are not read again | Running kiri again |
| `could not be drawn: …` | Something else, with the reason after the colon | |
| `worker broke the protocol: …` | The worker answered something the pager did not ask for | |
| `not tried: its worker ended too many times` | Too many pages before this one [ended their worker](#when-a-worker-ends) | `r` in the pager tries again |

## Fonts a PDF does not carry

Most PDFs carry their fonts with them. When one does not, kiri draws the text
with a Latin font of its own. That font has no Chinese, Japanese or Korean
characters, so for those kiri looks for a font on your system: first one made
for the language, such as Noto Sans CJK JP for Japanese, and of those one of
ordinary weight.

If no installed font fits, the text is missing from the page, and kiri warns
once for each language: `Japanese text is left out: no Japanese font is
installed`. After you install such a font, `r` brings the text back.

### Known problems with missing fonts

These concern only text whose font the PDF does not carry:

- With no fitting font installed, a few symbols go too: "10 μm" loses its
  `μ`, and `·` can show as `!`. kiri warns of these as of other missing text.
- A font can lack a rare character, and then another character is drawn in its
  place.
- Some fonts do not reveal which language they are for. Their text can show as
  wrong Latin letters, or be missing, without a warning.
- Chinese, Japanese and Korean text drawn with a font of your system is all in
  one face, so bold and italic do not show, and with some variable fonts it is
  very thin.
- In vertical text, commas and full stops sit in the wrong corner of their
  place.
- When no fitting font is found, kiri goes through the page a second time to see
  what is missing, within the same time limit. A very heavy page may therefore
  fail although it could have been drawn.
- A code font the PDF does not carry, other than Courier, such as Consolas or
  Menlo, is drawn with Helvetica stretched to the widths of the file: the
  columns stay straight, but `i` and `l` look thick and `m` narrow.

None of this has been tried on macOS.

## Why the pages are drawn in a process of their own

A PDF is closer to a program than to a picture: it is a list of drawing
commands, and a command can call other commands. A small file can therefore
ask for a huge amount of work. In our measurements files of a few kilobytes
kept the drawing busy for over a minute, and others asked for 4 to 13 GB of
memory at once.

kiri draws the pages with [hayro](https://crates.io/crates/hayro), a library
written in Rust. If it did that in the pager, a bad PDF could harm the pager in
two ways:

- **A page that never finishes.** Once hayro has started on a page, nothing in
  the same process can stop it. The pager would freeze.
- **A page that asks for too much memory.** Running out of memory ends the
  whole process. The pager would be gone.

So the pages are drawn in another process. The pager starts a second kiri, the
**worker**, and only the worker opens the PDF and draws its pages, within
limits of time and memory. When a page goes over a limit, the worker ends and
the pager stays: it shows the reason in the page's place and starts a new
worker for the next page.

There is one worker for a document, not one for each page
([several PDFs](#a-pdf-among-other-files) share a limit of four live workers). With a new process
for every page, going through a file took about twice as long. A worker is still
replaced now and then, once the pixels it has drawn add up to half its memory
limit, in case hayro leaves something behind in memory. With the default limit
that is about 130 pages of 1200 × 1600 pixels. The text it has read counts too:
some 16,000 ordinary pages come to the same.

## How a page gets to the screen

Follow page 3, not drawn yet, from a press of Space to the picture:

![Page 3 on its way to the screen: an empty box in the pager, the order in which the pages in and near the window are drawn, the request to the worker, the drawing, the check of the size, and the picture in place of the box](assets/pdf-page-to-screen.svg)

1. **The box.** When the PDF was opened, the worker listed the size of every
   page. The pager can therefore lay out the whole document, and scroll in it,
   before a single page is drawn.
2. **The order.** The pages in view come first, then the one below and the one
   above, so that the next page is often ready when you get there. Pages are
   drawn ahead only as far as the [image budget](config.md#image-budget) has
   room, and not at all once a page of the document has met a limit. A page you
   have scrolled away from is taken off the queue.
3. **The drawing.** The worker draws the page on white paper at exactly the
   width it is shown at, so that nothing has to scale it afterwards. Then it
   checks that the file is still the one it opened.
4. **The check.** The pager does not trust the worker, since a hostile PDF may
   have taken it over. It checks the size of the picture before it takes in any
   pixels.
5. **The picture.** In kitty, compressing the picture for the terminal happens
   in the background, so scrolling does not stop for it. With sixel or block
   characters the picture is built when it is shown.

Pages far from the view are let go of when the image budget is full, and drawn
again when you come back.

**When the window or the zoom changes**, the pages whose size changes need a new
picture. While you drag the edge of the window, the old pictures are only
stretched. The pages are drawn anew once the size has stayed the same for
0.3 seconds. Your place in the document does not move: halfway down page 3 is
still halfway down page 3.

## The limits

The worker sets the first three limits on itself, before it reads anything of
the PDF. The pager keeps the other four.

| What | Limit | What happens at the limit |
|---|---|---|
| CPU time | 10 seconds for each page, for opening, and for each slice of the outline or of the text | The system ends the worker |
| Memory | 2048 MB, or [`max_worker_heap`](config.md#worker-heap) | The worker ends before it gets the memory |
| Stack | 64 MB, for deeply nested drawing commands | The worker ends |
| Time on the clock | 10 seconds to open, 30 for a page, 3 for a slice of the outline or of the text | The pager ends the worker |
| Pages | At most 100,000 | The PDF is not opened |
| New workers | Five failures, and one more for every four pages drawn | The remaining pages are not tried |
| New workers for the text | Five failures, and one more for every 20 pages read | No more text is read, and the pages are drawn as before |

There are two time limits because a worker that waits, for a slow disk for
example, uses no CPU time.

The CPU and memory limits come from measuring 502 files with 10,559 pages,
most of them public documents of the US government, drawn 1920 pixels wide:

| For one page | Median | 99 % of pages | Largest |
|---|---|---|---|
| CPU time | 6 ms | at most 49 ms | 1.6 s |
| Memory | 26 MB | at most 56 MB | 711 MB |

An ordinary page takes 6 ms and 26 MB, against limits of 10 seconds and
2048 MB. The heaviest page, a large poster, took 1.6 seconds and 711 MB. The
CPU limit has no setting, so on a much slower computer a page like that poster
could meet it.

The memory limit counts what the worker allocates. The PDF file itself is not
part of it, nor is a font of your system, so a file larger than the limit opens.
A PDF that came through a pipe has to be held in memory, and the limit is raised
by its size.

A PDF with close to 100,000 pages opens but is slow to use.

## When a worker ends

A worker that meets a limit or crashes is gone, but usually only one page is
lost:

```mermaid
flowchart TD
    end1["The worker ends while drawing a page"] --> changed{"Did the file change?"}
    changed -- yes --> reload["The page shows 'the file changed, reload', and no new worker starts before r"]
    changed -- no --> retry{"Out of memory or killed, after drawing other pages?"}
    retry -- "yes, the first time" --> again["A new worker tries the same page once more"]
    retry -- no --> failed["The page shows why it failed"]
    again -- "fails too" --> failed
    failed --> many{"Too many failures?"}
    many -- no --> next["A new worker draws the next page"]
    many -- yes --> stop["The remaining pages show 'not tried'"]
```

- **Why a page is tried again.** When the memory runs out, the pages drawn
  before may have used up some of it. When something outside kiri has ended
  the worker, the page may have had nothing to do with it. A new worker
  starts clean, so the page gets a second chance, but never a third.
- **Why kiri gives up.** Otherwise a PDF made of bad pages could keep kiri
  starting workers for as long as you scroll. A document whose first five pages
  all end their worker is given up at once, while a long document with a bad
  page here and there is shown to the end. `r` starts the count from zero. A
  printed PDF and one that came through a pipe have no `r`: run kiri again, with
  a higher `max_worker_heap` if the memory ran out.
- **When hayro only reports an error**, or fails in a way the worker can catch,
  the worker lives on. The page shows the reason, and nothing is counted.

Pages that are already drawn stay, since the pager holds their pictures. Once
kiri has given up, or has reported that the file changed, a page that is let go
of for the image budget cannot be drawn again before `r`. When kiri itself ends,
even by a kill, the worker does not stay behind: it ends when its connection to
the pager closes, at the latest after the page it is drawing.

## Messages between the pager and the worker

The pager and the worker are connected by ordinary pipes. A request and an
answer both begin with a line of text, and data may follow it. Here the pager
asks for page 3 at a width of 1200 pixels, and the worker answers with a picture
of 1200 × 1600 pixels, four bytes for each:

```text
page 3 1200
```

```text
RGBA 7680000 1200 1600
<7,680,000 bytes>
```

There are four requests: to open a document, to draw a page, to read a slice of
the outline, which is the document's bookmarks, and to read the text of pages.
The worker answers each with a result or with an error. It gets the next request
only after its answer has been read. The pager refuses an answer of the wrong
kind or a picture of the wrong size, and replaces control characters in error
texts, so that a PDF cannot send commands to your terminal through them.

The links of a page go before its picture, as an answer of their own. The pager
refuses an answer with more than 2,000 links for a page, a link with more than
100 pieces, an address that is not of the web or of mail, longer than 2,048
bytes or with a control character in it, or a frame wider than 36 points. It
leaves out a link to a page that the document does not have.

The pager keeps 64 MB of the links of the pages drawn. Past that, it drops
those of the pages whose pictures it no longer holds, the least recently drawn
first; a page whose picture it holds keeps its links even then. Dropped links
come back when the page is drawn again, so a page on the screen has its links,
but until then Tab does not stop at the dropped ones.

The outline is read a slice at a time, so that a long one does not keep the
pages waiting. A request names the entry to start from and how long to read,
and the answer says whether there is more. For example, `outline 0 200` asks
for the entries from the first one, for 200 ms, and the answer may be:

```text
OUTLINE 53 2 more
1 folded 7 Page sizes
2 open - An entry with no page
```

Here `more` says that the outline goes on, and `whole` in its place that it does
not. For a PDF alone, the first slice, of 200 ms, comes before the first view,
which waits for it 300 ms at most; among several files, nothing is read before
the contents bar is shown. The rest is read while the contents bar is shown, 500
ms at a time, and `…` ends the list until all of it is there. kiri lists 10,000
bookmarks at most, among several files in the whole list, 32 levels deep (deeper
ones are left out), and cuts a title
at 300 characters. A worker that takes over 3 seconds for a slice is ended, and
the list then stays as far as it came.

The text of pages is read a slice at a time too. For example, `text 12 1000` asks
for the text of at most 1,000 pages from page 12 on, and the worker answers with
as many as it reads in 50 ms, or 4 MB of them, but at least one. With the text
comes the place of each character on its page. The pager refuses a text of more
than 200,000 characters for a page, one with a control character in it, and one
whose places do not fit its characters. A page that hayro cannot read is marked
as such, and the pages after it are read.

The text waits behind the drawing: it is not asked for while a page or an open
waits. One that comes while text is read waits for the slice, about 50 ms, and
the worker goes on to it. Only a slice still being read 100 ms after it began is
given up, and its worker ended, when a page or an open waits for it. When reading
a slice ends the worker by itself, the pages are asked for again one at a time,
until the one at fault is found, which is left out.

The exact format, with all the kinds of answer, is described in
[`src/load/worker/protocol.rs`](../src/load/worker/protocol.rs). It is kiri's
own and may change in any version.

## What is not covered or not measured

- **What the worker may do.** The limits hold back what a PDF costs, but the
  worker is not a sandbox. It runs with your rights, so a PDF that managed to
  take it over could do what you can: read, change and send your files.
- **Core dumps.** The worker turns them off, so a crash leaves no copy of its
  memory on the disk. On Linux this was measured with systemd-coredump, which
  is not even started. The exception is a kiri started with a hard core limit
  of 0, as after `ulimit -c 0`: a program that the system hands core dumps to
  is then started, and decides itself what it keeps. systemd-coredump keeps no
  memory in that case.
- **macOS.** The tests of the CPU and memory limits pass there too, but the
  measurements on this page were made only on Linux.
- **A file cut short while a page is drawn.** The worker should end and the
  page show `the file changed, reload`. This has not been tested with a real
  file.
- **Large real scans and maps.** The memory limit rests on one real poster and
  on scans made for the measurement, the largest of which took 1.1 GB.
- **Very tall pages.** A page is shrunk to the rows one picture can cover,
  297 in kitty. Whether real PDFs have pages that tall was not measured.
- **Going back to a page that was let go of.** It is drawn again. Whether
  holding it compressed in memory would be faster was not measured.
