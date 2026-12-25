---
title: Tables
description: Narrow, stacked and wide tables, and how their rows are marked.
tags: [tables, wrapping, rows]
columns:
  - name: Language
    type: text
    align: left
  - name: Released
    type: number
    align: right
layout:
  narrow:
    below: 40 columns
    cells: wrap
  stacked:
    when: a word does not fit
    rows: one block each
---

# Tables

Each section tells you what to look for; anything else is a bug. Themes and
colourless output: [README.md](README.md):

```sh
kiri examples/S03a-tables.md
```

The front matter above the first heading is a table too. Its `columns`
list is drawn as a small table for each map, one under the other, and its
`layout` map has a table in its cells and one more inside that. All their
borders stay in line.

## Narrow tables

This table is wider than the text, so its cells wrap inside the columns,
the right-aligned notes included. The borders stay in line, `new` is
inline code, and the link is a link. No short word is split while another
column can give up room.

| Element | Status | Notes |
|:--------|:------:|------:|
| Headings | done | Scaled with OSC 66 in kitty, bold and coloured elsewhere, with a rule or a band from the theme |
| Tables | `new` | Wrapped inside their columns when the window is narrow, keeping *inline* styles and [links](https://example.com) |
| Links | `new` | [A link with a long text wraps over the lines of its cell in a narrow window](https://example.com/cell) |

In the pager, Tab selects the link in the last row as one link: every
line of it shows in reverse video at once.

## Inline code in tables

The commands in this table wrap at their spaces, and the table stays a box
down to about 35 columns. With `inline_code_wrap = false` in your theme,
each command stays on one line at about 70 columns and wider.

| Step | Command | What it does |
|------|---------|--------------|
| Stage | `git add -p` | Picks the changes to commit, hunk by hunk |
| Commit | `git commit -m "Fix the parser"` | Records them with a message |

## Stacked tables

This table cannot fit without splitting short words, so each row becomes
a block: one line per cell, the header in bold, a colon and the value, with
thin rules between the rows. Empty cells show their header alone, and the
styles inside cells still show. Below about 27 columns each value goes
under its header.

| Language | Paradigm | Typing | Memory | Concurrency | Released | Toolchain | License | Notes |
|----------|----------|--------|--------|-------------|---------:|-----------|---------|-------|
| Rust | multi-paradigm | statically | ownership | async/await, threads | 2015 | cargo/rustup | MIT/Apache-2.0 | A crab 🦀, `cargo build`, and [the book](https://doc.rust-lang.org/book/) |
| Python | multi-paradigm | dynamically | garbage-collected | asyncio, threads | 1991 | pip/uv | PSF-2.0 | *Batteries included*: a large standard library, an interactive shell, and a package index with hundreds of thousands of projects to install |
| Lisp | functional | dynamically | garbage-collected | | 1958 | | | |

> The same table in a quote, stacked inside the bar:
>
> | Language | Paradigm | Typing | Memory | Concurrency | Released | Toolchain | License | Notes |
> |----------|----------|--------|--------|-------------|---------:|-----------|---------|-------|
> | Rust | multi-paradigm | statically | ownership | async/await, threads | 2015 | cargo/rustup | MIT/Apache-2.0 | A crab 🦀 |
> | Lisp | functional | dynamically | garbage-collected | | 1958 | | | |

## Row distinction

By default every second row is shaded, the header not. `NO_COLOR` shades
nothing. The notes below are long enough to wrap, to show how each style
treats the lines of a value:

| Step | Note |
|------|------|
| One | The first row, whose note is long enough to wrap onto a second line in most windows, and then some more to be sure of it |
| Two | The second row, shaded by default, and its note is just as long, so that its wrapped lines show how each style marks them |
| Three | The third row, short |
| Four | The fourth row, shaded by default too, with a note long enough to wrap onto a second line in a window of average width |

The other styles change every table drawn with borders; a stacked table
keeps its layout. `lines` draws a thin rule between the rows, `indent`
starts a wrapped value's later lines two cells in, `underline` underlines
each row's last line except the last row's, and `off` marks nothing. Plain
text output marks the rows only with `lines` and `indent`:

```sh
kiri --table-rows underline examples/S03a-tables.md
```

## Wide characters in tables

| 名前 | Emoji | Flag |
|------|-------|------|
| 東京 | 🦀    | 🇯🇵   |
| Oslo | 🌲🌲  | 🇳🇴   |
| Koti | 👨‍👩‍👧    | 🇫🇮   |

Every row has its borders in line.

## HTML tables

A table written in HTML is drawn as the Markdown tables above are. This
one has a `<thead>` with `<th>` cells and a picture and a line break in a
cell, and its last two rows have no `</td>` and no `</tr>`. Look for the
header in bold, the borders in line and the picture inside its cell, and for
the rows with no end tags looking the same as the one with them. In a narrow
window it wraps and stacks as they do.

<table>
  <thead>
    <tr><th>Item</th><th>Look</th><th>Notes</th></tr>
  </thead>
  <tbody>
    <tr><td>Icon</td><td><img src="../tests/fixtures/images/icon.png" width="32"><br>a small picture</td><td>The picture and its line stay in the cell.</td></tr>
    <tr><td>Fern<td>plant<td>A row with no end tags.
    <tr><td>Crab<td>animal<td>Another one, drawn the same.
  </tbody>
</table>

## A table without a header

Most of the HTML tables in READMEs are no tables of data but grids that
set pictures side by side. Without a `<th>` or a `<thead>` this one has no
header row: look for no bold row and no line under the first row. A picture
and its name in `<sub>` are in each cell, the name on the line under the
picture. The centring of the cells is not applied yet.

<table>
  <tr>
    <td align="center"><img src="../tests/fixtures/images/icon.png" width="32"><br><sub>Icon</sub></td>
    <td align="center"><img src="../tests/fixtures/images/pattern.png" width="64"><br><sub>Pattern</sub></td>
    <td align="center"><img src="../tests/fixtures/images/jiggy.gif" width="64"><br><sub>Jiggy</sub></td>
  </tr>
</table>

## Lists and headings in a cell

A cell of an HTML table may hold more than a line of text. The first cell
below has a list with a nested one, the second a heading and a paragraph,
and the third text that Markdown sets between blank lines; the table has a
caption above it. Look for the bullets and numbers as text at the start of a
line of the cell, the nested list further in, and the heading as a bold
line. A wrapped line of an item starts at the cell's left edge, not under
the item's text.

<table>
  <caption>What the cells hold</caption>
  <tr><th>List</th><th>Heading</th><th>Markdown</th></tr>
  <tr>
    <td><ul><li>Salt</li><li>Flour<ul><li>Rye</li><li>Oat</li></ul></li></ul><ol start="3"><li>Third</li><li>Fourth</li></ol></td>
    <td><h3>A heading</h3>and a paragraph under it</td>
    <td>

**Bold** and `code`, from Markdown

</td>
  </tr>
</table>

A cell may also hold a centred block, a `<p align="center">` or a
`<div align="center">`. It is read as the paragraphs and headings it holds,
not centred, as the `align` of cells is not applied yet. Look for the two
lines of the first cell and the heading of the second at the left edge of
their cells.

<table>
  <tr>
    <td><div align="center"><p>First line</p><p>Second line</p></div></td>
    <td><h3 align="center">Heading</h3></td>
  </tr>
</table>

## A table that stays source

Some HTML tables are not read yet and are shown as written, muted, as
before: the first has a `colspan` and the second a `<pre>` in a cell. Look
for each as the whole source of the table, not half of it. The third has a
fenced code block in a cell, so its tags are dim and the content of its
cell is shown on its own, as any HTML with Markdown inside is.

<table>
  <tr><td colspan="2">A cell over two columns</td></tr>
  <tr><td>a</td><td>b</td></tr>
</table>

<table>
  <tr><td><pre>fn main() {}</pre></td></tr>
</table>

<table>
  <tr><td>

```
let x = 1;
```

</td></tr>
</table>

## A CSV file

A CSV file is a table too, with its first row as the header. The file
[S03b-table.csv](S03b-table.csv) has four columns and three rows, and the
quoted note "Lake view, open all year" stays in one cell with its comma:

```sh
kiri examples/S03b-table.csv
```

## A long table

In the pager, a table of more than 128 rows is laid out a stretch of rows
at a time, so that a CSV file of a million rows opens at once and shows
every row. A CSV's columns are as wide as all its rows ask for, which kiri
finds as it reads the file: in
[S03c-long-table.csv](S03c-long-table.csv), of 300 rows, the note of day
200 is longer than any before it, and its column is as wide as that note,
as far as the window lets it, from the first screen on:

```sh
kiri examples/S03c-long-table.csv
```

A Markdown table of more than 20 000 cells takes the widths its first rows
ask for, the first 128, or fewer when the table has more than eight
columns, and a longer cell further down wraps in its column; `:w`, or `r`,
fits the columns to every row. A followed file that grows keeps its
widths, so that the view stays calm, until `:w` or `r`.

## In reading mode

In reading mode, which is the default, the tables are in the proportional
font, as wide as their content, and the front matter is as wide as the text
column. Nested tables shade their own rows, also inside a shaded row of the
table around them. A table is a rounded frame with lines between the columns
and under the header; for a line round every cell, as GitHub draws tables,
use `table_style = "grid"` in a theme file:

```sh
echo 'table_style = "grid"' > /tmp/grid.toml
kiri --theme /tmp/grid.toml examples/S03a-tables.md
```
