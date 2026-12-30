//! A stream of several files, some of them PDFs: the pages among the files of
//! the stream are shown, zoomed and followed as in a PDF alone, and a place
//! names a file and a page. What the tests of streams of pages share is here.

use super::opening::{self, BACKSPACE};
use super::pdf_ahead::{ROWS, drive_content, drive_tuned};
use super::pdf_place::{
    PORTRAIT, SHORT, TINY, arriving, arriving_with, number, pages_of, rested, top, tops,
};
use super::pdf_zoom::{said, text};
use super::sidebar::{marked, status_of};
use super::*;
use crate::load::testing::Expecting;
use crate::present::seen::Seen;
use crate::session::far_pages::near_of;
use crate::session::sidebar::Visibility;
use crate::session::view::Anchor;
use crate::typeset::contents::Given;
use crate::typeset::images::bookmarks::Bookmarks;
use crate::typeset::images::page_links::{LinkTarget, PageLink, Piece};
use crate::typeset::position::Pos;

/// A file `name` of `count` paragraphs, `name1` and on: each takes a line.
pub(super) fn words(name: &str, count: usize) -> File {
    let source: String = (1..=count).map(|n| format!("{name}{n}\n\n")).collect();
    File {
        name: format!("{name}.md"),
        document: crate::typeset::parse::parse(&source).into(),
    }
}

/// A file `name` that is a PDF of a page of each of `pages`, their width and
/// height in points.
pub(super) fn pdf(name: &str, pages: &[(f32, f32)]) -> File {
    File {
        name: format!("{name}.pdf"),
        document: pages_of(pages).into(),
    }
}

/// Runs the pager on the stream of `files` in a window of `columns` and
/// [`ROWS`] rows, typing `keys` after a frame each and then `q`, the pages
/// coming as `pictures` has them. Gives the frames.
pub(super) fn drive_stream(
    files: &[File],
    columns: u16,
    keys: &[&[u8]],
    pictures: impl FnOnce(&mut Fake, &Expecting),
) -> Vec<Seen> {
    drive_stream_tuned(files, columns, keys, pictures, |_| {})
}

/// [`drive_stream`] with the pager's settings as `tune` leaves them.
pub(super) fn drive_stream_tuned(
    files: &[File],
    columns: u16,
    keys: &[&[u8]],
    pictures: impl FnOnce(&mut Fake, &Expecting),
    tune: impl FnOnce(&mut PagerSettings),
) -> Vec<Seen> {
    let mut typed = vec![b"x".as_slice()];
    typed.extend_from_slice(keys);
    typed.push(b"q");
    let session = Session::new(files.iter().map(|file| file.name.as_str()));
    let content = (Content::Files(files), Some(session), Visibility::Auto);
    let window = (text(columns), (columns, ROWS));
    let (terminal, _) = drive_tuned(content, None, window, &typed, None, pictures, || {}, tune);
    terminal.seen().to_vec()
}

/// Keys `j`, `count` times.
pub(super) fn down(count: usize) -> Vec<&'static [u8]> {
    vec![b"j".as_slice(); count]
}

#[test]
fn z_zooms_the_pages_of_a_stream_and_says_their_percent() {
    let files = [words("a", 3), pdf("p", &[SHORT; 3])];
    let seen = drive_stream(&files, 120, &[b"z"], arriving);
    let said = seen
        .iter()
        .filter_map(|seen| said(&seen.text()))
        .next_back();
    assert_eq!(
        said.as_deref(),
        Some("zoom: 110 %"),
        "{}",
        seen.last().unwrap().text()
    );
}

#[test]
fn a_zoom_keeps_the_place_on_a_page_of_a_stream_in_proportion() {
    // Twenty rows down: the top is well into the first page of the PDF,
    // whose rows grow with the zoom.
    let files = [words("a", 3), pdf("p", &[PORTRAIT; 3])];
    let mut keys = down(20);
    keys.extend([b"".as_slice(); 3]);
    let before = drive_stream(&files, 120, &keys, arriving);
    let before = top(before.last().unwrap()).expect("a page at the top");
    keys.extend([b"z".as_slice(), b"", b""]);
    let after = drive_stream(&files, 120, &keys, arriving);
    let after = top(after.last().unwrap()).expect("a page at the top");
    let row = |top: &str| -> usize { top.split(" r").nth(1).unwrap().parse().unwrap() };
    // 100 % is 57 rows of the page, 110 % is 63.
    let scaled = (row(&before) * 63 + 57 / 2) / 57;
    assert_eq!(after.split(" r").next(), before.split(" r").next());
    assert_eq!(row(&after), scaled, "{before} then {after}");
}

