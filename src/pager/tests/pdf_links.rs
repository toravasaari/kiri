//! The links of a PDF's pages on the screen: they come with the page's
//! picture, and the reader's place stays on a row that has one. The worker's
//! handle is left out: each page comes at the next read with a picture and
//! its links. Following them: a click, Tab and Enter, and Backspace.

use std::cell::RefCell;
use std::rc::Rc;

use super::opening::{BACKSPACE, click};
use super::pdf_ahead::{
    A4_HEIGHT, COLUMNS, ROWS, drive_files, drive_terminal, drive_window, pages, pages_tall,
};
use super::pdf_place::{arriving, arriving_with, number as page_of, rested, top, tops};
use super::pdf_zoom::text;
use super::sidebar::status_of;
use super::*;
use crate::images::Source;
use crate::load::jobs::Loaded;
use crate::load::testing::Expecting;
use crate::present::seen::Seen;
use crate::typeset::images::page_links::{LinkFrame, LinkMarks, LinkTarget, PageLink, Piece};

/// The link of page 1, on columns 10 to 20 of its row 2 at 100 %.
fn link() -> PageLink {
    PageLink {
        pieces: vec![Piece {
            left: 75.0,
            top: 30.0,
            right: 150.0,
            bottom: 48.0,
        }],
        target: LinkTarget::Address("https://kiri.example/".to_owned()),
        spot: 0,
        frame: None,
    }
}

/// Has each page that is asked for come at the next read, page 1 with its
/// link.
fn links_come(terminal: &mut Fake, asked: &Expecting) {
    arriving_with(terminal, asked, |number| match number {
        1 => vec![link()],
        _ => Vec::new(),
    });
}

/// The frames of a PDF in a window of 120 columns as the reader goes to its
/// row 2, zooms in twice, and the window then narrows to 60 columns.
fn zoomed_and_narrowed(pictures: fn(&mut Fake, &Expecting)) -> Vec<Seen> {
    let document = pages_tall(3, A4_HEIGHT);
    let wide = [b"x".as_slice()]
        .into_iter()
        .chain(rested(&[b"j", b"j", b"z", b"z"]))
        .collect::<Vec<_>>();
    let narrow = rested(&[b"x"]);
    let typed = [wide.clone(), narrow.clone(), vec![b"q".as_slice()]].concat();
    let window = (text(120), (120, ROWS));
    let (seen, _) = drive_window(
        &document,
        window,
        &typed,
        None,
        |terminal, asked| {
            pictures(terminal, asked);
            terminal.sizes = (wide.iter().map(|_| 120))
                .chain(narrow.iter().map(|_| 60))
                .map(|columns| super::window(columns, ROWS))
                .collect();
        },
        || {},
    );
    seen
}

#[test]
#[ignore = "slow"]
fn a_link_on_the_top_row_leaves_the_place_as_it_is_through_a_zoom_and_a_narrower_window() {
    let linked = zoomed_and_narrowed(links_come);
    let on_link = (linked.iter())
        .find(|seen| top(seen).as_deref() == Some("p1 r2"))
        .unwrap();
    // The page is 80 columns in 120, so its column 10 is the window's 30.
    assert_eq!(link_at(on_link, 1, 30), Some("https://kiri.example/"));
    let plain = zoomed_and_narrowed(arriving);
    assert_eq!(tops(&linked), tops(&plain));
    assert_eq!(tops(&linked), ["p1 r0", "p1 r1", "p1 r2"]);
}

#[test]
fn a_page_narrower_than_the_window_after_a_resize_has_its_link_where_it_is() {
    let document = pages_tall(1, A4_HEIGHT);
    let typed = [
        vec![b"x".as_slice()],
        rested(&[b"x"]),
        vec![b"q".as_slice()],
    ]
    .concat();
    let window = (text(COLUMNS), (COLUMNS, ROWS));
    let (seen, _) = drive_window(
        &document,
        window,
        &typed,
        None,
        |terminal, asked| {
            links_come(terminal, asked);
            terminal.sizes = (0..typed.len())
                .map(|read| super::window(if read < 2 { COLUMNS } else { 120 }, ROWS))
                .collect();
        },
        || {},
    );
    let last = seen.last().unwrap();
    for (column, linked) in [
        (10, false),
        (29, false),
        (30, true),
        (39, true),
        (40, false),
    ] {
        let link = link_at(last, 3, column);
        assert_eq!(link.is_some(), linked, "{column}: {}", last.text());
    }
}

