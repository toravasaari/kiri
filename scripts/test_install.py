#!/usr/bin/env python3
"""Tests of scripts/install.sh. Run by hand after changing the script:

    python3 scripts/test_install.py

The archives are made by scripts/package-release.sh from a fake binary, so the
installer and the packer are tested against each other; that needs GNU tar
(`gtar` on macOS). The installer runs with a PATH of its own, made of stubs
for `uname`, `sysctl` and the checksum tool and of links to the few real
tools it may use, under `dash` when it is present and under the system's
`sh`. Nothing here runs macOS's /bin/sh; the macOS paths are covered by
stubs only.
"""

import functools
import http.server
import os
import re
import shutil
import signal
import socket
import stat
import subprocess
import tempfile
import threading
import time
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent
SCRIPT = HERE / "install.sh"
RELEASE_YML = ROOT / ".github" / "workflows" / "release.yml"

REPO = "https://github.com/toravasaari/kiri"
CARGO_INSTALL = f"cargo install --git {REPO}"

LINUX_X86 = "x86_64-unknown-linux-musl"
LINUX_ARM = "aarch64-unknown-linux-musl"
MAC_ARM = "aarch64-apple-darwin"
TARGETS = [LINUX_X86, LINUX_ARM, MAC_ARM]

# The real tools the installer may use; everything else is a stub or absent.
BASE_TOOLS = [
    "tar", "gzip", "mktemp", "mkdir", "cp", "rm", "chmod", "mv", "cat", "sed",
    "head", "tr", "ls", "dirname", "basename",
]  # fmt: skip

DIST = None
_work = None


def archive_name(target):
    return f"kiri-the-reader-{target}.tar.gz"


def gnu_tar():
    tar = shutil.which("gtar") or shutil.which("tar")
    if not tar:
        return None
    out = subprocess.run([tar, "--version"], capture_output=True, text=True).stdout
    return tar if "GNU tar" in out else None


def real_sum_tool():
    for name in ("sha256sum", "shasum"):
        path = shutil.which(name)
        if path:
            return name, path
    return None


def fake_binary(target):
    return (
        "#!/bin/sh\n"
        'case "$1" in\n'
        f'    --version) echo "kiri 9.9.9 ({target})" ;;\n'
        '    --completions) echo "# kiri completions for $2" ;;\n'
        "    *) exit 2 ;;\n"
        "esac\n"
    )


def setUpModule():
    """Makes one archive per target with package-release.sh."""
    global DIST, _work
    if not gnu_tar():
        raise unittest.SkipTest("package-release.sh needs GNU tar")
    if not real_sum_tool():
        raise unittest.SkipTest("neither sha256sum nor shasum is installed")
    _work = tempfile.mkdtemp(prefix="kiri-test-install.")
    target_dir = Path(_work) / "target"
    notices = target_dir / "notices"
    notices.mkdir(parents=True)
    (notices / "THIRD-PARTY-NOTICES.md").write_text("fake notices\n")
    for target in TARGETS:
        release = target_dir / target / "release"
        release.mkdir(parents=True)
        binary = release / "kiri"
        binary.write_text(fake_binary(target))
        binary.chmod(0o755)
        env = dict(os.environ, CARGO_TARGET_DIR=str(target_dir))
        subprocess.run(
            ["bash", str(HERE / "package-release.sh"), target],
            env=env,
            check=True,
            capture_output=True,
        )
    DIST = target_dir / "dist"


def tearDownModule():
    if _work:
        shutil.rmtree(_work, ignore_errors=True)


def write_exec(path, text):
    Path(path).write_text(text)
    Path(path).chmod(0o755)


class Result:
    def __init__(self, completed):
        self.rc = completed.returncode
        self.out = completed.stdout