#[test]
#[ignore = "slow"]
fn a_zoom_keeps_the_place_on_a_page_of_a_second_pdf() {
    let files = [pdf("p", &[PORTRAIT; 2]), pdf("q", &[PORTRAIT; 3])];
    // Into the first page of the second PDF, then zoomed.
    let mut keys = down(140);
    keys.extend([b"".as_slice(); 3]);
    let before = drive_stream(&files, 120, &keys, arriving);
    let before = top(before.last().unwrap()).expect("a page at the top");
    assert!(before.starts_with("p1@1 r"), "{before}");
    keys.extend([b"z".as_slice(), b"", b""]);
    let after = drive_stream(&files, 120, &keys, arriving);
    let after = top(after.last().unwrap()).expect("a page at the top");
    let row = |top: &str| -> usize { top.split(" r").nth(1).unwrap().parse().unwrap() };
    let scaled = (row(&before) * 63 + 57 / 2) / 57;
    assert!(after.starts_with("p1@1 r"), "{after}");
    assert_eq!(row(&after), scaled, "{before} then {after}");
}

/// Has each page come with its pictures, and page 1 of each PDF with a link
/// to `target`.
fn linked(target: LinkTarget) -> impl FnOnce(&mut Fake, &Expecting) {
    move |terminal, asked| {
        arriving_with(terminal, asked, move |number| match number {
            1 => vec![PageLink {
                pieces: vec![Piece {
                    left: 75.0,
                    top: 30.0,
                    right: 150.0,
                    bottom: 48.0,
                }],
                target: target.clone(),
                spot: 0,
                frame: None,
            }],
            _ => Vec::new(),
        });
    }
}

#[test]
fn a_link_of_a_page_of_the_second_pdf_goes_to_a_page_of_that_pdf_and_back() {
    let files = [pdf("p", &[SHORT; 4]), pdf("q", &[SHORT; 4])];
    // `:n` puts the header of the second PDF on the top, which is no page,
    // and Tab selects the link of its first page.
    let keys: [&[u8]; 7] = [b":n", b"", b"\t", b"\r", b"", BACKSPACE, b""];
    let seen = drive_stream(&files, 120, &keys, linked(LinkTarget::Page(3)));
    let tops: Vec<String> = seen.iter().filter_map(top).collect();
    let jumped = tops.iter().position(|top| top == "p3@1 r0");
    assert!(jumped.is_some(), "no jump: {tops:?}");
    // Backspace goes back to the header on the top, which is no page.
    assert_eq!(above_status(&seen[3]), above_status(seen.last().unwrap()));
}

/// How many layouts a run of `keys` on `files` begins, with the contents bar's
/// preview on and a link of each PDF's first page to its third.
fn layouts_of(files: &[File], keys: &[&[u8]]) -> usize {
    let before = crate::typeset::driver::layouts_begun();
    let preview = |pager: &mut PagerSettings| pager.toc_preview = true;
    let pictures = linked(LinkTarget::Page(3));
    drive_stream_tuned(files, 120, keys, pictures, preview);
    crate::typeset::driver::layouts_begun() - before
}

#[test]
fn a_jump_to_a_page_of_a_stream_lays_no_layout_anew() {
    let files = [words("a", 3), pdf("p", &[SHORT; 4]), pdf("q", &[SHORT; 4])];
    // To the link of a PDF's first page, through it, and back.
    let to_link = rested(&[b":n", b"\t"]);
    let jump = rested(&[b":n", b"\t", b"\r", BACKSPACE]);
    assert_eq!(layouts_of(&files, &jump), layouts_of(&files, &to_link));
}

#[test]
#[ignore = "slow"]
fn backspace_to_a_page_of_a_stream_lays_no_layout_anew() {
    let (files, mut typed) = deep_in_a_page();
    typed.extend(rested(&[b"t", b"G", b"\r"]));
    let mut back = typed.clone();
    back.extend(rested(&[BACKSPACE]));
    assert_eq!(layouts_of(&files, &back), layouts_of(&files, &typed));
}

