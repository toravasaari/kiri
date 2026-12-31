# Pictures in block characters

Some terminals draw no pictures at all: GNOME Terminal and other VTE
terminals, Alacritty, plain xterm, and tmux or ssh in any of them. kiri
still shows a picture there, built out of coloured block characters such as
`▀`, `▚` and `◢`, each cell in two colours. This page tells when kiri does
that, how a picture becomes characters, which characters a terminal gets and
what the colours do. The settings are in [config.md](config.md#mode), and
`kiri --doctor` ([doctor.md](doctor.md)) shows what kiri chose in your
terminal.

![A compass rose drawn in block characters in GNOME Terminal](assets/blocks-compass.png)

The picture above is the compass rose of kiri's test pictures, about 40 columns
wide. You can see the shapes and the colours, and that the letters are
blurred; the last point matters below.

## When kiri uses it

- **By itself**, when nothing else can draw pictures: the terminal has no
  image protocol (neither kitty's nor sixel), the output has colour, and
  `TERM` is not `linux`. `kiri --doctor` shows `automatically: no image
  protocol draws here` in its "Blocks chosen" row. A terminal that has sixel,
  such as Konsole, WezTerm, mlterm, foot or xterm started with `-ti vt340`,
  gets sixel pictures instead; only where the output goes through tmux's
  passthrough and is printed, not paged ([tmux.md](tmux.md)), are blocks used
  there too.
- **When you ask**: `kiri --mode blocks photo.png` draws blocks in any
  terminal that has colour, also one that draws real pictures.
- **Not** with `--no-images` (`-I`), which shows alt text, nor under
  `NO_COLOR`, which leaves the characters no colour to make a picture from,
  nor in the modes `plain` and `ansi`.

The number of colours comes from the terminal, and you can set it:
`--colors 16|256|gray|mono|truecolor` or `KIRI_COLORS`, as
[Colours](config.md#colours) describes. A terminal that reports 24-bit colour
gets truecolor.

### What stays text

A block picture is coarse: a cell is the size of a letter, so a picture 80
columns wide is only 640 pixels across, in cells of two colours each. Things
that need fine pixels therefore stay text, as they do with `--no-images`:

- **Reading mode** (`--reading`), which turns the document into pictures of
  its text, because the text would not be readable. kiri reports it and shows
  the document as text.
- **Headings** at their normal size, one row high, and **formulas** and
  **diagrams**, which are shown as their source.
- **Small pictures in a line of text.** A picture that the layout shows
  in one row, which is any picture up to about three rows high, such as a
  16-pixel icon in a sentence, keeps its alt text; a few cells would only be
  a smudge. A larger picture in text is drawn.

Text inside a picture is blurred for the same reason, as the letters N, E, S
and W of the compass show.

## How a picture becomes cells

kiri shrinks the picture to the cells it will take, 8 pixels across and 16
down for each cell, and then looks at one cell at a time. A cell can show two
colours and one character: the character sets which pixels of the cell take
the first colour (the foreground) and which the second (the background).

Every block character is such a *mask*. `▀` marks the upper half of the cell,
`▌` the left half, `◢` the lower right half cut along the diagonal. kiri
tries the characters of the set the terminal draws (next section), and for
each one:

1. The first colour is the average of the cell's pixels under the mask, and
   the second the average of the pixels outside it. Those are the two colours
   that fit the pixels best for that mask.
2. The error is how far the cell's pixels are from their colour, squared and
   added up over the cell.

The character with the least error wins, and the cell is written as that
character with its two colours. A cell of one colour is a space on that
colour. A character and its opposite (`▀` and `▄`) draw the same cell with
the colours swapped, so kiri tries only one of each pair.

![One cell, enlarged: its pixels and three candidate characters](assets/blocks-cell.png)

The figure shows one cell. A diagonal edge runs through it, dark blue above
and left, sand below and right, with a little noise. Three characters are
tried:

- the upper half `▀`: it paints the top half grey-blue and the bottom half
  sand, and misses the edge, with an error of about 1.2 million;
- the left half `▌`: it fits worse, about 1.3 million;
- the lower-right wedge `◢`: its mask follows the edge, the two colours are
  almost the cell's own, and the error is about 0.2 million.

The wedge wins. (The numbers are the squared differences of the red, green
and blue values from 0 to 255, summed over the 128 pixels.) A cell of one
colour ends as a space.

## The character sets

Characters come in groups; the more groups, the finer the edges a cell can
follow.

![The six groups of characters: half blocks, quadrants, eighths, sextants, wedges and octants, each with some of its masks](assets/blocks-groups.png)

The groups, from coarse to fine: half blocks (`▀ ▄`), quadrants (`▘ ▚ ▛`),
eighths (`▂ ▎`), sextants (`🬀 🬋`), wedges (`🬼 ◢`) and octants (`𜴀`). Only some
of each are in the figure.

Which groups kiri uses depends on the terminal, because a terminal that
takes a character from a font and not from its own drawing code shows gaps
and fringes, boxes where the font has none, or glyphs that run over the edge
of the cell, and a picture gets stripes from that. kiri recognises the
terminal by the name it gives (`kiri --doctor` shows it in the Terminal row;
Alacritty gives none, so kiri takes it from `TERM` or `ALACRITTY_WINDOW_ID`)
and uses the groups that were measured to look right in it:

| Terminal | Groups |
|---|---|
| kitty, Ghostty, GNOME Terminal and other VTE terminals | all six |
| Konsole, foot | all but the octants |
| Alacritty, WezTerm | up to the sextants, not the wedges |
| any other: mlterm, xterm, a terminal that does not name itself | half blocks and quadrants |

The measurements are of one version of each terminal (kitty 0.47.1, Ghostty
1.3.0-dev, VTE 8400 of GNOME Terminal, Konsole 25.12.3, foot 1.25.0,
Alacritty, WezTerm 20240203, mlterm 3.9.4, xterm 407), and the table follows
them. A later version may draw more than kiri uses; it is then only coarser
than it could be. Half blocks and quadrants are usable in every terminal
measured (mlterm's half blocks have a faint fringe, xterm's quadrants a
seam), so they are the safe set for the terminals that are not named.
Behind tmux kiri takes the name of the terminal outside from tmux, which
gives it in tmux 3.6, and the set follows that name. `kiri --doctor` shows the set in the
"Block characters" row and the reason in "Block characters, why".

Konsole, foot, WezTerm, mlterm and xterm with sixel draw sixel pictures by
themselves; they get blocks, with the set above, when you ask for
`--mode blocks`.

## Colours

The cell's two colours are written as the terminal can show them.

- **Truecolor** (24-bit): the two averages as they are. This is the picture
  at its best, and the default where the terminal reports 24-bit colour.
- **256 colours**: the same cells, with each colour replaced by the nearest
  of the terminal's colours number 16 to 255 (the colour cube and the greys;
  the first 16 are left out).
- **16 colours**: two colours of the terminal's own 16, or its default
  foreground and background, and that needs more than an average: the
  average of a cell is hardly ever one of 16 colours. kiri tries every
  character with every pair of the 16 and judges a pair by two things: the
  pixels under and outside the mask, as above, and the colour the cell has
  from a distance, where the eye mixes the two colours by how much of the cell
  each covers. Without the second, a plain grey would win over a pattern of two
  distant colours. Before this, a *tone step* lifts the lightest tones of the
  picture and strengthens faint colours, because 16 colours do not reach
  either. The 16 colours are the terminal's own, as it answered kiri's
  question; if it did not answer for all 16, kiri takes Tango's, the
  colours of GNOME Terminal.
- **Grey** (`--colors gray`): the same cells as truecolor, with each colour
  replaced by the nearest of black, white and the 24 greys of the 256
  palette. A picture for a terminal or a printout without colour, in as many
  tones as the palette has. kiri never picks it by itself.
- **Black and white** (`--colors mono`): the pairs as in 16 colours, but the
  only two colours are the terminal's own foreground and background, so a
  picture is made of characters alone; a cell is a block, or the same block
  with the colours swapped by reverse video. There is no tone step,
  so a faint picture comes out rough. kiri never picks it by itself either.

![The same photograph in truecolor, in 256 colours, in 16 colours, in grey and in black and white](assets/blocks-depths.png)

The picture is a fern from kiri's test pictures, about 40 columns wide, in the
five depths, as GNOME Terminal shows them. 256 colours comes out darker and
flatter; 16 colours is a poster of a few colours that holds the shapes; grey
keeps the lights and darks; black and white keeps only the outline of the
bright leaf.

Truecolor and 256 colours take about 25 milliseconds for a picture 80 columns
wide on one core, and so does grey (up to about 80 for a larger picture).
Black and white tries pairs and takes 40 to 140 milliseconds, and 16 colours
about a quarter of a second with all six groups; with only half blocks and
quadrants, about 40 milliseconds. These are release builds on a busy machine,
the large test photograph for the first three figures and a few photographs
for black and white.

## Animations

An animated GIF, WebP or APNG is drawn frame by frame: each frame is a
picture of blocks, written again where the one before it was, when you start
it, as [Animations](config.md#animations) describes. kiri draws every frame
itself, and a frame that is not ready when it is due shows the frame before it
until it comes, so an animation cannot play faster than kiri builds its
frames. Blocks make each frame's characters on the thread that builds the
frames, before the frame is due, so a key is read while the frames are being
made, and drawing a frame holds the pager no longer in the first loop than in
the second. Making the frames still takes time: in truecolor and 256 colours about 25
milliseconds a frame at 80 columns, and 16 colours a quarter of a second a
frame with all six groups, which limits how fast the frames come. A narrower
window makes the frames quicker.

The start is not all off the loop. The button and each step of the turning
mark that waits for the frames are drawn into the picture's pixels, so the
start still makes a whole picture on the loop for each of them. At 80 columns
in 16 colours with all six groups a step takes about 0.2 seconds, and at 120
by 34 about 0.45 seconds, so a key can wait that long while the mark turns.
