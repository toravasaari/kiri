//! The `…` rows of contents that are only partly read.

use super::tests::text_of;
use super::*;
use crate::typeset::contents::Given;
use crate::typeset::images::bookmarks::Bookmarks;
use crate::typeset::model::{Block, Document, PdfPage};
use crate::typeset::parse::parse;
use crate::typeset::targets::targets;

/// The outline Alpha, Beta under it and Gamma, all on the first page.
fn outline(partial: bool) -> Contents {
    let given = [(1, "Alpha"), (2, "Beta"), (1, "Gamma")];
    let given = given.map(|(level, text)| Given {
        level,
        text: text.to_owned(),
        page: Some(0),
        folded: false,
    });
    Contents::listed(given, partial)
}

fn names() -> Vec<String> {
    vec!["a.pdf".to_owned()]
}

fn drawn(partial: bool, rows_shown: usize, first: usize) -> Vec<String> {
    let looks = Looks::plain(Style::default(), Style::default(), Style::default());
    let folds = Folds::default();
    let lines = rows(
        &outline(partial),
        (&folds, &names()),
        (None, None),
        (20, rows_shown),
        (&looks, first),
    );
    let text = |line| text_of(line).trim_end().to_owned();
    lines.iter().map(text).collect()
}

#[test]
fn an_ellipsis_is_after_the_entries_of_a_list_that_goes_on() {
    assert_eq!(
        drawn(true, 5, 0),
        [" ▾ Alpha", "     Beta", "   Gamma", "   …", ""]
    );
    assert_eq!(
        drawn(false, 5, 0),
        [" ▾ Alpha", "     Beta", "   Gamma", "", ""]
    );
}

#[test]
fn the_ellipsis_scrolls_with_the_entries() {
    // The scroll bar is at the end of a row.
    let last = &drawn(true, 2, 2)[1];
    assert!(last.starts_with("   …"), "{last:?}");
}

#[test]
fn no_key_selects_the_ellipsis_and_every_way_down_ends_at_the_last_entry() {
    let contents = outline(true);
    let pressed = |key, from| press(key, from, &contents, (&mut Folds::default(), &names()), 10);
    for key in [BarKey::Last, BarKey::PageDown] {
        for from in 0..3 {
            assert_eq!(
                pressed(key, from),
                Chosen::Selected(2),
                "{key:?} from {from}"
            );
        }
    }
    assert_eq!(pressed(BarKey::Down, 2), Chosen::Selected(2));
    assert_eq!(pressed(BarKey::Up, 2), Chosen::Selected(1));
}

#[test]
fn a_click_on_the_ellipsis_does_nothing() {
    let folds = Folds::default();
    let clicked = |row| hit(&outline(true), (&folds, &names()), 0, (20, 4, row));
    assert_eq!(clicked(3), Some(Clicked::Entry(2)));
    assert_eq!(clicked(4), None);
}

/// The names of the files of [`among`].
fn three_names() -> Vec<String> {
    ["a.md", "p.pdf", "q.pdf"].map(str::to_owned).to_vec()
}

/// The contents of `a.md` with `A`, `p.pdf` with the entries `of_p` and
/// more that are not read, and `q.pdf` with `Q`, all of it read.
fn among(of_p: &[&str]) -> Contents {
    let documents = [parse("# A\n"), pdf(None), pdf(None)];
    let names = three_names();
    let files = names.iter().map(|name| Some(name.as_str())).zip(&documents);
    let contents = crate::typeset::contents::contents(files, &targets(documents.iter()));
    let given = |text: &&str| Given {
        level: 1,
        text: (*text).to_owned(),
        page: Some(0),
        folded: false,
    };
    (contents.grown(1, of_p.iter().map(given), true)).grown(2, [given(&"Q")], false)
}

/// A PDF of one page that brought `outline`.
fn pdf(outline: Option<Bookmarks>) -> Document {
    let mut document = Document::new(vec![Block::PdfPage(PdfPage::new(1, 600.0, 800.0))]);
    document.outline = outline;
    document
}

fn drawn_among(contents: &Contents, folds: &Folds, selected: Option<usize>) -> Vec<String> {
    let looks = Looks::plain(Style::default(), Style::default(), Style::default());
    let lines = rows(
        contents,
        (folds, &three_names()),
        (None, selected),
        (20, 10),
        (&looks, 0),
    );
    let text = |line| text_of(line).trim_end().to_owned();
    lines.iter().map(text).collect()
}

#[test]
fn a_file_that_goes_on_has_its_ellipsis_under_its_own_entries() {
    let folds = Folds::default();
    // Nothing read of `p.pdf`, as before its slice comes or when it fails.
    assert_eq!(
        drawn_among(&among(&[]), &folds, None),
        [
            " ▾ a.md",
            "     A",
            "",
            "   p.pdf",
            "   …",
            "",
            " ▾ q.pdf",
            "     Q",
            "",
            "",
        ]
    );
    // Read in part, and the rest failed or not read yet.
    assert_eq!(
        drawn_among(&among(&["P"]), &folds, None)[3..8],
        [" ▾ p.pdf", "     P", "   …", "", " ▾ q.pdf"]
    );
}

#[test]
fn keys_clicks_and_the_selection_pass_an_ellipsis_between_files() {
    let contents = among(&["P"]);
    let names = three_names();
    let mut folds = Folds::default();
    // Entries 0 to 5: a, A, p, P, q, Q. The list has a gap before p, then
    // after P the ellipsis and the gap before q.
    let mut pressed = |key, from, rows| press(key, from, &contents, (&mut folds, &names), rows);
    assert_eq!(pressed(BarKey::Down, 3, 4), Chosen::Selected(4));
    assert_eq!(pressed(BarKey::Up, 4, 4), Chosen::Selected(3));
    // A page that ends on the ellipsis or on the gap after it.
    assert_eq!(pressed(BarKey::PageDown, 3, 1), Chosen::Selected(4));
    assert_eq!(pressed(BarKey::PageDown, 3, 2), Chosen::Selected(4));
    assert_eq!(pressed(BarKey::PageUp, 4, 1), Chosen::Selected(3));
    assert_eq!(pressed(BarKey::PageUp, 4, 2), Chosen::Selected(3));
    let folds = Folds::default();
    let clicked = |row| hit(&contents, (&folds, &names), 0, (20, 5, row));
    assert_eq!(clicked(6), None);
    assert_eq!(clicked(7), None);
    assert_eq!(clicked(8), Some(Clicked::Entry(4)));
    assert_eq!(clicked(9), Some(Clicked::Entry(5)));
    // The selection below the ellipsis is on the row of its entry.
    let looks = Looks::plain(Style::default(), Style::default(), Style::default());
    let lines = rows(
        &contents,
        (&folds, &names),
        (None, Some(5)),
        (20, 10),
        (&looks, 0),
    );
    let reversed = |line: &Line| line.spans.iter().any(|span| span.style.reverse);
    let chosen: Vec<usize> = (0..10).filter(|&at| reversed(&lines[at])).collect();
    assert_eq!(chosen, [8]);
    assert!(text_of(&lines[8]).contains('Q'));
}
