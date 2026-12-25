# Installing kiri

kiri is a single binary, `kiri`. A release on GitHub carries a ready build for
Linux (x86_64 and aarch64) and for macOS on Apple silicon; anywhere else, build
it from source with Rust.

## With the installer

```sh
curl -fsSL https://github.com/toravasaari/kiri/releases/latest/download/install.sh | sh
```

The installer:

- downloads the archive for your machine from the latest release, and checks
  it against the checksum file next to it;
- puts `kiri` in `~/.local/bin`, making the directory when it is missing;
- writes the shell completions for bash and fish (see
  [Shell completions](#shell-completions));
- warns when the directory is not on your `PATH`, or when another `kiri` comes
  before it there.

It replaces only `kiri` and the completion files. It never asks for root
rights and never edits your shell's start-up files. It needs `curl` or `wget`,
and `sha256sum` or `shasum`.

The checksum comes from the same place as the archive, so it catches a broken
download, not a forged one.

### Options

Options go after `sh -s --` when the script comes from a pipe:

```sh
curl -fsSL https://github.com/toravasaari/kiri/releases/latest/download/install.sh | sh -s -- --to ~/bin
```

| Option | What it does |
|---|---|
| `--to DIR` | Install into `DIR` instead of `~/.local/bin`. The variable `KIRI_INSTALL_DIR` does the same. |
| `--version X.Y.Z` | Install that release instead of the latest one. |
| `--no-completions` | Do not write the shell completions. |
| `--from BASE` | Take the archives from `BASE`, a URL or a directory that holds them, instead of GitHub. |
| `--help` | Show the installer's help. |

### Reading the script first

To see what you run before you run it, download the script, read it, and run
it from the file:

```sh
curl -fsSL -o install.sh https://github.com/toravasaari/kiri/releases/latest/download/install.sh
less install.sh
sh install.sh
```

### Updating and removing

To update, run the installer again: it replaces `kiri` with the one from the
latest release.

To remove kiri, delete the binary and the completion files the installer
wrote:

```sh
rm ~/.local/bin/kiri
rm ~/.local/share/bash-completion/completions/kiri
rm ~/.config/fish/completions/kiri.fish
```

kiri's own settings, if you made any, are in `~/.config/kiri`, and its cache,
if it made one, in `~/.cache/kiri`.

## From source

With [Rust](https://rustup.rs) installed:

```sh
cargo install --git https://github.com/toravasaari/kiri
```

or, in a clone of the repository:

```sh
cargo install --path .
```

Either puts `kiri` in `~/.cargo/bin`.

A smaller build leaves out PDF pages, Mermaid diagrams and the rarer image
formats (BMP, ICO, TIFF, QOI, PNM and TGA):

```sh
cargo install --git https://github.com/toravasaari/kiri --no-default-features
```

## Shell completions

The installer writes the completions for fish into
`~/.config/fish/completions/kiri.fish` when fish is installed, and for bash
into `~/.local/share/bash-completion/completions/kiri` when bash is your login
shell. Bash reads that file when the bash-completion package is installed.

For zsh and other shells, or after installing from source, `kiri
--completions SHELL` writes the script; [options](options.md#completion) tells
where to put it.
