//! A picture's first showing waits for its still, prepared off the loop: its
//! cells are empty until the still comes, the keys typed meanwhile are read,
//! and the picture is drawn soon after the still comes, or on the loop when
//! the still fails. A picture the terminal holds, resized or selected, is
//! drawn at once.

use super::images::transmits;
use super::*;
use crate::load::runner::Held;
use crate::load::testing::Expecting;
use crate::present::encoder::tests::caps;
use crate::session::state::{LOAD, POLL};

/// A photo of 600 × 200 pixels as `p.png`, which a window of 80 columns
/// shows at its size and a narrower one scales down.
fn photo() -> crate::images::Source {
    let pixels = image::RgbaImage::from_pixel(600, 200, image::Rgba([90, 120, 30, 255]));
    crate::images::Source::Raster(pixels.into())
}

/// A document with `p.png` under a line of text, and `more` lines of text
/// after it.
fn with_photo(more: usize) -> Document {
    let mut source = String::from("Above\n\n![a photo](p.png)\n\n");
    source.push_str(&numbers_source(more));
    crate::typeset::parse::parse(&source)
}

/// How many images `out` sends.
fn sends(out: &[u8]) -> usize {
    transmits(&String::from_utf8_lossy(out))
}

/// What `terminal` wrote between the reads numbered `from` and `to`: what
/// it drew in answer to the keys of read `from`.
fn between(terminal: &Fake, from: usize, to: usize) -> &[u8] {
    let end = terminal.marks.get(to).map_or(terminal.out.len(), |m| m.0);
    &terminal.out[terminal.marks[from].0..end]
}

/// Runs the pager on `document` with `p.png` loaded and the lane held, on
/// `terminal`, calling `at` with the held lane at each read.
fn run_held(document: &Document, terminal: &mut Fake, at: impl Fn(usize, &Held) + 'static) {
    let mut inputs = Inputs::new(caps());
    inputs.images.insert("p.png", Ok(photo()));
    let (mut loads, held) = Loads::held_builds();
    terminal.hook = Some(Box::new(move |read| at(read, &held)));
    let options = Options::new(SearchCase::Smart);
    run_document_in(document, &mut inputs, options, &mut loads, terminal);
    loads.halt();
}

#[test]
fn a_picture_in_view_at_the_open_waits_empty_and_shows_soon_after_its_still() {
    let mut terminal = Fake::new(80, 12, &[b"", b"", b"", b"q"]);
    run_held(&with_photo(3), &mut terminal, |read, held| {
        if read == 1 {
            held.release();
        }
    });
    let first = &terminal.out[..terminal.marks[0].0];
    assert_eq!(sends(first), 0, "the first frame builds nothing");
    let placeholder = crate::present::kitty::graphics::PLACEHOLDER;
    assert!(!String::from_utf8_lossy(first).contains(placeholder));
    assert_eq!(terminal.waits[0], LOAD, "it looks for the still often");
    assert_eq!(sends(between(&terminal, 0, 1)), 0, "still under way");
    // The still is done at read 1, and drawn in answer to it.
    assert_eq!(sends(between(&terminal, 1, 2)), 1);
    assert_eq!(terminal.waits[2], POLL, "nothing waits any more");
}

#[test]
fn a_key_typed_while_a_picture_waits_is_handled_before_the_picture_shows() {
    let mut terminal = Fake::new(80, 12, &[b"j", b"", b"", b"q"]);
    run_held(&with_photo(30), &mut terminal, |read, held| {
        if read == 2 {
            held.release();
        }
    });
    let scrolled = between(&terminal, 0, 1);
    assert!(!scrolled.is_empty(), "the scroll is drawn");
    assert_eq!(sends(scrolled), 0, "with the picture still empty");
    assert_eq!(sends(&terminal.out[..terminal.marks[2].0]), 0);
    assert_eq!(sends(between(&terminal, 2, 3)), 1);
}

