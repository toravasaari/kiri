#!/usr/bin/env python3
"""Deletes old build entries from target/. `make sweep` runs it.

    python3 scripts/sweep.py [--dry-run] [--verbose] [--target DIR]

cargo does not remove what it no longer uses, and cargo-sweep does not see
the layout of recent cargo versions, where each compiled unit sits in
build/<package>/<hash>/ with its fingerprint/ and out/ in it. So this script
reads that layout itself. A profile is a directory under target/ with a
.cargo-lock in it (target/debug, target/release, target/dead-code/target and
so on). Its entries are the build/<package>/<hash>/ directories that have a
fingerprint/ in them, and each directory directly inside incremental/.
Nothing else is deleted: not the finished programs, such as
target/release/kiri, nor the logs or the other directories of target/.

An entry was last used at the newest access or modification time of its
files. For a unit only the files of fingerprint/ count, because cargo reads
them on every build. First the entries unused for 7 days go, then the least
recently used ones, until target/ is at most 100 GB. Sizes are the blocks on
the disk, a hard-linked file counted once; GB means 10**9 bytes. A profile
whose lock another cargo holds is skipped. No symlink is followed, and a path
that does not resolve to a plain path under target/ stops the run before
anything is deleted.

The last line shows how much was removed and how much is left. The entries
themselves are listed only with --dry-run or --verbose, as `make check` ends
with a sweep that may remove thousands. Its tests:
python3 scripts/test_sweep.py
"""

import argparse
import fcntl
import os
import shutil
import sys
import time
from collections import namedtuple
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
MAX_AGE_DAYS = 7
LIMIT_BYTES = 100 * 10**9
LOCK_FILES = (".cargo-lock", ".cargo-build-lock", ".cargo-artifact-lock")
DAY = 24 * 60 * 60

Entry = namedtuple("Entry", "path last size")


class SweepError(Exception):
    """A path the sweep will not touch."""


def fmt(size):
    return f"{size / 10**9:.1f} GB"


def is_real_dir(path):
    return path.is_dir() and not path.is_symlink()


def is_real_file(path):
    return path.is_file() and not path.is_symlink()


def children(path):
    """The directories directly in path, symlinks left out."""
    if not is_real_dir(path):
        return []
    with os.scandir(path) as it:
        return [Path(e.path) for e in it if e.is_dir(follow_symlinks=False)]


def raise_error(error):
    raise error


def files_under(path):
    """(device, inode, bytes on disk, newest access or modification time)
    for each file under path. Symlinks are read with lstat and never
    followed; directories are not counted."""
    for dirpath, dirnames, filenames in os.walk(path, onerror=raise_error):
        links = [d for d in dirnames if os.path.islink(os.path.join(dirpath, d))]
        for name in filenames + links:
            try:
                st = os.lstat(os.path.join(dirpath, name))
            except FileNotFoundError:
                continue  # removed by cargo during the walk
            yield st.st_dev, st.st_ino, st.st_blocks * 512, max(st.st_atime, st.st_mtime)


def unique_bytes(files):
    """Bytes on disk of the files, a hard-linked file counted once."""
    seen = set()
    total = 0
    for dev, ino, size, _ in files:
        if (dev, ino) not in seen:
            seen.add((dev, ino))
            total += size
    return total


def profiles(root):
    """Every directory under root that has a .cargo-lock. The search does
    not go into a profile."""
    found = []
    pending = [root]
    while pending:
        here = pending.pop()
        if is_real_file(here / ".cargo-lock"):
            found.append(here)
        else:
            pending.extend(children(here))
    return sorted(found)


def entries_of(profile):
    found = []
    for package in children(profile / "build"):
        for unit in children(package):
            if not is_real_dir(unit / "fingerprint"):
                continue
            used = [f[3] for f in files_under(unit / "fingerprint")]
            files = list(files_under(unit))
            found.append(Entry(unit, max(used, default=0.0), unique_bytes(files)))
    for directory in children(profile / "incremental"):
        files = list(files_under(directory))
        last = max((f[3] for f in files), default=0.0)
        found.append(Entry(directory, last, unique_bytes(files)))
    return found


