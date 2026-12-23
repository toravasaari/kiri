# PDF pages and kiri's worker

kiri is learning to show the pages of a PDF. A PDF is a program of sorts:
a small file can ask for gigabytes of memory or minutes of work, and the
library that draws it cannot be stopped from outside once it has started.
So kiri does not draw a PDF in its own process. It starts itself again as
a **worker**, a child process that opens the document and draws its pages
within limits it sets on itself, and the pager survives whatever the worker
does.

This page tells how the worker is started, what the pager and the worker
say to each other, and what each limit does. It describes what is built
now, and says what is not built yet.

## What is built and what is not

Built: the worker mode, its requests and answers, its loop, its limits,
drawing a page with hayro, and the pager's side: the handle that keeps one worker for a
document, asks it one request at a time, starts a new one after a worker ends
unless the document is at its limit or its file changed, and tells why a
request failed ([The pager's side](#the-pagers-side)). A kiri built without
the Cargo feature `pdf` answers every open with the error `this kiri was
built without PDF`.

Also built, on the pager's side of the pages ([The pages in the
pager](#the-pages-in-the-pager)): the block of a page, its key, its fit and its
job, and the draw of a page through the handle.

Also built, on the pager's side, **the open**: before the pager opens, kiri asks
the worker how many pages the PDF has and how large each is, waits for the
answer, and builds one block a page from it. An encrypted or damaged PDF, a
PDF of no pages and a worker that fails are told as any file that cannot be
opened is: `kiri: file.pdf: the PDF is encrypted`.

Also built: where a PDF cannot be shown, kiri says why in plain words and fails,
instead of printing something else ([When a PDF is not
shown](#when-a-pdf-is-not-shown)).

## Using it: `kiri file.pdf`

`kiri file.pdf` shows the pages of the PDF in the pager, one under the other,
each at its natural size at the zoom, in the middle of the window, and no
wider than it; `v` zooms so that one page fills the window. The status line
shows the page in view as `7/10` in place of the percent: the page with the
largest share of its rows in view, so that a short page that is whole in view
beats a tall one with more rows showing. On a tie the upper page is taken.
Without the pager (`kiri --paging never file.pdf`, or when the pages fit the
window) it prints every page into the terminal, one under the other, with a
blank line before a page that could not be drawn, and Ctrl-C stops it. A PDF
is shown on its own, on a terminal that draws pictures. It is not read at once:
kiri asks the worker how many pages the PDF has and how large each is, and only
then opens the pager or prints the pages. If that takes more than a moment,
kiri says `kiri: opening the PDF…` on the terminal, and Ctrl-C stops the wait.

- **The pages.** A page is a box of its size at first and the page when it
  is drawn. Pages are drawn as they come into view, and kiri draws ahead the
  page below the view and the one above it, as far as the picture budget
  (`image_budget`) has room beside the pages shown.
- **When a page fails**, the reason is shown in the page's place: `too slow
  (CPU limit)` after 10 seconds of CPU time, `too big (memory limit)` after
  `max_worker_heap` (2048 MB by default), `the file changed, reload` when the
  file was changed under the worker, and `could not be drawn: <why>` for any
  other. A worker that ends in the middle of a page fails that page only,
  unless it was killed from outside, when a new worker tries the page once
  more; the next page is drawn by a new worker, unless the document is at its
  limit or its file changed ([A new worker](#a-new-worker)). After a page
  ends in a limit kiri draws no pages ahead of the view in that document,
  since the next page is likely to end in the same way. Printed without the
  pager, a page that cannot be drawn is told on stderr as well as in its
  place.
- **When the PDF cannot be opened**, the error is told as for any file that
  cannot be opened: `the PDF is encrypted`, `the PDF is damaged`, `the PDF has
  no pages`. More than 10 seconds to open is `the PDF is too slow to open`.
- **A file that changes.** The pager reads a PDF again when its file changes,
  as it does a Markdown file. The pages of the new version have no picture
  standing in for them: each is an empty box until it is drawn. A PDF from
  standard input has no file to read again.
- **Standard input.** A PDF, or any text, from standard input or a pipe is
  read whole into memory, up to 1 GB (1 000 000 000 bytes); more is an error.
  A file on disk has no such limit.

## How the worker is started

The worker is the kiri binary itself, started with `--worker` as its first
argument:

```text
kiri --worker 2 10 2048000000
```

The words after `--worker` are the protocol the pager uses (`2`), the CPU
seconds one request may take (`10`) and the heap limit in bytes
(`2048000000`, 2048 MB).
The last two may be left out, and then those are the defaults. `--worker`
counts only as the first argument, so `kiri notes.md --worker` is an error
as any unknown option is, and it is neither in `kiri --help` nor in the
shell completion scripts: a person never needs to type it.

The worker reads requests on its standard input and writes answers on its
standard output, one answer to each request, and it gets the next request
only after its answer is read. It ends when its standard input ends, which
is also what happens when the pager is killed: the pipe closes, and an
orphaned worker ends once it has answered the request it is on.

## What the pager and the worker say

### The protocol number

The worker checks the protocol number first, before anything else it is
given. On Linux a worker is started from the pager's own program, even when
a kiri upgrade has replaced its file meanwhile, so the two always agree.
On macOS, where `current_exe()` is documented to give the path the program
was started with, a kiri that is upgraded while a pager runs may start a
worker of another version; this check catches it. This has not been run on
macOS. A worker given another number answers with an error and ends:

```text
ERROR 38
kiri's worker uses protocol 2, not "1"
```

The number changes when a request or an answer that either side knows
changes. Adding a new kind of answer does not change it (see below).

### Requests

A request is one line of words ending in a newline. An open carries a body
after its line, whose length the line gives, so that a path may hold any
byte, a newline too. The body has no newline of its own; the next request
follows it at once.

```text
open path 18
/home/me/paper.pdf
```

```text
open bytes 52340
%PDF-1.7 …
```

```text
page 3 1200
```

`open path` names the file, which the worker reads itself; `open bytes`
carries the document, for a PDF read from kiri's standard input; `page 3
1200` asks for the third page (the first is 1) drawn 1200 pixels wide. An
open takes the place of any document opened before.

Anything else breaks the protocol: an unknown word, a number with a sign
or a leading zero, page 0, a line longer than 256 bytes, or input that ends
inside a request. The worker answers it with an error and ends.

### Answers

An answer is a header line, the kind and the length of what follows and
then the kind's own words, followed by exactly that many bytes:

```text
PAGES 22 2
612 792
595.28 841.89
```

answers an open: the document has 2 pages, and each line is a page's width
and height in points (72 to the inch). Every page is listed, up to 100000
pages; a PDF with more is refused, by the worker and by the pager. A PDF
near that many pages opens, but is very slow to use: with 100000 pages, the
pager stops for about 0.4 s each time a drawn page arrives. A page's size
is the part of its media box that its crop box keeps, turned by its
rotation. A page whose box is empty or absurd (a side over 1,000,000
points) is listed as A4, as hayro would draw it, and asking for it is
answered with an error.

When the open named a file, the answer starts with a line that tells which
file the worker mapped, and as it was then:

```text
FILE 0 64769 1234567 52340 1797546052 624767315
PAGES 22 2
…
```

The words are the device, the inode, the length in bytes and the time it
was last written (seconds since 1970 and nanoseconds), all from `fstat` of
the file the worker opened. The pager reads the `FILE` line and the
`PAGES` after it as one answer. A pager from before `FILE` skips it as a
kind it does not know (see below), so it did not take a new protocol
number. After drawing a page the worker looks at the file again, and if
any of these has changed it answers the page with the error `the file
changed`, since hayro may have read the new bytes.

```text
RGBA 9600000 1200 2000
<9,600,000 bytes>
```

answers a page: 1200 pixels wide and 2000 tall, four bytes a pixel (red,
green, blue and alpha), row by row from the top. The length must be width ×
height × 4.

When text is left out of the page for want of a font ([Fonts a PDF does not
carry](#fonts-a-pdf-does-not-carry)), a line before its `RGBA` names the
regions, by their character collections:

```text
NOTE 0 Japan1 Korea1
RGBA 9600000 1200 2000
<9,600,000 bytes>
```

The words are `Japan1`, `GB1` (simplified Chinese), `CNS1` (traditional
Chinese) and `Korea1`, each at most once. As with `FILE`, the pager reads the
two as one answer, a pager that does not know `NOTE` skips it, and the
protocol's number stays.

The worker finds them so: hayro asks for a font where a page selects it,
whether or not anything is then shown in it, so when a font was missed the
page is read once more, without drawing it. A region counts only when its
font shows a visible glyph that the Latin font standing in does not draw as
its own for that character, and that is not white space: `é` or `©` does not
count, `、` and `μ` do. A glyph whose character is not known counts too.
The invisible text of a scanned page does not count. A page that missed no
font is read once. If hayro panics in the second reading, the page is shown
with no note.

```text
ERROR 19
no document is open
```

answers any request that could not be done, with one line of text. A
document the worker cannot open, or a page it does not have, is an error
answer, and the worker goes on with the next request.

### What the pager checks

The pager trusts nothing the worker says. As soon as a header is in,
before its body comes, the pager refuses:

- a page of another width than it asked for, or taller than the most it
  allows,
- a length that is not width × height × 4,
- an answer of the wrong kind for the request, such as a list of pages in
  answer to a page,
- an open that claims more than 100000 pages, so that the sizes of a
  billion pages are never waited for or kept,
- a header that is not one, or one longer than 256 bytes.

It also refuses an answer that does not come within the time it gives the
request, one longer than the most bytes it keeps, and a worker that ends
before its answer is whole. An error's text is shown only after control
characters are replaced, so that a file cannot send escape sequences to
the terminal through it.

### Kinds the pager does not know

An answer of a kind the pager does not know is skipped by its length, and
the pager goes on reading for the answer it expects. A later kiri can
then send more with a page, such as the links on it, without changing the
protocol number, and an older pager still reads the page.

## Opening a document and drawing a page

`open path` makes the worker open the file itself, without waiting, so
that a FIFO or a device is refused at once rather than waited on, and map
it into its memory, read-only. A mapped file is not counted in the heap,
so a PDF larger than the heap limit opens. The worker reads the file's
identity (the `FILE` line above) with `fstat` of the descriptor it maps,
so no other file can come between. `open bytes` keeps the document in the
heap, and the heap limit is raised by its length (see the limits below). A
second `open bytes` in the same worker is given room for its own body only,
so it needs room for both bodies: the worker holds the first until the
second is read.

An open is answered with an error when:

- the file cannot be opened or mapped: `cannot open the file: No such file
  or directory (os error 2)`, say;
- the PDF needs a password: `the PDF is encrypted`;
- hayro cannot read it as a PDF, such as a file cut short: `the PDF is
  damaged`;
- the PDF has more pages than kiri opens: `the PDF has 250000 pages, more
  than the 100000 kiri opens`.

hayro tells an encrypted or a damaged file within 0.01 s of CPU (measured
on 12 such files). Opening a real file took 0.15 ms (median) and 15.8 ms
at most over 501 files; the slowest open measured was a synthetic file of
a million pages, 2.4 s and 1.5 GiB.

A page is drawn as wide as asked, on white paper, and as tall as its size
in points gives at that width, rounded to a whole pixel: a page of 200 ×
100 points drawn 301 pixels wide is 151 tall. A page is answered with an
error when:

- its box is empty or absurd: `page 3 has an empty box`;
- it would be more than 65532 pixels on a side, which hayro cannot draw:
  `page 1 would be 1920 × 65882 pixels, more than 65532 on a side`. The
  pager is to ask for such a page in parts;
- hayro panics while drawing it: `hayro failed:` and the panic's message.
  The worker catches the panic and goes on;
- the file changed while it was drawn: `the file changed`.

A file that is shortened while the worker has it mapped makes a read past
its new end raise `SIGBUS`, which ends the worker: it has no handler, and
the pager is to tell from how the worker ended that the file changed. This
was not tested. A file replaced by renaming another over it does not
change for the worker, which keeps reading the one it opened.

## The limits

The worker sets its limits on itself when it starts, before it reads a
request.

- **No core files.** The worker asks the kernel for no core file when a
  hostile file crashes it. The limit is lowered for good, so nothing in the
  worker can raise it again. Where the system sends core dumps to a
  program (systemd-coredump, say), that program may not honour the limit;
  this was not measured.
- **CPU time**, 10 seconds a request by default. Before each request the
  worker sets its CPU time limit to the time it has used so far, rounded up
  to a whole second, plus the budget. A request that runs past it is
  stopped by the kernel, which sends `SIGXCPU`; that ends the worker. Only
  this "soft" limit is moved; the "hard" limit above it is left as it was
  found, because a process can lower its hard limit but never raise it
  again, and the next request needs more room. The limit counts CPU time,
  not time on the clock: a worker that waits uses none.
- **The heap**, 2048 MB by default. kiri's allocator counts the memory the
  worker allocates from the moment the limit is set, and refuses an
  allocation that would pass it before asking the system for any memory,
  so a file that asks for 10 GB at once gets none of it. A refused
  allocation ends the worker with `SIGABRT`, and it says
  `memory allocation of N bytes failed` on its standard error. The body of
  an open counts too, and the limit is raised by its length before it is
  read, so that a PDF from standard input leaves the whole limit for
  drawing it. A body whose room cannot be had at all is answered with an
  error, `an open's body does not fit in memory`, and the worker ends. The
  limit does not cover the stack, memory mapped directly, or what was
  allocated before it was set. Counting costs no CPU time that could be
  measured: a text page drawn 40 times at 1920 pixels took 0.56 s of user
  CPU time with the limit and 0.55 s without, and a poster drawn 3 times
  2.11 s and 2.17 s (the median of seven runs each, on a loaded Linux
  machine, so differences of a few per cent are noise).
- **The stack.** The work runs on a thread with a stack of 64 MiB, since
  drawing a page may go one level deeper for each level of nesting in the
  file.
- **The time on the clock**, given by the pager for each request: 10
  seconds for an open and 30 for a page. When it passes, the pager kills
  the worker, and the next request starts a new one, unless the document is
  at its limit or its file changed.

## The pager's side

### One worker for a document

The pager keeps a **handle** for each PDF it shows. The handle starts no
worker until the first request; then it starts one, which opens the
document, and keeps it for the requests that follow. Its first open's
answer, the number of pages and their sizes, is the document's baseline.
The handle lives as long as something that loads the document's pages
holds it, and ending it kills its worker at once, with whatever it
started, even in the middle of a page. When kiri itself is killed, the
worker ends at the end of its input, once it has answered the request it
is on.

The worker is in a process group of its own, so Ctrl-C in the terminal
reaches the pager and not the worker. It is ended with `SIGKILL`: a worker
has nothing to clean up.

### One request at a time

The handle has one thread, which sends the worker a request and waits for
its answer before it sends the next. The requests wait in a queue, in the
order the pager wants the pictures: the page in view goes before a page
drawn ahead, whatever order they were asked in. A request the pager no
longer wants, such as a page scrolled far away, is dropped from the queue
without being sent; one that the worker is already at is left to finish,
with one exception below. Whoever asked is always told what came of a
request: the page, or why there is none.

What the worker writes on its standard error is read while a request is
at work, so a worker that writes much there does not stop; the pager keeps
the first 64 KB of it for each request.

### A new worker

After any end of the worker, the next request starts a new one, which
opens the document again, unless the document is at its limit or its file
changed (below). The pages already shown stay shown: the handle
keeps no pictures. The handle ends a worker itself when:

- a request passes its time on the clock;
- the worker answers what the protocol does not allow;
- the request it is at is no longer wanted, has run for over a second, and
  a wanted one waits. A new worker costs an open, which took 0.15 ms in the
  median over 501 files, 16 ms at most; a page that is no longer wanted can
  take up to the CPU limit;
- the pages it has drawn come to half its heap limit, counted as the bytes
  of their pixels: four bytes a pixel, so a page 1200 pixels wide and 1600
  tall counts 7.7 MB, and a worker with the default limit of 2048 MB draws
  about 130 such pages. This is an estimate: the worker does not report
  how much of its heap it holds, which would change the protocol, and
  what hayro keeps between pages was measured at 4 to 30 MB after 300
  pages, so the estimate is cautious. The new worker starts at the next
  request.

A new worker whose open finds other pages than the baseline tells that the
file changed.

A page that ends its worker at the heap limit, in a worker that had already
drawn a page, is asked once more of a new worker: what earlier pages left
in the heap may be what passed the limit. If the new worker fails too, the
page fails; a page is never asked a third time.

A page whose worker was killed (`SIGKILL` or `SIGTERM`), in a worker that
had already drawn a page, is asked once more of a new worker too. A kill
that comes while the worker is idle between pages can look like one in the
middle of the next page, and kiri cannot tell the two apart. So if you kill
the worker by hand while it draws a heavy page, kiri starts that page once
more, and a second kill fails it. The same holds when the kernel kills the
worker for memory: the page is drawn once more, also when it was the page
that took the memory. One retry covers both reasons: a page whose worker
hits the heap limit and whose new worker is then killed, or the other way
round, fails at the second end.

A document whose pages keep ending their worker is held to a limit, so
that a hostile PDF cannot keep kiri starting workers. The handle counts the
requests whose worker ended, at a limit, by a crash, a kill or in any other
way while it worked on the request, and the pages drawn. Once the ends reach five, and one more for every
four pages drawn, no new worker starts, and each page asked after is told
`not tried: its worker ended too many times` at once, in one line. With no
page drawn that is five ends; a long document in which at most one page in
five fails is drawn to the end. A page asked once more of a new worker
counts once, so one end may be two workers. A stopped request and an error
answer of a worker that lives do not count.

So a document whose first five pages each end their worker shows those five
as their failures and every page after as not tried. Five heavy pages at
the start of a real document do the same, and so do five pages that pass
their time on a loaded machine. `r` reads the document again and starts the
count again, and the pages are asked anew. A printed PDF has no `r`: each
page after the limit is told not tried on stderr and in its place, and such
a document gets further only with a higher limit, such as `max_worker_heap`
when the heap limit ended its workers. A PDF from standard input cannot be
read again, and stays at the limit for the rest of the run.

A file found changed, in any of the ways the table below lists, starts no
new worker until `r`: each page asked after it is told `the file changed,
reload` at once. A worker that lives is still asked. A worker ended by
`SIGBUS` for another reason than a changed file leaves the document as
changed too.

### Text left out for want of a font

The handle keeps the regions that the pages it has drawn lack, as their `NOTE`
lines told. A new worker after a crash does not forget them; reading the file
again does. Printing asks for them after the last page, and the pager asks
each time a page comes.

### Reading the file again

When the file changes and the pager reads it again (`r`, or following the
file), the handle gives up the request its worker is at and ends the worker;
a worker at no request ends when the next request comes, and keeps the old
file mapped until then. The next worker's open is the new baseline. The pager
goes on showing the pages it has while the open is waited for, and when it
answers it shows the pages of the new version: the pictures of the old ones
are set aside (nothing shows them in the place of the new pages, which are
empty boxes until they are drawn), and the loads of the old pages stop. While
the open is waited for, the status line says `reloading…`, also when the file
changed without a key while it is followed, and it goes on saying so through
the keys the reader presses; a message told in between, such as `:w`, shows in
its place until it goes. If the open fails, the status line says why and the
old pages stay. A PDF read from
standard input cannot be read again.

### What the pager tells

How the worker ended, or what it answered, says why a request failed:

| How the worker ended or answered | What the pager tells |
|---|---|
| `SIGXCPU`, the CPU time limit | too slow (CPU limit) |
| `SIGABRT` after `memory allocation of N bytes failed`, the heap limit | too big (memory limit) |
| `SIGBUS`, a mapped file that changed, an error answer `the file changed`, or a new worker's other pages | the file changed, reload |
| the time on the clock passed | too slow |
| an error answer, a panic (exit status 101) or any other end | could not be drawn: the reason |
| an answer the protocol does not allow | worker broke the protocol: why |
| no worker started, at the limit on new workers | not tried: its worker ended too many times |

The reason is the worker's error answer, the message of its panic, the
first line it wrote on its standard error, or the signal or exit status
that ended it, as one line with control characters replaced.

## The pages in the pager

A PDF shown alone, in the pager or printed, on a terminal that draws
pictures, is a document of one block a page (`Block::PdfPage`, its number and
its size in points). Every layout has an arm for it, and reading mode leaves
it out, as it does an image file.

- **The fit.** A page is its natural size at the zoom: a point is 96/72 of a
  CSS pixel, and a CSS pixel a twentieth of the cell's height, so A4 at 100 %
  is 794 CSS pixels wide, 714 pixels in cells 18 high. The window's width, the
  rows an image may cover (297 on kitty) and the 65532 pixels the renderer
  draws at most limit it: a page larger than that is shrunk, wide and tall
  alike (`src/typeset/images/size.rs`). No zoom draws a page wider than the
  window, so memory and time are bounded by the window's size. A page narrower
  than the window stands in its middle, spaces before its rows
  (`Inputs::page_room` carries the zoom to the layout, the planner, the far
  pages and printing).
- **`v` and `V`.** In the pager `v` zooms once so that one page is as high as
  the window, less the status line, or as wide where the window's width stops
  it first, and puts that page's top at the window's. The page is the one the
  status line numbers (see above). The percent is rounded down, so that the
  page fits, and may be under 50 % or over 200 %.
  `z` and `Z` go on from it; past the ends of their steps the key that points
  inward goes to 50 % or 200 %, and the other keeps the value. Nothing is
  remembered: `v` again does not go back, and a window of another size does
  not fit the page again. `v` does nothing in a window whose height is not
  known. `V` sets 100 % again, keeping the place, wherever `z` works.
- **Page turns.** Space and `b` stop at the tops of the pages
  (`src/session/pages.rs`). When the rest of the page fits in the window,
  Space goes to the next page's top, and otherwise a window down, so nothing
  of a tall page is skipped: a page of 57 rows in a window of 23 is rows 0, 23
  and 46, and then the next page. `b` goes the same way up, measured from the
  last row of the page above. `PgDn` and `PgUp` move a window. When the last
  page fits in the window, its top is the last stop of the view at any zoom,
  with empty rows below it where the page is short: no move goes below it,
  and `G` and `End` put it at the top of the window. So also a document that
  is wholly in the window scrolls down, until only its last page shows.
- **The key.** A page is keyed by the number of the document in the session,
  its number and the width it is drawn at, which is the width of its picture,
  so that the picture is drawn at its own size and nothing scales it. The
  "document" of the key is the session's number of it, as for any image; the
  handle is not part of it, as one handle serves the one PDF the pager shows.
- **A new width.** A window of another width, by one column, or another zoom
  gives each page whose box changes a new key; a page that its natural size at
  the zoom or the rows hold back keeps its box, and so its key, while the
  window grows. The pager plans again, and the picture of
  the width before, the nearest, stands in for the page, scaled to the new picture
  and plain (never dimmed), until the new one comes. While the window is being
  resized nothing is asked of the worker: the pages keep the picture they have,
  and the pager's rest time after the last change of the room (the window's
  width, the zoom) the pages are laid out anew, where the reader is by
  then, and each is drawn at its new width. The time is that change's: keys that
  move the view, the wheel, the mouse and a reload neither lengthen nor shorten
  it, and another change of the room starts it again. When no page has a
  picture yet, as when the PDF is first opened, the pages are asked for at once;
  a page that was never drawn waits with the others. The loading band under a
  page that waits stays. Stand-ins of widths that a drag passed are let go of
  when the pager plans again.
- **The reader's place.** The reader's place, or the end of the document,
  stays until the reader moves. A zoom, a window of another size, a rest, a
  picture that comes, the end of a hold and a reload are not moves. A reader
  who came to the end, by `G`, `End` or by scrolling there, stays at the end
  of each new layout. At a page's top the
  place is that page, also at the end of the view, where only `G` and `End`
  mean the end. A reader inside a
  page stays on it, as far into it in proportion as they were, to the nearest
  row; a blank line before a page that failed stays the top line. The place
  is kept as the reader came to it (`pages::PagePlace`) and not read off the view of each
  layout, so that a window dragged there and back leaves them where they were,
  and so does a zoom whose shorter pages end above their place: the view stops
  at the end then, and is back on their row at the zoom before. A move starts
  anew, and `G`, `End`, `g` and Home go to the end or the start also from a
  view that is there. The one command that moves the place itself is `v`, to
  the top of the page it takes.
- **The job.** A page is a job that the handle draws, `What::Page`, run
  through the handle in its context and not on a thread of the loads: it
  holds no place of a program, may be let go of and drawn again when the
  budget is over, and has no measuring twin, as a page is drawn whole. Its
  answer comes as that of any load. A page whose draw fails shows why in the
  place of its box.
- **Preparing the pictures.** On kitty, the picture of a page is made ready
  for the terminal off the loop, for the pages near the view, so that the
  loop does not scale and encode it in the frame that shows it. A page in
  view whose picture the terminal holds nothing of waits for it while it is
  being prepared: its cells stay empty, then the frame is drawn again with
  the picture. This holds for a first showing, and again for a picture the
  terminal let go of, such as one deleted for the budget. A page the terminal
  already holds is shown at once. When the share for prepared pictures is
  full, or the preparing fails, the page is drawn on the loop and does not
  wait. Sixel and the cell blocks prepare no stills: a page is built on the
  loop and never waits.

## When a PDF is not shown

A PDF is shown, in the pager or printed, alone, on a terminal that draws
pictures. Where it cannot be, kiri tells why, as it does of any file it
cannot show, and ends with a failure. The first of these that holds is told:

| What kiri was asked | What it says |
|---|---|
| a PDF among several files (the other files are shown as ever) | `kiri: a.pdf: a PDF is shown on its own, not among other files` |
| output that is not a terminal, such as `kiri a.pdf \| less` | `the terminal cannot show images` |
| `images = off` | `PDF pages are pictures, and images are off` |
| a terminal that draws no pictures | `the terminal cannot show images` |

## Fonts a PDF does not carry

A PDF may name a font without carrying it. hayro then draws with one of its
own Latin fonts, which have no Chinese, Japanese or Korean characters. When
the PDF says that such a font is of one of these, the worker takes a font of
the system instead:

- Only a font with all of printable ASCII and about 20 characters of the
  region (Japan, simplified Chinese, traditional Chinese, Korea) is taken.
- Of those, a family made for the region comes first (its name ends in JP,
  SC, TC or KR), then the weight nearest to 400, then the families reading
  mode falls back to (`Noto Sans CJK JP`, say), then the name.
- When no font fits, the Latin font is used as before, and the text is
  missing. kiri says so once for each region, `Japanese text is left out: no
  Japanese font is installed`: printing on stderr after the last page, the
  pager on its warning line when a page that lacks the font has come. After a
  reload it says so again if the text is still left out.

The system's fonts are read only when a page asks for such a font, and the
choice is kept while the document is open. The chosen file is mapped into
the worker's memory, so the heap limit does not count it; a font file that
is shortened meanwhile ends the worker as a shortened PDF does, which kiri
tells as `the file changed, reload`.

What stays wrong:

- A font that lacks a single rare character draws some other character in
  its place, not a blank.
- The Latin font standing in has `μ`, but hayro looks for it under another
  name and does not draw it: "10 μm" loses its `μ`. In the sans stand-in `·`
  draws as `!` the same way. Both are warned of.
- Text can be very thin when a variable `Noto Sans CJK JP`, whose own weight
  is thin, covers the text: a family made for the region is taken before the
  others, whatever their weight.
- Bold and italic are not asked for: text of a missing font is drawn in the
  same face as regular text.
- With no fitting font, a few signs may draw as other characters: an
  ideographic comma of a Korean font, say.
- A missing font with "Arial", "Helvetica", "Courier" or "Times" in its
  name, such as Arial Unicode MS, is taken for that Latin font, and its
  Chinese, Japanese or Korean text is missing.
- A missing font whose collection is `Identity` does not say which of the
  four it is, and its text draws as wrong Latin letters.
- In vertical text, a comma or a full stop sits where it would in a
  horizontal line: at the lower left of its place, not the upper right.
- Text inside a tiling pattern or a soft mask is left out without a warning.
- Text outside the visible part of a page is told as left out too, though
  nobody would have seen it.
- A page that misses a font is read a second time, under the same CPU limit:
  one that takes nearly all of it to draw may be lost.

This has not been tried on macOS.

## What the limits do not cover

- The limit on new workers holds for one PDF. A document that shows several
  PDFs, which is not built yet, would start workers up to the limit for each
  of them, unless they share one limit.
- The worker can read any file the user can. The limits bound what a
  file costs, not what the worker may reach.
- The CPU time limit and the heap limit have been checked in tests on
  Linux only, with small hostile files made for the tests
  (`tests/fixtures/pdf/hostile.py`): a page that draws a form 2^20 times
  ends the worker by `SIGXCPU` with a limit of one second, and an inflate
  bomb and an image whose header lies end it by `SIGABRT` with a heap limit
  of 64 MiB. Nothing has been tested on macOS.
