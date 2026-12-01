//! What the pager does with the settings that a changed configuration file
//! chooses otherwise than those in effect, by what a change of each needs.
//!
//! `told` takes the list that comparing the settings gave, each with its
//! `SettingEffect`, and says what is to be told in the warning line above the
//! status line. For now every class waits for the next start, so every key
//! is told, in the order of the registry, with that. Taking a change up while
//! kiri runs (roadmap 4.6.9) changes the arm of the class that it takes up.

use crate::session::settings::{SettingChange, SettingEffect};
use crate::typeset::diagnostic::{Code, Diagnostic};

/// What the warning line's text that tells the settings is about: the
/// warning of an earlier change is taken out when a new one is told.
pub(crate) const SUBJECT: &str = "settings";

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

/// The warning that tells `changes`, none when they tell nothing: it names
/// the keys and says that they take effect when kiri is started again.
pub(crate) fn told(changes: &[SettingChange]) -> Option<Diagnostic> {
    let keys: Vec<&str> = (changes.iter())
        .filter(|change| matches!(handling(change.effect), Handling::Tell))
        .map(|change| change.key)
        .collect();
    let message = match keys.as_slice() {
        [] => return None,
        [key] => format!("{key} changed; it takes effect when kiri is started again"),
        keys => format!(
            "{} changed; they take effect when kiri is started again",
            keys.join(", ")
        ),
    };
    let mut warning = Diagnostic::new(Code::Config, message);
    warning.subject = Some(SUBJECT.to_owned());
    Some(warning)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn change(key: &'static str, effect: SettingEffect) -> SettingChange {
        SettingChange { key, effect }
    }

    #[test]
    fn no_change_tells_nothing() {
        assert_eq!(told(&[]), None);
    }

    #[test]
    fn a_key_is_told_with_when_it_takes_effect() {
        let warning = told(&[change("toc", SettingEffect::Restart)]).unwrap();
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
        let warning = told(&changes).unwrap();
        assert_eq!(
            warning.pager_message(),
            "settings: width, images, mode, search_case, toc changed; \
             they take effect when kiri is started again"
        );
    }
}
