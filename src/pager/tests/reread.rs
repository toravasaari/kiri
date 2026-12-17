//! What the pager gives the files it reads a document again from, pinned
//! before the reread moved to `src/pager/reread.rs`.

use super::*;

/// Files that say whether the pager told them the document it shows, once
/// for each reread, and fail it.
#[derive(Default)]
struct Told {
    shown: Vec<bool>,
}

impl SourceFiles for Told {
    fn reread(
        &mut self,
        _: &Reread,
        shown: Option<&Document>,
        _: &mut Images,
        _: &mut Loads,
        _: &Capabilities,
    ) -> (Option<Look>, Reloaded) {
        self.shown.push(shown.is_some());
        (Some(READ), Reloaded::Failed("gone".to_owned()))
    }

    fn look(&mut self, _: &Path) -> Result<Look, String> {
        Ok(READ)
    }
}

#[test]
fn a_reread_is_told_the_document_shown() {
    let mut told = Told::default();
    let mut terminal = Fake::new(60, 6, &[b"r", b"", b"q"]);
    let mut inputs = Inputs::new(Capabilities::ansi(80));
    let options = Options {
        files: Some(&mut told),
        ..Options::new(SearchCase::Smart)
    };
    run_document(&numbers(10), &mut inputs, options, &mut terminal);
    assert_eq!(told.shown, [true]);
}

#[test]
fn a_reread_of_several_files_is_told_no_document() {
    let mut told = Told::default();
    let mut terminal = Fake::new(60, 6, &[b"r", b"", b"q"]);
    let mut inputs = Inputs::new(Capabilities::ansi(80));
    let files = [("a.md", 3), ("b.md", 4)].map(|(name, count)| File {
        name: name.to_owned(),
        document: numbers(count),
    });
    let mut session = Session::new(["a.md", "b.md"]);
    let (path, input) = ("a.md".into(), Input::Markdown);
    let first = session.sources()[0].id();
    session.read_from(
        first,
        SourceFile {
            path,
            input,
            look: Some(READ),
        },
    );
    let options = Options {
        files: Some(&mut told),
        ..Options::new(SearchCase::Smart)
    };
    run(
        Content::Files(&files),
        None,
        session,
        &mut inputs,
        options,
        &mut Loads::new(),
        &mut terminal,
    )
    .unwrap();
    assert_eq!(told.shown, [false]);
}
