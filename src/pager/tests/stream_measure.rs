//! Measurements and no tests: what the round costs in which an image comes in
//! one file of a stream, after a long file of Markdown, and the one in which a
//! PDF of the stream has opened. Run them by hand, on a base and on a branch,
//! in a release build:
//!
//! ```sh
//! cargo test --release --lib stream_measure -- --ignored --nocapture --test-threads 1
//! ```
//!
//! The stream is `examples/S01-text.md` repeated to a number of lines, and then
//! a short file of [`IMAGES`] images, which come one after another. A round is
//! timed from the read before which an image came to the next read: the
//! layout, the view and the frame. The terminal's writes are made in memory.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Instant;

use super::arrivals::Late;
use super::loading::Coming;
use super::replaced::{named, note, pages};
use super::*;

const IMAGES: usize = 15;
const TEXT: &str = include_str!("../../../examples/S01-text.md");

/// `examples/S01-text.md` repeated to `count` lines.
fn long(count: usize) -> Document {
    let text: Vec<&str> = TEXT.lines().cycle().take(count).collect();
    crate::typeset::parse::parse(&text.join("\n"))
}

/// The median, the least and the most of the rounds of a stream after
/// `count` lines, with the view at its start or, when `there`, at the images.
fn measure(count: usize, reading: bool, there: bool) {
    let images: String = (0..IMAGES)
        .map(|n| format!("![{n}]({n}.png)\n\n"))
        .collect();
    let file = |name: &str, document: Document| File {
        name: name.to_owned(),
        document: document.into(),
    };
    let files = [
        file("long.md", long(count)),
        file("images.md", crate::typeset::parse::parse(&images)),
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

#[test]
#[ignore = "a measurement to run by hand, see the module's comment"]
fn stream_measure_of_an_image_that_comes_after_a_long_file() {
    for count in [10_000, 100_000] {
        for (reading, there) in [(false, false), (false, true), (true, false), (true, true)] {
            measure(count, reading, there);
        }
    }
}

/// How many PDFs open one after another, and how many polls apart, which is
/// enough to lay everything out again.
const PDFS: usize = 15;
const APART: usize = 60;

/// The rounds in which each of [`PDFS`] PDFs of ten pages, before the long file
/// of `count` lines or, when `after`, after it, has opened: the longest time
/// between two polls of the loads, which is what a key waits, and all the time
/// until the next PDF. The view is at the start or, when `end`, at the end.
fn measure_pdf(count: usize, reading: bool, (after, end): (bool, bool)) {
    let mut documents = vec![note(); PDFS];
    let long_at = if after { 0 } else { PDFS };
    documents.insert(long_at, long(count));
    let files = named(documents);
    let first = 4000;
    let mut late = Late::default();
    late.0.extend(vec![Vec::new(); first]);
    for n in 0..PDFS {
        late.0.push_back(vec![(n + usize::from(after), pages(10))]);
        late.0.extend(vec![Vec::new(); APART - 1]);
    }
    let stamps = Rc::clone(&late.1);
    let mut inputs = match reading {
        true => super::reading::reading_on(super::screen_caps(80)),
        false => Inputs::new(super::screen_caps(80)),
    };
    let mut keys: Vec<&[u8]> = vec![b""; first + PDFS * APART + 1];
    if end {
        keys[first - 200] = b"G";
    }
    let mut terminal = Fake::new(80, 24, &keys);
    let options = Options {
        files: Some(&mut late),
        ..Options::new(SearchCase::Smart)
    };
    let names: Vec<String> = files.iter().map(|file| file.name.clone()).collect();
    run(
        Content::Files(&files),
        None,
        Session::new(names.iter().map(String::as_str)),
        &mut inputs,
        options,
        &mut Loads::new(),
        &mut terminal,
    )
    .unwrap();
    let stamps = stamps.borrow();
    let took = |from: usize, to: usize| (stamps[to] - stamps[from]).as_secs_f64() * 1000.0;
    let middle = |mut times: Vec<f64>| {
        times.sort_by(f64::total_cmp);
        (times[times.len() / 2], times[times.len() - 1])
    };
    // The last has no poll of a next one to end at.
    let starts = || (0..PDFS - 1).map(|n| first + n * APART);
    let rounds = starts().map(|at| {
        let polls = (at..at + APART).map(|poll| took(poll, poll + 1));
        polls.fold(0.0, f64::max)
    });
    let (round, longest) = middle(rounds.collect());
    let (whole, _) = middle(starts().map(|at| took(at, at + APART)).collect());
    println!(
        "{count:>7} lines, {}, PDFs {} them, the view at the {}: \
         median {round:.1} ms, longest {longest:.1}; all until the next {whole:.1}",
        if reading { "reading mode" } else { "cells" },
        if after { "after" } else { "before" },
        if end { "end" } else { "start" },
    );
}

#[test]
#[ignore = "a measurement to run by hand, see the module's comment"]
fn stream_measure_of_a_pdf_that_opens_before_and_after_a_long_file() {
    for count in [10_000, 100_000] {
        for reading in [false, true] {
            for place in [(true, false), (true, true), (false, false), (false, true)] {
                measure_pdf(count, reading, place);
            }
        }
    }
}
