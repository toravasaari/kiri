---
title: Images
description: Images in every format, with scaling, orientation and alt text.
tags: [images, png, svg, webp]
---

# Images

Each section tells you what to look for; anything else is a bug.
[`README.md`](README.md) shows one PNG.

Images show in kitty unless turned off with `-I`, `KIRI_NO_IMAGES` or the
[configuration file](../docs/config.md). Elsewhere, and when an image cannot
be loaded, its alt text appears in brackets. An image is as large as in a
browser, enlarged only when HTML asks for a size, and never wider than the
text. kiri warns on stderr about the five images in "Alt text" that cannot
be loaded. This photo of a fern, 4845 pixels wide, is shrunk to the text
width:

![Fern](../tests/fixtures/images/photo-large.jpg)

```sh
kiri examples/S06a-images.md
kiri --theme examples/themes/opaque.toml examples/S06a-images.md
kiri --light examples/S06a-images.md
kiri --dark examples/S06a-images.md
NO_COLOR=1 kiri examples/S06a-images.md
```

Transparent parts show the page behind them: the terminal's background, the
theme's `background`, or the page of `--light` and `--dark`. Try a wide
window and a narrow one (about 40 columns), where wide images shrink to the
text and small ones keep their size.

The first image of [`README.md`](README.md) is also a file of its own,
[S06b-pattern.png](S06b-pattern.png). Shown alone it is fitted to the
window, and with other files it comes under a header with its name:

```sh
kiri examples/S06b-pattern.png
kiri examples/S06*
```

Ghostty draws images as kitty does, also inside tmux, but each heading is
an image there. Inside tmux in kitty, with `set -g focus-events on` in
tmux.conf, try:

- `kiri -P examples/S06a-images.md`: every image draws, also the five under
  "Alt text"; kiri asks kitty after printing and sends again what did not
  come.
- `kiri -f examples/S06a-images.md`: change the top heading's text in
  another tmux window and come back, and the heading shows the new text.
  Undo the change afterwards.
- Switch to another tmux window or pane while an animation plays, or lose
  the kitty window's focus, and come back: the animation stands stopped on
  its first frame, with its play button.
- Ctrl+L redraws the screen and the images stay; quitting one of two panes
  with the pager leaves the images in the other.

Inside tmux in xterm (started with `-ti vt340`) or foot, kiri draws sixel
pictures in the pager, at the pane's place, so the pager opens for every
document there. Try `kiri examples/S06a-images.md` in a short pane and in
the right half of a split: the pictures sit in kiri's pane and nowhere
else. Swap the panes (`prefix {`) and enter and leave copy mode: the pictures
follow the pane and come back by themselves, as do a resize and a window
switch. Only `tmux refresh-client` needs Ctrl+L. `kiri -P` prints each
picture in block characters instead.

In a terminal with colour and no image protocol, such as GNOME Terminal or
Alacritty, or tmux in them, `kiri examples/S06a-images.md` draws the pictures
in block characters such as `▀` and `▚` by itself; `--mode blocks` asks for
them in any terminal with colour. The fern shows as a coloured mosaic whose shapes you can still tell, and the
colours are the picture's, not the terminal's; with `--colors 16` they
shrink to the 16 of the terminal's palette (Tango's, when the terminal does
not report its own); with `--colors 256` the dark parts keep their greys and
the detail in the shadows of the fern and the trees, which a coarser grey
would flatten to black. `--colors gray` turns the fern into a grey mosaic with
the same shapes, and `--colors mono` into one of two tones, the terminal's own
foreground and background, so the fern is blocks of one of them on the other,
rougher where the picture is dim. `NO_COLOR=1` brings back the alt text. A
badge or an icon in a line of text, one row high, stays its alt text in
brackets, and so do headings, formulas and diagrams. An animation plays frame
by frame. `kiri --doctor` shows which adapter, characters and colours are
used, and why that set of characters: GNOME Terminal and other VTE terminals
get every group, Alacritty no wedges, and an unknown terminal half blocks and
quadrants only.

