#!/usr/bin/env python3
"""Tests of the `formula` command of scripts/release.sh. Run by hand after
changing the script:

    python3 scripts/test_release.py

The command reads the checksums of the three archives from their .sha256
files: from a directory of the test's own, or, through a stub `gh` on PATH,
from a download. It only reads Cargo.toml and writes to standard output, so
nothing here changes the tree or makes a release. `ruby -c` on the formula
needs Ruby, which is not required here.
"""

import hashlib
import os
import re
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent
RELEASE = HERE / "release.sh"

REPO = "https://github.com/toravasaari/kiri"
VERSION = "0.4.0"
TAG = f"v{VERSION}"

TARGETS = [
    "aarch64-apple-darwin",
    "x86_64-unknown-linux-musl",
    "aarch64-unknown-linux-musl",
]


def archive_name(target):
    return f"kiri-the-reader-{target}.tar.gz"


def sum_of(target):
    return hashlib.sha256(target.encode()).hexdigest()


def write_sums(directory, targets=TARGETS):
    """The .sha256 files, in the form package-release.sh writes them."""
    for target in targets:
        name = archive_name(target)
        (directory / f"{name}.sha256").write_text(f"{sum_of(target)}  {name}\n")


class TheFormula(unittest.TestCase):
    def setUp(self):
        self.tmp = Path(tempfile.mkdtemp(prefix="kiri-formula-"))
        self.addCleanup(shutil.rmtree, self.tmp, ignore_errors=True)
        self.dist = self.tmp / "dist"
        self.dist.mkdir()

    def formula(self, *args, path=None):
        env = dict(os.environ)
        if path:
            env["PATH"] = path + os.pathsep + env["PATH"]
        return subprocess.run(
            ["bash", str(RELEASE), "formula", *args],
            capture_output=True,
            text=True,
            env=env,
        )

    def pairs(self, text):
        """(url, sha256) of each archive in the formula, in order."""
        return re.findall(r'url "([^"]+)"\s*\n\s*sha256 "([^"]+)"', text)

    def assert_urls_and_sums(self, text, url_of):
        pairs = self.pairs(text)
        self.assertEqual(len(pairs), 3, text)
        for target in TARGETS:
            matches = [p for p in pairs if p[0].endswith("/" + archive_name(target))]
            self.assertEqual(len(matches), 1, f"{target} in\n{text}")
            url, checksum = matches[0]
            self.assertEqual(url, url_of(target))
            self.assertEqual(checksum, sum_of(target))

    def test_urls_and_checksums_are_in_their_places(self):
        write_sums(self.dist)
        result = self.formula(TAG, str(self.dist))
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assert_urls_and_sums(
            result.stdout,
            lambda t: f"{REPO}/releases/download/{TAG}/{archive_name(t)}",
        )

    def test_the_arm_mac_archive_is_under_on_macos(self):
        write_sums(self.dist)
        text = self.formula(TAG, str(self.dist)).stdout
        self.assertIn("on_macos do", text)
        self.assertIn("on_linux do", text)
        macos = text[text.index("on_macos do") : text.index("on_linux do")]
        self.assertIn(archive_name("aarch64-apple-darwin"), macos)
        self.assertIn("depends_on arch: :arm64", macos)

    def test_version_description_licence_and_homepage(self):
        write_sums(self.dist)
        text = self.formula(TAG, str(self.dist)).stdout
        self.assertIn(f'version "{VERSION}"', text)
        self.assertIn('desc "Markdown reader for the kitty terminal"', text)
        self.assertIn('license "MIT"', text)
        self.assertIn(f'homepage "{REPO}"', text)

    def test_completions_name_the_three_shells(self):
        write_sums(self.dist)
        text = self.formula(TAG, str(self.dist)).stdout
        self.assertIn("shells: [:bash, :zsh, :fish]", text)
        self.assertNotIn("pwsh", text)

    def test_missing_checksum_refuses(self):
        write_sums(self.dist, targets=TARGETS[:2])
        result = self.formula(TAG, str(self.dist))
        self.assertNotEqual(result.returncode, 0, result.stdout)
        self.assertEqual(result.stdout, "")
        self.assertIn(archive_name(TARGETS[2]), result.stderr)

    def test_checksum_that_is_not_a_sha256_refuses(self):
        write_sums(self.dist)
        name = archive_name(TARGETS[0])
        (self.dist / f"{name}.sha256").write_text(f"not-a-sum  {name}\n")
        result = self.formula(TAG, str(self.dist))
        self.assertNotEqual(result.returncode, 0, result.stdout)
        self.assertEqual(result.stdout, "")

    def test_version_must_be_a_tag(self):
        write_sums(self.dist)
        result = self.formula(VERSION, str(self.dist))
        self.assertNotEqual(result.returncode, 0, result.stdout)
        self.assertEqual(result.stdout, "")

    def test_usage_names_the_command(self):
        result = subprocess.run(
            ["bash", str(RELEASE), "formula"], capture_output=True, text=True
        )
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("formula vX.Y.Z", result.stderr)

    def test_checksums_from_github_with_gh(self):
        stubs = self.tmp / "stubs"
        stubs.mkdir()
        log = self.tmp / "gh.log"
        lines = [
            "#!/bin/sh",
            f'echo "$@" >> "{log}"',
            "dir=",
            'while [ $# -gt 0 ]; do',
            '  if [ "$1" = --dir ]; then dir=$2; fi',
            "  shift",
            "done",
            '[ -n "$dir" ] || exit 1',
        ]
        for target in TARGETS:
            name = archive_name(target)
            lines.append(
                f'echo "{sum_of(target)}  {name}" > "$dir/{name}.sha256"'
            )
        gh = stubs / "gh"
        gh.write_text("\n".join(lines) + "\n")
        gh.chmod(0o755)
        result = self.formula(TAG, path=str(stubs))
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn(f"release download {TAG} --pattern *.sha256 --dir", log.read_text())
        self.assert_urls_and_sums(
            result.stdout,
            lambda t: f"{REPO}/releases/download/{TAG}/{archive_name(t)}",
        )

    def test_gh_that_fails_refuses(self):
        stubs = self.tmp / "stubs"
        stubs.mkdir()
        gh = stubs / "gh"
        gh.write_text("#!/bin/sh\nexit 1\n")
        gh.chmod(0o755)
        result = self.formula(TAG, path=str(stubs))
        self.assertNotEqual(result.returncode, 0, result.stdout)
        self.assertEqual(result.stdout, "")

    def test_local_writes_file_addresses_of_the_archives(self):
        write_sums(self.dist)
        for target in TARGETS:
            (self.dist / archive_name(target)).write_bytes(b"")
        # Relative to the repository, as make runs it; the formula must name
        # the absolute path.
        relative = os.path.relpath(self.dist, ROOT)
        result = self.formula(TAG, relative, "--local")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assert_urls_and_sums(
            result.stdout,
            lambda t: f"file://{self.dist.resolve()}/{archive_name(t)}",
        )

    def test_local_needs_a_directory(self):
        result = self.formula(TAG, "--local")
        self.assertNotEqual(result.returncode, 0, result.stdout)
        self.assertEqual(result.stdout, "")

    def test_local_refuses_a_missing_archive(self):
        write_sums(self.dist)
        result = self.formula(TAG, str(self.dist), "--local")
        self.assertNotEqual(result.returncode, 0, result.stdout)
        self.assertEqual(result.stdout, "")
        self.assertIn(archive_name(TARGETS[0]), result.stderr)


class TheNotes(unittest.TestCase):
    """`notes` is the changelog text of the version, and then how to install
    that release: the text of the release page."""

    def notes(self, tag):
        return subprocess.run(
            [str(RELEASE), "notes", tag], capture_output=True, text=True, cwd=ROOT
        )

    def test_the_install_line_follows_the_changelog_text(self):
        result = self.notes(TAG)
        self.assertEqual(result.returncode, 0, result.stderr)
        install = f"{REPO}/releases/download/{TAG}/install.sh"
        self.assertIn(f"## Install kiri {VERSION}", result.stdout)
        self.assertIn(f"curl --proto '=https' --tlsv1.2 -LsSf {install} | sh", result.stdout)
        # After the changelog text, not before it.
        self.assertIn("### ", result.stdout)
        self.assertLess(result.stdout.index("### "), result.stdout.index("## Install"))

    def test_a_version_without_a_changelog_text_still_refuses(self):
        result = self.notes("v99.0.0")
        self.assertNotEqual(result.returncode, 0)
        self.assertEqual(result.stdout, "")


if __name__ == "__main__":
    unittest.main()