#[test]
#[ignore = "slow"]
fn a_preview_of_a_page_of_a_stream_and_esc_lay_no_layout_anew() {
    let (files, mut typed) = deep_in_a_page();
    typed.extend(rested(&[b"t"]));
    let mut previewed = typed.clone();
    previewed.extend(rested(&[b"G", b"\x1b"]));
    assert_eq!(layouts_of(&files, &previewed), layouts_of(&files, &typed));
}

#[test]
fn past_the_image_budget_pages_that_come_lay_no_layout_anew_in_reading_mode() {
    // No file has a picture that reading mode makes a copy of, so a layout
    // holds nothing that the budget could be kept by letting go of.
    let files = [words("a", 3), pdf("p", &[PORTRAIT; 8])];
    let keys = rested(&[b" ", b" ", b" ", b" ", b" ", b" ", b"q"]);
    let layouts = |budget| {
        let before = crate::typeset::driver::layouts_begun();
        let session = Session::new(files.iter().map(|file| file.name.as_str()));
        let content = (Content::Files(&files), Some(session), Visibility::Closed);
        let mut inputs = text(120);
        inputs.reading = Some(super::reading::reading());
        let window = (inputs, (120, ROWS));
        drive_content(content, None, window, &keys, budget, arriving, || {});
        crate::typeset::driver::layouts_begun() - before
    };
    assert_eq!(layouts(Some(100)), layouts(None));
}

#[test]
fn tab_selects_the_stops_of_a_stream_in_the_order_of_its_files() {
    let source = "[md](https://md.example/)\n";
    let markdown = File {
        name: "m.md".to_owned(),
        document: crate::typeset::parse::parse(source).into(),
    };
    let files = [pdf("p", &[SHORT]), markdown];
    let target = LinkTarget::Address("https://pdf.example/".to_owned());
    let keys: [&[u8]; 3] = [b"", b"\t", b""];
    let seen = drive_stream(&files, 120, &keys, linked(target));
    let status = status_of(seen.last().unwrap());
    assert!(status.contains("pdf.example"), "{status}");
}

#[test]
fn v_does_nothing_and_space_scrolls_a_window_in_a_stream() {
    let files = [words("a", 3), pdf("p", &[PORTRAIT; 3])];
    let keys: [&[u8]; 2] = [b"v", b""];
    let seen = drive_stream(&files, 120, &keys, arriving);
    let said: Vec<String> = seen.iter().filter_map(|seen| said(&seen.text())).collect();
    assert_eq!(said, Vec::<String>::new());
    let seen = drive_stream(&files, 120, &[b" ", b""], arriving);
    // The first page starts 14 lines down, after the header and the three
    // paragraphs of the file before and the header of the PDF: a window of 23
    // rows lands on the page's row 9, not on a top.
    let at = top(seen.last().unwrap());
    assert_eq!(at.as_deref(), Some("p1@1 r9"));
}

#[test]
fn the_entry_of_the_contents_is_the_file_while_a_page_of_it_is_in_view() {
    let files = [words("a", 3), pdf("p", &[PORTRAIT; 3])];
    let seen = drive_stream(&files, 120, &down(20), arriving);
    let last = seen.last().unwrap();
    // The entry of each file is on a row of its own, an empty row between.
    let rows = ["a.md", "", "p.pdf"];
    assert_eq!(marked(last, &rows), ["p.pdf"], "{}", last.text());
}

#[test]
#[ignore = "slow"]
fn moving_far_through_a_stream_of_long_pdfs_never_shows_a_stand_in() {
    let files = [pdf("p", &[PORTRAIT; 12]), pdf("q", &[PORTRAIT; 12])];
    let mut keys: Vec<&[u8]> = vec![b"\x1b[F"];
    keys.extend(std::iter::repeat_n(PAGE_UP, 25));
    keys.push(b"\x1b[H");
    keys.extend(std::iter::repeat_n(PAGE_DOWN, 40));
    let seen = drive_stream(&files, 120, &keys, arriving);
    for (frame, seen) in seen.iter().enumerate() {
        let rows: Vec<String> = seen.rows.iter().map(|row| row.text()).collect();
        let rows = &rows[..rows.len() - 1];
        let blank = |row: &String| row.trim().is_empty();
        // A far page is a window of blank rows; the header of a file and the
        // blank line before it are no more than two.
        let stands_in = rows.windows(3).any(|three| three.iter().all(blank));
        assert!(!stands_in, "frame {frame}: {}", seen.text());
    }
}

