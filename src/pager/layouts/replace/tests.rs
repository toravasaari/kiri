//! Files of a stream get other documents: only they are laid out again.

use super::*;
use crate::pager::layouts::RoundEnd;
use crate::session::step::Lines;
use crate::steps::assert_prefix;
use crate::typeset::caps::Capabilities;
use crate::typeset::driver;
use crate::typeset::inputs::Inputs;
use crate::typeset::model::{Block, Document, File, PdfPage};
use crate::typeset::parse::{file as text_file, parse};
use crate::typeset::stretch::Tables;

fn file(name: &str, document: Document) -> File {
    File {
        name: name.to_owned(),
        document: document.into(),
    }
}

fn pages(count: usize) -> Document {
    let page = |number| Block::PdfPage(PdfPage::new(number, 300.0, 400.0));
    Document::new((1..=count).map(page).collect())
}

/// Two of four files get other documents after a layout that ended with
/// `lines`: how many layouts are begun for the next round, whose lines are
/// held against those of a layout made anew.
fn begun_after(lines: Lines) -> usize {
    let code = || text_file(&"a line\n".repeat(600), None);
    let files = [
        file("a.txt", code()),
        file("b.pdf", parse("opening\n")),
        file("c.txt", code()),
        file("d.pdf", parse("opening\n")),
    ];
    let inputs = Inputs::new(Capabilities::kitty(60));
    let mut session = Session::new(files.iter().map(|file| file.name.as_str()));
    let mut views = Views::starting_with(Content::Files(&files), Tables::default());
    let mut layouts = Layouts::default();
    let first = session.base().document(0);
    let laid = driver::laid_measured(Content::Files(&files), first, &inputs);
    let end = RoundEnd {
        lines,
        ..RoundEnd::default()
    };
    layouts.end_round(Sheet::Base, (inputs.caps.clone(), laid), end, &inputs);
    let before: Vec<_> = session.sources().iter().map(|at| at.version()).collect();

    let replaced = [(1, pages(3)), (3, pages(1))].map(|(file, document)| Replaced {
        file,
        document: document.into(),
    });
    take_in(
        replaced.to_vec(),
        Sheet::Base,
        (&mut layouts, &mut views, &mut session),
    );

    let after: Vec<_> = session.sources().iter().map(|at| at.version()).collect();
    let next = |at: usize| before[at].next();
    assert_eq!(after, [before[0], next(1), before[2], next(3)]);
    let content = views.content(Sheet::Base);
    let Content::Files(shown) = content else {
        panic!("a stream stays one");
    };
    for (old, new) in [(0, true), (1, false), (2, true), (3, false)] {
        let same = std::sync::Arc::ptr_eq(&files[old].document, &shown[old].document);
        assert_eq!(same, new, "file {old} shares its document");
    }
    let begun = driver::layouts_begun();
    let mut laid = layouts.laid(Sheet::Base, content, first, &inputs, (10, &None, None));
    let begun = driver::layouts_begun() - begun;
    let mut anew = driver::laid_measured(content, first, &inputs);
    for laid in [&mut laid, &mut anew] {
        laid.show(content, &inputs, 0..usize::MAX);
    }
    assert!(laid.is_whole());
    assert_prefix(&laid, &anew, "as made anew");
    begun
}

#[test]
fn only_the_files_replaced_are_laid_out_and_have_a_next_version() {
    assert_eq!(begun_after(Lines::Pictures), 0, "no layout is begun");
}

/// A layout kept for the same lines, as when the terminal is asked for its
/// place at the same time, is of the documents before.
#[test]
fn a_layout_kept_whole_is_not_used_for_the_new_documents() {
    assert_eq!(begun_after(Lines::Same), 1);
}

#[test]
#[should_panic(expected = "the stream is on top")]
fn files_are_not_taken_in_under_an_opened_view() {
    let files = [file("a.md", parse("One\n"))];
    let mut session = Session::new(["a.md"]);
    let view = session.open(
        "b.md".to_owned(),
        crate::session::sources::SourceFile {
            path: "b.md".into(),
            input: crate::typeset::input::Input::Markdown,
            look: None,
        },
    );
    let mut views = Views::starting_with(Content::Files(&files), Tables::default());
    let mut layouts = Layouts::default();
    take_in(
        Vec::new(),
        Sheet::View(view),
        (&mut layouts, &mut views, &mut session),
    );
}
