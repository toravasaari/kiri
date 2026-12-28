//! Which program the editor's command starts, read as `sh` reads it, without
//! running anything.
//!
//! The command goes into the text of a script with the file after it, so a
//! command without a program word of its own would run the file. Only one
//! simple command is taken: words, quotes, backslashes, `$NAME` and
//! `${NAME}`. Anything else is refused, as it cannot be judged.

use std::ffi::OsString;

/// Words that `sh` reads as its own grammar, or that run a text or a file as
/// commands.
const REFUSED: &[&[u8]] = &[
    b"!",
    b"{",
    b"}",
    b"case",
    b"coproc",
    b"do",
    b"done",
    b"elif",
    b"else",
    b"esac",
    b"fi",
    b"for",
    b"function",
    b"if",
    b"in",
    b"select",
    b"then",
    b"time",
    b"until",
    b"while",
    b".",
    b"eval",
    b"source",
    // The home directory, which may be empty and leave no word.
    b"~",
];

/// Words that run the words after them as a command.
const PREFIXES: &[&[u8]] = &[b"builtin", b"command", b"exec"];

/// One word of a command as `sh` sees it: its variables expanded, its quotes
/// and backslashes taken out.
#[derive(Default)]
struct Word {
    text: Vec<u8>,
    /// Sets a variable, as `NAME=value` does, and `NAME+=value` in `bash`.
    assignment: bool,
    /// Has a pattern character or a `{` outside quotes, so it may become
    /// other words.
    pattern: bool,
}

/// The word that names the program `command` starts; `variable` gives the
/// value of a variable. `None` when `command` cannot be shown to have such a
/// word, and must not be run.
pub(super) fn command_word(
    command: &[u8],
    variable: impl Fn(&str) -> Option<OsString>,
) -> Option<Vec<u8>> {
    let words = words(command, variable)?;
    let mut words = words.into_iter().skip_while(|word| word.assignment);
    let mut word = words.next()?;
    while PREFIXES.contains(&word.text.as_slice()) {
        word = words.next()?;
        if word.text.starts_with(b"-") {
            return None;
        }
    }
    (!word.pattern && !REFUSED.contains(&word.text.as_slice())).then_some(word.text)
}

