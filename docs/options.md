# Options

These are the options kiri takes on the command line.

| Option | Meaning |
|---|---|
| `--format FORMAT` | What the file is: `markdown`, `csv`, `tsv`, `mermaid`, `text` (shown as it is), `math`, `image`, `pdf`, or an image format such as `png` |
| `--mode auto\|plain\|ansi\|kitty\|sixel\|blocks` | Override what kiri detects; `auto` unless set; see [Mode](config.md#mode) |
| `--colors 16\|256\|gray\|mono\|truecolor` | The number of colours the terminal shows, or, for pictures in block characters, grey or black and white; unset, the terminal's own answers decide; see [Colours](config.md#colours) |
| `--width N` | Render for `N` cells instead of the terminal width; 0 is the terminal's width; see [Width](config.md#width) |
| `--theme FILE-OR-NAME` | Colours and heading sizes, from a file or from a theme's name; see [Theme](theme.md) and [Theme](config.md#theme) |
| `--light`, `--dark` | Short for `--theme light` and `--theme dark`: a light or dark page in greys; see [Paper themes](theme.md#paper-themes) |
| `-M`, `--no-margins` | No margins or padding, so text and code copy cleanly |
| `--margins` | Keep the margins, whatever the environment and configuration set; see [Margins](config.md#margins) |
| `-I`, `--no-images` | Show images as their alt text, without reading them, and diagrams as code |
| `--images` | Show images, whatever the environment and configuration set; also behind tmux with sixel when kiri has no keys to read, where `images = "auto"` prints alt text |
| `--max-image-size MB` | Largest image file to read: 10 MB unless set, at most 100; see [Largest image](config.md#largest-image) |
| `--image-memory MB` | Most image memory the pager keeps in the terminal: 128 MB unless set, from 16 to 4000; printing has no budget; see [Image memory](config.md#image-memory) |
| `--image-budget MB` | Most decoded pictures the pager keeps in kiri's memory: 256 MB unless set, from 16 to 4000; the pictures on the screen are always kept; printing has no budget; see [Image budget](config.md#image-budget) |
| `--paging always\|auto\|never` | When to show the document in the pager; `auto` unless set; with `auto`, a document longer than the window, and every document behind tmux with sixel |
| `-p`, `-P` | The pager always (`--paging always`) or never (`--paging never`) |
| `--follow on\|off\|auto` | Follow a lone file in the pager: read it again whenever it changes, with the view kept where it is (`on`) or moved to a change (`auto`); pages the file unless paging is `never`; `off` unless set |
| `-f`, `--fa`, `-F` | Follow (`--follow on`), follow and move to a change (`--follow auto`) or not (`--follow off`) |
| `--follow-jump first\|last\|most` | Which change auto-follow moves the view to: the first, the last or the one that takes the most rows; `first` unless set |
| `--toc auto\|on\|off` | Whether the contents bar shows in the pager at the start: when the document keeps 80 columns (`auto`), when it keeps 40 (`on`), or not until `T` or `t` opens it (`off`); `auto` unless set; see [Contents bar](config.md#contents-bar) |
| `--initial-load wait\|background` | Whether the pager waits for the images before it shows the document, or shows the text at once and each image as it comes; only where the pager surely opens, as with `-p` or `-f`, or with paging on `auto` for a document longer than the window, each image counted at three rows (behind tmux with sixel, every document opens in the pager); `wait` unless set |
| `--passthrough detect\|none\|tmux` | Whether images pass through tmux: wrapped inside tmux, with the pane's `allow-passthrough` turned on as `kitten icat` does (`detect`), always (`tmux`, which wraps without asking, so `--mode sixel --passthrough tmux` has no pane's place and shows alt text) or never (`none`); `detect` unless set |
| `--mouse`, `--no-mouse` | Whether the pager takes the mouse, so that the wheel scrolls it inside tmux too; on unless set; see [Mouse](config.md#mouse) |
| `--front-matter table\|code\|hide\|off` | Front matter render style; `table` unless set |
| `--reading`, `--no-reading` | Experimental: headings, paragraphs, lists and quotes drawn as images, in the system's fonts; on where the terminal draws images, unless turned off; `--no-reading` turns it off whatever the variable and the file set, and `--reading` asks for it by name, so that a terminal without images is warned of; see [Reading](config.md#reading) |
| `--wide wrap\|scroll` | Experimental: in reading mode, a code block or table wider than its area wraps to fit it, or scrolls sideways in the pager; `wrap` unless set; see [Wide](config.md#wide) |
| `--zoom FACTOR` | How large reading mode shows text and pictures, and a PDF its pages, from 0.5 to 2; 1 unless set; see [Zoom](config.md#zoom) |
| `--headings auto\|sized\|images\|plain` | How headings show: large with text sizing, as images, or in one row; `auto` unless set; see [Headings](config.md#headings) |
| `--table-rows zebra\|lines\|indent\|underline\|off` | Table row style; `zebra` unless set |
| `--diagrams on\|off` | Diagrams in code blocks, such as Mermaid, and formulas, drawn or shown as code; `on` unless set |
| `--diagram-timeout SECS` | How long a program may take to draw one diagram, in seconds; 20 unless set |
| `--diagram-panel on\|off` | Whether a diagram in the other page's colours lies on a panel; `on` unless set |
| `--pdf-links off\|document\|all` | How the links of a PDF are marked: no frame, the frames the PDF asks for, or a thin frame on every link; `document` unless set; see [PDF links](config.md#pdf-links) |
| `--render-errors inline\|stderr\|both` | Why a diagram was not drawn: below its code, in a warning, or both; `both` unless set |
| `--hidden-characters mark\|keep` | Tag characters and stray variation selectors shown as a highlighted mark, blanks of no width such as zero-width spaces only in code, and the text that direction controls reorder highlighted (with `--bidi off` the controls show as marks instead), or all written as they are; `mark` unless set; see [Hidden characters](config.md#hidden-characters) |
| `--bidi on\|off` | Whether direction controls, such as U+202E, reorder the text; `on` unless set; see [Bidi](config.md#bidi) |
| `--doctor` | Show what kiri finds out about the terminal and which settings it uses; see [The doctor report](doctor.md) |
| `--raw` | With `--doctor`: the report as Markdown text, for a bug report |
| `--list-emojis` | List the emoji shortcodes, such as `:smile:`: a table in a terminal, one line per emoji with tabs between the fields in a pipe or a file |
| `--list-code-themes` | List the code block themes that `code_theme_dark` and `code_theme_light` may name: a table in a terminal, one line per theme in a pipe or a file, with `dark` or `light` after a tab |
| `--list-formats` | List the values of `--format` with their phrases: a table in a terminal, one line per format in a pipe or a file, with its phrase after a tab |
| `--list-languages` | List the languages of code blocks with the names a fence can give each and their file extensions: a table in a terminal, one line per language in a pipe or a file, with tabs between the grammar's name, its names and its extensions, which are separated by spaces; a fence may also name a language by an extension |
| `--completions SHELL` | Write the completion script for `bash`, `zsh`, `fish`, `elvish`, `powershell` or `nushell` to standard output; see [Completion](#completion) |

## Completion

`kiri --completions SHELL` writes a script that lets the shell complete kiri's options and their values, so `kiri --paging a` and Tab gives `always auto`. Options with a fixed list of values, such as `--paging`, complete those values; the other options complete file names.

For bash, put this in `~/.bashrc`:

```sh
eval "$(kiri --completions bash)"
```

For fish, put this in `~/.config/fish/config.fish`:

```fish
kiri --completions fish | source
```

For zsh, save the script as `_kiri` in a directory on your `fpath`, such as `~/.zfunc` (add `fpath+=~/.zfunc` before `compinit` in `~/.zshrc` if it is not there yet):

```sh
mkdir -p ~/.zfunc
kiri --completions zsh > ~/.zfunc/_kiri
```

`eval` and `source` run kiri at every shell start; a file does not, so it starts faster, but you write it again after a kiri update that adds options.
