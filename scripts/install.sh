#!/bin/sh
# Installs kiri, the Markdown reader for kitty, from a release on GitHub:
#
#   curl --proto '=https' --tlsv1.2 -LsSf https://github.com/toravasaari/kiri/releases/latest/download/install.sh | sh
#
# Options go after `sh -s --` when the script is read from a pipe; see --help.
# It is POSIX sh (Debian's sh is dash, macOS's is bash 3.2), it never reads
# standard input, and everything is in functions, so that a download cut
# short runs nothing: the last line starts it.

say() {
    printf '%s\n' "$*"
}

warn() {
    printf 'kiri-install: warning: %s\n' "$*" >&2
}

die() {
    printf 'kiri-install: %s\n' "$*" >&2
    exit 1
}

usage_error() {
    printf 'kiri-install: %s\n' "$*" >&2
    printf 'Try: install.sh --help\n' >&2
    exit 2
}

usage() {
    cat <<'EOF'
Installs kiri, the Markdown reader for kitty.

Usage: install.sh [OPTIONS]
       curl --proto '=https' --tlsv1.2 -LsSf URL/install.sh | sh -s -- [OPTIONS]

Options:
  --to DIR           Install into DIR. Default: $KIRI_INSTALL_DIR, else
                     ~/.local/bin (made when it is missing). Root rights are
                     never used.
  --version X.Y.Z    Install that release instead of the latest one.
  --from BASE        Take the archives from BASE, a URL or a directory that
                     holds them, instead of GitHub. --version has no effect
                     then.
  --no-completions   Do not write shell completions.
  --help             Show this text.

It downloads kiri-the-reader-<target>.tar.gz and its .sha256 file, checks the
sum, and copies the binary to DIR/kiri. Only that file is replaced, plus the
completions for fish and bash when the place is clear. Shell start-up files
are never edited.

The checksum comes from the same place as the archive, so it guards against a
broken download, not a forged one.

Archives exist for Linux (x86_64, aarch64) and macOS (Apple silicon). For
anything else:
  cargo install --git https://github.com/toravasaari/kiri
EOF
}

cleanup() {
    if [ -n "$STAGED" ]; then
        rm -f "$STAGED"
    fi
    if [ -n "$TMP" ]; then
        rm -rf "$TMP"
    fi
}

# Prints the target of this machine, or ends with a message.
detect_target() {
    os=$(uname -s)
    arch=$(uname -m)
    case "$os $arch" in
        "Linux x86_64" | "Linux amd64")
            say x86_64-unknown-linux-musl
            ;;
        "Linux aarch64" | "Linux arm64")
            say aarch64-unknown-linux-musl
            ;;
        "Darwin arm64")
            say aarch64-apple-darwin
            ;;
        "Darwin x86_64")
            # A shell run under Rosetta on an Apple silicon Mac says x86_64.
            translated=$(sysctl -n sysctl.proc_translated 2>/dev/null)
            if [ "$translated" = 1 ]; then
                say aarch64-apple-darwin
            else
                no_archive "an Intel Mac ($os $arch)"
            fi
            ;;
        *)
            no_archive "$os $arch"
            ;;
    esac
}

no_archive() {
    {
        printf 'kiri-install: there is no kiri archive for %s.\n' "$1"
        printf 'The way that is left is to build it with Rust:\n'
        printf '  %s\n' "$CARGO_INSTALL"
    } >&2
    exit 1
}

# fetch URL FILE: gets an address or copies a file, and tells a missing one
# (status 3) from other failures (status 1, with a message).
fetch() {
    url=$1
    dest=$2
    case "$BASE" in
        http://* | https://*)
            fetch_http "$url" "$dest"
            ;;
        *)
            if [ -f "$url" ]; then
                cp "$url" "$dest" || die "cannot copy $url"
            else
                return 3
            fi
            ;;
    esac
}

