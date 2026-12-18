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

The open is not built yet. Until it is, kiri shows the three pages of this
file whatever PDF it is given, at the sizes of this one, so check it with
this file only. A page the file lacks says why it could not be drawn.

## What you should see

Three pages one under the other, each as wide as the window and drawn when
it comes: first a box where it will be, then the page. The first is an A4
sheet standing up, the second an A4 sheet lying down, so it is lower than
the first, and the third is four times as tall as it is wide, so it reaches
far below the window. Scroll to see it; `q` quits.

Make the window narrower or wider. Each page takes the new width, and the
picture of the old width stays, paler, until the new one is drawn.

The pages need a terminal that draws pictures. With `--no-images`, in a
pipe or among other files, kiri tells that the pages are not shown, as it
did before they were.