class Cases:
    """The cases, run once per shell by the classes below."""

    shell = None

    def setUp(self):
        shell = shutil.which(self.shell) if self.shell else None
        if not shell:
            self.skipTest(f"{self.shell} is not installed")
        self.shell_path = shell
        self._tmp = tempfile.TemporaryDirectory(prefix="kiri-test-")
        self.addCleanup(self._tmp.cleanup)
        self.tmp = Path(self._tmp.name).resolve()
        self.home = self.tmp / "home"
        self.bin = self.tmp / "bin"
        self.tmpdir = self.tmp / "tmpdir"
        self.dest = self.tmp / "dest"
        self.home.mkdir()
        self.tmpdir.mkdir()

    # --- helpers ---------------------------------------------------------

    def mirror(self):
        """A copy of the archives that a test may damage."""
        mirror = self.tmp / "mirror"
        shutil.copytree(DIST, mirror)
        return mirror

    def make_bin(self, machine, sysctl, sums, links, stubs):
        shutil.rmtree(self.bin, ignore_errors=True)
        self.bin.mkdir()
        for name in [*BASE_TOOLS, *links]:
            real = shutil.which(name)
            if real:
                (self.bin / name).symlink_to(real)
        system, arch = machine
        write_exec(
            self.bin / "uname",
            "#!/bin/sh\n"
            'case "$1" in\n'
            f"    -s) echo '{system}' ;;\n"
            f"    -m) echo '{arch}' ;;\n"
            "    *) exit 2 ;;\n"
            "esac\n",
        )
        if sysctl == "fail":
            write_exec(self.bin / "sysctl", "#!/bin/sh\necho 'sysctl: unknown oid' >&2\nexit 1\n")
        elif sysctl is not None:
            write_exec(self.bin / "sysctl", f"#!/bin/sh\necho {sysctl}\n")
        name, real = real_sum_tool()
        if sums == "sha256sum":
            extra = "-a 256 " if name == "shasum" else ""
            write_exec(self.bin / "sha256sum", f'#!/bin/sh\nexec "{real}" {extra}"$@"\n')
        elif sums == "shasum":
            # What `shasum -a 256 FILE` prints, from whichever tool is real.
            tool = f'"{real}" -a 256' if name == "shasum" else f'"{real}"'
            write_exec(
                self.bin / "shasum",
                '#!/bin/sh\n[ "$1" = -a ] && [ "$2" = 256 ] || exit 2\n'
                f'shift 2\nexec {tool} "$@"\n',
            )
        for stub, text in (stubs or {}).items():
            write_exec(self.bin / stub, text)

    def environment(self, path_first, path_last, env):
        path = ":".join([*map(str, path_first), str(self.bin), *map(str, path_last)])
        full = {
            "PATH": path,
            "HOME": str(self.home),
            "TMPDIR": str(self.tmpdir),
            "LC_ALL": "C",
            # bash sets SHELL itself when it is unset, from the account's login
            # shell, so a test that wants no bash completion must say so.
            "SHELL": "/bin/sh",
        }
        for key, value in (env or {}).items():
            if value is None:
                full.pop(key, None)
            else:
                full[key] = str(value)
        return full

    def run_installer(
        self,
        *args,
        machine=("Linux", "x86_64"),
        sysctl=None,
        sums=None,
        links=(),
        stubs=None,
        path_first=(),
        path_last=(),
        env=None,
        pipe=False,
        script=None,
        cwd=None,
    ):
        """Runs the installer and returns its exit code and its output."""
        if sums is None:
            sums = "shasum" if machine[0] == "Darwin" else "sha256sum"
        self.make_bin(machine, sysctl, sums, links, stubs)
        environment = self.environment(path_first, path_last, env)
        if pipe:
            command = [self.shell_path, "-s", "--", *map(str, args)]
            text = script if script is not None else SCRIPT.read_text()
        else:
            command = [self.shell_path, str(SCRIPT), *map(str, args)]
            text = None
        completed = subprocess.run(
            command,
            input=text,
            stdin=None if pipe else subprocess.DEVNULL,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            text=True,
            env=environment,
            cwd=cwd,
            timeout=60,
        )
        return Result(completed)

    def install(self, *args, **kwargs):
        """A run that must succeed, from the archives, into self.dest."""
        result = self.run_installer("--from", DIST, "--to", self.dest, *args, **kwargs)
        self.assertEqual(result.rc, 0, result.out)
        return result

    def installed(self):
        return self.dest / "kiri"

    def assertNothingInstalled(self, result):
        self.assertNotEqual(result.rc, 0, result.out)
        self.assertFalse(self.installed().exists(), "kiri was installed")

    def assertTmpdirEmpty(self):
        # wget2 leaves lock files of its own (.wget-hsts_lck_*) in TMPDIR.
        left = [n for n in os.listdir(self.tmpdir) if not n.startswith(".wget")]
        self.assertEqual(left, [], "temporary files were left")

    def read(self, path):
        self.assertTrue(Path(path).is_file(), f"{path} does not exist")
        return Path(path).read_text()

    def version_of_installed(self):
        self.assertTrue(self.installed().is_file(), "kiri was not installed")
        return subprocess.run(
            [str(self.installed()), "--version"], capture_output=True, text=True
        ).stdout.strip()

    # --- the three targets -----------------------------------------------

    def check_target(self, target, machine, **kwargs):
        result = self.install(machine=machine, **kwargs)
        self.assertEqual(self.version_of_installed(), f"kiri 9.9.9 ({target})")
        self.assertIn(f"kiri 9.9.9 ({target})", result.out)
        self.assertTrue(os.access(self.installed(), os.X_OK))

    def test_linux_x86_64(self):
        self.check_target(LINUX_X86, ("Linux", "x86_64"))

    def test_linux_amd64(self):
        self.check_target(LINUX_X86, ("Linux", "amd64"))

    def test_linux_aarch64(self):
        self.check_target(LINUX_ARM, ("Linux", "aarch64"))

    def test_linux_arm64(self):
        self.check_target(LINUX_ARM, ("Linux", "arm64"))

    def test_mac_arm(self):
        self.check_target(MAC_ARM, ("Darwin", "arm64"))

    def test_mac_uses_shasum(self):
        # No sha256sum on the PATH: the sum comes from `shasum -a 256`.
        self.check_target(MAC_ARM, ("Darwin", "arm64"), sums="shasum")
        self.assertFalse((self.bin / "sha256sum").exists())

    def test_rosetta_gets_the_arm_archive(self):
        self.check_target(MAC_ARM, ("Darwin", "x86_64"), sysctl="1")

    def check_no_archive(self, machine, **kwargs):
        result = self.run_installer("--from", DIST, "--to", self.dest, machine=machine, **kwargs)
        self.assertNothingInstalled(result)
        self.assertIn(CARGO_INSTALL, result.out)
        return result

    def test_intel_mac(self):
        self.check_no_archive(("Darwin", "x86_64"), sysctl="0")

    def test_intel_mac_when_sysctl_fails(self):
        self.check_no_archive(("Darwin", "x86_64"), sysctl="fail")

    def test_intel_mac_without_sysctl(self):
        self.check_no_archive(("Darwin", "x86_64"), sysctl=None)

    def test_unsupported_machines(self):
        for machine in [
            ("Linux", "riscv64"),
            ("Linux", "i686"),
            ("FreeBSD", "amd64"),
            ("Darwin", "ppc"),
        ]:
            with self.subTest(machine=machine):
                result = self.check_no_archive(machine)
                self.assertIn(machine[1], result.out)

    # --- the archive -----------------------------------------------------

    def test_missing_archive(self):
        empty = self.tmp / "empty"
        empty.mkdir()
        result = self.run_installer("--from", empty, "--to", self.dest)
        self.assertNothingInstalled(result)
        self.assertIn("no archive", result.out)
        self.assertNotIn("--version", result.out)  # --from: it would do nothing
        self.assertNotIn(CARGO_INSTALL, result.out)
        self.assertTmpdirEmpty()

    def test_missing_checksum_file(self):
        mirror = self.mirror()
        (mirror / (archive_name(LINUX_X86) + ".sha256")).unlink()
        result = self.run_installer("--from", mirror, "--to", self.dest)
        self.assertNothingInstalled(result)
        self.assertTmpdirEmpty()

    def test_wrong_checksum_installs_nothing(self):
        mirror = self.mirror()
        sha = mirror / (archive_name(LINUX_X86) + ".sha256")
        sha.write_text("0" * 64 + f"  {archive_name(LINUX_X86)}\n")
        self.dest.mkdir()
        self.installed().write_text("old\n")
        result = self.run_installer("--from", mirror, "--to", self.dest)
        self.assertNotEqual(result.rc, 0, result.out)
        self.assertIn("checksum", result.out)
        self.assertEqual(self.installed().read_text(), "old\n")
        self.assertTmpdirEmpty()

    def test_corrupt_archive_stops_before_unpacking(self):
        mirror = self.mirror()
        with open(mirror / archive_name(LINUX_X86), "ab") as archive:
            archive.write(b"garbage")
        result = self.run_installer("--from", mirror, "--to", self.dest)
        self.assertNothingInstalled(result)
        self.assertIn("checksum", result.out)

    def test_checksum_is_compared_with_the_first_field(self):
        # package-release.sh writes the bare archive name after the sum, which
        # is not a file in the current directory when the installer runs.
        sha = (DIST / (archive_name(LINUX_X86) + ".sha256")).read_text()
        self.assertEqual(len(sha.split()), 2, sha)
        self.assertEqual(sha.split()[1], archive_name(LINUX_X86))
        self.install()

    def test_replaces_only_its_own_file(self):
        self.dest.mkdir()
        (self.dest / "other").write_text("keep\n")
        write_exec(self.installed(), "#!/bin/sh\necho old\n")
        self.install()
        self.assertEqual((self.dest / "other").read_text(), "keep\n")
        self.assertEqual(self.version_of_installed(), f"kiri 9.9.9 ({LINUX_X86})")
        self.assertEqual(sorted(os.listdir(self.dest)), ["kiri", "other"])

    def test_a_binary_that_does_not_run_is_no_install(self):
        import hashlib
        import io
        import tarfile

        mirror = self.mirror()
        name = archive_name(LINUX_X86)
        body = b"#!/bin/sh\necho 'cannot start: bad CPU type' >&2\nexit 1\n"
        info = tarfile.TarInfo(f"kiri-the-reader-{LINUX_X86}/kiri")
        info.size = len(body)
        info.mode = 0o755
        with tarfile.open(mirror / name, "w:gz") as archive:
            archive.addfile(info, io.BytesIO(body))
        digest = hashlib.sha256((mirror / name).read_bytes()).hexdigest()
        (mirror / (name + ".sha256")).write_text(f"{digest}  {name}\n")
        result = self.run_installer("--from", mirror, "--to", self.dest)
        self.assertNotEqual(result.rc, 0, result.out)
        self.assertIn("warning", result.out)
        self.assertIn(f"{self.dest}/kiri does not run", result.out)
        self.assertIn("bad CPU type", result.out)
        self.assertNotIn("Installed", result.out)
        self.assertTmpdirEmpty()

    def test_copies_only_the_binary(self):
        self.install()
        self.assertTrue(self.installed().is_file())
        self.assertEqual(os.listdir(self.dest), ["kiri"])

    def test_temporary_directory_is_gone_after_success(self):
        self.install()
        self.assertTmpdirEmpty()

    def test_temporary_directory_is_gone_after_a_signal(self):
        flag = self.tmp / "flag"
        sleep = shutil.which("sleep")
        stub = f'#!/bin/sh\n: > "{flag}"\nexec "{sleep}" 30\n'
        self.make_bin(("Linux", "x86_64"), None, "sha256sum", [], {"curl": stub})
        environment = self.environment([], [], {})
        process = subprocess.Popen(
            [self.shell_path, str(SCRIPT), "--from", "http://127.0.0.1:9", "--to", str(self.dest)],
            stdin=subprocess.DEVNULL,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            env=environment,
            start_new_session=True,
        )
        self.addCleanup(process.wait)
        deadline = time.time() + 20
        while not flag.exists() and time.time() < deadline:
            time.sleep(0.05)
        self.assertTrue(flag.exists(), "the installer never reached the download")
        os.killpg(process.pid, signal.SIGTERM)
        process.communicate(timeout=20)
        self.assertNotEqual(process.returncode, 0)
        self.assertTmpdirEmpty()
        self.assertFalse(self.installed().exists())

    # --- where it goes ---------------------------------------------------

    def test_to_option(self):
        self.install()
        self.assertTrue(self.installed().is_file())

    def test_install_dir_from_the_environment(self):
        other = self.tmp / "from-env"
        result = self.run_installer("--from", DIST, env={"KIRI_INSTALL_DIR": other})
        self.assertEqual(result.rc, 0, result.out)
        self.assertTrue((other / "kiri").is_file())

    def test_to_wins_over_the_environment(self):
        other = self.tmp / "from-env"
        self.install(env={"KIRI_INSTALL_DIR": other})
        self.assertTrue(self.installed().is_file())
        self.assertFalse(other.exists())

    def test_default_directory(self):
        result = self.run_installer("--from", DIST)
        self.assertEqual(result.rc, 0, result.out)
        self.assertTrue((self.home / ".local" / "bin" / "kiri").is_file())

    def test_relative_directory_with_cdpath_set(self):
        # With CDPATH set, a bare `cd` prints the directory it goes to.
        result = self.run_installer(
            "--from", DIST, "--to", "dest", cwd=self.tmp, env={"CDPATH": self.tmp}
        )
        self.assertEqual(result.rc, 0, result.out)
        self.assertIn(f"to {self.dest}/kiri\n", result.out)
        self.assertNotIn("not found", result.out)
        self.assertEqual(self.version_of_installed(), f"kiri 9.9.9 ({LINUX_X86})")

    def test_unwritable_directory(self):
        if os.geteuid() == 0:
            self.skipTest("root can write anywhere")
        self.dest.mkdir()
        self.dest.chmod(0o555)
        self.addCleanup(self.dest.chmod, 0o755)
        result = self.run_installer("--from", DIST, "--to", self.dest)
        self.assertNotEqual(result.rc, 0, result.out)
        self.assertIn("cannot write", result.out)
        self.assertIn("--to", result.out)
        self.assertNotIn("sudo", result.out)
        self.assertTmpdirEmpty()

    def test_directory_that_cannot_be_made(self):
        blocker = self.tmp / "blocker"
        blocker.write_text("a file\n")
        result = self.run_installer("--from", DIST, "--to", blocker / "bin")
        self.assertNotEqual(result.rc, 0, result.out)
        self.assertIn("cannot write", result.out)
        self.assertTmpdirEmpty()

    # --- the PATH --------------------------------------------------------

    def test_warns_when_the_directory_is_not_on_path(self):
        result = self.install()
        self.assertIn("not on your PATH", result.out)
        self.assertIn(str(self.dest), result.out)

    def test_no_path_warning_when_the_directory_is_on_path(self):
        result = self.install(path_last=[self.dest])
        self.assertNotIn("PATH", result.out)

    def test_no_warning_when_the_path_entry_ends_in_a_slash(self):
        # dash's `command -v` then answers `<dir>//kiri`.
        result = self.install(path_last=[f"{self.dest}/"])
        self.assertNotIn("PATH", result.out)

    def test_names_another_kiri_that_comes_first(self):
        other = self.tmp / "cargo-bin"
        other.mkdir()
        write_exec(other / "kiri", "#!/bin/sh\necho old\n")
        result = self.install(path_first=[other], path_last=[self.dest])
        self.assertIn(str(other / "kiri"), result.out)
        self.assertIn("first on your PATH", result.out)

    def test_another_kiri_that_comes_later_is_fine(self):
        other = self.tmp / "cargo-bin"
        other.mkdir()
        write_exec(other / "kiri", "#!/bin/sh\necho old\n")
        result = self.install(path_first=[self.dest], path_last=[other])
        self.assertNotIn(str(other / "kiri"), result.out)
        self.assertNotIn("PATH", result.out)

    # --- completions -----------------------------------------------------

    FISH = "#!/bin/sh\nexit 0\n"

    def fish_file(self, config=None):
        base = Path(config) if config else self.home / ".config"
        return base / "fish" / "completions" / "kiri.fish"

    def bash_file(self, data=None):
        base = Path(data) if data else self.home / ".local" / "share"
        return base / "bash-completion" / "completions" / "kiri"

    def test_fish_completions_when_fish_is_found(self):
        self.install(stubs={"fish": self.FISH})
        self.assertEqual(self.read(self.fish_file()), "# kiri completions for fish\n")
        self.assertFalse(self.bash_file().exists())

    def test_fish_completions_follow_xdg_config_home(self):
        config = self.tmp / "xdg-config"
        self.install(stubs={"fish": self.FISH}, env={"XDG_CONFIG_HOME": config})
        self.assertTrue(self.fish_file(config).is_file())
        self.assertFalse(self.fish_file().exists())

    def test_bash_completions_when_the_shell_is_bash(self):
        self.install(env={"SHELL": "/bin/bash"})
        self.assertEqual(self.read(self.bash_file()), "# kiri completions for bash\n")
        self.assertFalse(self.fish_file().exists())

    def test_bash_completions_follow_xdg_data_home(self):
        data = self.tmp / "xdg-data"
        self.install(env={"SHELL": "/usr/bin/bash", "XDG_DATA_HOME": data})
        self.assertTrue(self.bash_file(data).is_file())
        self.assertFalse(self.bash_file().exists())

    def test_both_when_fish_is_found_and_the_shell_is_bash(self):
        self.install(stubs={"fish": self.FISH}, env={"SHELL": "/bin/bash"})
        self.assertTrue(self.fish_file().is_file())
        self.assertTrue(self.bash_file().is_file())

    def test_no_completions_for_the_other_shells(self):
        self.install(env={"SHELL": "/bin/zsh"})
        self.assertFalse(self.fish_file().exists())
        self.assertFalse(self.bash_file().exists())
        self.assertEqual(os.listdir(self.home), [])

    def test_no_completions_option(self):
        result = self.install(
            "--no-completions", stubs={"fish": self.FISH}, env={"SHELL": "/bin/bash"}
        )
        self.assertFalse(self.fish_file().exists())
        self.assertFalse(self.bash_file().exists())
        self.assertNotIn("--completions", result.out)

    def test_zsh_message(self):
        result = self.install(env={"SHELL": "/bin/zsh"})
        self.assertIn("kiri --completions zsh", result.out)

    def test_completions_message_without_a_known_shell(self):
        result = self.install()
        self.assertIn("kiri --completions", result.out)

    def test_completion_that_cannot_be_written_is_a_warning(self):
        blocker = self.tmp / "blocker"
        blocker.write_text("a file\n")
        result = self.install(
            stubs={"fish": self.FISH},
            env={"XDG_CONFIG_HOME": blocker, "SHELL": "/bin/bash"},
        )
        self.assertIn("warning", result.out)
        self.assertIn("fish", result.out)
        self.assertTrue(self.installed().is_file())
        # The bash one is still written.
        self.assertTrue(self.bash_file().is_file())

    def test_completions_do_not_touch_start_up_files(self):
        self.install(stubs={"fish": self.FISH}, env={"SHELL": "/bin/bash"})
        for name in (".bashrc", ".bash_profile", ".profile", ".zshrc", ".zshenv"):
            self.assertFalse((self.home / name).exists(), name)

    # --- options ---------------------------------------------------------

    def test_help(self):
        result = self.run_installer("--help")
        self.assertEqual(result.rc, 0, result.out)
        for option in ("--to", "--version", "--from", "--no-completions", "--help"):
            self.assertIn(option, result.out)
        self.assertIn("KIRI_INSTALL_DIR", result.out)
        self.assertIn("forged", result.out)
        self.assertFalse(self.dest.exists())

    def test_unknown_option(self):
        result = self.run_installer("--frobnicate", "--from", DIST, "--to", self.dest)
        self.assertEqual(result.rc, 2, result.out)
        self.assertIn("--frobnicate", result.out)
        self.assertFalse(self.dest.exists())

    def test_option_without_value(self):
        for option in ("--to", "--from", "--version"):
            with self.subTest(option=option):
                result = self.run_installer(option)
                self.assertEqual(result.rc, 2, result.out)

    def test_bad_version(self):
        result = self.run_installer("--version", "latest", "--from", DIST, "--to", self.dest)
        self.assertEqual(result.rc, 2, result.out)

    def test_usage_hint_works_through_a_pipe(self):
        # `sh install.sh` names a file that a piped script does not have.
        result = self.run_installer("--frobnicate")
        self.assertNotIn("sh install.sh", result.out)
        self.assertIn("install.sh --help", result.out)

    def test_empty_from_is_a_usage_error(self):
        for value in ("", "/"):
            with self.subTest(value=value):
                result = self.run_installer("--from", value, "--to", self.dest)
                self.assertEqual(result.rc, 2, result.out)
                self.assertIn("--from", result.out)
                self.assertFalse(self.dest.exists())

    def test_sha256_file_without_a_final_newline(self):
        mirror = self.mirror()
        sha = mirror / (archive_name(LINUX_X86) + ".sha256")
        sha.write_text(sha.read_text().rstrip("\n"))
        result = self.run_installer("--from", mirror, "--to", self.dest)
        self.assertEqual(result.rc, 0, result.out)
        self.assertTrue(self.installed().exists())

    # --- reading from a pipe ---------------------------------------------

    def test_through_a_pipe(self):
        # If the script read standard input it would eat its own text.
        result = self.run_installer("--from", DIST, "--to", self.dest, pipe=True)
        self.assertEqual(result.rc, 0, result.out)
        self.assertTrue(self.installed().is_file())

    def test_a_download_cut_short_runs_nothing(self):
        text = SCRIPT.read_text().rstrip("\n")
        head, last = text.rsplit("\n", 1)
        self.assertEqual(last, 'main "$@"')
        result = self.run_installer("--from", DIST, "--to", self.dest, pipe=True, script=head + "\n")
        self.assertEqual(result.rc, 0, result.out)
        self.assertFalse(self.dest.exists())
        self.assertEqual(result.out, "")

    # --- the network -----------------------------------------------------

    def serve(self, directory):
        handler = functools.partial(QuietHandler, directory=str(directory))
        server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), handler)
        thread = threading.Thread(target=server.serve_forever, daemon=True)
        thread.start()
        self.addCleanup(thread.join)
        self.addCleanup(server.server_close)
        self.addCleanup(server.shutdown)
        return f"http://127.0.0.1:{server.server_address[1]}"

    def closed_port(self):
        with socket.socket() as sock:
            sock.bind(("127.0.0.1", 0))
            return sock.getsockname()[1]

    def need(self, tool):
        if not shutil.which(tool):
            self.skipTest(f"{tool} is not installed")

    def test_download_with_curl(self):
        self.need("curl")
        base = self.serve(DIST)
        result = self.run_installer("--from", base, "--to", self.dest, links=["curl"])
        self.assertEqual(result.rc, 0, result.out)
        self.assertEqual(self.version_of_installed(), f"kiri 9.9.9 ({LINUX_X86})")
        self.assertTmpdirEmpty()

    def test_download_with_wget(self):
        self.need("wget")
        base = self.serve(DIST)
        result = self.run_installer("--from", base + "/", "--to", self.dest, links=["wget"])
        self.assertEqual(result.rc, 0, result.out)
        self.assertEqual(self.version_of_installed(), f"kiri 9.9.9 ({LINUX_X86})")

    def check_404(self, tool):
        self.need(tool)
        empty = self.tmp / "empty"
        empty.mkdir()
        base = self.serve(empty)
        result = self.run_installer("--from", base, "--to", self.dest, links=[tool])
        self.assertNothingInstalled(result)
        self.assertIn("no archive", result.out)
        self.assertNotIn("--version", result.out)  # --from: it would do nothing
        self.assertTmpdirEmpty()

    def check_server_error(self, tool):
        self.need(tool)
        handler = functools.partial(ErrorHandler)
        server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), handler)
        thread = threading.Thread(target=server.serve_forever, daemon=True)
        thread.start()
        self.addCleanup(thread.join)
        self.addCleanup(server.server_close)
        self.addCleanup(server.shutdown)
        base = f"http://127.0.0.1:{server.server_address[1]}"
        result = self.run_installer("--from", base, "--to", self.dest, links=[tool])
        self.assertNothingInstalled(result)
        # A server error is not "the release has no archive for this machine".
        self.assertNotIn("no archive", result.out)
        self.assertIn(base, result.out)

    def test_server_error_with_curl(self):
        self.check_server_error("curl")

    def test_server_error_with_wget(self):
        self.check_server_error("wget")

    def test_404_with_curl(self):
        self.check_404("curl")

    def test_404_with_wget(self):
        self.check_404("wget")

    def check_network_failure(self, tool):
        self.need(tool)
        base = f"http://127.0.0.1:{self.closed_port()}"
        result = self.run_installer("--from", base, "--to", self.dest, links=[tool])
        self.assertNothingInstalled(result)
        self.assertIn(base, result.out)
        self.assertNotIn("no archive", result.out)
        # One line, not wget's whole progress log.
        self.assertEqual(len(result.out.strip().splitlines()), 1, result.out)
        self.assertTmpdirEmpty()

    def test_network_failure_with_curl(self):
        self.check_network_failure("curl")

    def test_network_failure_with_wget(self):
        self.check_network_failure("wget")

    def test_no_curl_and_no_wget(self):
        result = self.run_installer("--from", "http://127.0.0.1:9", "--to", self.dest)
        self.assertNothingInstalled(result)
        self.assertIn("curl", result.out)
        self.assertIn("wget", result.out)

    def test_curl_comes_before_wget(self):
        log = self.tmp / "log"
        curl = f'#!/bin/sh\necho curl >> "{log}"\nprintf 404\n'
        wget = f'#!/bin/sh\necho wget >> "{log}"\nexit 8\n'
        self.run_installer("--from", "http://127.0.0.1:9", stubs={"curl": curl, "wget": wget})
        self.assertEqual(self.read(log).split(), ["curl"])

    def logged_urls(self, *args):
        log = self.tmp / "urls"
        curl = (
            "#!/bin/sh\n"
            'while [ $# -gt 0 ]; do\n'
            '    case "$1" in -o|-w) shift ;; -*) ;; *) url=$1 ;; esac\n'
            "    shift\n"
            "done\n"
            f'echo "$url" >> "{log}"\n'
            "printf 404\n"
        )
        result = self.run_installer(*args, "--to", self.dest, stubs={"curl": curl})
        self.assertNothingInstalled(result)
        self.assertIn("no archive", result.out)
        return self.read(log).split()

    def test_github_address_of_the_latest_release(self):
        urls = self.logged_urls()
        self.assertEqual(
            urls[0], f"{REPO}/releases/latest/download/{archive_name(LINUX_X86)}"
        )

    def test_github_address_of_a_version(self):
        urls = self.logged_urls("--version", "1.2.3")
        self.assertEqual(
            urls[0], f"{REPO}/releases/download/v1.2.3/{archive_name(LINUX_X86)}"
        )

    def test_github_address_of_a_prerelease(self):
        urls = self.logged_urls("--version", "0.5.0-rc.1")
        self.assertEqual(
            urls[0], f"{REPO}/releases/download/v0.5.0-rc.1/{archive_name(LINUX_X86)}"
        )


