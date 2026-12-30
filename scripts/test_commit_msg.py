#!/usr/bin/env python3
"""Tests of scripts/hooks/commit-msg, which refuses split Assisted-by trailers.
Run by `make test-scripts`."""

import subprocess
import tempfile
import unittest
from pathlib import Path

HOOK = Path(__file__).resolve().parent / "hooks" / "commit-msg"
SUBJECT = "fix(pager): keep the row\n\nThe reason is one row longer.\n\n"
OPUS = "Assisted-by: Claude:claude-opus-5-6\n"
SONNET = "Assisted-by: Claude:claude-sonnet-5-6\n"


def runs_clean(message):
    with tempfile.NamedTemporaryFile("w", suffix=".txt") as file:
        file.write(message)
        file.flush()
        return subprocess.run([str(HOOK), file.name], capture_output=True).returncode == 0


class CommitMsgTests(unittest.TestCase):
    def test_trailers_in_one_block_pass(self):
        self.assertTrue(runs_clean(SUBJECT + OPUS + SONNET))

    def test_a_blank_line_between_trailers_fails(self):
        self.assertFalse(runs_clean(SUBJECT + OPUS + "\n" + SONNET))

    def test_a_sentence_naming_the_trailer_passes(self):
        self.assertTrue(runs_clean(SUBJECT + 'Named as "Assisted-by: Claude:x" here.\n\n' + OPUS))


if __name__ == "__main__":
    unittest.main()
