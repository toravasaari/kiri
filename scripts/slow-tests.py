#!/usr/bin/env python3
"""Runs cargo-nextest, and puts a test that is slow in two runs in a row on
the SLOW_TESTS list in the Makefile.

    python3 scripts/slow-tests.py [ARGUMENTS OF cargo nextest run...]

The make targets that run the ordinary tests call it instead of
`cargo nextest run`; `test-slow` and `props` do not. It
exits with the status of the run. Afterwards it reads the run's JUnit report,
which .config/nextest.toml has nextest write, and remembers in
target/slow-tests.json which tests took longer than the limit: 5 s, or 10 s
in a container, which has fewer CPUs for the same tests; SLOW_TEST_LIMIT
sets another number of seconds. A test over the limit in this run and in the
last run that measured it goes on SLOW_TESTS, and the script says so: commit
the Makefile. With KIRI_NO_TIMING set, as in agents' containers, it records
and flags nothing.

The tests on SAMPLED_TESTS go through every document, which is slow by
nature, so the script never puts one on SLOW_TESTS and does not keep its
times. In a run with a sample (KIRI_DOCS set) it prints a line for each of
them that is over the limit, with its name and the sample, and a person
decides what to do. A full run prints nothing about them.
Its own tests: `python3 scripts/test_slow_tests.py`.
"""

import json
import os
import subprocess
import sys
import xml.etree.ElementTree as ElementTree
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent

def list_start(list_name):
    """The text that starts the list of a Makefile's variable named list_name."""
    return f"{list_name} = \\\n"


def durations(junit):
    """Seconds per test name for the tests that ran and passed in a JUnit
    report; a test that ran more than once keeps its longest time."""
    times = {}
    for case in ElementTree.fromstring(junit).iter("testcase"):
        if any(case.find(tag) is not None for tag in ("skipped", "failure", "error")):
            continue
        name = case.get("name")
        times[name] = max(times.get(name, 0.0), float(case.get("time", "0")))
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


def listed(makefile, list_name):
    """The test names on the list named list_name in a Makefile's text."""
    start = makefile.index(list_start(list_name)) + len(list_start(list_name))
    names = set()
    for line in makefile[start:].splitlines():
        name = line.strip().rstrip("\\").strip()
        if name:
            names.add(name)
        if not line.rstrip().endswith("\\"):
            break
    return names


def add_to_list(makefile, names, list_name):
    """The Makefile's text with names put first on the list named list_name."""
    at = makefile.index(list_start(list_name)) + len(list_start(list_name))
    lines = "".join(f"\t{name} \\\n" for name in names)
    return makefile[:at] + lines + makefile[at:]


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
        record(junit, target / "slow-tests.json", os.environ)
    except Exception as error:  # the bookkeeping never changes the run's result
        print(f"slow-tests: could not record the times: {error}", file=sys.stderr)
    return status


def record(junit, history_file, environ, makefile_path=ROOT / "Makefile"):
    """Reads the run's report into the history, and puts the tests slow in
    two runs in a row on SLOW_TESTS."""
    if not junit.exists():
        return
    times = durations(junit.read_text(encoding="utf-8"))
    junit.unlink()
    if not flagging(environ):
        return
    seconds = limit(environ)
    makefile = makefile_path.read_text(encoding="utf-8")
    sampled = listed(makefile, "SAMPLED_TESTS")
    if not full_run(environ):
        for name, time in sorted(times.items()):
            if name in sampled and time > seconds:
                print(
                    f"slow-tests: {name} took {time:.1f} s, over {seconds:g} s, "
                    f"in the sample KIRI_DOCS={environ['KIRI_DOCS']}; it is on "
                    "SAMPLED_TESTS, so it is not moved to SLOW_TESTS",
                    file=sys.stderr,
                )
    others = {name: time for name, time in times.items() if name not in sampled}
    history, moved = update(load_history(history_file), others, seconds)
    temporary = history_file.with_suffix(".tmp")
    temporary.write_text(json.dumps(history, indent=0, sort_keys=True))
    temporary.replace(history_file)
    new = [name for name in moved if name not in listed(makefile, "SLOW_TESTS")]
    if new:
        makefile_path.write_text(add_to_list(makefile, new, "SLOW_TESTS"), encoding="utf-8")
        print(
            f"slow-tests: over {seconds:g} s in two runs in a row, now on SLOW_TESTS "
            "in the Makefile (commit it):",
            *new,
            sep="\n  ",
            file=sys.stderr,
        )


if __name__ == "__main__":
    sys.exit(main())