Inside zellij in kitty or Ghostty, kiri places each row of an image over
blank cells, as zellij draws no Unicode placeholders, so images show there as
in kitty, and each heading is an image where text sizing is missing. Scroll
the pager: the pictures move with the text and none stays behind. Open the
help with `?`: a picture behind it is dimmed, and one it covers is cut
around it. Split or resize the pane: the pictures come back by themselves
a moment after. `kiri -P` leaves its images in zellij's scrollback, each in
its place. Printed images may go when the pane is resized; that is not
measured yet. An animation plays there too: kiri draws each frame, as in
Ghostty.

## Animations

To play an animated GIF, WebP or APNG in the pager, click it, or select it
with Tab and press `p` or Enter. It shows its first frame with a play
button. A white half circle turns on it while its frames get ready, and
then it plays. A second click or `p` stops it, back on its first frame, and
starting another animation stops the one that plays. It plays as often as its
file specifies, at most 3 times (`animation_plays` in the configuration file;
0 is without limit), and then rests on its last frame with a replay icon.
Scrolling stops it. The status line shows what plays, in a pill at its right:
the alt text, a bar and the time, as `3.2 / 8.0 s`; the key hints come back
when Esc takes the pill off. Tab scrolls to show the whole picture. Printed,
with `-P`, an animation shows its first frame.

Muybridge's race horse, 15 frames of a tenth of a second, gallops for a
second and a half and stands in its last pose. In reading mode the picture
that plays is drawn over the page. Ghostty plays it too, also inside
tmux, where kiri draws each frame again. A sixel terminal such as foot or xterm plays the horse too, kiri
drawing each frame again. The horse changes pose every tenth of a second,
and the pill shows the time running to 1.5 s. There kiri does not wait for all 15
frames: the horse starts as soon as the first is built, and a frame not built
when it is due holds the pose before it, so on a slow machine or a very long
animation the horse may stand a moment on one pose and then jump ahead; the
time in the pill keeps running. In reading mode it plays too, inside the
page: only the rows the horse lies on change, and the text and the other
pictures stay as they are. Behind tmux with `--mode sixel` it shows the first
frame only.

