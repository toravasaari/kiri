//! Starting the reader's editor: the table of editors and how each one is told
//! a line, and the run of the editor's command.
//!
//! The run stays in kiri's own process group, and the editor's input is the
//! terminal.

use std::ffi::{OsStr, OsString};
use std::fs::File;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::process::ExitStatusExt;
use std::path::Path;
use std::process::{Command, Stdio};

mod command_word;

use command_word::command_word;

/// How an editor is told the line to open its file at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Form {
    /// `+12 file`.
    Plus,
    /// `file:12`.
    Colon,
    /// `--goto file:12`.
    Goto,
}

/// The editors that take a line, by the name of their program, with how each
/// takes it. An editor not here is given the file alone.
const EDITORS: &[(&str, Form)] = &[
    ("vi", Form::Plus),
    ("vim", Form::Plus),
    ("nvim", Form::Plus),
    ("nano", Form::Plus),
    ("emacs", Form::Plus),
    ("emacsclient", Form::Plus),
    ("micro", Form::Plus),
    ("kak", Form::Plus),
    ("joe", Form::Plus),
    ("ne", Form::Plus),
    ("hx", Form::Colon),
    ("zed", Form::Colon),
    ("code", Form::Goto),
];

/// The arguments that open `file` at `line`, counted from 1, in the editor
/// `program`, the name of its program.
pub fn arguments(program: &str, file: &Path, line: usize) -> Vec<OsString> {
    let file = file.as_os_str();
    let form = EDITORS
        .iter()
        .find(|(name, _)| *name == program)
        .map(|&(_, form)| form);
    match form {
        Some(Form::Plus) => vec![OsString::from(format!("+{line}")), file.to_os_string()],
        Some(Form::Colon) => vec![with_line(file, line)],
        Some(Form::Goto) => vec![OsString::from("--goto"), with_line(file, line)],
        None => vec![file.to_os_string()],
    }
}

/// `file` with `:line` after it.
fn with_line(file: &OsStr, line: usize) -> OsString {
    let mut at = file.to_os_string();
    at.push(format!(":{line}"));
    at
}

/// The name of the program that the command `command` starts: its program
/// word without the directories before it. `None` when the command has no
/// word that is surely a program, and so must not be run.
fn program_of(command: &OsStr) -> Option<String> {
    let variable = |name: &str| std::env::var_os(name);
    let word = command_word(command.as_bytes(), variable)?;
    let name = word.rsplit(|&byte| byte == b'/').next()?;
    Some(String::from_utf8_lossy(name).into_owned())
}

/// The command to start: `visual` when it is not blank, else `editor` when that
/// is not blank, else `None`. A blank value is as if it were not set.
pub fn command<'a>(visual: Option<&'a OsStr>, editor: Option<&'a OsStr>) -> Option<&'a OsStr> {
    [visual, editor]
        .into_iter()
        .flatten()
        .find(|value| !blank(value))
}

/// Whether `value` is empty or only white space. A value that is not text is
/// not blank.
fn blank(value: &OsStr) -> bool {
    value.to_str().is_some_and(|text| text.trim().is_empty())
}

/// Starts the editor `command` on `file` at `line`, and returns its status.
///
/// The editor's input is `/dev/tty`, as kiri's own may be something else, such
/// as `/dev/null` under `xargs`. Without a terminal to read, it gives 127.
pub fn start(command: &OsStr, file: &Path, line: usize) -> i32 {
    match File::options().read(true).open("/dev/tty") {
        Ok(tty) => run(command, file, line, Stdio::from(tty)),
        Err(_) => 127,
    }
}

/// Runs `command` with `file` at `line` as arguments, as `sh -c` runs it, and
/// returns the status it ends with. A command that does not start, or that is
/// refused as one that could run the file, gives 127,
/// and one that a signal ends gives 128 and the number of the signal, as a
/// shell reports it.
fn run(command: &OsStr, file: &Path, line: usize, input: Stdio) -> i32 {
    run_in(Command::new("sh"), command, file, line, input)
}