/// The address of the hyperlink on the cell at `column`, counted from 0, of
/// row `row`, counted from 1.
fn link_at(seen: &Seen, row: usize, column: usize) -> Option<&str> {
    seen.rows[row - 1].cells.get(column)?.style.link.as_deref()
}

#[test]
fn the_links_of_a_page_are_on_the_screen_when_its_picture_has_come() {
    let document = pages_tall(1, A4_HEIGHT);
    let window = (text(COLUMNS), (COLUMNS, ROWS));
    let typed: [&[u8]; 4] = [b"x", b"x", b"x", b"q"];
    let (seen, _) = drive_window(&document, window, &typed, None, links_come, || {});
    let last = seen.last().unwrap();
    assert_eq!(
        link_at(last, 3, 10),
        Some("https://kiri.example/"),
        "{}",
        last.text()
    );
    assert_eq!(link_at(last, 3, 19), Some("https://kiri.example/"));
    assert_eq!(link_at(last, 3, 20), None);
    assert_eq!(link_at(last, 2, 10), None);
}

#[test]
fn a_reread_keeps_the_place_on_a_row_with_a_link() {
    let document = pages_tall(3, A4_HEIGHT);
    let mut then = Then::new([Reloaded::Document(pages_tall(3, A4_HEIGHT))]);
    let typed = rested(&[b"j", b"j", b"r", b"z"]);
    let typed: Vec<&[u8]> = [b"x".as_slice()]
        .into_iter()
        .chain(typed)
        .chain([b"q".as_slice()])
        .collect();
    let window = (text(COLUMNS), (COLUMNS, ROWS));
    let files = Some(&mut then as &mut dyn SourceFiles);
    let (seen, _) = drive_files(&document, files, window, &typed, None, links_come, || {});
    assert_eq!(then.asked, 1);
    let mut tops: Vec<String> = seen.iter().filter_map(top).collect();
    tops.dedup();
    assert_eq!(tops, ["p1 r0", "p1 r1", "p1 r2"]);
    let last = seen.last().unwrap();
    // At 110 % the link is a column further on.
    assert_eq!(
        link_at(last, 1, 11),
        Some("https://kiri.example/"),
        "{}",
        last.text()
    );
}

const TAB: &[u8] = b"\t";
const PAGE_UP: &[u8] = b"\x1b[5~";
const SHIFT_TAB: &[u8] = b"\x1b[Z";
const ENTER: &[u8] = b"\r";

/// A link to `target` on the row whose top is `top` points down the page,
/// over the columns of `left` to `left + 75` points.
fn placed(left: f32, top: f32, target: LinkTarget) -> PageLink {
    PageLink {
        pieces: vec![Piece {
            left,
            top,
            right: left + 75.0,
            bottom: top + 14.0,
        }],
        target,
        spot: 0,
        frame: None,
    }
}

fn web(address: &str) -> LinkTarget {
    LinkTarget::Address(address.to_owned())
}

/// The frames of a PDF of three pages with `links` on page 1, as `typed` is
/// read, after the pictures have come.
fn following(links: Vec<PageLink>, typed: &[&[u8]]) -> Vec<Seen> {
    following_pages(links, pages_tall(3, A4_HEIGHT), None, typed)
}

fn following_pages(
    links: Vec<PageLink>,
    document: Document,
    files: Option<&mut dyn SourceFiles>,
    typed: &[&[u8]],
) -> Vec<Seen> {
    following_with(text(COLUMNS), links, document, files, typed)
}

fn following_with(
    inputs: Inputs,
    links: Vec<PageLink>,
    document: Document,
    files: Option<&mut dyn SourceFiles>,
    typed: &[&[u8]],
) -> Vec<Seen> {
    let typed: Vec<&[u8]> = [b"x".as_slice(), b"x"]
        .into_iter()
        .chain(rested(typed))
        .chain([b"q".as_slice()])
        .collect();
    let window = (inputs, (COLUMNS, ROWS));
    let come = move |terminal: &mut Fake, asked: &Expecting| {
        let links = links.clone();
        arriving_with(terminal, asked, move |number| match number {
            1 => links.clone(),
            _ => Vec::new(),
        });
    };
    drive_files(&document, files, window, &typed, None, come, || {}).0
}

