---
title: PDF pages
description: The pages of a PDF as pictures, zoomed with z or fitted with v.
tags: [pdf, experimental]
---

# PDF pages

A document for checking the pages of a PDF by eye in a real kitty window.
The pages are drawn by kiri's worker, and the PDF is not a Markdown file, so
it is its own command, run from a checkout:

```sh
kiri tests/fixtures/pdf/three-pages.pdf
```

kiri asks the worker how many pages the file has and how large they are
before the pages are shown, so the pages are those of whatever PDF you give it.
Try `tests/fixtures/pdf/encrypted.pdf` and `tests/fixtures/pdf/truncated.pdf`
too: each ends with a line that says why it cannot be shown, `the PDF is
encrypted` and `the PDF is damaged`.

## What you should see

Three pages one under the other, each at its natural size and drawn when it
comes: first a box where it will be, then the page. The first is an A4 sheet
standing up, the second an A4 sheet lying down, so it is wider and lower than
the first, and the third is narrow and four times as tall as it is wide, so
it reaches far below the window. Scroll to see it; `q` quits.

A page narrower than the window stands in its middle, with the same empty room
on both sides, and in a window wide enough each page is as large as its sheet
would be in a browser: the text of an A4 page is about the size of reading
mode's. In a window narrower than a page the page is as wide as the window.

Page the document down: the page below the window is drawn before you reach
it, so it is there when you scroll to it. Replace a copy of the PDF with
another PDF while the pager is open, and the pages of the new version are
drawn as they come.

Press `z` and `Z` to zoom, or turn the wheel with Ctrl held: the pages grow
and shrink by a step, and the status line says how large they are, as
`zoom: 110 %`, which is of the page at the top of the view. Where the window
holds that page below the zoom, the percent has a star, as `zoom: 80 %*`, and
`z` goes no further. `KIRI_ZOOM=1.5 kiri tests/fixtures/pdf/three-pages.pdf`
starts at 150 %.

Scroll down until only a few lines of the first page are left at the top of the
window and press `v`: the zoom changes so that the page that had the most rows
in the window, the second unless your window is very tall, is as high as the
window, or as wide, and its top is at the window's top. The status line says the
zoom it came to. Nothing is remembered: `v` again changes nothing, `z` and `Z`
go on from that zoom, and `V` is 100 % again, on the same page.

Space and `b` stop at the tops of the pages. After `v` on the second page, Space
goes to the top of the third, which is taller than the window, and then through
it a window at a time; `b` comes back the same way. `PgDn` and `PgUp` move a
window. After `v` a page is as tall as the window, so each press of PgDn turns
whole pages; in a window whose width keeps a page shorter, as in
`three-pages.pdf`, each press moves the pages a little against the window, which
is expected. Between two pages you see no empty row, only a thin
gap that differs from one page size to another: the rest of the last row, which
the picture does not fill, and a thin strip under the picture.

Press `v` with the third page, four times as tall as wide, in most of the
window: it is a thin strip as high as the window, and `G` and `j` go no further
than its top. In a window of 42 rows or more, press `Z` too: the page gets
lower than the window, its top stays at the window's, empty rows show below it,
and `j` still goes no further.

A zoom pressed with a page's top scrolled past keeps you on that page, as far
into it as you were. Press `G` and then `z` or `Z`: you stay at the end.
Press `G`, `k` a few times and `Z` until the view stops at the end, then `z`
as many times: you are on the row you left, not at the end.

Make the window narrower or wider, by a column or by dragging its edge. A page
wider than the window takes the new width, to the column, and the picture it
had stays, scaled and plain, until the new one is drawn, which is sharp at the
width the page is shown at and not scaled. A page narrower than the window
keeps its size and stays in the middle. Dragging the edge shows the pages
scaled while you move it, and they turn sharp a moment after you let go, also
if you scroll meanwhile; a page is never paler for it. A zoom is drawn the
same way: the pages are scaled for a moment and then sharp. Scroll halfway
down a page, drag the edge in until the page shrinks, and drag it back: you
are on the line you started from.

## Printed without the pager

```sh
kiri --paging never tests/fixtures/pdf/three-pages.pdf
```

The same three pages are written straight into the terminal, one after the
other with a blank line between them, and the shell's prompt comes back
below the third. kiri draws one page at a time, so each comes a moment after
the one above it. Ctrl-C stops it: the pages written so far stay, and no
more come.

The pages need a terminal that draws pictures. With `--no-images`, in a
pipe or among other files, kiri says why the pages are not shown; in a pipe,
as for an image file, that the terminal cannot show images.