def lock(profile):
    """Takes the profile's lock files, without waiting. Returns the open
    descriptors, or None when another cargo holds one of them."""
    fds = []
    for name in LOCK_FILES:
        path = profile / name
        if not is_real_file(path):
            continue
        fd = os.open(path, os.O_RDONLY)
        fds.append(fd)
        try:
            fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError:
            release(fds)
            return None
    return fds


def release(fds):
    for fd in fds:
        os.close(fd)


def check_inside(root, path):
    """Raises SweepError unless path is a plain path under root, with no
    symlink on the way."""
    text = str(path)
    if (
        not text.startswith(str(root) + os.sep)
        or os.path.realpath(text) != text
        or os.path.islink(text)
    ):
        raise SweepError(f"refuses to remove {path}: not a plain path under {root}")


def sweep(
    target,
    *,
    now,
    max_age_days=MAX_AGE_DAYS,
    limit_bytes=LIMIT_BYTES,
    dry_run=False,
    verbose=False,
    out=print,
):
    """Removes the due entries of target and returns (bytes removed, bytes
    left). In a dry run nothing is removed, and the two numbers are the
    estimate of what a run would do. The entries are listed in a dry run
    and when verbose."""
    root = Path(os.path.realpath(target))
    if not is_real_dir(root):
        out(f"sweep: {root} is not a directory, nothing to sweep")
        return 0, 0

    def shown(path):
        return f"{root.name}/{path.relative_to(root)}"

    held = []
    try:
        entries = []
        for profile in profiles(root):
            fds = lock(profile)
            if fds is None:
                out(f"sweep: skipped {shown(profile)}, a cargo run holds its lock")
                continue
            held.extend(fds)
            entries.extend(entries_of(profile))

        total = unique_bytes(list(files_under(root)))
        cutoff = now - max_age_days * DAY
        victims = sorted((e for e in entries if e.last < cutoff), key=lambda e: e.last)
        left = total - sum(e.size for e in victims)
        recent = sorted((e for e in entries if e.last >= cutoff), key=lambda e: e.last)
        for entry in recent:
            if left <= limit_bytes:
                break
            victims.append(entry)
            left -= entry.size

        for entry in victims:
            check_inside(root, entry.path)
        freed = sum(e.size for e in victims)
        for entry in victims:
            age = (now - entry.last) / DAY
            if dry_run:
                verb = "would remove"
            else:
                verb = "removed"
                shutil.rmtree(entry.path)
            if dry_run or verbose:
                out(
                    f"sweep: {verb} {shown(entry.path)}, {fmt(entry.size)}, "
                    f"last used {age:.1f} days ago"
                )

        if dry_run:
            out(
                f"sweep: would remove {fmt(freed)} in {len(victims)} entries, "
                f"{root.name}/ would be {fmt(left)}"
            )
            return freed, left
        after = unique_bytes(list(files_under(root)))
        out(
            f"sweep: removed {fmt(total - after)} in {len(victims)} entries, "
            f"{root.name}/ is {fmt(after)}"
        )
        return total - after, after
    finally:
        release(held)


def main(argv=None):
    parser = argparse.ArgumentParser(description="Delete old build entries in target/.")
    parser.add_argument(
        "--dry-run",
        action="store_true",
        help="list what would be removed and delete nothing",
    )
    parser.add_argument(
        "--verbose", action="store_true", help="list what is removed"
    )
    parser.add_argument(
        "--target",
        type=Path,
        default=Path(os.environ.get("CARGO_TARGET_DIR") or ROOT / "target"),
        help="the directory to sweep (default: CARGO_TARGET_DIR, or target/)",
    )
    args = parser.parse_args(argv)
    try:
        sweep(
            args.target,
            now=time.time(),
            dry_run=args.dry_run,
            verbose=args.verbose,
        )
    except (SweepError, OSError) as error:
        print(f"sweep: {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
