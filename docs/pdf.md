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
drawing a page with hayro, and the pager's side of one request and its
answer. A kiri built without the Cargo feature `pdf` answers every open
with the error `this kiri was built without PDF`.

Not built yet:

- **The pager starting it.** Nothing in kiri starts a worker yet. When it
  does, the pager will start one worker for each PDF it shows, keep it as
  long as the document is open, and start a new one after a worker ends.
- **Telling why a worker ended.** The pager does not yet turn how a worker
  ended (the signals below) into a message.

## How the worker is started

The worker is the kiri binary itself, started with `--worker` as its first
argument:

```text
kiri --worker 1 10 2147483648
```

The words after `--worker` are the protocol the pager speaks (`1`), the CPU
seconds one request may take (`10`) and the heap limit in bytes (2 GiB).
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
given. A kiri that is upgraded while a pager runs may start a worker of
another version, and this check catches it. A worker given another number
answers with an error and ends:

```text
ERROR 40
kiri's worker speaks protocol 1, not "2"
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
and height in points (72 to the inch). At most the first 10,000 pages are
listed; a document with more still says how many it has, so the pager can
tell that the list is cut. A page's size is the part of its media box that
its crop box keeps, turned by its rotation. A page whose box is empty or
absurd (a side over 1,000,000 points) is listed as A4, as hayro would draw
it, and asking for it is answered with an error.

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
  damaged`.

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
- **The heap**, 2 GiB by default. kiri's allocator counts the memory the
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
- **The time on the clock**, given by the pager for each request: when it
  passes, the pager stops waiting. Killing the worker then, and starting a
  new one, is not built yet.

## What the limits do not cover

- The worker can read any file the user can. The limits bound what a
  file costs, not what the worker may reach.
- The CPU time limit and the heap limit have been checked in tests on
  Linux only, with small hostile files made for the tests
  (`tests/fixtures/pdf/hostile.py`): a page that draws a form 2^20 times
  ends the worker by `SIGXCPU` with a limit of one second, and an inflate
  bomb and an image whose header lies end it by `SIGABRT` with a heap limit
  of 64 MiB. Nothing has been tested on macOS.