/// Which of `marks` the status line shows in turn, a frame with none left
/// out.
fn shown_in_status(seen: &[Seen], marks: &[&str]) -> Vec<String> {
    let mut shown: Vec<String> = (seen.iter().map(status_of))
        .filter_map(|status| marks.iter().find(|mark| status.contains(*mark)))
        .map(|mark| (*mark).to_owned())
        .collect();
    shown.dedup();
    shown
}

#[test]
fn a_click_on_a_link_to_a_page_goes_to_its_top_and_backspace_comes_back() {
    let click = click(11, 3);
    let links = vec![placed(75.0, 30.0, LinkTarget::Page(3))];
    let seen = following(links.clone(), &[&click]);
    assert_eq!(page_of(seen.last().unwrap()).as_deref(), Some("3/3"));
    let seen = following(links, &[&click, BACKSPACE]);
    assert_eq!(tops(&seen), ["p1 r0", "p3 r0", "p1 r0"]);
}

#[test]
fn tab_and_enter_follow_a_link_to_a_page_and_the_status_line_shows_it() {
    let links = vec![placed(75.0, 30.0, LinkTarget::Page(3))];
    let seen = following(links.clone(), &[TAB]);
    let status = status_of(seen.last().unwrap());
    assert!(status.contains("page 3"), "{status}");
    let seen = following(links, &[TAB, ENTER, BACKSPACE]);
    assert_eq!(tops(&seen), ["p1 r0", "p3 r0", "p1 r0"]);
}

#[test]
fn enter_and_a_click_on_a_web_link_copy_its_address() {
    let address = "https://kiri.example/";
    for key in [ENTER.to_vec(), click(11, 3)] {
        let links = vec![placed(75.0, 30.0, web(address))];
        let seen = following(links, &[TAB, &key]);
        assert_eq!(
            shown_in_status(&seen, &["link copied", address]),
            [address, "link copied"],
            "{key:?}"
        );
        assert_eq!(tops(&seen), ["p1 r0"]);
    }
}

#[test]
fn an_address_broken_over_two_lines_is_one_stop() {
    let (long, other) = ("https://kiri.example/long", "https://other.example/");
    let links = vec![
        placed(400.0, 30.0, web(long)),
        placed(20.0, 48.0, web(long)),
        placed(75.0, 200.0, web(other)),
    ];
    let seen = following(links, &[TAB, TAB, TAB]);
    assert_eq!(shown_in_status(&seen, &[long, other]), [long, other, long]);
}

#[test]
fn the_same_link_lines_apart_is_two_stops_and_so_is_another_target() {
    let (first, other) = ("https://kiri.example/", "https://other.example/");
    let links = vec![
        placed(75.0, 30.0, web(first)),
        placed(75.0, 200.0, web(first)),
        placed(200.0, 200.0, web(other)),
    ];
    // Two presses of Tab, a copy, and two more: `first` is two stops.
    let seen = following(links, &[TAB, TAB, ENTER, TAB, TAB]);
    assert_eq!(
        shown_in_status(&seen, &["link copied", first, other]),
        [first, "link copied", other, first]
    );
}

#[test]
fn two_links_in_one_cell_are_two_stops() {
    let (first, other) = ("https://kiri.example/", "https://other.example/");
    let links = vec![
        placed(75.0, 30.0, web(first)),
        placed(75.0, 30.0, web(other)),
    ];
    let seen = following(links, &[TAB, TAB, TAB]);
    assert_eq!(
        shown_in_status(&seen, &[first, other]),
        [first, other, first]
    );
}

#[test]
fn a_link_that_arrives_while_another_is_selected_leaves_the_selection() {
    // Page 2's picture and link come only some reads after the Tab.
    let (first, late) = ("https://kiri.example/", "https://late.example/");
    let document = pages_tall(2, A4_HEIGHT);
    let typed: Vec<&[u8]> = [b"x".as_slice(), b"x", TAB]
        .into_iter()
        .chain(rested(&[b"x", SHIFT_TAB]))
        .chain([b"q".as_slice()])
        .collect();
    let window = (text(COLUMNS), (COLUMNS, ROWS));
    let (seen, _) = drive_window(
        &document,
        window,
        &typed,
        None,
        |terminal, asked| {
            let asked = asked.clone();
            let mut reads = 0;
            terminal.hook = Some(Box::new(move |_| {
                reads += 1;
                let waiting: Vec<_> = asked.0.borrow_mut().drain(..).collect();
                for (key, arrival) in waiting {
                    let (link, at) = match super::pdf_ahead::number(&key) {
                        1 => (first, 1),
                        _ => (late, 6),
                    };
                    if reads < at {
                        asked.0.borrow_mut().push((key, arrival));
                        continue;
                    }
                    let picture = Source::Raster(image::RgbaImage::new(8, 8).into());
                    let links = vec![placed(75.0, 30.0, web(link))];
                    arrival.come_as(Ok(Loaded::Page { picture, links }));
                }
            }));
        },
        || {},
    );
    // Shift+Tab from the first link goes round to the late one.
    assert_eq!(shown_in_status(&seen, &[first, late]), [first, late]);
}

