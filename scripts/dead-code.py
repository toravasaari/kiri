#!/usr/bin/env python3
"""Lists the code that nothing in kiri uses, by part.

    python3 scripts/dead-code.py        (or `make dead-code`)
    python3 scripts/test_dead_code.py   this script's own tests

rustc's dead-code lint treats a `pub` item of a library as used, so it finds
nothing in kiri's library. This script copies the checkout into
target/dead-code/copy/ (or $DEAD_CODE_DIR/copy), makes the binary declare the
library's modules itself and drops the library, and runs `cargo check` there
three times: with the default features, without them, and with `cfg(test)`.
The copy keeps its files' times between runs, so a rerun checks only kiri.
`--cfg kiri_dead_code` is set in all three, for the marks that say an item is
used only by the integration tests of tests/it/.

The copy differs from the checkout in `src/main.rs`, `Cargo.toml`, the missing
`src/lib.rs`, and in that `allow(dead_code)` attributes are taken out of the
`.rs` files of src/ (an attribute whose only lint is `dead_code`), so that
`allow` hides no item from the list. `expect(dead_code, ...)` is left alone: it
is the one way to keep an item that only tests/it/ uses. Symlinked directories
of the checkout are not followed, so they are not in the copy.

One line per item: `path:line kind name`, under the part it belongs to. A tag
at the end of a line: `[tests]` when the item is dead in the default build but
used by unit tests and dead in the minimal build too, so that it is safe
behind `#[cfg(test)]`; `[default only]` or `[minimal only]` when it is dead in
one feature build and not in the other. A last group, "Stale marks", lists the
`expect(dead_code)` marks that nothing fulfils: their item is used. The exit
code is 0 with dead items too; it
is 1 only when a build fails.
"""

import importlib.util
import json
import os
import re
import shutil
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
LINTS = ("dead_code", "unused_imports")
STALE = "unfulfilled_lint_expectations"
# `#[allow(dead_code)]` and `#[cfg_attr(<condition>, allow(dead_code))]`, outer
# or inner, alone on a line; the condition may hold one level of parentheses.
ALLOW_DEAD = re.compile(
    r"^[ \t]*#!?\[(?:cfg_attr\((?:[^()\n]|\([^()\n]*\))*?,\s*)?"
    r"allow\(dead_code\)\)?\][ \t]*\n",
    re.M,
)
SKIPPED = ("target", ".git", ".local")  # top-level entries left out of the copy
# The three builds: a name for its set, and the arguments of its cargo check.
BUILDS = [
    ("default", []),
    ("minimal", ["--no-default-features"]),
    ("test", ["--profile", "test"]),
]


def load_module_map():
    """scripts/module-map.py, loaded as scripts/test_module_map.py loads it."""
    spec = importlib.util.spec_from_file_location(
        "module_map", Path(__file__).resolve().parent / "module-map.py"
    )
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def lib_items(lib: str):
    """The lines of lib.rs that are items, with their attributes: the doc
    comments, blank lines, inner attributes (`#![...]`, which main.rs cannot
    take after its own items), and the `extern crate self` that main.rs gets
    unconditionally are left out, with the `#[cfg(test)]` above it.
    `pub mod x;` becomes `mod x;`."""
    items = []
    for line in lib.splitlines():
        stripped = line.strip()
        if not stripped or stripped.startswith("//") or stripped.startswith("#!["):
            continue
        if stripped.startswith("extern crate self"):
            if items and items[-1].strip() == "#[cfg(test)]":
                items.pop()
            continue
        items.append(re.sub(r"^pub\s+mod\s", "mod ", line))
    return items


def rewrite_main(main: str, lib: str) -> str:
    """main.rs with the library's modules declared in it, so that the binary
    owns them and `kiri::` still names them."""
    text = main if main.endswith("\n") else main + "\n"
    added = ["", "extern crate self as kiri;", ""] + lib_items(lib)
    return text + "\n".join(added) + "\n"


def strip_dead_allow(source: str) -> str:
    """A Rust source without its attributes that only allow `dead_code`."""
    return ALLOW_DEAD.sub("", source)


def remove_lib_section(manifest: str) -> str:
    """Cargo.toml without its `[lib]` section."""
    return re.sub(r"^\[lib\]\n(?:(?!\[).*\n?)*", "", manifest, flags=re.M)


