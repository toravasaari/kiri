//! A measurement and no test: what the round costs in which an image comes in
//! one file of a stream, after a long file of Markdown. Run it by hand, on a
//! base and on a branch, in a release build:
//!
//! ```sh
//! cargo test --release --lib stream_measure -- --ignored --nocapture --test-threads 1
//! ```
//!
//! The stream is `examples/S01-text.md` repeated to a number of lines, and then
//! a short file of [`IMAGES`] images, which come one after another. A round is
//! timed from the read before which an image came to the next read: the
//! layout, the view and the frame. The terminal's writes are made in memory.
//!
//! The second measurement has a PDF of [`PAGES`] pages after the Markdown, and
//! times the round after a key that brings other pages near: a page down, a
//! link to a page far on, and Backspace from it.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Instant;

use super::loading::Coming;
use super::opening::BACKSPACE;
use super::pdf_ahead::{drive_content, number};
use super::pdf_place::{SHORT, pages_of};
use super::*;
use crate::images::{Loaded, Source};
use crate::session::sidebar::Visibility;
use crate::typeset::images::page_links::{LinkTarget, PageLink, Piece};

const IMAGES: usize = 15;
const TEXT: &str = include_str!("../../../examples/S01-text.md");

/// The median, the least and the most of the rounds of a stream after
/// `count` lines, with the view at its start or, when `there`, at the images.
fn measure(count: usize, reading: bool, there: bool) {
    let text: Vec<&str> = TEXT.lines().cycle().take(count).collect();
    let images: String = (0..IMAGES)
        .map(|n| format!("![{n}]({n}.png)\n\n"))
        .collect();
    let file = |name: &str, text: &str| File {
        name: name.to_owned(),
        document: crate::typeset::parse::parse(text).into(),
    };
    let files = [
        file("long.md", &text.join("\n")),
        file("images.md", &images),
    ];
    let coming = Coming::default();
    let mut inputs = match reading {
        true => super::reading::reading_on(super::screen_caps(80)),
        false => Inputs::new(super::screen_caps(80)),
    };
    for n in 0..IMAGES {
        let key = ImageKey::from(format!("{n}.png")).in_document(1);
        let picture = crate::images::Source::Raster(image::RgbaImage::new(40, 200).into());
        coming.planned.borrow_mut().push(key.clone());
        coming.outcomes.borrow_mut().insert(key, Ok(picture));
    }
    // The reads before the images leave time to lay everything out, which
    // reading mode does in pieces: `:n` comes when it is done.
    let first = 4000;
    let mut keys: Vec<&[u8]> = vec![b""; first + 2 * IMAGES + 1];
    if there {
        keys[first - 20] = b":n";
    }
    let mut terminal = Fake::new(80, 24, &keys);
    let stamps: Rc<RefCell<Vec<Instant>>> = Rc::default();
    let (bring, stamped) = (coming.clone(), stamps.clone());
    terminal.hook = Some(Box::new(move |read| {
        if (first..first + 2 * IMAGES).contains(&read) && (read - first).is_multiple_of(2) {
            bring.bring();
        }
        stamped.borrow_mut().push(Instant::now());
    }));
    let options = Options::new(SearchCase::Smart);
    let (options, mut loads) = coming.options(options);
    run(
        Content::Files(&files),
        None,
        Session::new(["long.md", "images.md"]),
        &mut inputs,
        options,
        &mut loads,
        &mut terminal,
    )
    .unwrap();
    loads.halt();
    let stamps = stamps.borrow();
    let mut took: Vec<f64> = (0..IMAGES)
        .map(|n| first + 2 * n)
        .map(|at| (stamps[at + 1] - stamps[at]).as_secs_f64() * 1000.0)
        .collect();
    took.sort_by(f64::total_cmp);
    println!(
        "{count:>7} lines, {}, the view at the {}: median {:.1} ms, {:.1} to {:.1}",
        if reading { "reading mode" } else { "cells" },
        if there { "images" } else { "start" },
        took[IMAGES / 2],
        took[0],
        took[IMAGES - 1],
    );
}

const PAGES: usize = 300;
/// The keys timed in a run, and the reads between one and the next.
const ROUNDS: usize = 15;
const STEP: usize = 14;

const DOWN: &str = "a page down";
const JUMP: &str = "a jump through a link";
const BACK: &str = "Backspace";