#[test]
fn a_reload_clears_the_selected_link() {
    let address = "https://kiri.example/";
    let mut then = Then::new([Reloaded::Document(pages_tall(3, A4_HEIGHT))]);
    let links = vec![placed(75.0, 30.0, web(address))];
    let files = Some(&mut then as &mut dyn SourceFiles);
    let seen = following_pages(links, pages_tall(3, A4_HEIGHT), files, &[TAB, b"r"]);
    assert_eq!(then.asked, 1);
    assert_eq!(shown_in_status(&seen, &[address]), [address]);
    let status = status_of(seen.last().unwrap());
    assert!(!status.contains(address), "{status}");
}

#[test]
fn a_link_that_arrives_before_the_selected_one_leaves_the_selection() {
    // Page 1's picture and link come only after page 2's link is selected.
    let (selected, late) = ("https://kiri.example/", "https://late.example/");
    let document = pages_tall(2, A4_HEIGHT);
    let typed: Vec<&[u8]> = [b"x".as_slice(), b"x"]
        .into_iter()
        .chain(rested(&[TAB, b"x", b"x", SHIFT_TAB]))
        .chain([b"q".as_slice()])
        .collect();
    let window = (text(COLUMNS), (COLUMNS, ROWS));
    let (seen, _) = drive_window(
        &document,
        window,
        &typed,
        None,
        |terminal, asked| {
            let asked = asked.clone();
            let mut reads = 0;
            terminal.hook = Some(Box::new(move |_| {
                reads += 1;
                let waiting: Vec<_> = asked.0.borrow_mut().drain(..).collect();
                for (key, arrival) in waiting {
                    let (link, at) = match super::pdf_ahead::number(&key) {
                        1 => (late, 15),
                        _ => (selected, 1),
                    };
                    if reads < at {
                        asked.0.borrow_mut().push((key, arrival));
                        continue;
                    }
                    if arrival.stopped() {
                        continue;
                    }
                    let picture = Source::Raster(image::RgbaImage::new(8, 8).into());
                    let links = vec![placed(75.0, 30.0, web(link))];
                    arrival.come_as(Ok(Loaded::Page { picture, links }));
                }
            }));
        },
        || {},
    );
    // The second page's link stays selected when the first page's comes, and
    // Shift+Tab from it then goes to that one.
    assert_eq!(shown_in_status(&seen, &[selected, late]), [selected, late]);
}

#[test]
fn two_links_to_one_place_in_one_cell_are_one_stop() {
    let (same, other) = ("https://kiri.example/", "https://other.example/");
    let links = vec![
        placed(75.0, 30.0, web(same)),
        placed(75.0, 30.0, web(same)),
        placed(75.0, 200.0, web(other)),
    ];
    let seen = following(links, &[TAB, TAB, TAB]);
    assert_eq!(shown_in_status(&seen, &[same, other]), [same, other, same]);
}

#[test]
fn after_a_reload_tab_starts_at_the_first_link_on_the_screen() {
    let (first, other) = ("https://kiri.example/", "https://other.example/");
    // A third link, which is selected at the reload: had the selection stayed,
    // or had Tab gone to the first link of the document, it would show `first`.
    let third = "https://third.example/";
    let mut then = Then::new([Reloaded::Document(pages_tall(3, A4_HEIGHT))]);
    let links = vec![
        placed(75.0, 30.0, web(first)),
        placed(75.0, 30.0, web(first)),
        placed(75.0, 200.0, web(other)),
        placed(75.0, 260.0, web(third)),
    ];
    let files = Some(&mut then as &mut dyn SourceFiles);
    // Three rows down, the first link is above the screen.
    let typed = [TAB, TAB, TAB, b"j", b"j", b"j", b"r", TAB];
    let seen = following_pages(links, pages_tall(3, A4_HEIGHT), files, &typed);
    assert_eq!(then.asked, 1);
    assert_eq!(tops(&seen).last().map(String::as_str), Some("p1 r3"));
    assert_eq!(
        shown_in_status(&seen, &[first, other, third]),
        [first, other, third, other]
    );
}

