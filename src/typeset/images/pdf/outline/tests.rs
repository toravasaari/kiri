use std::time::Duration;

use super::super::Pdf;
use super::super::tests::{opened, pdf_of};
use super::*;

const EXAMPLE: &[u8] = include_bytes!("../../../../../examples/S11a-pdf.pdf");
const ONE_PAGE: &[u8] = include_bytes!("../../../../../tests/fixtures/pdf/one-page.pdf");
const BAD: &[u8] = include_bytes!("../../../../../tests/fixtures/pdf/bad-outline.pdf");

/// Long enough for a loaded machine.
const LONG: Duration = Duration::from_secs(600);

/// A document of three pages, objects 3 to 5, whose outline is object 6 and
/// `entries` the objects from 7 on.
fn outlined(entries: &[String]) -> Pdf {
    let mut objects = vec![
        "<< /Type /Catalog /Pages 2 0 R /Outlines 6 0 R >>".to_owned(),
        "<< /Type /Pages /Kids [3 0 R 4 0 R 5 0 R] /Count 3 >>".to_owned(),
    ];
    objects.extend((0..3).map(|_| "<< /Type /Page /Parent 2 0 R >>".to_owned()));
    objects.push("<< /Type /Outlines /First 7 0 R >>".to_owned());
    objects.extend_from_slice(entries);
    opened(&pdf_of(&objects))
}

fn slice(pdf: &mut Pdf, from: usize, most: Duration) -> Bookmarks {
    let mut read = Bookmarks::default();
    pdf.outline(from, most, &mut read);
    read
}

/// The whole outline of `pdf`, which takes one slice.
fn whole(pdf: &mut Pdf) -> Vec<Given> {
    let read = slice(pdf, 0, LONG);
    assert!(!read.more);
    read.entries
}

/// `entries` as lines: the level, the title, the page counted from 0, and
/// `+` for one that starts folded.
fn lines(entries: &[Given]) -> Vec<String> {
    let line = |entry: &Given| {
        let page = entry.page.map_or("-".to_owned(), |page| page.to_string());
        let fold = if entry.folded { " +" } else { "" };
        format!("{} {} {page}{fold}", entry.level, entry.text)
    };
    entries.iter().map(line).collect()
}

#[test]
fn the_outline_of_the_example_is_nested_with_a_closed_group() {
    let entries = whole(&mut opened(EXAMPLE));
    let groups: Vec<_> = (entries.iter())
        .filter(|entry| entry.level == 1)
        .map(|entry| (entry.text.as_str(), entry.folded))
        .collect();
    let example = [("Drawing", false), ("Page sizes", true), ("Limits", false)];
    assert_eq!(groups, example);
    assert_eq!(entries.len(), 14);
    assert!(entries.iter().all(|entry| entry.page.is_some()));
}

#[test]
fn a_document_without_an_outline_has_no_entries() {
    assert_eq!(slice(&mut opened(ONE_PAGE), 0, LONG), Bookmarks::default());
}

#[test]
fn an_entry_goes_to_its_page_and_one_of_no_page_is_kept() {
    let mut pdf = outlined(&[
        "<< /Title (Last page) /Next 8 0 R /Dest [5 0 R /Fit] >>".into(),
        "<< /Title (By an action) /Next 9 0 R /A << /S /GoTo /D [4 0 R /Fit] >> >>".into(),
        "<< /Title (Of the web) /Next 10 0 R \
         /A << /S /URI /URI (https://a.example/) >> >>"
            .into(),
        "<< /Title (Gone) /Next 11 0 R /Dest [2 0 R /Fit] >>".into(),
        "<< /Title (A group) /Count -1 /First 12 0 R /Next 13 0 R >>".into(),
        "<< /Title (In it) /Dest [3 0 R /Fit] >>".into(),
        "<< /Dest [3 0 R /Fit] >>".into(),
    ]);
    let entries = [
        "1 Last page 2",
        "1 By an action 1",
        "1 Of the web -",
        "1 Gone -",
        "1 A group - +",
        "2 In it 0",
        "1  0",
    ];
    assert_eq!(lines(&whole(&mut pdf)), entries);
}

