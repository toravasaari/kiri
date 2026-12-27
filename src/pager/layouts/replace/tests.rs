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

#[test]
fn only_the_files_replaced_are_laid_out_and_have_a_next_version() {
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
        lines: Lines::Pictures,
        ..RoundEnd::default()
    };
    layouts.end_round(Sheet::Base, (inputs.caps.clone(), laid), end, &inputs);
    let before: Vec<_> = session.sources().iter().map(|at| at.version()).collect();

    let replaced = [(1, pages(3)), (3, pages(1))].map(|(file, document)| Replaced {
        file,
        document: document.into(),
    });
    take_in(replaced.to_vec(), (&mut layouts, &mut views, &mut session));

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
    assert_eq!(driver::layouts_begun(), begun, "no layout is begun");
    let mut anew = driver::laid_measured(content, first, &inputs);
    for laid in [&mut laid, &mut anew] {
        laid.show(content, &inputs, 0..usize::MAX);
    }
    assert!(laid.is_whole());
    assert_prefix(&laid, &anew, "as made anew");
}
