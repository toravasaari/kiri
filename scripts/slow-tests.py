#!/usr/bin/env python3
"""Runs cargo-nextest, and prints a test that is slow in two runs in a row,
so that someone marks it #[ignore = "slow"].

    python3 scripts/slow-tests.py [ARGUMENTS OF cargo nextest run...]

The make targets that run the ordinary tests call it instead of
`cargo nextest run`; `test-slow` and `props` do not. It exits with the status
of the run. Afterwards it reads the run's JUnit report, which
.config/nextest.toml has nextest write, and remembers in
target/slow-tests.json which tests took longer than the limit: 5 s, or 10 s
in a container, which has fewer CPUs for the same tests; SLOW_TEST_LIMIT
sets another number of seconds. A test over the limit in this run and in the
last run that measured it is printed with its binary and the line to add,
`#[ignore = "slow"]` above its fn. The script edits no file. A test that
already carries the ignore attribute is not printed: the script asks
`cargo nextest list` for the ignored tests, with the build arguments of the
run (such as --no-default-features) and without its --run-ignored. Tests are
kept apart by binary as well as by name, since two test binaries can each
have a test with the same name.

A test whose name ends in __sampled goes through every document, which is
slow by nature, so it is never printed for a mark and its times are not
kept. In a run with a sample (KIRI_DOCS set) the script prints a line for each
of them that is over the limit, with its name and the sample, and a person
decides what to do. A full run prints nothing about them.

With KIRI_NO_TIMING set, as in agents' containers, it records and prints
nothing. Its own tests: `python3 scripts/test_slow_tests.py`.
"""

import json
import os
import subprocess
import sys
import xml.etree.ElementTree as ElementTree
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent

def durations(junit):
    """Seconds per test, keyed by binary and name, for the tests that ran and
    passed in a JUnit report; a test that ran more than once keeps its longest
    time."""
    times = {}
    for case in ElementTree.fromstring(junit).iter("testcase"):
        if any(case.find(tag) is not None for tag in ("skipped", "failure", "error")):
            continue
        key = f"{case.get('classname', '')} {case.get('name')}"
        times[key] = max(times.get(key, 0.0), float(case.get("time", "0")))
    return times


def load_history(path):
    """The history saved at path; an empty one when the file is missing or
    cannot be read."""
    try:
        history = json.loads(path.read_text())
    except (OSError, ValueError):
        return {}
    return history if isinstance(history, dict) else {}


def update(history, times, limit):
    """The history after a run, and the tests over the limit in this run and
    in the one before that measured them, sorted. History maps a test name
    to whether its last measured run was over the limit."""
    moved = sorted(name for name, time in times.items() if time > limit and history.get(name))
    after = dict(history)
    after.update({name: time > limit for name, time in times.items()})
    return after, moved


def test_name(key):
    """The test's name from a key, which is its binary and its name."""
    return key.partition(" ")[2]


def is_sampled(name):
    """Whether a test goes through every document, by its suffix."""
    return name.endswith("__sampled")


# The arguments of `cargo nextest run` that choose what is built, which
# `cargo nextest list` takes too; the others (such as --no-fail-fast or
# --run-ignored) are left out, and so are the test filters.
BUILD_FLAGS = {
    "--workspace",
    "--lib",
    "--bins",
    "--tests",
    "--all-targets",
    "--no-default-features",
    "--all-features",
    "--release",
}
BUILD_VALUE_FLAGS = {"-p", "--package", "--exclude", "-F", "--features", "--test", "--bin", "--example"}


def build_arguments(arguments):
    """The arguments of a run that choose what is built, in their order."""
    arguments = list(arguments)
    if "--" in arguments:
        arguments = arguments[: arguments.index("--")]
    kept = []
    index = 0
    while index < len(arguments):
        flag, equals, _ = arguments[index].partition("=")
        if flag in BUILD_FLAGS or (flag in BUILD_VALUE_FLAGS and equals):
            kept.append(arguments[index])
        elif flag in BUILD_VALUE_FLAGS and index + 1 < len(arguments):
            kept += arguments[index : index + 2]
            index += 1
        index += 1
    return kept


