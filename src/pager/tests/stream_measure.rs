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

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Instant;

use super::loading::Coming;
use super::*;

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

#[test]
#[ignore = "a measurement to run by hand, see the module's comment"]
fn stream_measure_of_an_image_that_comes_after_a_long_file() {
    for count in [10_000, 100_000] {
        for (reading, there) in [(false, false), (false, true), (true, false), (true, true)] {
            measure(count, reading, there);
        }
    }
}