/// The rows of the screen, counted from 1, and the columns on them, from 0,
/// where the box of the selected link is.
fn boxed(seen: &Seen) -> Vec<(usize, std::ops::Range<usize>)> {
    (seen.rows.iter().enumerate())
        .filter_map(|(row, shown)| {
            // The status line's cells are no page's.
            let is_page = shown.text().contains('⟦');
            let on = |at: &usize| is_page && shown.cells[*at].style.reverse;
            let columns: Vec<usize> = (0..shown.cells.len()).filter(on).collect();
            let (first, last) = (*columns.first()?, *columns.last()?);
            Some((row + 1, first..last + 1))
        })
        .collect()
}

#[test]
fn the_selected_link_has_a_box_on_every_row_that_it_touches() {
    // 100 to 200 pixels across and 40 to 59 down: columns 10 to 20 of row 2,
    // counted from 0, and the box reaches into the cells round them.
    let links = vec![
        placed(75.0, 30.0, web("https://kiri.example/")),
        placed(75.0, 90.0, web("https://other.example/")),
    ];
    let seen = following(links.clone(), &[]);
    assert_eq!(boxed(seen.last().unwrap()), []);
    let seen = following(links.clone(), &[TAB]);
    assert_eq!(boxed(seen.last().unwrap()), [(2, 9..21), (3, 9..21)]);
    // The next one, 120 pixels down.
    let seen = following(links.clone(), &[TAB, TAB]);
    assert_eq!(boxed(seen.last().unwrap()), [(6, 9..21), (7, 9..21)]);
    let seen = following(links, &[TAB, b"\x1b"]);
    assert_eq!(boxed(seen.last().unwrap()), [], "Esc");
}

#[test]
fn an_address_broken_over_two_lines_has_a_box_on_each() {
    let long = "https://kiri.example/long";
    let links = vec![
        placed(400.0, 30.0, web(long)),
        placed(75.0, 48.0, web(long)),
    ];
    let seen = following(links, &[TAB]);
    let last = seen.last().unwrap();
    // Two links of the file: 533 to 633 pixels across and 40 to 59 down, and
    // 100 to 200 across and 64 to 83 down.
    let rows = [(2, 53..64), (3, 53..64), (4, 9..21), (5, 9..21)];
    assert_eq!(boxed(last), rows, "{}", last.text());
}

#[test]
fn a_page_whose_picture_has_not_come_has_no_box() {
    // The links stay when the width changes, and the picture of the width
    // before stands in.
    let links = vec![placed(75.0, 30.0, web("https://kiri.example/"))];
    let document = pages_tall(1, A4_HEIGHT);
    let typed: Vec<&[u8]> = [b"x".as_slice(), b"x"]
        .into_iter()
        .chain(rested(&[TAB, b"Z"]))
        .chain([b"q".as_slice()])
        .collect();
    let window = (text(COLUMNS), (COLUMNS, ROWS));
    let come = |terminal: &mut Fake, asked: &Expecting| {
        let asked = asked.clone();
        let mut come = 0;
        terminal.hook = Some(Box::new(move |_| {
            for (_, arrival) in asked.0.borrow_mut().drain(..) {
                come += 1;
                if come == 1 {
                    let picture = Source::Raster(image::RgbaImage::new(8, 8).into());
                    let links = links.clone();
                    arrival.come_as(Ok(Loaded::Page { picture, links }));
                }
            }
        }));
    };
    let (seen, _) = drive_window(&document, window, &typed, None, come, || {});
    assert!(seen.iter().any(|seen| !boxed(seen).is_empty()), "selected");
    let last = seen.last().unwrap();
    assert!(last.text().contains("dimmed"), "{}", last.text());
    assert_eq!(boxed(last), []);
}

