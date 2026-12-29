//! Starting the reader's editor: the table of editors and how each one is told
//! a line, and the run of the editor's command.
//!
//! The run stays in kiri's own process group, and the editor's input is the
//! terminal.

use crate::term::controlling_terminal;
use std::ffi::{OsStr, OsString};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::process::ExitStatusExt;
use std::path::Path;
use std::process::{Command, Stdio};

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

/// The name of the program in `command`, for the table of editors: its first
/// word that sets no variable, without quotes and directories. A command
/// written some other way gives a name that is not in the table.
fn program_of(command: &[u8]) -> String {
    let mut word = Vec::new();
    let mut quote = None;
    for &byte in command.iter().chain(b" ") {
        match quote {
            Some(open) if byte == open => quote = None,
            Some(_) => word.push(byte),
            None if byte == b'\'' || byte == b'"' => quote = Some(byte),
            None if b" \t\n;&|<>()".contains(&byte) => {
                if !word.is_empty() && !sets_variable(&word) {
                    break;
                }
                word.clear();
            }
            None => word.push(byte),
        }
    }
    let name = word.rsplit(|&byte| byte == b'/').next().unwrap_or_default();
    String::from_utf8_lossy(name).into_owned()
}

/// Whether `word` is `NAME=value`.
fn sets_variable(word: &[u8]) -> bool {
    let name = |byte: &u8| byte.is_ascii_alphanumeric() || *byte == b'_';
    word.iter()
        .position(|&byte| byte == b'=')
        .is_some_and(|at| at > 0 && word[..at].iter().all(name))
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
    match controlling_terminal() {
        Some(tty) => run(command, file, line, Stdio::from(tty)),
        None => 127,
    }
}

/// Runs `command` with `file` at `line` as arguments, as git runs an editor:
/// by `sh -c`, whatever it holds. Returns the status the shell ends with. A
/// blank command, or a shell that does not start, gives 127, and a shell that
/// a signal ends gives 128 and the number of the signal, as a shell reports it.
fn run(command: &OsStr, file: &Path, line: usize, input: Stdio) -> i32 {
    // The value goes into the text of the script, and the file is an argument
    // of its own. White space at the end is left out: a line break there would
    // end the command and run the file.
    let command = command.as_bytes().trim_ascii_end();
    if command.is_empty() {
        return 127;
    }
    let mut script = OsStr::from_bytes(command).to_os_string();
    script.push(" \"$@\"");
    let file = std::path::absolute(file).unwrap_or_else(|_| file.to_path_buf());
    let status = Command::new("sh")
        .arg("-c")
        .arg(script)
        .arg("sh")
        .args(arguments(&program_of(command), &file, line))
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

    use super::{arguments, program_of, run};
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
            ("\"$HOME\"/bin/nvim", "nvim"),
            ("  vim", "vim"),
            ("vim 2>/dev/null", "vim"),
            ("vim>log", "vim"),
            ("FOO=1 vim", "vim"),
            ("GIT_DIR=/x/code vim", "vim"),
            ("A=1 B=\"c d\" /usr/bin/nvim -u x", "nvim"),
            ("A=1; vim", "vim"),
            ("=x vim", "=x"),
            ("FOO=1", ""),
            ("", ""),
        ];
        for (command, program) in cases {
            assert_eq!(program_of(command.as_bytes()), program, "{command}");
        }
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

    /// A script in `dir`, with a space in its name, that runs `body`.
    fn script(dir: &Path, body: &str) -> PathBuf {
        let path = dir.join("ed script.sh");
        executable(&path, body);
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
    fn the_value_runs_as_a_shell_runs_it() {
        let scratch = Scratch::new("editor-shell");
        let file = scratch.join("a.md");
        std::fs::write(&file, "text\n").unwrap();
        for command in [
            "true 2>/dev/null",
            "true $(true)",
            "true; true",
            "true && true",
            "A=1; true",
            "${KIRI_TEST_UNSET:-true}",
            "# only a comment",
        ] {
            let status = run(command.as_ref(), &file, 1, std::process::Stdio::null());
            assert_eq!(status, 0, "{command}");
        }
        // A script that records its arguments shows that the file is given to
        // the program the shell runs last, not only that the shell ends.
        let args = scratch.join("args.txt");
        let body = format!("printf '%s\\n' \"$@\" > '{}'", args.display());
        let script = script(&scratch, &body);
        let quoted = format!("\"{}\"", script.display());
        for command in [format!("true && {quoted}"), format!("A=1; {quoted}")] {
            let _ = std::fs::remove_file(&args);
            let status = run(command.as_ref(), &file, 1, std::process::Stdio::null());
            assert_eq!(status, 0, "{command}");
            let written = std::fs::read_to_string(&args).unwrap_or_default();
            assert_eq!(written, format!("{}\n", file.display()), "{command}");
        }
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
}