#[test]
fn a_still_that_fails_ends_the_wait_and_the_picture_is_drawn_on_the_loop() {
    let mut terminal = Fake::new(80, 12, &[b"", b"", b"", b"q"]);
    run_held(&with_photo(3), &mut terminal, |read, held| {
        if read == 1 {
            // The lane loses the task: the still will not come.
            held.drop_all();
        }
    });
    assert_eq!(sends(&terminal.out[..terminal.marks[1].0]), 0);
    assert_eq!(sends(between(&terminal, 1, 2)), 1, "drawn on the loop");
    assert_eq!(terminal.waits[2], POLL);
}

#[test]
fn a_still_for_a_picture_near_the_view_but_out_of_it_draws_no_frame() {
    // The picture starts just below the view.
    let mut source = numbers_source(6);
    source.push_str("![a photo](p.png)\n");
    let document = crate::typeset::parse::parse(&source);
    let mut terminal = Fake::new(80, 12, &[b"", b"", b"", b"q"]);
    run_held(&document, &mut terminal, |read, held| {
        if read == 1 {
            assert_eq!(held.len(), 1, "its still is under way");
            held.release();
        }
    });
    assert_eq!(terminal.waits[0], POLL, "nothing in view waits");
    // The still comes at read 1, and is kept for when the picture shows.
    assert!(between(&terminal, 1, 2).is_empty(), "no frame drawn");
}

/// The screen after the frames drawn in answer to read `read` of
/// `terminal`.
fn screen_after(terminal: &Fake, read: usize) -> String {
    let end = terminal
        .marks
        .get(read + 1)
        .map_or(terminal.out.len(), |m| m.0);
    let out = String::from_utf8_lossy(&terminal.out[..end]).into_owned();
    let frames = crate::frontend::sim::frames_in(&out).len();
    screen_text(&terminal.screens()[frames - 1])
}

// A selection frame goes round an animation or a picture in a line of
// text, neither of which is prepared off the loop: a still that Tab selects
// is tested in `src/present/encoder/stills/tests.rs`.
#[test]
fn a_picture_shown_and_then_resized_is_drawn_at_once() {
    let placeholder = crate::present::kitty::graphics::PLACEHOLDER;
    let mut terminal = Fake::new(80, 12, &[b"", b"", b"", b"", b"q"]);
    let narrower = [window(80, 12), window(80, 12), window(40, 12)];
    terminal.sizes = narrower.into_iter().collect();
    run_held(&with_photo(3), &mut terminal, |read, held| {
        // The first showing's still comes; none after it does.
        if read == 0 {
            held.release();
        }
    });
    assert_eq!(sends(between(&terminal, 0, 1)), 1);
    // Scaled anew and sent in answer to the resize, never blank.
    assert_eq!(sends(between(&terminal, 2, 3)), 1);
    for read in 0..4 {
        let screen = screen_after(&terminal, read);
        assert!(screen.contains(placeholder), "read {read}: {screen:?}");
    }
}

#[test]
fn a_picture_that_arrives_in_view_waits_empty_for_its_still() {
    let (started, held) = Expecting::holding_lane();
    let bringer = started.clone();
    let mut terminal = Fake::new(80, 12, &[b"", b"", b"", b"", b"q"]);
    let lane = held.clone();
    terminal.hook = Some(Box::new(move |read| match read {
        0 => {
            let (key, arrival) = bringer.take();
            assert_eq!(key, ImageKey::from("p.png"));
            arrival.come(Ok(photo()));
        }
        2 => lane.release(),
        _ => {}
    }));
    let planner: crate::pager::Planner =
        Box::new(|_, _, _, _| vec![crate::images::Job::named("p.png")]);
    let options = Options {
        planner: Some(planner),
        ..Options::new(SearchCase::Smart)
    };
    let mut inputs = Inputs::new(caps());
    let mut loads = Loads::with(Box::new(started));
    run_document_in(
        &with_photo(3),
        &mut inputs,
        options,
        &mut loads,
        &mut terminal,
    );
    loads.halt();
    // It came at read 0 and was laid out; nothing is built on the loop.
    assert_eq!(sends(&terminal.out[..terminal.marks[2].0]), 0);
    assert!(held.len() == 0, "the lane ran the still");
    assert_eq!(terminal.waits[1], LOAD, "waiting");
    assert_eq!(sends(between(&terminal, 2, 3)), 1);
}