#[test]
fn a_changes_the_marks_of_the_links_on_the_pages_in_view_without_asking_the_worker() {
    let document = pages_tall(1, A4_HEIGHT);
    let window = (text(COLUMNS), (COLUMNS, ROWS));
    let asked: Rc<RefCell<Vec<usize>>> = Rc::default();
    let record = asked.clone();
    let come = move |terminal: &mut Fake, expecting: &Expecting| {
        let record = record.clone();
        arriving_with(terminal, expecting, move |number| {
            record.borrow_mut().push(number);
            match number {
                1 => vec![PageLink {
                    frame: Some(LinkFrame {
                        width: 2.0,
                        colour: [0, 255, 0],
                    }),
                    ..link()
                }],
                _ => Vec::new(),
            }
        });
    };
    let typed: [&[u8]; 5] = [b"x", b"x", b"A", b"x", b"q"];
    let (terminal, _) = drive_terminal(&document, None, window, &typed, None, come, || {});
    let seen = terminal.seen();
    let said = shown_in_status(seen, &["PDF links: all", "no PDF here"]);
    assert_eq!(said, ["PDF links: all"]);
    assert_eq!(
        *asked.borrow(),
        [1],
        "page 1 is asked once, and A asks nothing"
    );
    // The page's picture is sent again, with other pixels: an id is made of
    // them.
    let sent = sent_ids(&String::from_utf8(terminal.out).unwrap());
    assert_eq!(sent.len(), 2, "{sent:?}");
    assert_ne!(sent[0], sent[1]);
}

/// What is written for a page with a link behind tmux as Tab selects the link
/// and `after` is read then.
fn selected_behind_tmux(after: &[&[u8]]) -> String {
    let typed: Vec<&[u8]> = [b"x".as_slice(), b"x"]
        .into_iter()
        .chain(rested(&[TAB]))
        .chain(after.iter().copied())
        .chain([b"q".as_slice()])
        .collect();
    let mut inputs = text(COLUMNS);
    inputs.caps.carrier = crate::typeset::caps::Carrier::tmux();
    let window = (inputs, (COLUMNS, ROWS));
    let document = pages_tall(1, A4_HEIGHT);
    let (terminal, _) = drive_terminal(&document, None, window, &typed, None, links_come, || {});
    String::from_utf8(terminal.out).unwrap()
}

#[test]
fn the_box_of_the_selected_link_that_kitty_lost_is_sent_again_with_no_key() {
    let sent = sent_ids(&selected_behind_tmux(&[]));
    let id = *sent.last().unwrap();
    assert_eq!(sent.iter().filter(|sent| **sent == id).count(), 1);
    let lost = super::images::answer(id, false);
    let sends = |after: &[&[u8]]| {
        let out = selected_behind_tmux(after);
        sent_ids(&out).iter().filter(|sent| **sent == id).count()
    };
    assert_eq!(sends(&[&lost]), 2);
    // As any image: three tries, and no more.
    assert_eq!(sends(&[&lost, &lost, &lost, &lost, &lost]), 4);
}

#[test]
fn a_link_is_followed_whatever_frames_the_marks_put_on_the_links() {
    for marks in [LinkMarks::Off, LinkMarks::All] {
        for key in [&[TAB, ENTER][..], &[&click(11, 3)]] {
            let mut inputs = text(COLUMNS);
            inputs.link_marks = marks;
            let links = vec![placed(75.0, 30.0, LinkTarget::Page(3))];
            let typed = [key, &[BACKSPACE]].concat();
            let seen = following_with(inputs, links, pages_tall(3, A4_HEIGHT), None, &typed);
            assert_eq!(
                tops(&seen),
                ["p1 r0", "p3 r0", "p1 r0"],
                "{marks:?} {key:?}"
            );
        }
    }
}

#[test]
fn a_leaves_the_selected_link_selected() {
    let address = "https://kiri.example/";
    let links = vec![placed(75.0, 30.0, web(address))];
    let seen = following(links, &[TAB, b"A"]);
    assert_eq!(
        shown_in_status(&seen, &["PDF links: all", address]),
        [address, "PDF links: all"]
    );
    let last = seen.last().unwrap();
    assert_eq!(boxed(last), [(2, 9..21), (3, 9..21)], "{}", last.text());
}