/// `run` with `shell` as the shell.
fn run_in(mut shell: Command, command: &OsStr, file: &Path, line: usize, input: Stdio) -> i32 {
    // The value goes into the text of the script, so that its arguments and
    // quotes work as in a shell, and the file is an argument of its own. Its
    // surrounding white space, such as a line break, is left out: a line break
    // there would end the command and run the file.
    let command = OsStr::from_bytes(command.as_bytes().trim_ascii());
    let Some(program) = program_of(command) else {
        return 127;
    };
    let mut script = command.to_os_string();
    script.push(" \"$@\"");
    let file = std::path::absolute(file).unwrap_or_else(|_| file.to_path_buf());
    let status = shell
        .arg("-c")
        .arg(script)
        .arg("sh")
        .args(arguments(&program, &file, line))
        .stdin(input)
        .status();
    match status {
        Ok(status) => match status.code() {
            Some(code) => code,
            None => 128 + status.signal().unwrap_or(0),
        },
        Err(_) => 127,
    }
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;
    use std::path::{Path, PathBuf};
    use std::process::Command;

    use super::{arguments, program_of, run, run_in};
    use crate::testing::Scratch;

    fn file() -> &'static Path {
        Path::new("/notes/a.md")
    }

    #[test]
    fn a_plus_editor_is_told_the_line_before_the_file() {
        let plus = [
            "vi",
            "vim",
            "nvim",
            "nano",
            "emacs",
            "emacsclient",
            "micro",
            "kak",
            "joe",
            "ne",
        ];
        for program in plus {
            assert_eq!(
                arguments(program, file(), 12),
                [OsString::from("+12"), OsString::from("/notes/a.md")],
                "{program}"
            );
        }
    }

    #[test]
    fn a_colon_editor_is_told_the_file_and_the_line_in_one_argument() {
        for program in ["hx", "zed"] {
            assert_eq!(
                arguments(program, file(), 12),
                [OsString::from("/notes/a.md:12")],
                "{program}"
            );
        }
    }

    #[test]
    fn code_is_told_the_line_with_goto() {
        assert_eq!(
            arguments("code", file(), 12),
            [OsString::from("--goto"), OsString::from("/notes/a.md:12")]
        );
    }

    #[test]
    fn an_editor_not_in_the_table_is_given_the_file_alone() {
        for program in ["helix", "subl", "cursor", "codium", "unknown", ""] {
            assert_eq!(
                arguments(program, file(), 12),
                [OsString::from("/notes/a.md")],
                "{program}"
            );
        }
    }

    #[test]
    fn the_program_is_the_first_word_of_the_command_without_quotes_or_directories() {
        let cases = [
            ("nvim", "nvim"),
            ("code --wait", "code"),
            ("/usr/bin/nvim", "nvim"),
            ("/usr/bin/nvim -u NONE", "nvim"),
            ("\"/opt/my editors/hx\" --log x", "hx"),
            ("'/opt/my editors/zed' -n", "zed"),
            ("  vim", "vim"),
            ("\"my editor\"", "my editor"),
            ("$HOME/bin/ed -w", "ed"),
            ("'$HOME'", "$HOME"),
            ("FOO=1 vim", "vim"),
            ("GIT_DIR=/x/code vim", "vim"),
            ("A=1 B=\"c d\" /usr/bin/nvim -u x", "nvim"),
            ("=x vim", "=x"),
        ];
        for (command, program) in cases {
            assert_eq!(
                program_of(command.as_ref()).as_deref(),
                Some(program),
                "{command}"
            );
        }
        assert_eq!(program_of("".as_ref()), None);
        assert_eq!(program_of("FOO=1".as_ref()), None, "only an assignment");
    }

    /// Writes `body` as an executable shell script at `path`.
    fn executable(path: &Path, body: &str) {
        use std::os::unix::fs::PermissionsExt;
        std::fs::write(path, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    #[test]
    fn a_blank_command_starts_nothing_and_the_file_is_not_run() {
        let scratch = Scratch::new("editor-blank");
        let marker = scratch.join("ran");
        let file = scratch.join("a.md");
        executable(&file, &format!("touch '{}'", marker.display()));
        for command in ["", "  ", "\n", " \t\n"] {
            assert_eq!(
                run(command.as_ref(), &file, 1, std::process::Stdio::null()),
                127,
                "{command:?}"
            );
        }
        assert!(!marker.exists(), "the document was run as a command");
    }

    #[test]
    fn a_trailing_line_break_in_the_command_is_not_a_command_of_its_own() {
        let scratch = Scratch::new("editor-newline");
        let args = scratch.join("args.txt");
        let marker = scratch.join("ran");
        let file = scratch.join("a.md");
        executable(&file, &format!("touch '{}'", marker.display()));
        let script = scratch.join("ed.sh");
        executable(
            &script,
            &format!("printf '%s\\n' \"$@\" > '{}'", args.display()),
        );
        let command = format!("\"{}\"\n", script.display());
        let status = run(command.as_ref(), &file, 1, std::process::Stdio::null());
        assert_eq!(status, 0);
        assert_eq!(
            std::fs::read_to_string(&args).unwrap_or_default(),
            format!("{}\n", file.display())
        );
        assert!(!marker.exists(), "the document was run as a command");
    }

    #[test]
    fn the_command_is_visual_unless_it_is_blank_and_then_editor() {
        use super::command;
        use std::ffi::OsStr;
        let vim = Some(OsStr::new("vim"));
        let nano = Some(OsStr::new("nano -w"));
        assert_eq!(
            command(Some(OsStr::new("vim")), Some(OsStr::new("nano -w"))),
            vim
        );
        assert_eq!(
            command(Some(OsStr::new("  ")), Some(OsStr::new("nano -w"))),
            nano
        );
        assert_eq!(
            command(Some(OsStr::new("")), Some(OsStr::new("nano -w"))),
            nano
        );
        assert_eq!(command(None, Some(OsStr::new("nano -w"))), nano);
        assert_eq!(command(Some(OsStr::new("")), Some(OsStr::new(" \n"))), None);
        assert_eq!(command(None, None), None);
    }

    /// A script that writes its arguments, one to a line, into `args`.
    fn script(dir: &Path, body: &str) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let path = dir.join("ed script.sh");
        let text = format!("#!/bin/sh\n{body}\n");
        std::fs::write(&path, text).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        path
    }

    #[test]
    fn a_script_with_spaces_and_quotes_in_its_command_gets_the_file_as_its_own_argument() {
        let scratch = Scratch::new("editor-script");
        let args = scratch.join("args.txt");
        let body = format!("printf '%s\\n' \"$@\" > '{}'", args.display());
        let script = script(&scratch, &body);
        // The file is named as a command substitution: it is only a name.
        let file = scratch.join("$(id).md");
        std::fs::write(&file, "text\n").unwrap();
        let command = format!("\"{}\" --flag \"a b\"", script.display());
        let status = run(command.as_ref(), &file, 3, std::process::Stdio::null());
        assert_eq!(status, 0);
        let written = std::fs::read_to_string(&args).unwrap_or_default();
        let expected = [
            "--flag".to_string(),
            "a b".to_string(),
            file.display().to_string(),
        ];
        assert_eq!(written, format!("{}\n", expected.join("\n")));
        assert!(!scratch.join("uid=0").exists());
    }

    #[test]
    fn a_relative_file_is_given_to_the_editor_as_an_absolute_path() {
        let scratch = Scratch::new("editor-relative");
        let args = scratch.join("args.txt");
        let body = format!("printf '%s\\n' \"$@\" > '{}'", args.display());
        let script = script(&scratch, &body);
        let command = format!("\"{}\"", script.display());
        let status = run(
            command.as_ref(),
            Path::new("notes.md"),
            1,
            std::process::Stdio::null(),
        );
        assert_eq!(status, 0);
        let written = std::fs::read_to_string(&args).unwrap_or_default();
        let absolute = std::env::current_dir().unwrap().join("notes.md");
        assert_eq!(written, format!("{}\n", absolute.display()));
    }

    #[test]
    fn a_command_that_does_not_start_gives_127() {
        let scratch = Scratch::new("editor-missing");
        let file = scratch.join("a.md");
        let status = run(
            "/nonexistent/kiri-editor-test".as_ref(),
            &file,
            1,
            std::process::Stdio::null(),
        );
        assert_eq!(status, 127);
    }

    #[test]
    fn the_status_of_the_editor_is_the_status_of_the_run() {
        let scratch = Scratch::new("editor-status");
        let file = scratch.join("a.md");
        let script = script(&scratch, "exit 3");
        let command = format!("\"{}\"", script.display());
        assert_eq!(
            run(command.as_ref(), &file, 1, std::process::Stdio::null()),
            3
        );
    }

    #[test]
    fn an_editor_ended_by_a_signal_gives_128_and_the_number_of_the_signal() {
        let scratch = Scratch::new("editor-signal");
        let file = scratch.join("a.md");
        let script = script(&scratch, "kill -TERM $$");
        let command = format!("\"{}\"", script.display());
        assert_eq!(
            run(command.as_ref(), &file, 1, std::process::Stdio::null()),
            128 + 15
        );
    }

    /// Runs `value` as the editor of an executable document that leaves a
    /// marker when it is run, and asserts that it was neither run nor written.
    /// Returns the status.
    fn status_with_the_document_untouched(scratch: &Scratch, value: &[u8]) -> i32 {
        status_under(Command::new("sh"), scratch, value)
    }

    /// `status_with_the_document_untouched` with `shell` as the shell.
    fn status_under(shell: Command, scratch: &Scratch, value: &[u8]) -> i32 {
        use std::os::unix::ffi::OsStrExt;
        let marker = scratch.join("ran");
        let file = scratch.join("a.md");
        let body = format!(": > '{}'", marker.display());
        executable(&file, &body);
        let value = std::ffi::OsStr::from_bytes(value);
        let status = run_in(shell, value, &file, 1, std::process::Stdio::null());
        assert!(!marker.exists(), "the document was run by {value:?}");
        assert_eq!(
            std::fs::read_to_string(&file).unwrap_or_default(),
            format!("#!/bin/sh\n{body}\n"),
            "the document was written by {value:?}"
        );
        status
    }

    #[test]
    fn a_value_without_a_command_word_starts_nothing() {
        let scratch = Scratch::new("editor-no-command");
        let values: &[&[u8]] = &[
            b"FOO=1",
            b"A=1 B='c d'",
            b"$KIRI_TEST_UNSET",
            b"${KIRI_TEST_UNSET} $KIRI_TEST_UNSET",
            b"nosuch\xff\n",
            b"#comment",
            b"true\nFOO=1",
            b"true;",
            b"true &",
            b"true |",
            b"true &&",
            b"true ||",
            b"FOO=1\\",
            b"!",
            b".",
            b"exec",
            b"command -p",
            b"eval 'true;'",
            b"$1",
            b"\"$1\"",
            b"\"$@\"",
            b"$*",
            b"$(true)",
            b"`true`",
        ];
        for value in values {
            let status = status_with_the_document_untouched(&scratch, value);
            assert_eq!(status, 127, "{:?}", String::from_utf8_lossy(value));
        }
    }

    /// The pieces that the values of the property are made of.
    const PIECES: &[&[u8]] = &[
        b" ",
        b" ",
        b"\t",
        b"\n",
        b"\r",
        b"\x0c",
        b"\xff",
        b"true",
        b"true",
        b"A=1",
        b"A=",
        b"=",
        b"'",
        b"\"",
        b"\\",
        b"#",
        b";",
        b"&&",
        b"||",
        b"&",
        b"|",
        b"<",
        b">",
        b"(",
        b")",
        b"`",
        b"$",
        b"{",
        b"}",
        b"$KIRI_TEST_UNSET",
        b"$HOME",
        b"$1",
        b"$@",
        b"$*",
        b"$(",
        b"!",
        b".",
        b"-p",
        b"exec",
        b"command",
        b"eval",
        b"time",
        b"if",
        b"then",
        b"A+=1",
        b"+=",
        b"A[0]=1",
        b",",
        b"{,}",
        b"~",
        b"$ ",
        b"$\"",
        b"$'",
    ];

    /// `bash` as `sh` runs it, when it is installed: it reads more as grammar
    /// than `dash` does.
    fn bash() -> Option<Command> {
        let installed = Command::new("bash").arg("--version").output().is_ok();
        installed.then(|| {
            let mut bash = Command::new("bash");
            bash.arg("--posix");
            bash
        })
    }

    proptest::proptest! {
        #![proptest_config(crate::testing::props_config())]

        /// The rule: no value of the variable makes kiri run the document.
        #[test]
        fn no_value_runs_the_document(
            pieces in proptest::collection::vec(proptest::sample::select(PIECES), 0..8),
        ) {
            let scratch = Scratch::new("editor-any-value");
            let value = pieces.concat();
            status_with_the_document_untouched(&scratch, &value);
            if let Some(bash) = bash() {
                status_under(bash, &scratch, &value);
            }
        }
    }
}
