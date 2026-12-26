//! A stream of several files, some of them PDFs: the pages among the files of
//! the stream are shown, zoomed and followed as in a PDF alone, and a place
//! names a file and a page. What the tests of streams of pages share is here.

use super::opening::BACKSPACE;
use super::pdf_ahead::{ROWS, drive_content};
use super::pdf_place::{PORTRAIT, SHORT, arriving, arriving_with, pages_of, top};
use super::pdf_zoom::{said, text};
use super::sidebar::{marked, status_of};
use super::*;
use crate::load::testing::Expecting;
use crate::present::seen::Seen;
use crate::session::sidebar::Visibility;
use crate::typeset::images::page_links::{LinkTarget, PageLink, Piece};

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
    let mut typed = vec![b"x".as_slice()];
    typed.extend_from_slice(keys);
    typed.push(b"q");
    let session = Session::new(files.iter().map(|file| file.name.as_str()));
    let content = (Content::Files(files), Some(session), Visibility::Auto);
    let window = (text(columns), (columns, ROWS));
    let (terminal, _) = drive_content(content, None, window, &typed, None, pictures, || {});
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
    let rows = |seen: &Seen| {
        let mut rows: Vec<String> = seen.text().lines().map(str::to_owned).collect();
        rows.pop();
        rows
    };
    assert_eq!(rows(&seen[3]), rows(seen.last().unwrap()));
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
    // The PDF starts on line 8, after the 7 lines of the file before and the
    // blank one: a window of 23 rows lands on its row 15, not on a top.
    let at = top(seen.last().unwrap()).expect("a page at the top");
    assert!(!at.ends_with(" r0"), "{at}");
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