def sync(source: Path, copy: Path, managed: dict):
    """Makes `copy` the checkout's files except SKIPPED, keeping the times of
    files that did not change. `managed` maps a relative path to the text the
    copy must hold instead of the checkout's file; a path that is None is not
    copied."""
    wanted = set()
    for directory, names, files in os.walk(source):
        here = Path(directory)
        if here == source:
            names[:] = [n for n in names if n not in SKIPPED]
        for name in files:
            path = here / name
            relative = path.relative_to(source)
            if relative in managed:
                continue
            wanted.add(relative)
            target = copy / relative
            before = path.stat()
            if target.exists():
                after = target.stat()
                if (before.st_size, before.st_mtime_ns) == (
                    after.st_size,
                    after.st_mtime_ns,
                ):
                    continue
            target.parent.mkdir(parents=True, exist_ok=True)
            shutil.copy2(path, target)
    for relative, text in managed.items():
        if text is None:
            continue
        wanted.add(relative)
        target = copy / relative
        if not target.exists() or target.read_text(encoding="utf-8") != text:
            target.parent.mkdir(parents=True, exist_ok=True)
            target.write_text(text, encoding="utf-8")
    for directory, names, files in os.walk(copy, topdown=False):
        here = Path(directory)
        for name in files:
            relative = (here / name).relative_to(copy)
            if relative not in wanted:
                (here / name).unlink()
        if here != copy and not any(here.iterdir()):
            here.rmdir()


def prepare(source: Path, copy: Path):
    """Brings the copy up to date with the checkout and rewrites it."""
    copy.mkdir(parents=True, exist_ok=True)
    lib = (source / "src/lib.rs").read_text(encoding="utf-8")
    main = (source / "src/main.rs").read_text(encoding="utf-8")
    manifest = (source / "Cargo.toml").read_text(encoding="utf-8")
    managed = {}
    for path in sorted((source / "src").rglob("*.rs")):
        text = path.read_text(encoding="utf-8")
        if strip_dead_allow(text) != text:
            managed[path.relative_to(source)] = strip_dead_allow(text)
    managed.update(
        {
            Path("src/main.rs"): strip_dead_allow(rewrite_main(main, lib)),
            Path("Cargo.toml"): remove_lib_section(manifest),
            Path("src/lib.rs"): None,
        }
    )
    sync(source, copy, managed)


def kind_of(message: str) -> str:
    """The kind of item a warning names: its words before the first backtick,
    or before " is never" or " are never" when it names none (rustc's grouped
    "multiple methods are never used"), in the singular, as in "function" or
    "associated item"."""
    if message.startswith("unused import"):
        return "import"
    head = re.split(r"`| (?:is|are) never", message, maxsplit=1)[0].strip()
    head = head.removeprefix("multiple ").strip()
    return head[:-1] if head.endswith("s") else head


def span_text(span) -> str:
    texts = span.get("text") or []
    if texts:
        line = texts[0]
        return line["text"][line["highlight_start"] - 1 : line["highlight_end"] - 1]
    return ""


def items_of(message: dict):
    """(path, line, kind, name) for each item a rustc message names, when the
    message is a dead_code or unused_imports warning under src/. A message that
    names several items gives one for each of its primary spans."""
    code = (message.get("code") or {}).get("code")
    if code not in LINTS or message.get("level") != "warning":
        return []
    text = message.get("message", "")
    kind = kind_of(text)
    spans = [s for s in message.get("spans", []) if s.get("is_primary")]
    names = re.findall(r"`([^`]+)`", text)
    result = []
    for index, span in enumerate(spans):
        path = span["file_name"]
        if not path.startswith("src/"):
            continue
        if len(names) == len(spans):
            name = names[index]
        else:
            name = span_text(span) or (names[0] if names else "?")
        result.append((path, span["line_start"], kind, name))
    return result


def messages(output: str):
    """The compiler messages in the JSON lines of one `cargo check` run."""
    for line in output.splitlines():
        if not line.startswith("{"):
            continue
        try:
            record = json.loads(line)
        except ValueError:
            continue
        if record.get("reason") == "compiler-message":
            yield record["message"]


def read_items(output: str):
    """The set of items in the JSON lines of one `cargo check` run."""
    found = set()
    for message in messages(output):
        found.update(items_of(message))
    return found


