//! Starting the reader's editor: the table of editors and how each one is told
//! a line, and the run of the editor's command.
//!
//! The run stays in kiri's own process group, and the editor's input is the
//! terminal.

use std::ffi::{OsStr, OsString};
use std::fs::File;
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

/// The name of the program that the command `command` starts: its first word,
/// without quotes and without the directories before it. `None` when the
/// command is not text.
pub fn program_of(command: &OsStr) -> Option<String> {
    let words = words(command.to_str()?)?;
    let word = words.into_iter().find(|word| !assignment(word))?;
    let name = word.rsplit('/').next()?;
    (!name.is_empty()).then(|| name.to_string())
}

/// The words of `text` as the shell splits them: at white space outside
/// quotes, with the quotes and a backslash taken out. `None` when it ends in a
/// backslash.
fn words(text: &str) -> Option<Vec<String>> {
    let mut words = Vec::new();
    let mut word: Option<String> = None;
    let mut quote = None;
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        match (quote, c) {
            (None, c) if c.is_whitespace() => words.extend(word.take()),
            (None, '"' | '\'') => {
                quote = Some(c);
                word.get_or_insert_default();
            }
            (Some(end), c) if c == end => quote = None,
            // A backslash escapes the next character, but not in single quotes.
            (None | Some('"'), '\\') => word.get_or_insert_default().push(chars.next()?),
            (_, c) => word.get_or_insert_default().push(c),
        }
    }
    words.extend(word);
    Some(words)
}

/// Whether `word` sets a variable for the command, as `NAME=value` does: a
/// name of letters, digits and underscores, not starting with a digit, before
/// the first `=`.
fn assignment(word: &str) -> bool {
    let Some((name, _)) = word.split_once('=') else {
        return false;
    };
    let mut chars = name.chars();
    chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// The command to start: `visual` when it is not blank, else `editor` when that
/// is not blank, else `None`. A blank value is as if it were not set. Only
/// tests call it until `E` does.
#[cfg(test)]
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
/// returns the status it ends with. A command that does not start gives 127,
/// and one that a signal ends gives 128 and the number of the signal, as a
/// shell reports it.
fn run(command: &OsStr, file: &Path, line: usize, input: Stdio) -> i32 {
    if blank(command) {
        return 127;
    }
    // The value goes into the text of the script, so that its arguments and
    // quotes work as in a shell, and the file is an argument of its own. Its
    // surrounding white space, such as a line break, is left out: a line break
    // there would end the command and run the file.
    let command = command
        .to_str()
        .map_or(command, |text| text.trim().as_ref());
    let mut script = command.to_os_string();
    script.push(" \"$@\"");
    let file = std::path::absolute(file).unwrap_or_else(|_| file.to_path_buf());
    let program = program_of(command).unwrap_or_default();
    let status = Command::new("sh")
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
            ("  vim", "vim"),
            ("\"my editor\"", "my editor"),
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
}