#[test]
fn a_picture_in_view_is_looked_for_often_from_its_measure_to_its_still() {
    // Behind tmux no band moves, which would have the loop look by itself.
    let (started, held) = Expecting::holding_lane();
    let bringer = started.clone();
    let mut terminal = Fake::new(80, 12, &[b"", b"", b"", b"", b"", b"q"]);
    terminal.hook = Some(Box::new(move |read| {
        if let 0 | 1 = read {
            let (_, arrival) = bringer.take();
            assert_eq!(arrival.measures(), read == 0);
            arrival.come(Ok(photo()));
        }
        if read == 3 {
            held.release();
        }
    }));
    let planner: crate::pager::Planner =
        Box::new(|_, _, _, _| vec![crate::images::Job::file("p.png")]);
    let options = Options {
        planner: Some(planner),
        ..Options::new(SearchCase::Smart)
    };
    let mut inputs = Inputs::new(caps());
    inputs.caps.carrier = crate::typeset::caps::Carrier::tmux();
    let mut loads = Loads::with(Box::new(started));
    run_document_in(
        &with_photo(3),
        &mut inputs,
        options,
        &mut loads,
        &mut terminal,
    );
    loads.halt();
    // Its size, its pixels, and twice its still; then nothing is loading.
    assert_eq!(terminal.waits[..4], [LOAD; 4], "{:?}", terminal.waits);
    assert_eq!(terminal.waits[4], POLL, "{:?}", terminal.waits);
}

/// How many stills are under way off the loop at the reads of a run with a
/// picture budget of `megabytes`: two pictures of 1.3 MB each, the second
/// just below the view, and the lane released at read 1. A `j` at read 2
/// makes the draw that lists the second still again.
fn stills_under_way(megabytes: usize) -> Vec<usize> {
    // Noise does not compress, so a still holds as many bytes as it has.
    let mut seed = 7u32;
    let noise = image::RgbaImage::from_fn(2000, 1000, |_, _| {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        image::Rgba(seed.to_be_bytes())
    });
    let source = format!("![a](p.png)\n\n{}![b](q.png)\n", numbers_source(4));
    let document = crate::typeset::parse::parse(&source);
    let mut inputs = Inputs::new(caps());
    for url in ["p.png", "q.png"] {
        let picture = crate::images::Source::Raster(noise.clone().into());
        inputs.images.insert(url, Ok(picture));
    }
    let (mut loads, held) = Loads::held_builds();
    let mut terminal = Fake::new(80, 24, &[b"", b"", b"j", b"", b"q"]);
    let counts = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let noted = counts.clone();
    terminal.hook = Some(Box::new(move |read| {
        noted.borrow_mut().push(held.len());
        if read == 1 {
            held.release();
        }
    }));
    let options = Options {
        image_budget: megabytes * 1_000_000,
        ..Options::new(SearchCase::Smart)
    };
    run_document_in(&document, &mut inputs, options, &mut loads, &mut terminal);
    loads.halt();
    counts.take()
}

#[test]
fn a_small_picture_budget_gives_the_stills_a_small_share() {
    // Both stills are made at read 1: 2.6 MB. At 256 MB the share is 32 MB
    // and both are kept. At 16 MB it is 2 MB, the second is let go, and
    // when the first is sent its room lists the second again.
    assert_eq!(stills_under_way(256), [2, 2, 0, 0, 0]);
    assert_eq!(stills_under_way(16), [2, 2, 0, 1, 1]);
}