def stale_of(message: dict):
    """(path, line) of an `expect` mark that nothing fulfils, under src/."""
    code = (message.get("code") or {}).get("code")
    if code != STALE:
        return []
    return [
        (s["file_name"], s["line_start"])
        for s in message.get("spans", [])
        if s.get("is_primary") and s["file_name"].startswith("src/")
    ]


def read_stale(output: str):
    found = set()
    for message in messages(output):
        found.update(stale_of(message))
    return found


def tag_items(default: set, minimal: set, test: set):
    """[(item, tags)] for the items of the two feature builds, sorted by path
    and line. An item is its path, line and name; its kind is only for show.
    `tests` marks an item dead in both feature builds that the cfg(test) build
    does not report, so safe behind `#[cfg(test)]`; `default only` and
    `minimal only` one dead in a single feature build."""
    key = lambda item: (item[0], item[1], item[3])
    d, m, t = ({key(i) for i in s} for s in (default, minimal, test))
    shown = {key(i): i for i in sorted(minimal)}
    shown.update({key(i): i for i in sorted(default)})
    rows = []
    for k in sorted(shown):
        tags = []
        if k in d and k in m and k not in t:
            tags.append("tests")
        if k in d and k not in m:
            tags.append("default only")
        if k in m and k not in d:
            tags.append("minimal only")
        rows.append((shown[k], tags))
    return rows


def group_by_part(rows, part_of, titles, order):
    """[(title, [row])] in the order of `order`, parts with no row left out."""
    parts = {name: [] for name in order}
    for row in rows:
        relative = Path(row[0][0]).relative_to("src")
        parts[part_of(relative)].append(row)
    return [(titles[name], parts[name]) for name in order if parts[name]]


def format_row(row) -> str:
    (path, line, kind, name), tags = row
    text = f"{path}:{line} {kind} {name}"
    return text + "".join(f" [{tag}]" for tag in tags)


def report(rows, mm, stale=()) -> str:
    lines = []
    for title, part_rows in group_by_part(rows, mm.part_of, mm.TITLES, mm.PARTS):
        lines.append(title)
        lines.extend("  " + format_row(row) for row in part_rows)
        lines.append("")
    if stale:
        lines.append("Stale marks (the item is used; delete the mark)")
        lines.extend(f"  {path}:{line}" for path, line in sorted(stale))
        lines.append("")
    count = lambda tag: sum(tag in tags for _, tags in rows)
    imports = sum(item[2] == "import" for item, _ in rows)
    lines.append(
        f"{len(rows)} items ({imports} unused imports); {count('tests')} tagged "
        f"tests, {count('default only')} default only, "
        f"{count('minimal only')} minimal only; {len(stale)} stale marks"
    )
    return "\n".join(lines)


def errors_of(output: str) -> str:
    """The rendered errors in the JSON lines of a failed run."""
    return "".join(
        m.get("rendered", "") for m in messages(output) if m["level"] == "error"
    )


def build_env(environ, target: Path) -> dict:
    """The environment of a build: the caller's RUSTFLAGS kept, with
    `--cfg kiri_dead_code` added."""
    env = dict(environ)
    env.pop("CARGO_ENCODED_RUSTFLAGS", None)
    env["RUSTFLAGS"] = (env.get("RUSTFLAGS", "") + " --cfg kiri_dead_code").strip()
    env["CARGO_TARGET_DIR"] = str(target)
    return env


def run_build(copy: Path, target: Path, extra):
    env = build_env(os.environ, target)
    command = ["cargo", "check", "--bin", "kiri", "--message-format", "json"] + extra
    return subprocess.run(
        command, cwd=copy, env=env, capture_output=True, text=True, encoding="utf-8"
    )


def main() -> int:
    base = Path(os.environ.get("DEAD_CODE_DIR") or ROOT / "target/dead-code")
    copy, target = base / "copy", base / "target"
    prepare(ROOT, copy)
    sets, stale = {}, set()
    for name, extra in BUILDS:
        done = run_build(copy, target, extra)
        if done.returncode != 0:
            print(f"cargo check failed ({name} build):", file=sys.stderr)
            sys.stderr.write(errors_of(done.stdout) or done.stderr)
            return 1
        sets[name] = read_items(done.stdout)
        if name != "test":
            stale |= read_stale(done.stdout)
    rows = tag_items(sets["default"], sets["minimal"], sets["test"])
    print(report(rows, load_module_map(), stale))
    return 0


if __name__ == "__main__":
    sys.exit(main())
