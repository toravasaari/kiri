//! What a file is for `E`, as the frontend records it in the session.

use crate::frontend::given::Shown;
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