def ignored_from_list(text):
    """The keys of the tests that `cargo nextest list --message-format json`
    reports as ignored."""
    listing = json.loads(text)
    return {
        f"{suite['binary-id']} {name}"
        for suite in listing["rust-suites"].values()
        for name, case in suite["testcases"].items()
        if case["ignored"]
    }


def ignored_tests(arguments):
    """The keys of the ignored tests of the build that the arguments choose."""
    listed = subprocess.run(
        ["cargo", "nextest", "list", "--message-format", "json", *arguments],
        capture_output=True,
        text=True,
    )
    if listed.returncode != 0:
        last = listed.stderr.strip().splitlines()[-1:]
        raise RuntimeError(f"cargo nextest list exited with {listed.returncode} {last}")
    return ignored_from_list(listed.stdout)


def full_run(environ):
    """Whether the run covers every document: no KIRI_DOCS sample is set."""
    return not environ.get("KIRI_DOCS")


def flagging(environ):
    """Whether a slow test may be put on the list: not when KIRI_NO_TIMING is
    set, as it is in the containers of agents, where many builds share the
    machine and a test is slow for that reason."""
    return "KIRI_NO_TIMING" not in environ


def limit(environ):
    if "SLOW_TEST_LIMIT" in environ:
        return float(environ["SLOW_TEST_LIMIT"])
    try:
        detect = ["systemd-detect-virt", "--container", "--quiet"]
        in_container = subprocess.run(detect).returncode == 0
    except FileNotFoundError:
        in_container = False
    return 10.0 if in_container else 5.0


def main():
    target = Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "target"))
    junit = target / "nextest" / os.environ.get("NEXTEST_PROFILE", "default") / "junit.xml"
    # A report left by another run, such as `make props`, is not this one's.
    junit.unlink(missing_ok=True)
    status = subprocess.run(["cargo", "nextest", "run", *sys.argv[1:]]).returncode
    try:
        record(
            junit,
            target / "slow-tests.json",
            os.environ,
            lambda: ignored_tests(build_arguments(sys.argv[1:])),
        )
    except Exception as error:  # the bookkeeping never changes the run's result
        print(f"slow-tests: could not record the times: {error}", file=sys.stderr)
    return status


def record(junit, history_file, environ, ignored):
    """Reads the run's report into the history, and prints the tests slow in
    two runs in a row that do not carry the ignore attribute yet. ignored is
    a function that returns the keys of the ignored tests; it is called only
    when a test has to be printed, and a failure of it prints a line and
    nothing else."""
    if not junit.exists():
        return
    times = durations(junit.read_text(encoding="utf-8"))
    junit.unlink()
    if not flagging(environ):
        return
    seconds = limit(environ)
    if not full_run(environ):
        for key, time in sorted(times.items()):
            if is_sampled(test_name(key)) and time > seconds:
                print(
                    f"slow-tests: {test_name(key)} took {time:.1f} s, over {seconds:g} s, "
                    f"in the sample KIRI_DOCS={environ['KIRI_DOCS']}; its name ends in "
                    "__sampled, so it is not given an ignore attribute",
                    file=sys.stderr,
                )
    others = {key: time for key, time in times.items() if not is_sampled(test_name(key))}
    history, moved = update(load_history(history_file), others, seconds)
    temporary = history_file.with_suffix(".tmp")
    temporary.write_text(json.dumps(history, indent=0, sort_keys=True))
    temporary.replace(history_file)
    if not moved:
        return
    try:
        marked = ignored()
    except Exception as error:  # the bookkeeping never changes the run's result
        print(f"slow-tests: could not list the ignored tests, no mark suggested: {error}", file=sys.stderr)
        return
    for key in moved:
        if key not in marked:
            binary, _, name = key.partition(" ")
            print(
                f"slow-tests: {name} (in {binary}) was over {seconds:g} s in two runs "
                'in a row; mark it with #[ignore = "slow"] above its fn',
                file=sys.stderr,
            )


if __name__ == "__main__":
    sys.exit(main())
