#!/usr/bin/env python3
"""Tests of scripts/slow-tests.py. Run by hand after changing the script:

    python3 scripts/test_slow_tests.py
"""

import contextlib
import importlib.util
import io
import itertools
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

MAKEFILE = """# The slow tests.
SLOW_TESTS = \\
\tb::one \\
\tb::two

# The tests that go through every document.
SAMPLED_TESTS = \\
\ts::one

other:
\techo hi
"""


class Durations(unittest.TestCase):
    def test_reads_each_test_that_ran(self):
        self.assertEqual(st.durations(JUNIT), {"a::fast": 0.2, "a::slow": 7.5})


FAILED = """<testsuites>
  <testsuite name="kiri-the-reader">
    <testcase name="a::failed" time="9.0"><failure message="boom"/></testcase>
    <testcase name="a::broken" time="9.0"><error message="boom"/></testcase>
    <testcase name="a::twice" time="2.0"/>
    <testcase name="a::twice" time="6.0"/>
    <testcase name="a::twice" time="1.0"/>
  </testsuite>
</testsuites>
"""


class DurationsOfOddRuns(unittest.TestCase):
    def test_leaves_out_failed_tests_and_keeps_the_longest_time(self):
        self.assertEqual(st.durations(FAILED), {"a::twice": 6.0})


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


class Makefile(unittest.TestCase):
    def test_lists_the_slow_tests(self):
        self.assertEqual(st.listed(MAKEFILE, "SLOW_TESTS"), {"b::one", "b::two"})

    def test_lists_the_sampled_tests(self):
        self.assertEqual(st.listed(MAKEFILE, "SAMPLED_TESTS"), {"s::one"})

    def test_adds_new_names_first_and_keeps_the_rest(self):
        text = st.add_to_list(MAKEFILE, ["c::new"], "SLOW_TESTS")
        self.assertEqual(st.listed(text, "SLOW_TESTS"), {"b::one", "b::two", "c::new"})
        self.assertIn("SLOW_TESTS = \\\n\tc::new \\\n\tb::one \\\n", text)
        self.assertTrue(text.endswith("other:\n\techo hi\n"))

    def test_adding_to_slow_leaves_the_sampled_list_alone(self):
        text = st.add_to_list(MAKEFILE, ["c::new"], "SLOW_TESTS")
        self.assertEqual(st.listed(text, "SAMPLED_TESTS"), {"s::one"})

    def test_adds_a_name_to_the_sampled_list(self):
        text = st.add_to_list(MAKEFILE, ["s::new"], "SAMPLED_TESTS")
        self.assertEqual(st.listed(text, "SAMPLED_TESTS"), {"s::one", "s::new"})
        self.assertEqual(st.listed(text, "SLOW_TESTS"), {"b::one", "b::two"})


LIMIT = {"SLOW_TEST_LIMIT": "5"}
RUNS = {
    "full-slow": (60.0, {}),
    "sample-slow": (60.0, {"KIRI_DOCS": "4:abc"}),
    "sample-fast": (1.0, {"KIRI_DOCS": "4:abc"}),
}


def report(directory, name, seconds):
    junit = Path(directory) / "junit.xml"
    junit.write_text(
        f'<testsuites><testsuite name="k">'
        f'<testcase name="{name}" time="{seconds}"/>'
        f"</testsuite></testsuites>"
    )
    return junit


def record_capturing(*args):
    """Runs st.record and returns what it printed to stderr."""
    stderr = io.StringIO()
    with contextlib.redirect_stderr(stderr):
        st.record(*args)
    return stderr.getvalue()


class Record(unittest.TestCase):
    def test_a_sampled_test_over_the_limit_in_two_sample_runs_leaves_the_makefile_alone(self):
        with tempfile.TemporaryDirectory() as directory:
            makefile = Path(directory) / "Makefile"
            makefile.write_text(MAKEFILE)
            history = Path(directory) / "slow-tests.json"
            for _ in range(2):
                record_capturing(report(directory, "s::one", 60.0), history, {"KIRI_DOCS": "4:abc", **LIMIT}, makefile)
            self.assertEqual(makefile.read_text(), MAKEFILE)

    def test_a_slow_sample_run_prints_the_name_and_the_sample(self):
        with tempfile.TemporaryDirectory() as directory:
            makefile = Path(directory) / "Makefile"
            makefile.write_text(MAKEFILE)
            history = Path(directory) / "slow-tests.json"
            printed = record_capturing(report(directory, "s::one", 60.0), history, {"KIRI_DOCS": "4:abc", **LIMIT}, makefile)
            self.assertIn("s::one", printed)
            self.assertIn("4:abc", printed)

    def test_a_slow_full_run_prints_nothing_about_a_sampled_test(self):
        with tempfile.TemporaryDirectory() as directory:
            makefile = Path(directory) / "Makefile"
            makefile.write_text(MAKEFILE)
            history = Path(directory) / "slow-tests.json"
            printed = record_capturing(report(directory, "s::one", 60.0), history, dict(LIMIT), makefile)
            self.assertEqual(printed, "")

    def test_kiri_no_timing_prints_nothing_about_a_sampled_test(self):
        with tempfile.TemporaryDirectory() as directory:
            makefile = Path(directory) / "Makefile"
            makefile.write_text(MAKEFILE)
            history = Path(directory) / "slow-tests.json"
            printed = record_capturing(
                report(directory, "s::one", 60.0),
                history,
                {"KIRI_DOCS": "4:abc", "KIRI_NO_TIMING": "1", **LIMIT},
                makefile,
            )
            self.assertEqual(printed, "")

    def test_an_other_test_over_the_limit_in_two_runs_in_a_row_goes_to_slow(self):
        with tempfile.TemporaryDirectory() as directory:
            makefile = Path(directory) / "Makefile"
            makefile.write_text(MAKEFILE)
            history = Path(directory) / "slow-tests.json"
            for _ in range(2):
                record_capturing(report(directory, "c::slow", 60.0), history, dict(LIMIT), makefile)
            self.assertEqual(st.listed(makefile.read_text(), "SLOW_TESTS"), {"b::one", "b::two", "c::slow"})

    def test_whatever_the_order_of_runs_a_sampled_test_stays_off_slow_and_each_slow_sample_run_is_printed(self):
        for events in itertools.product(RUNS, repeat=3):
            with self.subTest(events=events):
                with tempfile.TemporaryDirectory() as directory:
                    makefile = Path(directory) / "Makefile"
                    makefile.write_text(MAKEFILE)
                    history = Path(directory) / "slow-tests.json"
                    printed = ""
                    for event in events:
                        seconds, env = RUNS[event]
                        printed += record_capturing(
                            report(directory, "s::one", seconds), history, {**env, **LIMIT}, makefile
                        )
                    self.assertEqual(makefile.read_text(), MAKEFILE)
                    self.assertEqual(printed.count("s::one"), events.count("sample-slow"))


if __name__ == "__main__":
    unittest.main()