fetch_http() {
    errors=$TMP/errors
    if command -v curl >/dev/null 2>&1; then
        code=$(curl -sSL -o "$2" -w '%{http_code}' "$1" 2>"$errors")
        status=$?
        if [ "$status" -ne 0 ]; then
            last=
        while IFS= read -r line || [ -n "$line" ]; do
            last=$line
        done <"$errors"
        die "cannot download $1: $last"
        fi
        case "$code" in
            2??) return 0 ;;
            404) return 3 ;;
            *) die "cannot download $1: the server answered HTTP $code" ;;
        esac
    elif command -v wget >/dev/null 2>&1; then
        # No -nv: wget2 prints nothing at all for a 404 with it. LC_ALL=C keeps
        # the words of the match below, and only the last line is shown.
        LC_ALL=C wget -O "$2" "$1" >"$errors" 2>&1
        status=$?
        if [ "$status" -eq 0 ]; then
            return 0
        elif [ "$status" -eq 8 ]; then
            # Exit 8 is any server error; only a 404 means a missing archive.
            case $(cat "$errors") in
                # wget says "ERROR 404: Not Found", wget2 "HTTP ERROR response 404".
                *"ERROR 404"* | *"response 404"*) return 3 ;;
            esac
        fi
        last=
        while IFS= read -r line || [ -n "$line" ]; do
            last=$line
        done <"$errors"
        die "cannot download $1: $last"
    fi
    die "needs curl or wget to download $1"
}

# fetch_or_die NAME: the file NAME of the release, into $TMP.
fetch_or_die() {
    fetch "$BASE/$1" "$TMP/$1"
    status=$?
    if [ "$status" -eq 3 ]; then
        {
            printf 'kiri-install: no archive %s at %s\n' "$1" "$BASE"
            printf 'The release has no archive for this machine.\n'
            if [ -z "$FROM_GIVEN" ]; then
                printf -- 'Try another release with --version X.Y.Z.\n'
            fi
        } >&2
        exit 1
    fi
}

# sum_of FILE: the SHA-256 of FILE.
sum_of() {
    if command -v sha256sum >/dev/null 2>&1; then
        out=$(sha256sum "$1") || return 1
    elif command -v shasum >/dev/null 2>&1; then
        out=$(shasum -a 256 "$1") || return 1
    else
        die "needs sha256sum or shasum to check the download"
    fi
    say "${out%% *}"
}

# Compares the first field of the .sha256 file, the one package-release.sh
# writes, with the sum of the archive, which `sha256sum -c` would look for
# under its bare name in the current directory.
verify() {
    # A last line without its newline makes `read` fail, but it still reads.
    read -r expected _ <"$TMP/$1.sha256" || [ -n "$expected" ] || die "cannot read $1.sha256"
    actual=$(sum_of "$TMP/$1") || die "cannot compute the checksum of $1"
    if [ "$expected" != "$actual" ]; then
        die "checksum mismatch for $1: expected $expected, got $actual; nothing was installed"
    fi
}

install_binary() {
    target=$1
    dir=$2
    if ! { mkdir -p "$dir" 2>/dev/null && [ -d "$dir" ] && [ -w "$dir" ]; }; then
        die "cannot write to $dir; choose another directory with --to DIR"
    fi
    # Made in the directory itself, so that the move is one step and a kiri
    # that is running is replaced, not overwritten.
    STAGED=$dir/.kiri-install.$$
    if ! { cp "$TMP/kiri-the-reader-$target/kiri" "$STAGED" &&
        chmod 755 "$STAGED" &&
        mv -f "$STAGED" "$dir/kiri"; }; then
        die "cannot write to $dir; choose another directory with --to DIR"
    fi
    STAGED=
}

# write_completions SHELL FILE
write_completions() {
    shell=$1
    file=$2
    if mkdir -p "$(dirname "$file")" 2>/dev/null &&
        "$DIR/kiri" --completions "$shell" >"$TMP/completions" 2>/dev/null &&
        cp "$TMP/completions" "$file" 2>/dev/null; then
        say "Wrote the $shell completions to $file"
    else
        warn "could not write the $shell completions to $file"
    fi
}

