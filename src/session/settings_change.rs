//! What the pager does with the settings that a changed configuration file
//! chooses otherwise than those in effect, by what a change of each needs.
//!
//! `told` takes what resolving the settings again found: the list that
//! comparing the settings gave, each with its `SettingEffect`, or why the
//! configuration could not be resolved. It says what is to be told in the
//! warning line above the status line. For now every class waits for the next
//! start, so every key is told, in the order of the registry, with that.
//! Taking a change up while kiri runs (roadmap 4.6.9) changes the arm of the
//! class that it takes up. A configuration that does not read changes
//! nothing: the settings in effect stay, and the error is told as it is at
//! the start.

use crate::session::settings::{Checked, SettingChange, SettingEffect};
use crate::typeset::diagnostic::{Code, Diagnostic};

/// What the warning line's text that tells the settings is about: the
/// warning of an earlier change is taken out when a new one is told.
pub(crate) const SUBJECT: &str = "settings";

/// Whether `warning` is the warning that tells the settings: a configuration
/// warning about `SUBJECT`, as `told` makes it.
pub(crate) fn is_told(warning: &Diagnostic) -> bool {
    warning.code == Code::Config && warning.subject.as_deref() == Some(SUBJECT)
}

/// What becomes of a change of a setting while kiri runs.
enum Handling {
    /// It is told, and takes effect when kiri is started again.
    Tell,
}

/// What a change of a setting that needs `effect` becomes. Every class is
/// told until the pager takes changes up while it runs.
fn handling(effect: SettingEffect) -> Handling {
    match effect {
        SettingEffect::Paint
        | SettingEffect::Layout
        | SettingEffect::Images
        | SettingEffect::Display
        | SettingEffect::Restart => Handling::Tell,
    }
}

/// The warning that tells what resolving the settings again `found`, none
/// when it tells nothing.
pub(crate) fn told(found: &Checked) -> Option<Diagnostic> {
    let message = match found {
        Checked::Changes(changes) => changed(changes)?,
        Checked::Broken(error) => format!("left as they are; {}", one_line(error)),
    };
    let mut warning = Diagnostic::new(Code::Config, message);
    warning.subject = Some(SUBJECT.to_owned());
    Some(warning)
}

/// The error of a configuration that does not read, in one line: the first
/// line, which names the file and where, and the last, which says what is
/// wrong, of the lines that a parser draws between them.
fn one_line(error: &str) -> String {
    let mut lines = error.lines().map(str::trim).filter(|line| !line.is_empty());
    match (lines.next(), lines.next_back()) {
        (Some(first), Some(last)) => format!("{first}: {last}"),
        (Some(only), None) => only.to_owned(),
        (None, _) => String::new(),
    }
}

/// What tells `changes`, none when they are none: it names the keys and
/// says that they take effect when kiri is started again.
fn changed(changes: &[SettingChange]) -> Option<String> {
    let keys: Vec<&str> = (changes.iter())
        .filter(|change| matches!(handling(change.effect), Handling::Tell))
        .map(|change| change.key)
        .collect();
    match keys.as_slice() {
        [] => None,
        [key] => Some(format!(
            "{key} changed; it takes effect when kiri is started again"
        )),
        keys => Some(format!(
            "{} changed; they take effect when kiri is started again",
            keys.join(", ")
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn change(key: &'static str, effect: SettingEffect) -> SettingChange {
        SettingChange { key, effect }
    }

    #[test]
    fn no_change_tells_nothing() {
        assert_eq!(told(&Checked::Changes(Vec::new())), None);
    }

    #[test]
    fn a_key_is_told_with_when_it_takes_effect() {
        let found = Checked::Changes(vec![change("toc", SettingEffect::Restart)]);
        let warning = told(&found).unwrap();
        assert_eq!(
            warning.pager_message(),
            "settings: toc changed; it takes effect when kiri is started again"
        );
        assert_eq!(warning.code, Code::Config);
    }

    #[test]
    fn every_class_is_told_for_now_in_the_order_given() {
        let all = [
            ("width", SettingEffect::Layout),
            ("images", SettingEffect::Images),
            ("mode", SettingEffect::Display),
            ("search_case", SettingEffect::Paint),
            ("toc", SettingEffect::Restart),
        ];
        let changes: Vec<_> = all
            .iter()
            .map(|(key, effect)| change(key, *effect))
            .collect();
        let warning = told(&Checked::Changes(changes)).unwrap();
        assert_eq!(
            warning.pager_message(),
            "settings: width, images, mode, search_case, toc changed; \
             they take effect when kiri is started again"
        );
    }

    #[test]
    fn only_the_settings_message_is_told_as_the_settings() {
        let settings = told(&Checked::Changes(vec![change(
            "toc",
            SettingEffect::Restart,
        )]));
        assert!(is_told(&settings.unwrap()));
        let other_subject = Diagnostic {
            subject: Some("theme".to_owned()),
            ..Diagnostic::new(Code::Config, "theme changed")
        };
        assert!(!is_told(&other_subject));
        let other_code = Diagnostic {
            subject: Some(SUBJECT.to_owned()),
            ..Diagnostic::new(Code::Image, "settings")
        };
        assert!(!is_told(&other_code));
        assert!(!is_told(&Diagnostic::new(Code::Config, "no subject")));
    }

    #[test]
    fn a_configuration_that_does_not_read_is_told_in_one_line() {
        let error = "/c.toml: TOML parse error at line 1, column 7\n  |\n1 | toc = \"x\"\n  |       ^^^\n\
                     unknown variant `x`\n";
        let warning = told(&Checked::Broken(error.to_owned())).unwrap();
        assert_eq!(
            warning.pager_message(),
            "settings: left as they are; /c.toml: TOML parse error at line 1, \
             column 7: unknown variant `x`"
        );
        let one = told(&Checked::Broken("/c.toml: No such file".to_owned())).unwrap();
        assert_eq!(
            one.pager_message(),
            "settings: left as they are; /c.toml: No such file"
        );
    }
}