/// The median, the least and the most of `took`, as printed.
fn said(mut took: Vec<f64>) -> String {
    took.sort_by(f64::total_cmp);
    let (median, least) = (took[took.len() / 2], took[0]);
    format!(
        "median {median:.1} ms, {least:.1} to {:.1}",
        took[took.len() - 1]
    )
}

/// The link on page 1, to page [`PAGES`] / 2.
fn links(page: usize) -> Vec<PageLink> {
    let link = PageLink {
        pieces: vec![Piece {
            left: 75.0,
            top: 30.0,
            right: 150.0,
            bottom: 48.0,
        }],
        target: LinkTarget::Page(PAGES / 2),
        spot: 0,
        frame: None,
    };
    if page == 1 { vec![link] } else { Vec::new() }
}

/// The rounds after keys in a PDF after `count` lines of Markdown: pages down,
/// or when `jumps`, a link to a page far on and Backspace.
fn measure_pages(count: usize, reading: bool, jumps: bool) {
    let text: Vec<&str> = TEXT.lines().cycle().take(count).collect();
    let files = [
        File {
            name: "long.md".to_owned(),
            document: crate::typeset::parse::parse(&text.join("\n")).into(),
        },
        File {
            name: "pages.pdf".to_owned(),
            document: pages_of(&[SHORT; PAGES]).into(),
        },
    ];
    let mut inputs = match reading {
        true => super::reading::reading_on(super::screen_caps(80)),
        false => Inputs::new(super::screen_caps(80)),
    };
    inputs.caps.height = Some(24);
    // Reads before the keys leave time to lay everything out, which reading
    // mode does in pieces: `:n` comes when it is done.
    let first = 4000;
    let mut keys: Vec<&[u8]> = vec![b""; first + STEP * ROUNDS];
    keys[first - 40] = b":n";
    // Each timed round by the read it starts at. A page down is read as a
    // whole sequence only at the read after it.
    let mut timed: Vec<(usize, &str)> = Vec::new();
    for round in 0..ROUNDS {
        let at = first + STEP * round;
        if jumps {
            // Esc lets go of the link selected before.
            (keys[at], keys[at + 3], keys[at + 5]) = (b"\x1b", b"\t", b"\r");
            keys[at + 10] = BACKSPACE;
            timed.extend([(at + 5, JUMP), (at + 10, BACK)]);
        } else {
            keys[at] = b"\x1b[6~";
            timed.push((at + 1, DOWN));
        }
    }
    keys.push(b"q");
    let stamps: Rc<RefCell<Vec<Instant>>> = Rc::default();
    let stamped = stamps.clone();
    let session = Session::new(files.iter().map(|file| file.name.as_str()));
    let content = (Content::Files(&files), Some(session), Visibility::Closed);
    let window = (inputs, (80, 24));
    drive_content(
        content,
        None,
        window,
        &keys,
        None,
        move |terminal, asked| {
            let asked = asked.clone();
            terminal.hook = Some(Box::new(move |_| {
                for (key, arrival) in asked.0.borrow_mut().drain(..) {
                    if !arrival.stopped() {
                        let picture = Source::Raster(image::RgbaImage::new(8, 8).into());
                        let links = links(number(&key));
                        arrival.come_as(Ok(Loaded::Page { picture, links }));
                    }
                }
                stamped.borrow_mut().push(Instant::now());
            }));
        },
        || {},
    );
    let stamps = stamps.borrow();
    for what in [DOWN, JUMP, BACK] {
        let took: Vec<f64> = (timed.iter())
            .filter(|(_, timed)| *timed == what)
            .map(|&(at, _)| (stamps[at + 1] - stamps[at]).as_secs_f64() * 1000.0)
            .collect();
        if !took.is_empty() {
            println!(
                "{count:>7} lines, {}, {what}: {}",
                if reading { "reading mode" } else { "cells" },
                said(took),
            );
        }
    }
}

#[test]
#[ignore = "a measurement to run by hand, see the module's comment"]
fn stream_measure_of_a_new_page_of_a_pdf_after_a_long_file() {
    for count in [10_000, 100_000] {
        for reading in [false, true] {
            for jumps in [false, true] {
                measure_pages(count, reading, jumps);
            }
        }
    }
}

#[test]
#[ignore = "a measurement to run by hand, see the module's comment"]
fn stream_measure_of_an_image_that_comes_after_a_long_file() {
    for count in [10_000, 100_000] {
        for (reading, there) in [(false, false), (false, true), (true, false), (true, true)] {
            measure(count, reading, there);
        }
    }
}