class QuietHandler(http.server.SimpleHTTPRequestHandler):
    def log_message(self, *args):
        pass


class ErrorHandler(http.server.BaseHTTPRequestHandler):
    """A server that answers every request with HTTP 500."""

    def do_GET(self):
        self.send_error(500)

    def log_message(self, *args):
        pass


class UnderDash(Cases, unittest.TestCase):
    shell = "dash"


class UnderSh(Cases, unittest.TestCase):
    shell = "sh"


class TheScript(unittest.TestCase):
    """What can be said of the script's text."""

    def setUp(self):
        self.text = SCRIPT.read_text()

    def test_is_posix_sh_and_executable(self):
        self.assertEqual(self.text.splitlines()[0], "#!/bin/sh")
        self.assertTrue(SCRIPT.stat().st_mode & stat.S_IXUSR)

    def test_everything_is_in_functions(self):
        # A line that starts in column 0 is a comment, a function head, its
        # closing brace or the last line; the text of a here-document is
        # not code.
        in_here_document = False
        for number, line in enumerate(self.text.splitlines(), 1):
            if in_here_document:
                in_here_document = line != "EOF"
                continue
            if "<<'EOF'" in line:
                in_here_document = True
            if not line or line[0] in "# }":
                continue
            self.assertTrue(
                re.match(r"^[a-z_]+\(\) \{$", line) or line == 'main "$@"',
                f"line {number} is outside a function: {line}",
            )
        self.assertEqual(self.text.rstrip("\n").splitlines()[-1], 'main "$@"')

    def test_no_bashisms_and_no_sudo(self):
        code = "\n".join(
            line for line in self.text.splitlines() if not line.lstrip().startswith("#")
        )
        self.assertIsNone(re.search(r"(^|[;&|({])\s*local\s", code, re.M))
        self.assertNotIn("[[", code)
        self.assertIsNone(re.search(r"\bsudo\b", code))
        self.assertNotIn("/dev/stdin", code)

    def test_targets_equal_the_release_matrix(self):
        triple = re.compile(r"\b[a-z0-9_]+-(?:unknown|apple|pc)-[a-z0-9-]*[a-z0-9]\b")
        in_script = set(triple.findall(self.text))
        in_matrix = set(
            re.findall(r"^\s*-\s*target:\s*(\S+)\s*$", RELEASE_YML.read_text(), re.M)
        )
        self.assertTrue(in_matrix, "no matrix found in release.yml")
        self.assertEqual(in_script, in_matrix)
        self.assertEqual(set(TARGETS), in_matrix)

    @unittest.skipUnless(shutil.which("shellcheck"), "shellcheck is not installed")
    def test_shellcheck(self):
        result = subprocess.run(
            ["shellcheck", "-s", "sh", str(SCRIPT)], capture_output=True, text=True
        )
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)