/// The file that the status line of `seen` names, with its number, and the
/// page number, if it has one in the place of the percent.
fn named_page(seen: &Seen) -> (String, Option<String>) {
    let status = status_of(seen);
    let file = status
        .split_whitespace()
        .skip_while(|word| *word != "kiri")
        .skip(1)
        .take(2)
        .collect::<Vec<_>>()
        .join(" ");
    (file, number(seen))
}

#[test]
fn the_status_line_numbers_the_page_of_the_file_it_names() {
    let files = [words("a", 3), pdf("p", &[SHORT; 3])];
    // At the start the first file is named, with a page of the PDF below it.
    let seen = drive_stream(&files, 120, &rested(&[]), arriving);
    let first = named_page(seen.last().unwrap());
    assert_eq!(first, ("a.md [1/2]".to_owned(), None));
    let seen = drive_stream(&files, 120, &rested(&[b":n"]), arriving);
    let second = named_page(seen.last().unwrap());
    assert_eq!(second, ("p.pdf [2/2]".to_owned(), Some("1/3".to_owned())));
}

#[test]
fn a_page_of_another_file_than_the_one_named_gives_no_page_number() {
    // Down to the last rows of the page of the first PDF, with much of the
    // first page of the second below it.
    let files = [pdf("p", &[SHORT]), pdf("q", &[PORTRAIT; 2])];
    let mut keys = down(16);
    keys.extend([b"".as_slice(); 3]);
    let seen = drive_stream(&files, 120, &keys, arriving);
    let last = seen.last().unwrap();
    assert_eq!(top(last).as_deref(), Some("p1 r12"));
    assert_eq!(
        named_page(last),
        ("p.pdf [1/2]".to_owned(), None),
        "{}",
        last.text()
    );
    let status = status_of(last);
    assert!(status.contains('%'), "{status}");
}

/// The rows of `seen` above the status line.
pub(super) fn above_status(seen: &Seen) -> Vec<String> {
    let mut rows: Vec<String> = seen.text().lines().map(str::to_owned).collect();
    rows.pop();
    rows
}

#[test]
fn a_colon_number_goes_to_that_page_of_the_pdf_the_status_line_names_and_back() {
    let files = [words("a", 3), pdf("p", &[SHORT; 3]), pdf("q", &[SHORT; 5])];
    let before = drive_stream(&files, 120, &rested(&[b":n", b":n"]), arriving);
    let jumped = drive_stream(&files, 120, &rested(&[b":n", b":n", b":4\r"]), arriving);
    let last = jumped.last().unwrap();
    assert_eq!(top(last).as_deref(), Some("p4@2 r0"), "{}", last.text());
    assert_eq!(
        named_page(last),
        ("q.pdf [3/3]".to_owned(), Some("4/5".to_owned()))
    );
    // The place left is of that file, and Backspace comes back to it.
    let keys = rested(&[b":n", b":n", b":4\r", BACKSPACE]);
    let back = drive_stream(&files, 120, &keys, arriving);
    let back = back.last().unwrap();
    assert_eq!(above_status(back), above_status(before.last().unwrap()));
}

#[test]
fn a_page_number_past_the_last_of_the_named_pdf_says_so_and_stays() {
    let files = [words("a", 3), pdf("p", &[SHORT; 3]), pdf("q", &[SHORT; 5])];
    let keys = rested(&[b":n", b":4\r"]);
    let seen = drive_stream(&files, 120, &keys, arriving);
    let status = status_of(seen.last().unwrap());
    assert!(status.contains("no page 4, the last is 3"), "{status}");
    let stayed = drive_stream(&files, 120, &rested(&[b":n"]), arriving);
    assert_eq!(
        above_status(seen.last().unwrap()),
        above_status(stayed.last().unwrap())
    );
}

#[test]
fn a_colon_number_on_a_text_file_of_a_stream_goes_to_its_line() {
    // Line 5 of the file is its third paragraph, with the pages of the PDF
    // below in the view.
    let files = [words("a", 40), pdf("p", &[SHORT; 3])];
    let seen = drive_stream(&files, 120, &rested(&[b":5\r"]), arriving);
    let last = seen.last().unwrap();
    assert!(last.row(1).contains("a3"), "{}", last.text());
    assert_eq!(named_page(last), ("a.md [1/2]".to_owned(), None));
}