completions() {
    if command -v fish >/dev/null 2>&1; then
        write_completions fish "${XDG_CONFIG_HOME:-$HOME/.config}/fish/completions/kiri.fish"
    fi
    case "$SHELL" in
        */bash)
            write_completions bash "${XDG_DATA_HOME:-$HOME/.local/share}/bash-completion/completions/kiri"
            ;;
    esac
    case "$SHELL" in
        */zsh)
            say "For zsh, make the completions with kiri --completions zsh"
            ;;
        *)
            say "For zsh, elvish, powershell or nushell, make the completions with"
            say "kiri --completions SHELL"
            ;;
    esac
    say "and put them where your shell reads them; see kiri --help."
}

# Warns when the installed kiri is not the one a shell finds.
check_path() {
    case ":$PATH:" in
        *":$DIR:"* | *":$DIR/:"*) ;;
        *)
            warn "$DIR is not on your PATH."
            say "Add it in your shell's start-up file, for example:"
            say "  export PATH=\"$DIR:\$PATH\""
            say "or, in fish: fish_add_path $DIR"
            return
            ;;
    esac
    first=$(command -v kiri 2>/dev/null)
    # A PATH entry with a trailing slash gives `$DIR//kiri` in some shells.
    case "$first" in
        "" | "$DIR/kiri" | "$DIR//kiri") ;;
        *)
            warn "another kiri comes first on your PATH: $first"
            say "It hides $DIR/kiri; remove it, or put $DIR earlier in your PATH."
            ;;
    esac
}

main() {
    REPO=https://github.com/toravasaari/kiri
    CARGO_INSTALL="cargo install --git $REPO"
    # The temporary directory and the file in the install directory that
    # cleanup removes.
    TMP=
    STAGED=
    DIR=${KIRI_INSTALL_DIR:-$HOME/.local/bin}
    VERSION=
    BASE=
    FROM_GIVEN=
    WITH_COMPLETIONS=1
    while [ $# -gt 0 ]; do
        case "$1" in
            --to | --version | --from)
                [ $# -ge 2 ] || usage_error "$1 needs a value"
                case "$1" in
                    --to) DIR=$2 ;;
                    --version) VERSION=${2#v} ;;
                    --from)
                        FROM_GIVEN=1
                        BASE=${2%/}
                        [ -n "$BASE" ] || usage_error "--from needs a URL or a directory"
                        ;;
                esac
                shift 2
                ;;
            --no-completions)
                WITH_COMPLETIONS=0
                shift
                ;;
            --help | -h)
                usage
                exit 0
                ;;
            *)
                usage_error "unknown option $1"
                ;;
        esac
    done
    case "$VERSION" in
        "" | [0-9]*.[0-9]*.[0-9]*) ;;
        *) usage_error "the version must look like 1.2.3, not $VERSION" ;;
    esac

    target=$(detect_target) || exit 1
    name=kiri-the-reader-$target.tar.gz

    if [ -z "$BASE" ]; then
        if [ -n "$VERSION" ]; then
            BASE=$REPO/releases/download/v$VERSION
        else
            BASE=$REPO/releases/latest/download
        fi
    fi

    trap cleanup EXIT
    trap 'exit 1' HUP INT TERM
    if ! TMP=$(mktemp -d "${TMPDIR:-/tmp}/kiri-install.XXXXXX"); then
        TMP=
        die "cannot make a temporary directory"
    fi

    fetch_or_die "$name"
    fetch_or_die "$name.sha256"
    verify "$name"
    tar -xzf "$TMP/$name" -C "$TMP" || die "cannot unpack $name"
    [ -f "$TMP/kiri-the-reader-$target/kiri" ] || die "$name holds no kiri"

    install_binary "$target" "$DIR"
    # The directory as a shell sees it, for the PATH check.
    DIR=$(CDPATH='' cd -- "$DIR" && pwd)
    if ! version=$("$DIR/kiri" --version 2>&1); then
        warn "the binary at $DIR/kiri does not run: $version"
        exit 1
    fi
    say "Installed $version to $DIR/kiri"

    if [ "$WITH_COMPLETIONS" = 1 ]; then
        completions
    fi
    check_path
}

main "$@"
