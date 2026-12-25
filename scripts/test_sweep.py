#!/usr/bin/env python3
"""Tests of scripts/sweep.py, on a small target/ built in a temporary
directory, with the file times set by os.utime. Run by hand after changing
the script, and by `make test-scripts`:

    python3 scripts/test_sweep.py
"""

import fcntl
import importlib.util
import os
import tempfile
import time
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location("sweep", HERE / "sweep.py")
sweep = importlib.util.module_from_spec(spec)
spec.loader.exec_module(sweep)

MB = 1_000_000
HUGE = 10**15
DAY = sweep.DAY


class SweepTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.tmp = Path(tmp.name)
        self.target = self.tmp / "target"
        self.target.mkdir()
        self.now = time.time()
        self.lines = []

    def age(self, path, days):
        t = self.now - days * DAY
        os.utime(path, (t, t))

    def write(self, path, size, days):
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(os.urandom(size))
        self.age(path, days)
        return path

    def profile(self, rel):
        path = self.target / rel
        path.mkdir(parents=True, exist_ok=True)
        (path / ".cargo-lock").touch()
        return path

    def unit(self, profile, name, size, days):
        unit = profile / "build" / "pkg" / name
        self.write(unit / "fingerprint" / "dep-info", size, days)
        return unit

    def run_sweep(self, limit=HUGE, dry_run=False, verbose=True):
        return sweep.sweep(
            self.target,
            now=self.now,
            limit_bytes=limit,
            dry_run=dry_run,
            verbose=verbose,
            out=self.lines.append,
        )

    def test_unit_unused_for_a_week_is_removed(self):
        p = self.profile("debug")
        old = self.unit(p, "old", MB, 8)
        recent = self.unit(p, "recent", MB, 6)
        self.run_sweep()
        self.assertFalse(old.exists())
        self.assertTrue(recent.exists())
        self.assertIn("removed", self.lines[0])
        self.assertIn("build/pkg/old,", self.lines[0])

    def test_size_limit_removes_least_recently_used_first(self):
        p = self.profile("debug")
        a = self.unit(p, "a", MB, 1)
        b = self.unit(p, "b", MB, 2)
        c = self.unit(p, "c", MB, 3)
        d = self.unit(p, "d", MB, 4)
        self.run_sweep(limit=2_500_000)
        self.assertFalse(d.exists())
        self.assertFalse(c.exists())
        self.assertTrue(b.exists())
        self.assertTrue(a.exists())
        removed = [line for line in self.lines[:-1] if "removed" in line]
        self.assertIn("build/pkg/d,", removed[0])
        self.assertIn("build/pkg/c,", removed[1])
        self.assertEqual(len(removed), 2)
        self.assertTrue(self.lines[-1].startswith("sweep: removed"), self.lines)
        self.assertIn("target/ is", self.lines[-1])

    def test_size_limit_stops_once_under_the_limit(self):
        p = self.profile("debug")
        a = self.unit(p, "a", MB, 1)
        b = self.unit(p, "b", MB, 2)
        self.run_sweep(limit=3 * MB)
        self.assertTrue(a.exists())
        self.assertTrue(b.exists())
        self.assertEqual(self.lines[:-1], [])

    def test_fingerprint_files_decide_the_age(self):
        p = self.profile("debug")
        fresh_output = self.unit(p, "x", MB, 8)
        self.write(fresh_output / "out" / "lib.so", 100, 0)
        old_dir_fresh = self.unit(p, "y", MB, 8)
        self.age(old_dir_fresh / "fingerprint", 0)
        self.run_sweep()
        self.assertFalse(fresh_output.exists())
        self.assertFalse(old_dir_fresh.exists())

    def test_incremental_directories_are_entries(self):
        p = self.profile("debug")
        old = self.write(p / "incremental" / "kiri-old" / "s.bin", MB, 9)
        recent = self.write(p / "incremental" / "kiri-new" / "s.bin", MB, 1)
        self.run_sweep(limit=HUGE)
        self.assertFalse(old.parent.exists())
        self.assertTrue(recent.exists())

    def test_held_lock_skips_only_that_profile(self):
        held = self.profile("debug")
        held_unit = self.unit(held, "u", MB, 30)
        free = self.profile("release")
        free_unit = self.unit(free, "u", MB, 30)
        fd = os.open(held / ".cargo-lock", os.O_RDONLY)
        fcntl.flock(fd, fcntl.LOCK_EX)
        try:
            self.run_sweep()
        finally:
            os.close(fd)
        self.assertTrue(held_unit.exists())
        self.assertFalse(free_unit.exists())
        self.assertTrue(
            any("skipped target/debug" in line for line in self.lines), self.lines
        )

    def test_symlinks_are_not_followed(self):
        outside = self.tmp / "outside"
        keep = self.write(outside / "keep.bin", MB, 60)
        p = self.profile("debug")
        (p / "build" / "pkg").mkdir(parents=True)
        os.symlink(outside, p / "build" / "pkg" / "linked")
        unit = self.unit(p, "u", MB, 1)
        os.symlink(keep, unit / "fingerprint" / "link")
        self.run_sweep(limit=0)
        self.assertFalse(unit.exists())
        self.assertTrue(keep.exists())
        self.assertTrue(outside.is_dir())

    def test_programs_logs_and_other_files_stay(self):
        release = self.profile("release")
        kept = [
            self.write(release / "kiri", MB, 90),
            self.write(release / "deps" / "t-1", MB, 90),
            self.write(self.target / "render-check" / "run.log", 100, 90),
            self.write(self.target / "slow-tests.json", 100, 90),
            self.write(self.profile("debug") / ".fingerprint" / "x", 100, 90),
            self.write(self.target / "debug" / "deps" / "y", 100, 90),
        ]
        unit = self.unit(self.target / "debug", "u", MB, 90)
        self.run_sweep(limit=0)
        for path in kept:
            self.assertTrue(path.exists(), path)
        self.assertTrue((release / ".cargo-lock").exists())
        self.assertFalse(unit.exists())

    def test_dead_code_and_other_target_profiles_count(self):
        dead = self.profile("dead-code/target")
        dead_unit = self.unit(dead, "u", MB, 30)
        other = self.profile("aarch64-apple-darwin")
        other_unit = self.unit(other, "u", MB, 30)
        self.run_sweep()
        self.assertFalse(dead_unit.exists())
        self.assertFalse(other_unit.exists())

    def test_dry_run_removes_nothing(self):
        p = self.profile("debug")
        unit = self.unit(p, "u", MB, 30)
        freed, left = self.run_sweep(dry_run=True)
        self.assertTrue(unit.exists())
        self.assertGreater(freed, 0)
        self.assertTrue(self.lines[0].startswith("sweep: would remove"), self.lines)
        self.assertIn("target/ would be", self.lines[-1])
        self.assertEqual(len(self.lines), 2)

    def test_a_run_shows_only_the_total_unless_verbose(self):
        profile = self.profile("debug")
        self.unit(profile, "one", MB, 10)
        self.unit(profile, "two", MB, 9)
        self.run_sweep(verbose=False)
        self.assertEqual(len(self.lines), 1, self.lines)
        self.assertIn("removed", self.lines[0])
        self.assertIn("2 entries", self.lines[0])

    def test_hard_link_counted_once(self):
        p = self.profile("debug")
        unit = self.unit(p, "u", MB, 1)
        os.link(unit / "fingerprint" / "dep-info", unit / "out-copy")
        self.assertEqual(
            sweep.unique_bytes(list(sweep.files_under(unit))),
            sweep.unique_bytes(list(sweep.files_under(unit / "fingerprint"))),
        )

    def test_path_outside_target_is_refused(self):
        outside = self.tmp / "elsewhere"
        outside.mkdir()
        os.symlink(outside, self.target / "link")
        with self.assertRaises(sweep.SweepError):
            sweep.check_inside(self.target, outside)
        with self.assertRaises(sweep.SweepError):
            sweep.check_inside(self.target, self.target / "link" / "x")
        sweep.check_inside(self.target, self.target / "debug" / "build")

    def test_missing_target_is_reported_not_an_error(self):
        sweep.sweep(self.tmp / "nope", now=self.now, out=self.lines.append)
        self.assertIn("nothing to sweep", self.lines[0])


if __name__ == "__main__":
    unittest.main()