#[test]
fn an_outline_read_in_slices_is_the_one_read_at_once() {
    let all = whole(&mut opened(EXAMPLE));
    let mut pdf = opened(EXAMPLE);
    let mut entries: Vec<Given> = Vec::new();
    for _ in 0..all.len() {
        // No time at all still gives an entry, so that every slice goes on.
        let read = slice(&mut pdf, entries.len(), Duration::ZERO);
        assert_eq!(read.entries.len(), 1);
        entries.extend(read.entries);
        assert_eq!(read.more, entries.len() < all.len());
    }
    assert_eq!(entries, all);
}

#[test]
fn a_slice_starts_from_any_entry() {
    let all = whole(&mut opened(EXAMPLE));
    // From one that this worker has not come to, as after a restart, and
    // then from one it has passed.
    let mut pdf = opened(EXAMPLE);
    for from in [5, 2, all.len(), 0] {
        let read = slice(&mut pdf, from, LONG);
        assert_eq!((read.entries.as_slice(), read.more), (&all[from..], false));
    }
    assert_eq!(slice(&mut pdf, 100, LONG), Bookmarks::default());
}

#[test]
fn a_slice_out_of_time_before_its_first_entry_goes_on() {
    let all = whole(&mut opened(EXAMPLE));
    let mut pdf = opened(EXAMPLE);
    let read = std::iter::repeat_with(|| slice(&mut pdf, 5, Duration::ZERO));
    let read: Vec<Bookmarks> = read.take(6).collect();
    assert!(read.iter().all(|read| read.more));
    assert_eq!(read[5].entries, all[5..6]);
}

#[test]
fn an_outline_that_loops_ends() {
    let mut pdf = outlined(&[
        "<< /Title (a) /First 7 0 R /Next 8 0 R >>".into(),
        "<< /Title (b) /First 9 0 R /Next 7 0 R >>".into(),
        "<< /Title (c) /First 6 0 R /Next 8 0 R >>".into(),
    ]);
    let titles: Vec<String> = whole(&mut pdf)
        .into_iter()
        .map(|entry| entry.text)
        .collect();
    assert_eq!(titles[..3], ["a", "b", "c"]);
}

#[test]
fn an_outline_is_followed_as_deep_as_the_limit() {
    let deeper = |at: usize| format!("<< /Title ({at}) /First {} 0 R >>", at + 8);
    let mut pdf = outlined(&(0..40).map(deeper).collect::<Vec<_>>());
    let levels: Vec<u8> = whole(&mut pdf).iter().map(|entry| entry.level).collect();
    assert_eq!(levels, (1..=DEEPEST).collect::<Vec<_>>());
}

#[test]
fn an_outline_of_too_many_entries_is_cut() {
    let next = |at: usize| format!("<< /Title (a) /Next {} 0 R >>", at + 8);
    let mut pdf = outlined(&(0..MOST_ENTRIES + 5).map(next).collect::<Vec<_>>());
    assert_eq!(whole(&mut pdf).len(), MOST_ENTRIES);
    // One entry before the limit, and at it.
    let read = slice(&mut pdf, MOST_ENTRIES - 1, Duration::ZERO);
    assert_eq!(read.entries.len() + usize::from(read.more), 1);
    assert_eq!(slice(&mut pdf, MOST_ENTRIES, LONG), Bookmarks::default());
}

#[test]
fn a_hostile_outline_is_read_within_the_limits() {
    use crate::typeset::images::bookmarks::takes_title;

    let entries = whole(&mut opened(BAD));
    // The three side by side, 31 levels below them, and the outline itself,
    // which one entry has as its child.
    assert_eq!(entries.len(), 35);
    assert_eq!(entries[0].text, "2Jevil");
    assert_eq!(entries[1].text, "x".repeat(LONGEST_TITLE));
    assert!(entries.iter().all(|entry| takes_title(&entry.text)));
    assert_eq!(entries.iter().map(|entry| entry.level).max(), Some(DEEPEST));
}