#[test]
fn a_jump_to_a_typed_page_of_a_stream_lays_no_layout_anew() {
    let files = [words("a", 3), pdf("p", &[SHORT; 4]), pdf("q", &[SHORT; 4])];
    let to_file = rested(&[b":n"]);
    let jump = rested(&[b":n", b":3\r"]);
    assert_eq!(layouts_of(&files, &jump), layouts_of(&files, &to_file));
}

#[test]
fn a_marks_the_links_of_the_pdfs_of_a_stream() {
    let files = [words("a", 3), pdf("p", &[SHORT; 3])];
    let seen = drive_stream(&files, 120, &rested(&[b"A"]), arriving);
    let status = status_of(seen.last().unwrap());
    assert!(status.contains("PDF links: all"), "{status}");
}

#[test]
fn a_marks_the_links_of_a_stream_from_a_view_that_a_link_opened_over_it() {
    let linking = File {
        name: "a.md".to_owned(),
        document: crate::typeset::parse::parse("[go](other.md)\n").into(),
    };
    let files = [linking, pdf("p", &[SHORT])];
    let mut then = opening::opens([opening::with_rows("Other", 3)]);
    let options = Options {
        files: Some(&mut then),
        ..Options::new(SearchCase::Smart)
    };
    let mut session = Session::new(["a.md", "p.pdf"]);
    session.came_from(
        session.sources()[0].id(),
        Some("a.md".into()),
        FileKind::Regular,
    );
    // The link of the first file, and `A` in the view it opens, which has no
    // PDF of its own.
    let keys: [&[u8]; 5] = [b"x", b"\t", b"\r", b"A", b"q"];
    let mut terminal = Fake::new(120, ROWS, &keys);
    let mut loads = Loads::inline_builds();
    let mut inputs = text(120);
    let content = Content::Files(&files);
    let mut driver = Driver::new(
        content,
        None,
        session,
        &mut inputs,
        options,
        &mut loads,
        &mut terminal,
    );
    while driver.round().unwrap() {}
    drop(driver);
    loads.halt();
    loads.wait(crate::images::STOPPING);
    let seen = terminal.seen();
    let status = status_of(seen.last().unwrap());
    assert!(
        status.contains("other.md"),
        "the link was followed: {status}"
    );
    assert!(status.contains("PDF links: all"), "{status}");
}

/// A stream of a text, a PDF of 30 pages and a text, and keys that bring
/// the second page of the PDF to the top, deep into it: its far pages stand
/// in, so that a place counted in lines from its page is many pages on once
/// that page stands in too.
fn deep_in_a_page() -> ([File; 3], Vec<&'static [u8]>) {
    let files = [words("a", 3), pdf("p", &[PORTRAIT; 30]), words("c", 3)];
    let mut keys = down(94);
    keys.extend([b"".as_slice(); 8]);
    (files, keys)
}

/// The top of the last frame of `seen`, and the tops met on the way.
fn last_top(seen: &[Seen]) -> (Option<String>, Vec<String>) {
    (seen.last().and_then(top), tops(seen))
}

