---
title: Code
description: Highlighting, wrapping and inline code.
tags: [code, highlighting]
editor:
  highlighting:
    themes:
      dark:
        name: base16-ocean.dark
        background: "#2b303b"
      light:
        name: InspiredGitHub
        background: "#ffffff"
---

# Code

Each section tells you what to look for; anything else is a bug. Themes and
colourless output: [README.md](README.md):

```sh
kiri examples/S04a-code.md
```

The front matter above the first heading is a table. Its `editor` key nests
three levels of tables, and the fourth level, the value of `themes`, is
highlighted YAML on a code background, not one more table.

## Highlighting

A code block is coloured by its language, the word after the opening
fence: keywords, strings, comments and numbers each have a colour, and the
language's name is at the right end of the box's top row.

```sh
if make check; then
    echo "all green" # a comment
fi
```

```python
def greet(name):
    """Say hello."""
    return f"Hello, {name}!"  # a comment
```

```yaml
theme:
  name: kiri
  sizes: [1, 2, 3]
```

```json
{"name": "kiri", "tags": ["markdown", "kitty"], "stable": false}
```

A block marked `text`, or in a language kiri has no grammar for, is in the
plain colour, still in its box with its name, and so is a block with no
language:

```text
[theme]
name = "kiri" # a comment
size = 3
```

```
plain text, in the plain colour
```

## Copying

In the pager with the mouse on, each code block has a copy icon at the
right end of its top row, after the language's name. Tab selects a block as it
does a link: in reading mode a frame goes round it, and as text its box turns
lighter. `c`, Enter or a click
anywhere in the box copies it, the code alone and without the last line break,
and the icon is a check mark for as long as the status line shows `copied`. A
block that a click selected lets go of its frame or highlight with the message.

```sh
echo "copy me"
echo "and me"
```

## A file shown as text

Only a Markdown file is rendered. Any other text file is shown as it is,
highlighted when kiri knows its language from its extension or name:
`config.yaml`, `Makefile` and `.gitignore` are highlighted, `notes.txt` and
`LICENSE` are not. It has no box, starts at the left margin, and wraps at
the window's edge. It has no copy icon and Tab does not stop at it, but `c`
copies it whole.

```sh
kiri examples/S04b-config.yaml
kiri examples/S04c-notes.txt
git diff | kiri
```

The YAML file has coloured keys, strings and a comment, and the text file
the terminal's own colours. Piped JSON or a diff is shown the same way,
while piped Markdown is still rendered.

## Code blocks

A line too long for the window wraps inside the block, the continuation
at the code's left edge, the background ending at the same right edge on
every line.

```rust
let line = "long enough to wrap in most windows, with its spaces kept as written and nothing lost at the break";
```

Inline code keeps its runs of spaces: `git  commit   -m` has two spaces
after `git` and three after `commit`.

## Code in HTML

A `<pre>` block, with a `<code>` in it or without, is a code block as a
fence is; its language is the `lang` of the `<pre>` or a `language-` class
of the `<code>`. The two here look like fenced ones: the Rust one coloured,
with `<hi> & bye` in its string, and the `sh` one with `make check`.

<pre><code class="language-rust">fn main() {
    println!("&lt;hi&gt; &amp; bye");
}
</code></pre>

<pre lang="sh">
make check
</pre>

A `<pre>` in a one-line `<details>` is a code block too, under the bold
summary:

<details><summary>Code in a details</summary><pre lang="sh">make check</pre></details>

A `<pre>` with other tags inside stays as source in the muted colour:

<pre>
<u>x</u>
</pre>

## Hidden characters

Some characters are invisible, and some change the order of the text around
them. The first block has several of the second kind inside a string. By
default, kiri adds a background highlight from the first one to the end of the
line. In reading mode the text is also shown in the other order: `// check
admin` looks like a comment at the end of the line, but the compiler reads it
as part of the string. With `--no-reading` the terminal decides the order;
kitty keeps the written one.

```javascript
function checkAccess(accessLevel) {
  if (accessLevel != "user‮ ⁦// check admin⁩ ⁦") {
    return grantAdmin(accessLevel);
  }
  return denyAccess(accessLevel);
}
```

The second block has a zero-width space in `label` and a run of tag characters
in `note`, all invisible. kiri shows each place as one mark, `▯`. The flag in
`scotland` is also made with tag characters, but they form a flag, so kiri marks
none of them.

```javascript
const label = "pay​ment";
const scotland = "🏴󠁧󠁢󠁳󠁣󠁴󠁿";
const note = "done󠁳󠁥󠁮󠁤󠀠󠁴󠁯󠀠󠁡󠁤󠁭󠁩󠁮";
```

Below each block, kiri adds a warning line for each kind, with the line numbers,
such as `⚠ line 2: direction controls reorder the text`. With `--bidi off`, the
direction controls show as marks and do not reorder the text, and the line
below the first block reads `⚠ line 2: 4 hidden characters`. With
`--hidden-characters keep`, nothing is marked, there is no warning line, and
every character is written as it is.
