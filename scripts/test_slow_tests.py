#!/usr/bin/env python3
"""Tests of scripts/slow-tests.py. Run by hand after changing the script:

    python3 scripts/test_slow_tests.py
"""

import contextlib
import importlib.util
import io
import itertools
import json
import tempfile
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location("slow_tests", HERE / "slow-tests.py")
st = importlib.util.module_from_spec(spec)
spec.loader.exec_module(st)

JUNIT = """<?xml version="1.0" encoding="UTF-8"?>
<testsuites name="nextest-run" tests="3" failures="0" errors="0">
  <testsuite name="kiri-the-reader" tests="3">
    <testcase name="a::fast" classname="kiri-the-reader" time="0.2"/>
    <testcase name="a::slow" classname="kiri-the-reader" time="7.5"/>
    <testcase name="a::skipped" classname="kiri-the-reader" time="9.0">
      <skipped/>
    </testcase>
  </testsuite>
</testsuites>
"""

FAILED = """<testsuites>
  <testsuite name="kiri-the-reader">
    <testcase name="a::failed" classname="kiri-the-reader" time="9.0"><failure message="boom"/></testcase>
    <testcase name="a::broken" classname="kiri-the-reader" time="9.0"><error message="boom"/></testcase>
    <testcase name="a::twice" classname="kiri-the-reader" time="2.0"/>
    <testcase name="a::twice" classname="kiri-the-reader" time="6.0"/>
    <testcase name="a::twice" classname="kiri-the-reader" time="1.0"/>
  </testsuite>
</testsuites>
"""

LISTING = {
    "rust-suites": {
        "kiri-the-reader": {
            "binary-id": "kiri-the-reader",
            "testcases": {
                "a::slow": {"ignored": True},
                "a::fast": {"ignored": False},
            },
        },
        "kiri-the-reader::it": {
            "binary-id": "kiri-the-reader::it",
            "testcases": {"a::slow": {"ignored": False}},
        },
    }
}


class Durations(unittest.TestCase):
    def test_reads_each_test_that_ran_keyed_by_binary_and_name(self):
        self.assertEqual(
            st.durations(JUNIT),
            {"kiri-the-reader a::fast": 0.2, "kiri-the-reader a::slow": 7.5},
        )

    def test_leaves_out_failed_tests_and_keeps_the_longest_time(self):
        self.assertEqual(st.durations(FAILED), {"kiri-the-reader a::twice": 6.0})