/// The words of `command`, or `None` when it is not one simple command of the
/// kind that is taken. A variable that gives only blanks, outside quotes,
/// leaves no word, as in `sh`.
fn words(command: &[u8], variable: impl Fn(&str) -> Option<OsString>) -> Option<Vec<Word>> {
    let mut words = Vec::new();
    let mut word: Option<Word> = None;
    let mut bytes = command.iter().copied().peekable();
    let mut double = false;
    // Where the word being written starts in `command`: nothing, a name so
    // far, or something that cannot be the start of an assignment.
    let mut name: Option<bool> = None;
    while let Some(byte) = bytes.next() {
        if !double && matches!(byte, b' ' | b'\t') {
            words.extend(word.take());
            name = None;
            continue;
        }
        let comment = byte == b'#' && name.is_none();
        if !double && (b"\n;&|<>()".contains(&byte) || comment) {
            return None;
        }
        let in_name =
            byte.is_ascii_alphabetic() || byte == b'_' || (byte.is_ascii_digit() && name.is_some());
        let sets = byte == b'=' || (byte == b'+' && bytes.peek() == Some(&b'='));
        if sets && name == Some(true) {
            word.get_or_insert_default().assignment = true;
        }
        name = Some(in_name && name != Some(false));
        match byte {
            b'"' => {
                double = !double;
                word.get_or_insert_default();
            }
            b'\'' if !double => {
                let word = word.get_or_insert_default();
                loop {
                    match bytes.next()? {
                        b'\'' => break,
                        quoted => word.text.push(quoted),
                    }
                }
            }
            b'\\' => {
                let next = bytes.next()?;
                if next == b'\n' {
                    // Outside quotes it joins lines, which is not judged.
                    if !double {
                        return None;
                    }
                    continue;
                }
                let word = word.get_or_insert_default();
                if double && !b"$`\"\\".contains(&next) {
                    word.text.push(b'\\');
                }
                word.text.push(next);
            }
            b'`' => return None,
            // A `$` with nothing to name after it is text.
            b'$' if !(matches!(bytes.peek(), None | Some(b' ' | b'\t'))
                || double && bytes.peek() == Some(&b'"')) =>
            {
                let braced = bytes.next_if_eq(&b'{').is_some();
                let mut variable_name = String::new();
                while let Some(next) =
                    bytes.next_if(|next| next.is_ascii_alphanumeric() || *next == b'_')
                {
                    variable_name.push(char::from(next));
                }
                // `$1`, `$@` and the other parameters that are not names can
                // hold the file.
                if variable_name.is_empty()
                    || variable_name.starts_with(|c: char| c.is_ascii_digit())
                    || (braced && bytes.next() != Some(b'}'))
                {
                    return None;
                }
                // `sh` sets its own `IFS`, whatever the environment holds.
                let value = variable(&variable_name)
                    .filter(|_| variable_name != "IFS")
                    .unwrap_or_default();
                let split = !double && !word.as_ref().is_some_and(|word| word.assignment);
                for &byte in value.as_encoded_bytes() {
                    if split && b" \t\n".contains(&byte) {
                        words.extend(word.take());
                    } else {
                        let word = word.get_or_insert_default();
                        word.text.push(byte);
                        word.pattern |= split && b"*?[".contains(&byte);
                    }
                }
            }
            _ => {
                let word = word.get_or_insert_default();
                word.text.push(byte);
                word.pattern |= !double && b"*?[{".contains(&byte);
            }
        }
    }
    words.extend(word);
    (!double).then_some(words)
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;

    use super::command_word;

    fn word(command: &str) -> Option<String> {
        let variable = |name: &str| match name {
            "SET" => Some(OsString::from("/opt/ed")),
            "BLANK" => Some(OsString::from(" \t")),
            "EXEC" => Some(OsString::from("exec")),
            "TWO" => Some(OsString::from("code --wait")),
            _ => None,
        };
        command_word(command.as_bytes(), variable)
            .map(|word| String::from_utf8_lossy(&word).into_owned())
    }

    #[test]
    fn the_variables_are_expanded_before_the_program_is_named() {
        assert_eq!(word("$SET"), Some("/opt/ed".to_owned()));
        assert_eq!(word("${SET} -w"), Some("/opt/ed".to_owned()));
        assert_eq!(word("$UNSET/bin/ed"), Some("/bin/ed".to_owned()));
        assert_eq!(word("$UNSET vim"), Some("vim".to_owned()));
        assert_eq!(word("\"$UNSET\""), Some(String::new()));
        assert_eq!(word("$TWO"), Some("code".to_owned()));
        assert_eq!(word("\"$TWO\""), Some("code --wait".to_owned()));
        assert_eq!(word("A=$TWO vim"), Some("vim".to_owned()));
        for command in ["$UNSET", "$BLANK", "$IFS", "A=$SET", "$EXEC", "exec$UNSET"] {
            assert_eq!(word(command), None, "{command}");
        }
    }

    #[test]
    fn a_prefix_is_not_the_program() {
        assert_eq!(word("exec vim -w"), Some("vim".to_owned()));
        assert_eq!(word("command vim"), Some("vim".to_owned()));
        assert_eq!(word("command -p vim"), None);
    }

    #[test]
    fn marks_inside_quotes_are_text() {
        assert_eq!(word("vim -c 'set ft=markdown | x'"), Some("vim".to_owned()));
        assert_eq!(
            word("emacsclient -a \"\" -nw"),
            Some("emacsclient".to_owned())
        );
        assert_eq!(word("\"a;b#\" c#d"), Some("a;b#".to_owned()));
        assert_eq!(word("\"a\\$1\""), Some("a$1".to_owned()));
        assert_eq!(word("vim \"x"), None);
    }

    #[test]
    fn a_name_with_plus_equals_is_an_assignment() {
        for command in ["A+=1", "A=1 B+=2", "A+=$TWO"] {
            assert_eq!(word(command), None, "{command}");
        }
        assert_eq!(word("A+=1 vim"), Some("vim".to_owned()));
        assert_eq!(word("A+ =1"), Some("A+".to_owned()));
        assert_eq!(word("\"A\"+=1"), Some("A+=1".to_owned()));
    }

    #[test]
    fn a_brace_outside_quotes_is_not_a_program_word() {
        for command in [
            "{,}",
            "{,,}",
            "exec {,}",
            "{exec,}",
            "$UNSET{,}",
            "{$UNSET,}",
        ] {
            assert_eq!(word(command), None, "{command}");
        }
        assert_eq!(word("\"{,}\""), Some("{,}".to_owned()));
        assert_eq!(word("vim -c {,}"), Some("vim".to_owned()));
        assert_eq!(word("A={,} vim"), Some("vim".to_owned()));
    }

    #[test]
    fn a_tilde_alone_is_not_a_program_word() {
        for command in ["~", "exec ~", "~ vim", "~$BLANK"] {
            assert_eq!(word(command), None, "{command}");
        }
        assert_eq!(word("~/bin/ed"), Some("~/bin/ed".to_owned()));
    }

    #[test]
    fn a_dollar_before_a_blank_a_closing_quote_or_the_end_is_text() {
        for command in ["vim +$", "vim -c \"normal G$\"", "vim $ x", "vim \"$\tx\""] {
            assert_eq!(word(command), Some("vim".to_owned()), "{command}");
        }
        assert_eq!(word("\"a$\""), Some("a$".to_owned()));
        assert_eq!(word("a$"), Some("a$".to_owned()));
        for command in [
            "vim $'x'",
            "vim \"$'\"",
            "vim $\"x\"",
            "vim $(x)",
            "vim $1",
            "vim \"$@\"",
            "vim $$",
        ] {
            assert_eq!(word(command), None, "{command}");
        }
    }
}
