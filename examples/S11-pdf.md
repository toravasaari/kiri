---
title: PDF pages
description: The pages of a PDF as pictures, each as wide as the window.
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

Three pages one under the other, each as wide as the window and drawn when
it comes: first a box where it will be, then the page. The first is an A4
sheet standing up, the second an A4 sheet lying down, so it is lower than
the first, and the third is four times as tall as it is wide, so it reaches
far below the window. Scroll to see it; `q` quits.

Page the document down: the page below the window is drawn before you reach
it, so it is there when you scroll to it. Replace a copy of the PDF with
another PDF while the pager is open, and the pages of the new version are
drawn as they come.

Make the window narrower or wider, by a column or by dragging its edge. Each
page takes the new width, to the column, and the picture it had stays, scaled
and plain, until the new one is drawn, which is sharp at the width the page
is shown at and not scaled. Dragging the edge shows the pages scaled while you
move it, and they turn sharp a moment after you let go, also if you scroll
meanwhile; a page is never paler for it.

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
