//! What a file is for `E`, as the frontend records it in the session.

use std::path::Path;

use std::ffi::OsString;

use crate::config::Environment;
use crate::frontend::given::{Shown, edit_kind};
use crate::frontend::pager::editor_of;
use crate::frontend::pager::origin_kind;
use crate::session::sources::FileKind;

#[test]
fn a_file_that_could_not_be_shown_was_not_opened_unless_it_is_a_pdf() {
    let failed = || Shown::Failed("missing.md: no such file".into());
    assert_eq!(
        origin_kind(&failed(), FileKind::Regular),
        FileKind::NotOpened
    );
    assert_eq!(origin_kind(&failed(), FileKind::Pdf), FileKind::Pdf);
    let shown = Shown::AsIs(String::new());
    assert_eq!(origin_kind(&shown, FileKind::Regular), FileKind::Regular);
}

#[test]
fn a_pipe_given_by_its_path_is_not_a_regular_file_and_a_pdf_stays_one() {
    let pipe = Path::new("/dev/fd/63");
    assert_eq!(
        edit_kind(false, Some(pipe), |_| false),
        FileKind::NotRegular
    );
    assert_eq!(edit_kind(false, Some(pipe), |_| true), FileKind::Regular);
    assert_eq!(edit_kind(false, None, |_| false), FileKind::Regular);
    assert_eq!(edit_kind(true, Some(pipe), |_| false), FileKind::Pdf);
}

#[test]
fn visual_then_editor_is_the_editor_of_the_pager_and_a_blank_one_is_not_used() {
    let env = |visual: Option<&str>, editor: Option<&str>| Environment {
        visual: visual.map(OsString::from),
        editor: editor.map(OsString::from),
        ..Environment::default()
    };
    let editor = |env: &Environment| editor_of(env);
    assert_eq!(
        editor(&env(Some("code --wait"), Some("vi"))),
        Some("code --wait".into())
    );
    assert_eq!(editor(&env(Some("  "), Some("vi"))), Some("vi".into()));
    assert_eq!(editor(&env(None, Some("nano"))), Some("nano".into()));
    assert_eq!(editor(&env(None, None)), None);
}