class TheReleaseWorkflow(unittest.TestCase):
    """The steps of release.yml that use the installer. The workflow runs on
    GitHub, so these only read its text; actionlint checks its syntax."""

    def setUp(self):
        self.text = RELEASE_YML.read_text()

    def build_step(self):
        packed = self.text.index("scripts/package-release.sh ${{ matrix.target }}")
        upload = self.text.index("- uses: actions/upload-artifact", packed)
        return self.text[packed:upload]

    def test_each_runner_installs_its_archive_after_packing(self):
        step = self.build_step()
        self.assertIn('sh scripts/install.sh --from target/dist --to "$RUNNER_TEMP/bin"', step)

    def test_publish_adds_install_sh_to_the_release(self):
        publish = self.text[self.text.index("\n  publish:") :]
        self.assertIn("cp scripts/install.sh dist/install.sh", publish)
        self.assertLess(
            publish.index("cp scripts/install.sh dist/install.sh"),
            publish.index("gh release create"),
        )

    def test_the_install_step_sets_bash_so_its_completions_are_written(self):
        step = self.build_step()
        self.assertIn("SHELL: /bin/bash", step)
        self.assertIn("XDG_DATA_HOME:", step)
        self.assertIn("bash-completion/completions/kiri", step)


if __name__ == "__main__":
    unittest.main()