![Muybridge's race horse](../tests/fixtures/images/muybridge-race-horse.gif)

Four more, close together: a square that turns from red to green to blue,
from a GIF and from a WebP, a puzzle piece with eyes, and a bouncing beach
ball from an APNG. Click one and it plays while the others stay still;
click another and the first goes back to its first frame. Two never play at
once.

![Animated GIF](../tests/fixtures/images/animated.gif)

![Animated WebP](../tests/fixtures/images/animated.webp)

![Jiggy](../tests/fixtures/images/jiggy.gif)

![Beach ball](../tests/fixtures/images/beachball-apng.png)

The same file twice plays at one place at a time: click the first square
below and the second keeps its play button, and the other way round.

![Animated GIF](../tests/fixtures/images/animated.gif)

between the two

![Animated GIF](../tests/fixtures/images/animated.gif)

An animation in a table that scrolls sideways, or in a line of text, shows
its first frame in reading mode. Try `kiri --wide scroll
examples/S06a-images.md`: the puzzle piece sits in a cell of a table too
wide for the window, which scrolls with ← and →. Its header is one unbroken
word per cell, so the cells cannot wrap.

| ThIsHeAdErIsSoLoNgBeCaUsEiTiSaPaRtOfThEpArAgRaPhBeFoReItWrItTeNwItHoUtSpAcEsSoThAtThEtAbLeCaNnOtWrApAnDhAsToScRoLlSiDeWaYs | ScRoLlThEtAbLeSiDeWaYsWiThThEaRrOwKeYsToSeEtHeCeLlWiThThEpUzZlEpIeCeAnDtHeWoRdBeSiDeIt |
|---|---|
| ![Jiggy in a cell](../tests/fixtures/images/jiggy.gif) | and a word beside it |

The beach ball ![Beach ball in a line](../tests/fixtures/images/beachball-apng.png) sits in a line of text; in reading mode it shows its first frame and does not play, and with `--no-reading` it should play.

## Scaling

The test pattern, red, green, blue and yellow quadrants on a black grid,
about 32 columns wide and 12 rows high:

![Test pattern](../tests/fixtures/images/pattern.png)

A checkered icon of about two cells, not enlarged:

![Icon](../tests/fixtures/images/icon.png)

A gradient from yellow to blue as wide as the text, and a tall one about 20
columns wide:

![Panorama](../tests/fixtures/images/panorama.png)

![Portrait](../tests/fixtures/images/portrait.png)

A lake in portrait format at 30% of the text width:

<img src="../tests/fixtures/images/photo-portrait.jpg" alt="Portrait photo" width="30%">

## Formats

Each group is a few small images side by side, so that a whole format
fits on the screen.

The same lake under clouds eight times, each upright although the files
store it turned and mirrored in every way EXIF allows, and then the test
pattern stored on its side in a PNG and a WebP, red at the top left:

Orientation:\
<img src="../tests/fixtures/images/exif-1.jpg" height="48" alt="Orientation 1">
<img src="../tests/fixtures/images/exif-2.jpg" height="48" alt="Orientation 2">
<img src="../tests/fixtures/images/exif-3.jpg" height="48" alt="Orientation 3">
<img src="../tests/fixtures/images/exif-4.jpg" height="48" alt="Orientation 4">
<img src="../tests/fixtures/images/exif-5.jpg" height="48" alt="Orientation 5">
<img src="../tests/fixtures/images/exif-6.jpg" height="48" alt="Orientation 6">
<img src="../tests/fixtures/images/exif-7.jpg" height="48" alt="Orientation 7">
<img src="../tests/fixtures/images/exif-8.jpg" height="48" alt="Orientation 8">
<img src="../tests/fixtures/images/pattern-exif-6.png" height="48" alt="PNG with orientation 6">
<img src="../tests/fixtures/images/pattern-exif-6.webp" height="48" alt="WebP with orientation 6">

The lake as a baseline, a progressive and a CMYK JPEG, with the same
colours, then a file cut off halfway, whose lower part is grey or smeared:

JPEG:\
<img src="../tests/fixtures/images/photo-landscape.jpg" height="48" alt="Baseline">
<img src="../tests/fixtures/images/photo-progressive.jpg" height="48" alt="Progressive">
<img src="../tests/fixtures/images/photo-cmyk.jpg" height="48" alt="CMYK">
<img src="../tests/fixtures/images/truncated.jpg" height="48" alt="Truncated">

PngSuite images: 16-bit grey, an 8-bit palette, 16-bit colour with alpha,
interlaced grey and a palette with a transparent background, then a lossy
WebP and a lossless one of grey noise:

PNG and WebP:\
![16-bit grey](../tests/fixtures/images/pngsuite/basn0g16.png)
![8-bit palette](../tests/fixtures/images/pngsuite/basn3p08.png)
![16-bit RGBA](../tests/fixtures/images/pngsuite/basn6a16.png)
![Interlaced](../tests/fixtures/images/pngsuite/basi0g08.png)
![Palette with transparency](../tests/fixtures/images/pngsuite/tbbn3p08.png)
<img src="../tests/fixtures/images/lossy.webp" height="48" alt="Lossy WebP">
<img src="../tests/fixtures/images/lossless.webp" height="48" alt="Lossless WebP">

SVGs are sharp at any size: the test pattern without its grid, from a
plain file and from a gzip-compressed one, a sunset in gradients and a
soccer ball:

SVG:\
<img src="../tests/fixtures/images/pattern.svg" height="48" alt="Pattern SVG">
<img src="../tests/fixtures/images/pattern.svgz" height="48" alt="Compressed SVG">
<img src="../tests/fixtures/images/sunset-icon.svg" height="48" alt="Sunset icon">
<img src="../tests/fixtures/images/soccer-ball.svg" height="48" alt="Soccer ball">

Four SVGs are black lines on a transparent background, as in a browser, so
they show only on a light background, a light terminal or `--light`: the
forces on an airfoil, labelled in Greek in the system's sans-serif font, a
gearset diagram labelled in its serif font, a racetrack with numbered
corners, and a silhouette with softly blurred edges:

Black SVG:\
<img src="../tests/fixtures/images/airfoil-forces.svg" height="96" alt="Forces on an airfoil">
<img src="../tests/fixtures/images/planetary-gearset.svg" height="96" alt="Planetary gearset">
<img src="../tests/fixtures/images/speedway.svg" height="96" alt="Speedway">
<img src="../tests/fixtures/images/silhouette.svg" height="96" alt="Silhouette">

The full build, the default, also shows BMP, TIFF, QOI, PPM, TGA and ICO.
Here is the test pattern in the first five, each like the first image on
this page, and the transparency example in an ICO. A build without default
features shows their alt text and warns about each:

Formats:\
<img src="../tests/fixtures/images/pattern.bmp" height="48" alt="BMP">
<img src="../tests/fixtures/images/pattern.tif" height="48" alt="TIFF">
<img src="../tests/fixtures/images/pattern.qoi" height="48" alt="QOI">
<img src="../tests/fixtures/images/pattern.ppm" height="48" alt="PPM">
<img src="../tests/fixtures/images/pattern.tga" height="48" alt="TGA">
<img src="../tests/fixtures/images/transparent.ico" height="48" alt="ICO">

## Transparency

A red disc and a half-transparent blue square, with the background showing
around them and through the square:

![Transparent](../tests/fixtures/images/transparent.png)

A compass rose without a background of its own, shrunk to the text width.
Its thin lines and points have clean edges, with no halo on any
background:

![Compass rose](../tests/fixtures/images/compass-rose.png)

## Lists, quotes and links

Images in a list and a quote start after the bullet and the bar, and the
bar runs beside every row of the image:

- ![Icon in a list](../tests/fixtures/images/icon.png)

- An item with text, then an image lined up with the text:

  ![Pattern in a list](../tests/fixtures/images/pattern.png)

> ![Pattern in a quote](../tests/fixtures/images/pattern.png)

> > ![Panorama in a nested quote](../tests/fixtures/images/panorama.png)

A linked image shows, but clicking it does nothing yet:

[![Linked icon](../tests/fixtures/images/icon.png)](https://example.com)

## HTML images

An `<img>` on a line of its own shows like a Markdown image: the checkered
icon of about two cells.

<img src="../tests/fixtures/images/icon.png" alt="Icon in HTML">

A logo wrapped and centred the way READMEs do it shows in the middle of the
line: the test pattern at half its size, about 16 columns by 6 rows.

<p align="center">
  <img src="../tests/fixtures/images/pattern.png" alt="Half pattern" width="160">
</p>

A `<div align="center">` with the logo on the next line, as many READMEs
start, centres the logo and the line below it, up to its `</div>`:

<div align="center">
  <img src="../tests/fixtures/images/pattern.png" alt="Logo pattern" width="80">

A centred line under the logo.

</div>

The test pattern squashed to 16 columns and 2 rows:

<img src="../tests/fixtures/images/pattern.png" alt="Squashed pattern" width="160" height="40">

The icon enlarged to about 7 columns and 4 rows, a little soft:

<img src="../tests/fixtures/images/icon.png" alt="Enlarged icon" width="64">

The panorama at half the text width:

<img src="../tests/fixtures/images/panorama.png" alt="Half panorama" width="50%">

A `<picture>` shows its `<img>`, the red disc and blue square, never its
`<source>`, a tall gradient:

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../tests/fixtures/images/portrait.png">
  <img src="../tests/fixtures/images/transparent.png" alt="Transparent in a picture">
</picture>

A linked icon shows, but clicking it does nothing yet:

<a href="https://example.com"><img src="../tests/fixtures/images/icon.png" alt="Linked icon in HTML"></a>

## In running text

An image in the middle of a line is drawn in the line's cells. A small one
keeps its size: the icon in <img src="../tests/fixtures/images/icon.png" alt="an icon"> this
sentence is two cells wide, and the line is one row high. So is the icon in
a link, [![an icon](../tests/fixtures/images/icon.png) with
words](https://example.com), and each of two images side by side:
![First icon](../tests/fixtures/images/icon.png) ![Second icon](../tests/fixtures/images/icon.png)

A badge, an image at most one row high and more than twice as wide, keeps its
shape: <img src="../tests/fixtures/images/panorama.png" height="20" alt="a badge"> is
the panorama as a strip standing in the line.

An image a little too high for the row is shrunk into it, keeping its shape:
<img src="../tests/fixtures/images/compass-rose.png" height="28" alt="a compass rose"> is the compass rose, a
little smaller than the row.

A tall image makes its line higher, with its bottom on the text's baseline.
Here <img src="../tests/fixtures/images/pattern.png" height="96" alt="a test pattern"> the test pattern is five rows high, and
these words are on the last.

## Alt text

An image in a table cell still shows its alt text in brackets, for now. An
image in a heading is drawn in the heading's rows, at its own size with its
bottom on the heading's row, as the icon here is:

### A heading with ![an icon](../tests/fixtures/images/icon.png)

| Image | Note |
|---|---|
| ![Icon in a cell](../tests/fixtures/images/icon.png) | Alt text in a table |

A missing file, a file that is no image, a broken SVG, an image with too
many pixels and a remote image show their alt text, and kiri warns about
each on stderr:

![Missing image](../tests/fixtures/images/no-such-file.png)

![Not an image](../tests/fixtures/images/not-an-image.png)

![Broken SVG](../tests/fixtures/images/truncated.svg)

![Huge image](../tests/fixtures/images/huge.png)

![Remote image](https://example.com/image.png)

## Many large photos

The eight photos below are large: 4845 × 2980 pixels, about 58 MB each once
decoded. kiri does not keep them all in memory at once (see
[Image budget](../docs/config.md#image-budget)).

The pager opens at once, with a box and a loading band for each photo. A
photo fills its box when you scroll near it. Scroll down and back up: the
text does not jump, though a photo may take a moment to come back.

<!-- Each photo has a different path, so kiri takes them for eight pictures. -->


![Photo 1 of 8](../tests/fixtures/images/../images/photo-large.jpg)

Photo 1 of 8.

![Photo 2 of 8](../tests/fixtures/images/../images/../images/photo-large.jpg)

Photo 2 of 8.

![Photo 3 of 8](../tests/fixtures/images/../images/../images/../images/photo-large.jpg)

Photo 3 of 8.

![Photo 4 of 8](../tests/fixtures/images/../images/../images/../images/../images/photo-large.jpg)

Photo 4 of 8.

![Photo 5 of 8](../tests/fixtures/images/../images/../images/../images/../images/../images/photo-large.jpg)

Photo 5 of 8.

![Photo 6 of 8](../tests/fixtures/images/../images/../images/../images/../images/../images/../images/photo-large.jpg)

Photo 6 of 8.

![Photo 7 of 8](../tests/fixtures/images/../images/../images/../images/../images/../images/../images/../images/photo-large.jpg)

Photo 7 of 8.

![Photo 8 of 8](../tests/fixtures/images/../images/../images/../images/../images/../images/../images/../images/../images/photo-large.jpg)

Photo 8 of 8.

### Photos given on the command line

Photos given as arguments are read near the view too, not all when the
pager opens. From the `examples` directory, give kiri several large photos
under different names, such as the same photo copied:

```
mkdir -p /tmp/photos && for n in 1 2 3 4 5 6 7 8; do
  cp ../tests/fixtures/images/photo-large.jpg /tmp/photos/photo-$n.jpg
done
kiri /tmp/photos/*.jpg
```

The pager opens at once, with a box for each photo and the first one
filling in. Scroll down and back up: a photo fills its box when you get near
it, and the ones far away are let go of, so memory stays near the
[budget](../docs/config.md#image-budget). Try it with `-p` too.

## In reading mode

In reading mode, which is the default, an image is in the page at its
natural size in CSS pixels, shrunk to the column when it is wider. An image
in the middle of a line stands on its baseline, as the badge here does:
<img src="S06b-pattern.png" width="16" alt="a badge">. An image that cannot
be shown is its alt text in grey.

## Editing and stopping

Run this in kitty with `$VISUAL` or `$EDITOR` set (see
[Editor](../docs/config.md#editor)). Scroll so that a paragraph is at the top
of the window, near a picture in this document, and press `E`. Your editor
opens this file at the line where that paragraph starts. Change a word in the
paragraph, save and close the editor. kiri comes back at once, shows the document at the same
place, with the top line where it was, shows your change there, and draws
the pictures again. The status line shows `reloaded`.

Press Ctrl+Z to stop kiri: the shell's prompt comes back. Type `fg` and kiri
comes back at the same place, drawn whole, pictures too. Run kiri with no
shell to go back to, as `kitty kiri S06a-images.md` does, and Ctrl+Z does
nothing but show `no shell to go back to` on the status line; kiri stays on
the screen.