/// `keys` after those of [`deep_in_a_page`]: the top of the page before them
/// and the run.
fn from_deep_in_a_page(keys: &[&'static [u8]]) -> (String, Vec<Seen>) {
    let (files, mut typed) = deep_in_a_page();
    let before = drive_stream(&files, 120, &typed, arriving);
    let before = top(before.last().unwrap()).expect("a page at the top");
    assert!(before.starts_with("p2@1 r"), "{before}");
    typed.extend(rested(keys));
    (before, drive_stream(&files, 120, &typed, arriving))
}

#[test]
#[ignore = "slow"]
fn backspace_after_a_jump_from_a_page_of_a_stream_comes_back_to_its_row() {
    // To the entry of the last file in the contents bar.
    let (before, seen) = from_deep_in_a_page(&[b"t", b"G", b"\r", BACKSPACE]);
    let (last, met) = last_top(&seen);
    assert_eq!(last.as_deref(), Some(before.as_str()), "{met:?}");
}

#[test]
#[ignore = "slow"]
fn a_zoom_between_a_jump_and_backspace_keeps_the_row_of_a_page_in_proportion() {
    let (before, seen) = from_deep_in_a_page(&[b"t", b"G", b"\r", b"z", BACKSPACE]);
    let (files, mut keys) = deep_in_a_page();
    keys.extend(rested(&[b"z"]));
    let zoomed = drive_stream(&files, 120, &keys, arriving);
    let zoomed = top(zoomed.last().unwrap()).expect("a page at the top");
    assert_ne!(zoomed, before);
    let (last, met) = last_top(&seen);
    assert_eq!(last, Some(zoomed), "{met:?}");
}

#[test]
fn after_a_link_to_a_page_the_status_line_names_the_file_of_that_page() {
    // `:n` to the last file, a page too small to reach the top, so the view
    // stops at the end with the last page of the first PDF above it, and Tab
    // selects its link.
    let files = [pdf("p", &[PORTRAIT; 6]), pdf("q", &[TINY])];
    let keys = rested(&[b":n", b"\t", b"\r"]);
    let seen = drive_stream(&files, 120, &keys, |terminal, asked| {
        arriving_with(terminal, asked, |number| match number {
            6 => vec![PageLink {
                pieces: vec![Piece {
                    left: 0.0,
                    top: 0.0,
                    right: 600.0,
                    bottom: 849.0,
                }],
                target: LinkTarget::Page(1),
                spot: 0,
                frame: None,
            }],
            _ => Vec::new(),
        });
    });
    let last = seen.last().unwrap();
    assert_eq!(top(last).as_deref(), Some("p1 r0"), "{}", last.text());
    let status = status_of(last);
    assert!(
        status.contains("p.pdf") && !status.contains("q.pdf"),
        "{status}"
    );
}

/// [`from_deep_in_a_page`] with `toc_preview` on: the top before the keys
/// and the run.
fn previewing_from_deep_in_a_page(keys: &[&'static [u8]]) -> (String, Vec<Seen>) {
    let (files, mut typed) = deep_in_a_page();
    let preview = |pager: &mut PagerSettings| pager.toc_preview = true;
    let before = drive_stream_tuned(&files, 120, &typed, arriving, preview);
    let before = top(before.last().unwrap()).expect("a page at the top");
    typed.extend(rested(keys));
    let seen = drive_stream_tuned(&files, 120, &typed, arriving, preview);
    (before, seen)
}

#[test]
#[ignore = "slow"]
fn esc_from_a_preview_of_the_bar_comes_back_to_the_row_of_a_page_of_a_stream() {
    // To the entry of the last file, then Esc.
    let (before, seen) = previewing_from_deep_in_a_page(&[b"t", b"G", b"\x1b"]);
    let (last, met) = last_top(&seen);
    assert_eq!(last.as_deref(), Some(before.as_str()), "{met:?}");
}

#[test]
#[ignore = "slow"]
fn giving_the_focus_back_after_a_preview_comes_back_to_the_row_of_a_page() {
    let (before, seen) = previewing_from_deep_in_a_page(&[b"t", b"G", b"0"]);
    let (last, met) = last_top(&seen);
    assert_eq!(last.as_deref(), Some(before.as_str()), "{met:?}");
}

#[test]
#[ignore = "slow"]
fn enter_after_a_preview_stays_there_and_backspace_comes_back_to_the_row_of_a_page() {
    let (before, seen) = previewing_from_deep_in_a_page(&[b"t", b"G", b"\r"]);
    let (last, met) = last_top(&seen);
    assert_ne!(last.as_deref(), Some(before.as_str()), "{met:?}");
    let (before, seen) = previewing_from_deep_in_a_page(&[b"t", b"G", b"\r", BACKSPACE]);
    let (last, met) = last_top(&seen);
    assert_eq!(last.as_deref(), Some(before.as_str()), "{met:?}");
}

/// The sizes of a window that is wide for `wide` reads, and then 50 columns,
/// which hide the contents bar, for `narrow` reads.
pub(super) fn narrowing(wide: usize, narrow: usize) -> Vec<WindowSize> {
    std::iter::repeat_n(super::window(120, ROWS), wide)
        .chain(std::iter::repeat_n(super::window(50, ROWS), narrow))
        .collect()
}

#[test]
#[ignore = "slow"]
fn a_bar_hidden_by_a_narrower_window_gives_the_preview_s_row_of_a_page_back() {
    let (files, mut typed) = deep_in_a_page();
    let preview = |pager: &mut PagerSettings| pager.toc_preview = true;
    // The window narrows, which hides the bar, after `wide` reads, then `x`.
    let narrowed = |typed: &[&[u8]], wide: usize| {
        let sizes = narrowing(wide, typed.len());
        let seen = drive_stream_tuned(
            &files,
            120,
            typed,
            |terminal, asked| {
                arriving(terminal, asked);
                terminal.sizes = sizes.into();
            },
            preview,
        );
        top(seen.last().unwrap()).expect("a page at the top")
    };
    let wide = typed.len() + 1;
    typed.extend(rested(&[b""]));
    let before = narrowed(&typed, wide);
    typed.truncate(wide - 1);
    typed.extend(rested(&[b"t", b"G"]));
    let wide = typed.len() + 1;
    typed.extend(rested(&[b"", b"x"]));
    assert_eq!(narrowed(&typed, wide), before);
}

#[test]
fn a_bar_hidden_with_nothing_previewed_leaves_the_next_key_to_the_document() {
    let (files, mut typed) = deep_in_a_page();
    let preview = |pager: &mut PagerSettings| pager.toc_preview = true;
    // The focus comes to the bar and nothing is selected before the window
    // narrows, which hides it; `j` then moves a line.
    typed.extend(rested(&[b"t"]));
    let wide = typed.len() + 1;
    typed.extend(rested(&[b"", b"j"]));
    let sizes = narrowing(wide, typed.len());
    let seen = drive_stream_tuned(
        &files,
        120,
        &typed,
        |terminal, asked| {
            arriving(terminal, asked);
            terminal.sizes = sizes.into();
        },
        preview,
    );
    let row = |top: String| -> usize { top.split(" r").nth(1).unwrap().parse().unwrap() };
    let mut narrow: Vec<usize> = tops(&seen).into_iter().map(row).collect();
    let last = narrow.pop().expect("a page at the top");
    let before = narrow.pop().expect("a page before the key");
    assert_eq!(last, before + 1, "{:?}", tops(&seen));
}

#[test]
#[ignore = "slow"]
fn a_bar_hidden_after_backspace_to_a_page_gives_the_place_of_the_focus_back() {
    let (files, mut typed) = deep_in_a_page();
    let preview = |pager: &mut PagerSettings| pager.toc_preview = true;
    // To the last file from the bar, the focus back to the bar there, and the
    // window narrowed, which hides it, after `wide` reads; then `x`.
    typed.extend(rested(&[b"t", b"G", b"\r", b"t"]));
    let narrowed = |keys: &[&'static [u8]]| {
        let mut typed = typed.clone();
        typed.extend(rested(keys));
        let wide = typed.len() + 1;
        typed.extend(rested(&[b"", b"x"]));
        let sizes = narrowing(wide, typed.len());
        let seen = drive_stream_tuned(
            &files,
            120,
            &typed,
            |terminal, asked| {
                arriving(terminal, asked);
                terminal.sizes = sizes.into();
            },
            preview,
        );
        top(seen.last().unwrap()).expect("a page at the top")
    };
    let stayed = narrowed(&[]);
    assert!(!stayed.starts_with("p2@1"), "{stayed}");
    // Backspace goes to the page the jump left, which moves the view.
    assert_eq!(narrowed(&[BACKSPACE]), stayed);
}

#[test]
fn blocks_that_lay_out_no_line_do_not_make_the_near_range_short() {
    // Sixty empty quotes, none of which has a line, and more than a window of
    // short pages after them.
    let quotes = File {
        name: "q.md".to_owned(),
        document: crate::typeset::parse::parse(&">\n\n".repeat(60)).into(),
    };
    let files = [quotes, pdf("p", &[(600.0, 200.0); 12])];
    let session = Session::new(files.iter().map(|file| file.name.as_str()));
    let content = (Content::Files(&files), Some(session), Visibility::Closed);
    let window = (text(120), (120, 60));
    let typed: [&[u8]; 4] = [b"x", b"", b"", b"q"];
    let (terminal, _) = drive_content(content, None, window, &typed, None, arriving, || {});
    let last = terminal.seen().last().unwrap().clone();
    let rows: Vec<String> = last.rows.iter().map(|row| row.text()).collect();
    let blank = |row: &String| row.trim().is_empty();
    let stands_in = rows[..rows.len() - 1]
        .windows(3)
        .any(|three| three.iter().all(blank));
    assert!(!stands_in, "{}", last.text());
}

#[test]
fn a_place_deep_in_a_block_of_text_asks_for_no_more_than_a_window_of_pages() {
    // Rows into a block that is no page are not rows of pages.
    let files = [words("a", 1), pdf("p", &[SHORT; 200])];
    let anchor = Anchor::At {
        pos: Pos::block(0, &[0]),
        lines: 5000,
    };
    let inputs = text(120);
    let near = near_of(
        Content::Files(&files),
        (Some(&anchor), None),
        (&inputs, 0),
        23,
    )
    .expect("a PDF");
    let (file, last) = *near.pages.end();
    assert!(file == 1 && last < 20, "{:?}", near.pages);
}

/// [`pdf`] with the bookmarks `entries`, each its text and its page.
pub(super) fn bookmarked(name: &str, pages: &[(f32, f32)], entries: &[(&str, usize)]) -> File {
    let mut document = pages_of(pages);
    let entries = entries.iter().map(|&(text, page)| Given {
        level: 1,
        text: text.to_owned(),
        page: Some(page),
        folded: false,
    });
    document.outline = Some(Bookmarks {
        entries: entries.collect(),
        more: false,
    });
    File {
        name: format!("{name}.pdf"),
        document: document.into(),
    }
}

#[test]
fn the_bar_marks_the_bookmark_of_the_page_that_the_status_line_numbers() {
    let files = [
        bookmarked("p", &[SHORT; 3], &[("P one", 0)]),
        bookmarked("q", &[SHORT; 3], &[("Q one", 0), ("Q two", 1)]),
    ];
    // Down until the second page of q has most of the window, with the page
    // above it still at the top.
    let keys = [b":n".as_slice(), b"", b""];
    let mut keys = keys.to_vec();
    keys.extend(down(12));
    let seen = drive_stream(&files, 120, &keys, arriving);
    let last = seen.last().unwrap();
    assert_eq!(number(last).as_deref(), Some("2/3"), "{}", last.text());
    assert!(top(last).unwrap().starts_with("p1@1 "), "{}", last.text());
    let rows = ["p.pdf", "P one", "", "q.pdf", "Q one", "Q two"];
    assert_eq!(marked(last, &rows), ["Q two"], "{}", last.text());
}

/// Two PDFs, each with a bookmark of a page past its first.
fn two_bookmarked() -> [File; 2] {
    [
        bookmarked("p", &[SHORT; 4], &[("P two", 1)]),
        bookmarked("q", &[SHORT; 4], &[("Q three", 2)]),
    ]
}

/// `keys` once the top of the view is well into the first page of the first
/// PDF of [`two_bookmarked`].
fn from_page_1(keys: &[&'static [u8]]) -> Vec<&'static [u8]> {
    let mut typed = down(5);
    typed.extend([b"".as_slice(); 3]);
    typed.extend(rested(keys));
    typed
}

#[test]
fn enter_on_a_bookmark_in_a_stream_goes_to_that_page_of_its_own_pdf() {
    let to = |keys: &[&'static [u8]]| {
        let seen = drive_stream(&two_bookmarked(), 120, &from_page_1(keys), arriving);
        last_top(&seen).0
    };
    let q = to(&[b"t", b"G", b"\r"]);
    assert_eq!(q.as_deref(), Some("p3@1 r0"));
    let p = to(&[b"t", b"G", b"k", b"k", b"\r"]);
    assert_eq!(p.as_deref(), Some("p2 r0"));
    let back = to(&[b"t", b"G", b"\r", BACKSPACE]);
    assert_eq!(back, to(&[]));
}

#[test]
fn a_preview_of_a_bookmark_in_a_stream_shows_that_page_of_its_own_pdf() {
    let preview = |pager: &mut PagerSettings| pager.toc_preview = true;
    let to = |keys: &[&'static [u8]]| {
        let files = two_bookmarked();
        let seen = drive_stream_tuned(&files, 120, &from_page_1(keys), arriving, preview);
        last_top(&seen).0
    };
    assert_eq!(to(&[b"t", b"G"]).as_deref(), Some("p3@1 r0"));
    assert_eq!(to(&[b"t", b"G", b"k", b"k"]).as_deref(), Some("p2 r0"));
    assert_eq!(to(&[b"t", b"G", b"\x1b"]), to(&[]));
}