class History(unittest.TestCase):
    def test_a_missing_or_broken_file_is_an_empty_history(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "slow-tests.json"
            self.assertEqual(st.load_history(path), {})
            path.write_text("{not json")
            self.assertEqual(st.load_history(path), {})
            path.write_text("[1]")
            self.assertEqual(st.load_history(path), {})


class Update(unittest.TestCase):
    def test_slow_once_is_remembered_but_not_moved(self):
        history, moved = st.update({}, {"a::slow": 7.5, "a::fast": 0.2}, 5.0)
        self.assertEqual(history, {"a::slow": True, "a::fast": False})
        self.assertEqual(moved, [])

    def test_slow_in_two_runs_in_a_row_is_moved(self):
        _, moved = st.update({"a::slow": True}, {"a::slow": 6.0}, 5.0)
        self.assertEqual(moved, ["a::slow"])

    def test_a_fast_run_in_between_starts_over(self):
        history, _ = st.update({"a::slow": True}, {"a::slow": 1.0}, 5.0)
        _, moved = st.update(history, {"a::slow": 6.0}, 5.0)
        self.assertEqual(moved, [])

    def test_a_run_without_the_test_keeps_its_last_measure(self):
        history, _ = st.update({"a::slow": True}, {"a::fast": 0.1}, 5.0)
        _, moved = st.update(history, {"a::slow": 6.0}, 5.0)
        self.assertEqual(moved, ["a::slow"])


class Flagging(unittest.TestCase):
    def test_kiri_no_timing_stops_the_flagging(self):
        self.assertTrue(st.flagging({}))
        self.assertFalse(st.flagging({"KIRI_NO_TIMING": "1"}))


class FullRun(unittest.TestCase):
    def test_no_sample_means_a_full_run(self):
        self.assertTrue(st.full_run({}))
        self.assertTrue(st.full_run({"KIRI_DOCS": ""}))
        self.assertFalse(st.full_run({"KIRI_DOCS": "4:abc"}))


class Sampled(unittest.TestCase):
    def test_a_sampled_test_is_known_by_its_suffix(self):
        self.assertTrue(st.is_sampled("typeset::docs::every_document__sampled"))
        self.assertFalse(st.is_sampled("typeset::docs::every_document"))
        self.assertFalse(st.is_sampled("typeset::docs::sampled_by_hand"))


class BuildArguments(unittest.TestCase):
    def test_keeps_what_builds_the_tests_and_drops_what_runs_them(self):
        arguments = [
            "--workspace",
            "--no-default-features",
            "--no-fail-fast",
            "--run-ignored",
            "all",
            "-E",
            "not test(/__child$$/)",
            "--lib",
            "-p",
            "kiri",
            "--features=foo",
            "-F",
            "bar",
            "kiri::filter",
        ]
        self.assertEqual(
            st.build_arguments(arguments),
            ["--workspace", "--no-default-features", "--lib", "-p", "kiri", "--features=foo", "-F", "bar"],
        )

    def test_the_run_ignored_value_is_dropped_in_both_forms(self):
        self.assertEqual(st.build_arguments(["--run-ignored", "all", "--lib"]), ["--lib"])
        self.assertEqual(st.build_arguments(["--run-ignored=all", "--lib"]), ["--lib"])

    def test_the_arguments_after_a_separator_are_for_the_tests(self):
        self.assertEqual(st.build_arguments(["--lib", "--", "--run-ignored", "all"]), ["--lib"])


class IgnoredTests(unittest.TestCase):
    def test_lists_the_ignored_tests_keyed_by_binary_and_name(self):
        text = json.dumps(LISTING)
        self.assertEqual(st.ignored_from_list(text), {"kiri-the-reader a::slow"})


class Listing:
    """A stand-in for the listing of ignored tests, which counts its calls."""

    def __init__(self, ignored=frozenset()):
        self.calls = 0
        self.ignored = set(ignored)

    def __call__(self):
        self.calls += 1
        return self.ignored


def report(directory, name, seconds, binary="kiri-the-reader"):
    junit = Path(directory) / "junit.xml"
    junit.write_text(
        f'<testsuites><testsuite name="{binary}">'
        f'<testcase name="{name}" classname="{binary}" time="{seconds}"/>'
        f"</testsuite></testsuites>"
    )
    return junit


LIMIT = {"SLOW_TEST_LIMIT": "5"}


def record_capturing(*args):
    """Runs st.record and returns what it printed to stderr."""
    stderr = io.StringIO()
    with contextlib.redirect_stderr(stderr):
        st.record(*args)
    return stderr.getvalue()


class Record(unittest.TestCase):
    def test_a_sampled_test_over_the_limit_in_two_sample_runs_gets_no_mark(self):
        with tempfile.TemporaryDirectory() as directory:
            history = Path(directory) / "slow-tests.json"
            listing = Listing()
            printed = ""
            for _ in range(2):
                printed += record_capturing(
                    report(directory, "s::one__sampled", 60.0), history, {"KIRI_DOCS": "4:abc", **LIMIT}, listing
                )
            self.assertNotIn('#[ignore = "slow"]', printed)
            self.assertEqual(listing.calls, 0)

    def test_a_slow_sample_run_prints_the_name_and_the_sample(self):
        with tempfile.TemporaryDirectory() as directory:
            history = Path(directory) / "slow-tests.json"
            printed = record_capturing(
                report(directory, "s::one__sampled", 60.0), history, {"KIRI_DOCS": "4:abc", **LIMIT}, Listing()
            )
            self.assertIn("s::one__sampled", printed)
            self.assertIn("4:abc", printed)

    def test_a_slow_full_run_prints_nothing_about_a_sampled_test(self):
        with tempfile.TemporaryDirectory() as directory:
            history = Path(directory) / "slow-tests.json"
            printed = record_capturing(report(directory, "s::one__sampled", 60.0), history, dict(LIMIT), Listing())
            self.assertEqual(printed, "")

    def test_kiri_no_timing_prints_nothing_and_lists_nothing(self):
        with tempfile.TemporaryDirectory() as directory:
            history = Path(directory) / "slow-tests.json"
            listing = Listing()
            printed = ""
            for _ in range(2):
                printed += record_capturing(
                    report(directory, "c::slow", 60.0),
                    history,
                    {"KIRI_NO_TIMING": "1", **LIMIT},
                    listing,
                )
            self.assertEqual(printed, "")
            self.assertEqual(listing.calls, 0)

    def test_an_unmarked_test_over_the_limit_in_two_runs_in_a_row_is_printed_with_the_line_to_add(self):
        with tempfile.TemporaryDirectory() as directory:
            history = Path(directory) / "slow-tests.json"
            listing = Listing()
            printed = ""
            for _ in range(2):
                printed += record_capturing(report(directory, "c::slow", 60.0), history, dict(LIMIT), listing)
            self.assertEqual(printed.count('#[ignore = "slow"]'), 1)
            self.assertIn("c::slow", printed)
            self.assertIn("kiri-the-reader", printed)
            self.assertEqual(listing.calls, 1)

    def test_a_test_already_marked_is_not_printed(self):
        with tempfile.TemporaryDirectory() as directory:
            history = Path(directory) / "slow-tests.json"
            listing = Listing({"kiri-the-reader c::slow"})
            printed = ""
            for _ in range(2):
                printed += record_capturing(report(directory, "c::slow", 60.0), history, dict(LIMIT), listing)
            self.assertEqual(printed, "")

    def test_the_same_name_in_another_binary_is_a_different_test(self):
        with tempfile.TemporaryDirectory() as directory:
            history = Path(directory) / "slow-tests.json"
            listing = Listing({"kiri-the-reader::it c::slow"})
            printed = ""
            for _ in range(2):
                printed += record_capturing(
                    report(directory, "c::slow", 60.0, binary="kiri-the-reader"), history, dict(LIMIT), listing
                )
            self.assertEqual(printed.count('#[ignore = "slow"]'), 1)

    def test_a_failing_listing_prints_nothing_and_does_not_raise(self):
        def broken():
            raise RuntimeError("cargo nextest list exited with 100")

        with tempfile.TemporaryDirectory() as directory:
            history = Path(directory) / "slow-tests.json"
            stderr = io.StringIO()
            with contextlib.redirect_stderr(stderr):
                for _ in range(2):
                    st.record(report(directory, "c::slow", 60.0), history, dict(LIMIT), broken)
            self.assertNotIn('#[ignore = "slow"]', stderr.getvalue())
            self.assertIn("exited with 100", stderr.getvalue())

    def test_whatever_the_order_of_runs_a_sampled_test_gets_no_mark_and_each_slow_sample_run_is_printed(self):
        runs = {
            "full-slow": (60.0, {}),
            "sample-slow": (60.0, {"KIRI_DOCS": "4:abc"}),
            "sample-fast": (1.0, {"KIRI_DOCS": "4:abc"}),
        }
        for events in itertools.product(runs, repeat=3):
            with self.subTest(events=events):
                with tempfile.TemporaryDirectory() as directory:
                    history = Path(directory) / "slow-tests.json"
                    listing = Listing()
                    printed = ""
                    for event in events:
                        seconds, env = runs[event]
                        printed += record_capturing(
                            report(directory, "s::one__sampled", seconds), history, {**env, **LIMIT}, listing
                        )
                    self.assertNotIn('#[ignore = "slow"]', printed)
                    self.assertEqual(listing.calls, 0)
                    self.assertEqual(printed.count("s::one__sampled"), events.count("sample-slow"))


if __name__ == "__main__":
    unittest.main()