#[test]
fn every_page_in_the_window_keeps_its_links_past_the_limit_of_kept_links() {
    // Three pages of 7 rows, all in view, and no room for links at all: their
    // pictures are held, so no page is drawn again to bring them back.
    let (first, second, third) = (
        "https://one.example/",
        "https://two.example/",
        "https://three.example/",
    );
    let mut inputs = text(COLUMNS);
    inputs.images.set_link_limit(0);
    let typed: Vec<&[u8]> = [b"x".as_slice(), b"x"]
        .into_iter()
        .chain(rested(&[TAB, TAB, TAB, TAB]))
        .chain([b"q".as_slice()])
        .collect();
    let drawn = Rc::new(RefCell::new(Vec::new()));
    let record = drawn.clone();
    let (seen, _) = drive_window(
        &pages_tall(3, 100.0),
        (inputs, (COLUMNS, ROWS)),
        &typed,
        None,
        |terminal, asked| {
            let asked = asked.clone();
            terminal.hook = Some(Box::new(move |_| {
                for (key, arrival) in asked.0.borrow_mut().drain(..) {
                    let number = super::pdf_ahead::number(&key);
                    record.borrow_mut().push(number);
                    let link = placed(75.0, 30.0, web([first, second, third][number - 1]));
                    let picture = Source::Raster(image::RgbaImage::new(8, 8).into());
                    let links = vec![link];
                    arrival.come_as(Ok(Loaded::Page { picture, links }));
                }
            }));
        },
        || {},
    );
    assert_eq!(*drawn.borrow(), [1, 2, 3]);
    assert_eq!(
        shown_in_status(&seen, &[first, second, third]),
        [first, second, third, first]
    );
}

/// Runs the pager on six pages of which two pictures fit the budget, with a
/// link on each and no room for links, as `typed` is read. The frames, the
/// pages drawn in turn, and the images at the end.
fn with_no_room_for_links(typed: &[&[u8]]) -> (Vec<Seen>, Vec<usize>, Inputs) {
    let mut inputs = text(COLUMNS);
    inputs.images.set_link_limit(0);
    let typed: Vec<&[u8]> = [b"x".as_slice(), b"x"]
        .into_iter()
        .chain(rested(typed))
        .chain([b"q".as_slice()])
        .collect();
    let drawn = Rc::new(RefCell::new(Vec::new()));
    let record = drawn.clone();
    let (seen, inputs) = drive_window(
        &pages(6),
        (inputs, (COLUMNS, ROWS)),
        &typed,
        Some(3_000_000),
        |terminal, asked| {
            let asked = asked.clone();
            terminal.hook = Some(Box::new(move |_| {
                for (key, arrival) in asked.0.borrow_mut().drain(..) {
                    if arrival.stopped() {
                        continue;
                    }
                    let number = super::pdf_ahead::number(&key);
                    record.borrow_mut().push(number);
                    let address = format!("https://page{number}.example/");
                    let picture = Source::Raster(image::RgbaImage::new(800, 400).into());
                    let links = vec![placed(75.0, 30.0, web(&address))];
                    arrival.come_as(Ok(Loaded::Page { picture, links }));
                }
            }));
        },
        || {},
    );
    let drawn = drawn.borrow().clone();
    (seen, drawn, inputs)
}

#[test]
fn links_dropped_past_the_limit_come_back_when_their_page_is_drawn_again() {
    // To the end, and up: page 1's picture goes for the budget, and its links
    // when the links of another page come.
    let away: [&[u8]; 3] = [b"G", PAGE_UP, PAGE_UP];
    let (_, _, inputs) = with_no_room_for_links(&away);
    assert_eq!(inputs.images.page_links(0, 1), []);

    let back: Vec<&[u8]> = away.into_iter().chain([b"g".as_slice(), TAB]).collect();
    let (seen, drawn, inputs) = with_no_room_for_links(&back);
    assert_eq!(
        drawn.iter().filter(|&&page| page == 1).count(),
        2,
        "{drawn:?}"
    );
    assert_eq!(inputs.images.page_links(0, 1).len(), 1);
    let status = status_of(seen.last().unwrap());
    assert!(status.contains("https://page1.example/"), "{status}");
}

#[test]
fn c_on_a_link_to_a_page_reports_no_text_to_copy() {
    let links = vec![placed(75.0, 30.0, LinkTarget::Page(2))];
    let seen = following(links, &[TAB, b"c"]);
    let text = seen.last().expect("a frame").text();
    assert!(text.contains("no text to copy"), "{text:?}");
}
