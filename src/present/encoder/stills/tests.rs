use std::rc::Rc;
use std::sync::atomic::AtomicBool;
use std::time::Instant;

use image::RgbaImage;

use super::*;
use crate::present::adapter::Sending;
use crate::present::encoder::tests::{caps, keys, placed, sequences};
use crate::typeset::images::size::Frame;
use crate::typeset::images::{ImageKey, Images};
use crate::typeset::style::Line;

/// What a still prepared off the loop is sent as in these tests: no
/// adapter makes it, so a draw that writes it took the prepared still.
const MARKED: &[u8] = b"TUFSS0VEIFNUSUxM";

/// The share at the default budget of pictures.
fn share() -> u64 {
    still_share(DEFAULT_IMAGE_BUDGET_MB * MEGABYTE as u64)
}

/// A picture of 20 × 40 pixels in `rgba`, as `p.png`.
fn picture(images: &mut Images, rgba: [u8; 4]) {
    let pixels = RgbaImage::from_pixel(20, 40, image::Rgba(rgba));
    images.insert("p.png", Ok(Source::Raster(pixels.into())));
}

/// `p.png` over 2 × 2 cells, the lines that place it, and the pictures.
fn shown() -> (Images, Placement, Vec<Line>) {
    let mut images = Images::new();
    picture(&mut images, [200, 0, 0, 255]);
    let placement = placed("p.png", 2, 2, Shows::Image);
    let lines = lines_of(&placement);
    (images, placement, lines)
}

/// A line of text, then the lines of `placement`: with the text alone in
/// view, the picture is near it.
fn lines_of(placement: &Placement) -> Vec<Line> {
    let placement = Rc::new(placement.clone());
    let rows = (0..placement.size.rows).map(|row| Line::image(Rc::clone(&placement), row));
    std::iter::once(Line::blank()).chain(rows).collect()
}

/// The still `job` lists for `place`, prepared as kitty would but with the
/// payload [`MARKED`].
fn marked(place: &Placement, job: &StillJob) -> ReadyStill {
    let (canvas, id) = super::super::still(job, &AtomicBool::new(false)).expect("no stop");
    let (width, height) = canvas.dimensions();
    ReadyStill {
        place: place.clone(),
        signature: job.signature(),
        id,
        still: PreparedStill {
            width,
            height,
            opaque: true,
            payload: MARKED.to_vec(),
        },
    }
}

/// An encoder that has listed the stills near the view of `lines` and
/// taken each as prepared with the payload [`MARKED`].
fn with_marked(images: &Images, lines: &[Line]) -> Encoder {
    let caps = caps();
    let mut encoder = Encoder::with(Sending::default(), &caps);
    let jobs = encoder.still_jobs(lines, 0..1, images, &caps);
    assert_eq!(jobs.len(), 1, "the picture near the view is listed");
    for (place, job) in &jobs {
        encoder.take_ready(marked(place, job), images, &caps);
    }
    encoder
}

/// Whether a sequence of `out` transmits the payload [`MARKED`].
fn sends_marked(out: &[u8]) -> bool {
    let marked = std::str::from_utf8(MARKED).unwrap();
    (sequences(out).iter())
        .any(|sequence| keys(sequence).contains("a=T") && sequence.contains(marked))
}

/// What a draw of `placement` from `images` writes on an encoder that has
/// prepared nothing.
fn made_on_the_loop(placement: &Placement, images: &Images) -> Vec<u8> {
    let caps = caps();
    let mut encoder = Encoder::with(Sending::default(), &caps);
    let mut out = Vec::new();
    encoder.id(placement, images, &caps, &mut out).unwrap();
    out
}

#[test]
fn a_page_whose_still_was_prepared_before_it_came_into_view_is_sent_with_it_at_its_first_draw() {
    let (images, placement, lines) = shown();
    let mut encoder = with_marked(&images, &lines);
    assert_eq!(encoder.ready_stills(), 1);
    let mut out = Vec::new();
    let id = encoder.id(&placement, &images, &caps(), &mut out).unwrap();
    assert!(sends_marked(&out), "{:?}", sequences(&out));
    // Under the id the loop would have given it, and let go once sent.
    let mut fresh = Encoder::with(Sending::default(), &caps());
    let loop_id = fresh.id(&placement, &images, &caps(), &mut Vec::new());
    assert_eq!(id, loop_id.unwrap());
    assert_eq!(encoder.ready_stills(), 0);
}

#[test]
fn a_reload_between_the_preparing_and_the_draw_sends_the_new_pixels() {
    for told in [false, true] {
        let (mut images, placement, lines) = shown();
        let mut encoder = with_marked(&images, &lines);
        // The file changed: the loader's new picture under the same key.
        picture(&mut images, [0, 0, 200, 255]);
        if told {
            encoder.changed();
        }
        let mut out = Vec::new();
        encoder.id(&placement, &images, &caps(), &mut out).unwrap();
        assert!(!sends_marked(&out), "told {told}");
        assert_eq!(out, made_on_the_loop(&placement, &images), "told {told}");
    }
}

#[test]
fn a_still_prepared_without_the_selection_frame_is_not_used_for_a_selected_placement() {
    let (images, placement, lines) = shown();
    let mut encoder = with_marked(&images, &lines);
    let mut selected = placement.clone();
    selected.frame = Some(Frame {
        color: crate::typeset::color::Color::Rgb(1, 2, 3),
        rows: 0..2,
        picture: None,
    });
    let mut out = Vec::new();
    encoder.id(&selected, &images, &caps(), &mut out).unwrap();
    assert!(!sends_marked(&out), "{:?}", sequences(&out));
    assert_eq!(out, made_on_the_loop(&selected, &images));
}

#[test]
fn a_still_that_comes_after_its_placement_was_sent_is_let_go() {
    let (images, placement, lines) = shown();
    let caps = caps();
    let mut encoder = Encoder::with(Sending::default(), &caps);
    let jobs = encoder.still_jobs(&lines, 0..1, &images, &caps);
    let (place, job) = jobs.first().expect("a still to prepare");
    // The loop drew it first.
    encoder
        .id(&placement, &images, &caps, &mut Vec::new())
        .unwrap();
    encoder.take_ready(marked(place, job), &images, &caps);
    assert_eq!(encoder.ready_stills(), 0);
    // And nothing is listed for it any more, so its task is stopped.
    assert!(encoder.still_jobs(&lines, 0..1, &images, &caps).is_empty());
}

#[test]
fn a_still_whose_placement_left_the_near_lines_is_let_go_and_no_longer_listed() {
    let (images, _, lines) = shown();
    let mut encoder = with_marked(&images, &lines);
    let text = [Line::blank()];
    assert!(encoder.still_jobs(&text, 0..1, &images, &caps()).is_empty());
    assert_eq!(encoder.ready_stills(), 0);
}

#[test]
fn a_still_whose_picture_was_evicted_is_let_go_and_no_longer_listed() {
    let (mut images, placement, lines) = shown();
    let mut encoder = with_marked(&images, &lines);
    images.evict(&ImageKey::from("p.png"));
    assert!(
        encoder
            .still_jobs(&lines, 0..1, &images, &caps())
            .is_empty()
    );
    assert_eq!(encoder.ready_stills(), 0);
    // One that comes after the eviction is let go as it comes.
    let (images, _, lines) = shown();
    let caps = caps();
    let mut encoder = Encoder::with(Sending::default(), &caps);
    let jobs = encoder.still_jobs(&lines, 0..1, &images, &caps);
    let ready = marked(&placement, &jobs[0].1);
    drop((images, jobs));
    encoder.take_ready(ready, &Images::new(), &caps);
    assert_eq!(encoder.ready_stills(), 0);
}

#[test]
fn a_still_made_from_something_else_than_what_its_placement_shows_is_let_go_as_it_comes() {
    let (images, _, lines) = shown();
    let caps = caps();
    let mut encoder = Encoder::with(Sending::default(), &caps);
    let jobs = encoder.still_jobs(&lines, 0..1, &images, &caps);
    let (place, job) = jobs.first().expect("a still to prepare");
    let other = StillJob {
        run: Some(7),
        ..job.clone()
    };
    encoder.take_ready(marked(place, &other), &images, &caps);
    assert_eq!(encoder.ready_stills(), 0);
}

#[test]
fn a_still_waiting_when_the_pixels_may_have_changed_is_let_go_though_the_picture_is_the_same() {
    let (images, placement, lines) = shown();
    let mut encoder = with_marked(&images, &lines);
    encoder.changed();
    assert_eq!(encoder.ready_stills(), 0);
    let mut out = Vec::new();
    encoder.id(&placement, &images, &caps(), &mut out).unwrap();
    assert!(!sends_marked(&out), "{:?}", sequences(&out));
    assert_eq!(out, made_on_the_loop(&placement, &images));
}

#[test]
fn a_picture_embedded_in_a_line_of_text_is_not_prepared_off_the_loop() {
    let (images, placement, _) = shown();
    let embed = crate::typeset::style::Embed::new(Rc::new(placement), 0, 2);
    let style = crate::typeset::style::Style::default();
    let mut text = Line::blank();
    (text.spans).push(crate::typeset::style::Span::embed("e", style, embed));
    let lines = [Line::blank(), text];
    let caps = caps();
    let mut encoder = Encoder::with(Sending::default(), &caps);
    assert!(encoder.still_jobs(&lines, 0..1, &images, &caps).is_empty());
}

/// `marked`, with its payload [`MARKED`] padded to `len` bytes.
fn marked_of(place: &Placement, job: &StillJob, len: usize) -> ReadyStill {
    let mut ready = marked(place, job);
    ready.still.payload.resize(len, 0);
    ready
}

/// `p.png` and `q.png` over 2 × 2 cells each, and the lines of `p.png`
/// then, farther from a view of the first line, those of `q.png`.
fn two_shown() -> (Images, [Placement; 2], Vec<Line>) {
    let mut images = Images::new();
    picture(&mut images, [200, 0, 0, 255]);
    let pixels = RgbaImage::from_pixel(20, 40, image::Rgba([0, 200, 0, 255]));
    images.insert("q.png", Ok(Source::Raster(pixels.into())));
    let near = placed("p.png", 2, 2, Shows::Image);
    let far = placed("q.png", 2, 2, Shows::Image);
    let mut lines = lines_of(&near);
    lines.push(Line::blank());
    lines.extend(lines_of(&far).into_iter().skip(1));
    (images, [near, far], lines)
}

#[test]
fn with_the_share_full_the_next_placement_is_not_listed_and_is_drawn_on_the_loop() {
    let (images, [near, far], lines) = two_shown();
    let caps = caps();
    let mut encoder = Encoder::with(Sending::default(), &caps);
    let jobs = encoder.still_jobs(&lines, 0..1, &images, &caps);
    assert_eq!(jobs.len(), 2, "both are listed while there is room");
    let (place, job) = jobs.iter().find(|(place, _)| *place == near).unwrap();
    let full = share() as usize;
    encoder.take_ready(marked_of(place, job, full), &images, &caps);
    assert_eq!(encoder.ready_bytes(), share());
    let jobs = encoder.still_jobs(&lines, 0..1, &images, &caps);
    assert!(jobs.is_empty(), "{:?}", jobs.len());
    let mut out = Vec::new();
    encoder.id(&far, &images, &caps, &mut out).unwrap();
    assert_eq!(out, made_on_the_loop(&far, &images));
    assert!(!sends_marked(&out));
}

#[test]
fn the_farthest_prepared_still_is_let_go_first() {
    let (images, [near, far], lines) = two_shown();
    let caps = caps();
    let mut encoder = Encoder::with(Sending::default(), &caps);
    let jobs = encoder.still_jobs(&lines, 0..1, &images, &caps);
    let half = share() as usize / 2 + 1;
    // The farther comes first, the nearer after it, and the two are over
    // the share together.
    for want in [&far, &near] {
        let (place, job) = jobs.iter().find(|(place, _)| place == want).unwrap();
        encoder.take_ready(marked_of(place, job, half), &images, &caps);
    }
    assert_eq!(encoder.ready_stills(), 1);
    assert_eq!(encoder.ready_bytes(), half as u64);
    // It is not listed again while the share has no room for it.
    assert!(encoder.still_jobs(&lines, 0..1, &images, &caps).is_empty());
    let mut out = Vec::new();
    encoder.id(&near, &images, &caps, &mut out).unwrap();
    assert!(sends_marked(&out), "the nearer one is kept");
    let mut out = Vec::new();
    encoder.id(&far, &images, &caps, &mut out).unwrap();
    assert!(!sends_marked(&out), "the farther one is let go");
}

#[test]
fn of_three_the_farthest_goes_first_and_then_the_next_farthest() {
    let (images, [near, middle, far], lines, _) = three_shown();
    let caps = caps();
    let mut encoder = Encoder::with(Sending::default(), &caps);
    let jobs = encoder.still_jobs(&lines, 0..1, &images, &caps);
    let limit = share() as usize;
    // Held in this order, the farthest 1/8 and the middle 1/2 fit the
    // share; the nearest, 3/4, takes it past the share, so the farthest
    // goes, which is not enough, and then the middle one.
    for (want, len) in [
        (&far, limit / 8),
        (&middle, limit / 2),
        (&near, limit / 4 * 3),
    ] {
        let (place, job) = jobs.iter().find(|(place, _)| place == want).unwrap();
        encoder.take_ready(marked_of(place, job, len), &images, &caps);
    }
    assert_eq!(encoder.ready_stills(), 1);
    assert_eq!(encoder.ready_bytes(), (limit / 4 * 3) as u64);
    let mut out = Vec::new();
    encoder.id(&near, &images, &caps, &mut out).unwrap();
    assert!(sends_marked(&out), "the nearest one is kept");
    for place in [&middle, &far] {
        let mut out = Vec::new();
        encoder.id(place, &images, &caps, &mut out).unwrap();
        assert!(!sends_marked(&out), "{place:?} is let go");
    }
}

/// `p.png`, `q.png` and `r.png` over 2 × 2 cells each, the lines of the
/// three one after the other, and the lines of the last two alone.
fn three_shown() -> (Images, [Placement; 3], Vec<Line>, Vec<Line>) {
    let mut images = Images::new();
    let mut places = Vec::new();
    for (i, name) in ["p.png", "q.png", "r.png"].into_iter().enumerate() {
        let pixels = RgbaImage::from_pixel(20, 40, image::Rgba([i as u8 * 90, 0, 0, 255]));
        images.insert(name, Ok(Source::Raster(pixels.into())));
        places.push(placed(name, 2, 2, Shows::Image));
    }
    let after = |places: &[Placement]| {
        let mut lines = vec![Line::blank()];
        for place in places {
            lines.extend(lines_of(place).into_iter().skip(1));
            lines.push(Line::blank());
        }
        lines
    };
    let (all, rest) = (after(&places), after(&places[1..]));
    let [near, middle, far] = <[Placement; 3]>::try_from(places).unwrap();
    (images, [near, middle, far], all, rest)
}

/// Takes the still of `want` from `jobs`, `megabytes` of it, as prepared.
fn take_of(
    (images, encoder): (&Images, &mut Encoder),
    jobs: &[(Placement, StillJob)],
    want: &Placement,
    megabytes: usize,
) {
    let (place, job) = jobs.iter().find(|(place, _)| place == want).unwrap();
    let ready = marked_of(place, job, megabytes * 1_000_000);
    encoder.take_ready(ready, images, &caps());
}

/// An encoder that holds 10 MB for the first of the three placements, 20 MB
/// for the second, and has refused the third, 5 MB, which was over the share.
fn with_the_far_one_refused() -> (Encoder, Images, [Placement; 3], Vec<Line>) {
    let (images, places, lines, rest) = three_shown();
    let caps = caps();
    let mut encoder = Encoder::with(Sending::default(), &caps);
    let jobs = encoder.still_jobs(&lines, 0..1, &images, &caps);
    assert_eq!(jobs.len(), 3);
    take_of((&images, &mut encoder), &jobs, &places[0], 10);
    let jobs = encoder.still_jobs(&lines, 0..1, &images, &caps);
    assert_eq!(jobs.len(), 2);
    take_of((&images, &mut encoder), &jobs, &places[1], 20);
    take_of((&images, &mut encoder), &jobs, &places[2], 5);
    assert_eq!(
        encoder.ready_bytes(),
        30_000_000,
        "35 MB are over the share"
    );
    (encoder, images, places, rest)
}

#[test]
fn a_refused_placement_is_listed_again_when_room_comes_after_a_draw() {
    let (mut encoder, images, [near, _, far], _) = with_the_far_one_refused();
    let caps = caps();
    // The draw sends the nearest still: 20 MB are held, 12 MB are free.
    let mut out = Vec::new();
    encoder.id(&near, &images, &caps, &mut out).unwrap();
    assert!(sends_marked(&out));
    assert_eq!(encoder.ready_bytes(), 20_000_000);
    let (_, _, lines, _) = three_shown();
    let jobs = encoder.still_jobs(&lines, 0..1, &images, &caps);
    let listed: Vec<&Placement> = jobs.iter().map(|(place, _)| place).collect();
    assert_eq!(listed, [&far], "far not relisted");
}

#[test]
fn a_refused_placement_is_listed_again_when_a_waiting_still_is_not_listed_any_more() {
    let (mut encoder, images, [_, _, far], rest) = with_the_far_one_refused();
    let caps = caps();
    // The first placement left the view: its 10 MB are let go.
    let jobs = encoder.still_jobs(&rest, 0..1, &images, &caps);
    assert_eq!(encoder.ready_bytes(), 20_000_000);
    let listed: Vec<&Placement> = jobs.iter().map(|(place, _)| place).collect();
    assert_eq!(listed, [&far], "far not relisted");
}

#[test]
fn the_share_is_an_eighth_of_the_default_budget_in_bytes() {
    let budget = DEFAULT_IMAGE_BUDGET_MB * MEGABYTE as u64;
    assert_eq!(share() * 8, budget);
    assert_eq!(share(), 32_000_000);
}

#[test]
fn the_share_is_up_to_32_mb_and_never_more_than_an_eighth_of_the_budget() {
    let mb = |megabytes: u64| megabytes * MEGABYTE as u64;
    assert_eq!(still_share(mb(16)), mb(2));
    assert_eq!(still_share(mb(64)), mb(8));
    assert_eq!(still_share(mb(256)), mb(32));
    assert_eq!(still_share(mb(4000)), mb(32));
}

#[test]
fn at_a_small_budget_the_next_placement_past_the_share_is_drawn_on_the_loop() {
    let (images, [near, far], lines) = two_shown();
    let caps = caps();
    let mut encoder = Encoder::with(Sending::default(), &caps);
    encoder.size_still_share(16 * MEGABYTE as u64);
    let jobs = encoder.still_jobs(&lines, 0..1, &images, &caps);
    assert_eq!(jobs.len(), 2, "both are listed while there is room");
    take_of((&images, &mut encoder), &jobs, &near, 2);
    assert_eq!(encoder.ready_bytes(), 2_000_000, "the share is 2 MB");
    assert!(encoder.still_jobs(&lines, 0..1, &images, &caps).is_empty());
    let mut out = Vec::new();
    encoder.id(&far, &images, &caps, &mut out).unwrap();
    assert_eq!(out, made_on_the_loop(&far, &images));
}

/// An encoder at a budget whose share is 2 MB that holds 1 MB for the
/// first of two placements and has refused the second, of 3 MB, which no
/// room can hold.
fn with_a_still_too_big_for_the_share() -> (Encoder, Images, [Placement; 2], Vec<Line>) {
    let (images, [near, far], lines) = two_shown();
    let caps = caps();
    let mut encoder = Encoder::with(Sending::default(), &caps);
    encoder.size_still_share(16 * MEGABYTE as u64);
    let jobs = encoder.still_jobs(&lines, 0..1, &images, &caps);
    take_of((&images, &mut encoder), &jobs, &near, 1);
    take_of((&images, &mut encoder), &jobs, &far, 3);
    assert_eq!(encoder.ready_bytes(), 1_000_000, "the far one is refused");
    (encoder, images, [near, far], lines)
}

#[test]
fn a_still_too_big_for_the_share_is_not_listed_again_though_every_draw_sends() {
    let (mut encoder, images, [near, _], lines) = with_a_still_too_big_for_the_share();
    let caps = caps();
    // The draw sends the still that waits: a still left the share.
    let mut out = Vec::new();
    encoder.id(&near, &images, &caps, &mut out).unwrap();
    assert!(sends_marked(&out));
    assert_eq!(encoder.ready_bytes(), 0);
    let jobs = encoder.still_jobs(&lines, 0..1, &images, &caps);
    assert!(jobs.is_empty(), "listed again: {}", jobs.len());
}

#[test]
fn a_refused_still_is_listed_again_when_the_pixels_may_have_changed() {
    let (mut encoder, images, [_, far], lines) = with_a_still_too_big_for_the_share();
    let caps = caps();
    encoder.changed();
    let jobs = encoder.still_jobs(&lines, 0..1, &images, &caps);
    assert!(
        jobs.iter().any(|(place, _)| *place == far),
        "far listed again"
    );
}

#[test]
fn a_refused_still_is_listed_when_it_fits_the_room_a_still_leaves() {
    let (images, [near, far], lines) = two_shown();
    let caps = caps();
    let mut encoder = Encoder::with(Sending::default(), &caps);
    encoder.size_still_share(16 * MEGABYTE as u64);
    let jobs = encoder.still_jobs(&lines, 0..1, &images, &caps);
    take_of((&images, &mut encoder), &jobs, &near, 1);
    take_of((&images, &mut encoder), &jobs, &far, 2);
    assert_eq!(encoder.ready_bytes(), 1_000_000, "the far one is refused");
    let listed = |encoder: &mut Encoder| {
        let jobs = encoder.still_jobs(&lines, 0..1, &images, &caps);
        jobs.iter().any(|(place, _)| *place == far)
    };
    assert!(!listed(&mut encoder), "1 MB of room, 2 MB needed");
    // The nearest still is sent: the 2 MB of room are free.
    let mut out = Vec::new();
    encoder.id(&near, &images, &caps, &mut out).unwrap();
    assert!(listed(&mut encoder), "room came");
}

#[test]
fn a_still_that_failed_is_not_listed_again_until_the_pixels_may_have_changed() {
    let (images, placement, lines) = shown();
    let caps = caps();
    let mut encoder = Encoder::with(Sending::default(), &caps);
    assert_eq!(encoder.still_jobs(&lines, 0..1, &images, &caps).len(), 1);
    encoder.still_failed(placement.clone());
    let jobs = encoder.still_jobs(&lines, 0..1, &images, &caps);
    assert!(jobs.is_empty(), "listed again: {}", jobs.len());
    // A reload may make it again.
    encoder.changed();
    assert_eq!(encoder.still_jobs(&lines, 0..1, &images, &caps).len(), 1);
    // As may coming near again after it left the near lines.
    encoder.still_failed(placement);
    let text = [Line::blank()];
    assert!(encoder.still_jobs(&text, 0..1, &images, &caps).is_empty());
    assert_eq!(encoder.still_jobs(&lines, 0..1, &images, &caps).len(), 1);
}

/// An encoder that has listed the still of `p.png`, near the view of
/// `lines`, to prepare off the loop, where it is under way.
fn listed(images: &Images, lines: &[Line]) -> Encoder {
    let caps = caps();
    let mut encoder = Encoder::with(Sending::default(), &caps);
    let jobs = encoder.still_jobs(lines, 0..1, images, &caps);
    assert_eq!(jobs.len(), 1, "the picture near the view is listed");
    encoder
}

#[test]
fn a_first_showing_waits_while_its_still_is_under_way_and_not_once_it_came() {
    let (images, placement, lines) = shown();
    let caps = caps();
    let mut encoder = listed(&images, &lines);
    encoder.start_frame();
    assert!(!encoder.waited());
    assert!(encoder.waits_for_still(&placement));
    assert!(encoder.waited(), "the loop looks for it within a frame");
    let jobs = encoder.still_jobs(&lines, 0..1, &images, &caps);
    encoder.take_ready(marked(&placement, &jobs[0].1), &images, &caps);
    encoder.start_frame();
    assert!(!encoder.waits_for_still(&placement));
    assert!(!encoder.waited());
}

#[test]
fn a_still_that_failed_or_was_never_listed_does_not_wait() {
    let (images, placement, lines) = shown();
    let mut encoder = listed(&images, &lines);
    encoder.still_failed(placement.clone());
    assert!(!encoder.waits_for_still(&placement), "failed");
    // As kiri prints without the pager: nothing is listed.
    let mut printing = Encoder::with(Sending::default(), &caps());
    assert!(!printing.waits_for_still(&placement), "printed");
}

#[test]
fn with_the_share_full_a_first_showing_does_not_wait() {
    let (images, [near, far], lines) = two_shown();
    let caps = caps();
    let mut encoder = Encoder::with(Sending::default(), &caps);
    let jobs = encoder.still_jobs(&lines, 0..1, &images, &caps);
    assert!(encoder.waits_for_still(&far), "under way");
    let (place, job) = jobs.iter().find(|(place, _)| *place == near).unwrap();
    let full = share() as usize;
    encoder.take_ready(marked_of(place, job, full), &images, &caps);
    assert!(encoder.still_jobs(&lines, 0..1, &images, &caps).is_empty());
    assert!(!encoder.waits_for_still(&far));
}

/// `placement` as a resize or a selection shows it: at another size, or
/// with the selection frame round it.
fn shown_anew(placement: &Placement, selected: bool) -> Placement {
    let mut anew = placement.clone();
    match selected {
        true => {
            anew.frame = Some(Frame {
                color: crate::typeset::color::Color::Rgb(1, 2, 3),
                rows: 0..2,
                picture: None,
            });
        }
        false => anew.size.columns += 1,
    }
    anew
}

#[test]
fn a_picture_the_terminal_holds_does_not_wait_when_resized_or_selected() {
    for selected in [false, true] {
        let (images, placement, _) = shown();
        let caps = caps();
        let mut encoder = Encoder::with(Sending::default(), &caps);
        encoder
            .id(&placement, &images, &caps, &mut Vec::new())
            .unwrap();
        let anew = shown_anew(&placement, selected);
        let lines = lines_of(&anew);
        // A new layout, whose first frame draws it.
        encoder.keep(&lines, &caps);
        encoder.start_frame();
        let jobs = encoder.still_jobs(&lines, 0..1, &images, &caps);
        assert_eq!(jobs.len(), 1, "selected {selected}");
        assert!(!encoder.waits_for_still(&anew), "selected {selected}");
    }
}

#[test]
fn a_picture_back_after_a_delete_or_a_loss_waits_as_a_first_showing() {
    for how in ["budget", "lost", "lost away"] {
        let (images, placement, lines) = shown();
        let mut caps = caps();
        if how == "lost away" {
            caps.carrier = crate::typeset::caps::Carrier::tmux();
        }
        let mut encoder = Encoder::with(Sending::default(), &caps);
        let mut out = Vec::new();
        encoder.id(&placement, &images, &caps, &mut out).unwrap();
        match how {
            "budget" => {
                // Far from the view, past a budget of one byte.
                encoder.set_budget(Some(1));
                encoder.start_frame();
                encoder.start_frame();
                encoder.delete_unused(&mut out).unwrap();
                assert_eq!(encoder.image_bytes(), 0, "deleted");
            }
            "lost" => encoder.lost(),
            _ => {
                encoder
                    .ask_waiting(Instant::now(), &mut Vec::new())
                    .unwrap();
                assert!(encoder.lost_away());
            }
        }
        encoder.start_frame();
        let jobs = encoder.still_jobs(&lines, 0..1, &images, &caps);
        assert_eq!(jobs.len(), 1, "{how}");
        assert!(encoder.waits_for_still(&placement), "{how}");
    }
}

#[test]
fn a_picture_one_of_whose_stills_is_deleted_while_another_is_held_does_not_wait() {
    let (images, placement, lines) = shown();
    let caps = caps();
    let mut encoder = Encoder::with(Sending::default(), &caps);
    let selected = shown_anew(&placement, true);
    for shown in [&placement, &selected] {
        encoder.id(shown, &images, &caps, &mut Vec::new()).unwrap();
    }
    // A layout without the selection: its still is deleted.
    encoder.keep(&lines, &caps);
    encoder.start_frame();
    let mut out = Vec::new();
    encoder.delete_unused(&mut out).unwrap();
    assert!(String::from_utf8_lossy(&out).contains("a=d"), "{out:?}");
    let selected_lines = lines_of(&selected);
    let jobs = encoder.still_jobs(&selected_lines, 0..1, &images, &caps);
    assert_eq!(jobs.len(), 1);
    assert!(!encoder.waits_for_still(&selected));
}

#[test]
fn a_picture_whose_resized_still_the_budget_deleted_waits_as_a_first_showing() {
    let (images, placement, lines) = shown();
    let caps = caps();
    let taller = Capabilities {
        cell_pixels: Some((10, 25)),
        ..caps.clone()
    };
    let mut encoder = Encoder::with(Sending::default(), &caps);
    let mut out = Vec::new();
    let old = encoder.id(&placement, &images, &caps, &mut out).unwrap();
    // The window's cells grow: the still is scaled anew, and the old one
    // deleted at once.
    out.clear();
    let new = encoder.id(&placement, &images, &taller, &mut out).unwrap();
    assert_ne!(old, new);
    assert!(String::from_utf8_lossy(&out).contains("a=d"), "{out:?}");
    // Far from the view, past a budget of one byte.
    encoder.set_budget(Some(1));
    encoder.start_frame();
    encoder.start_frame();
    encoder.delete_unused(&mut out).unwrap();
    assert_eq!(encoder.image_bytes(), 0, "deleted");
    encoder.start_frame();
    let jobs = encoder.still_jobs(&lines, 0..1, &images, &taller);
    assert_eq!(jobs.len(), 1);
    assert!(encoder.waits_for_still(&placement));
}

#[test]
fn a_still_made_with_the_stop_flag_set_gives_nothing() {
    let (images, _, lines) = shown();
    let caps = caps();
    let mut encoder = Encoder::with(Sending::default(), &caps);
    let jobs = encoder.still_jobs(&lines, 0..1, &images, &caps);
    let (_, job) = jobs.first().expect("a still to prepare");
    assert!(super::super::still(job, &AtomicBool::new(true)).is_none());
}

/// A page of a PDF as the worker draws it, a picture of its height, and the
/// placement of its box (the picture and the strip under it) with the lines
/// that place it near the view.
fn page_shown() -> (Images, Placement, Vec<Line>, usize) {
    use crate::typeset::images::size::{PageRoom, fitted_height, page_fit};
    use crate::typeset::model::PdfPage;
    let page = PdfPage::new(1, 600.0, 300.0);
    let room = PageRoom {
        cell: (10, 20),
        columns: 80,
        rows: 24,
        zoom: 100,
    };
    let fit = page_fit(page.points(), room).unwrap();
    let key = ImageKey::page(&page, room);
    let ImageKey::Page { width, .. } = key else {
        unreachable!()
    };
    let picture = fitted_height(page.points(), width) as usize;
    let pixels = RgbaImage::from_pixel(width, picture as u32, image::Rgba([9, 9, 9, 255]));
    let mut images = Images::new();
    images.insert(key.clone(), Ok(Source::Raster(pixels.into())));
    let placement = Placement::block(key, fit.size, Shows::Image);
    let lines = lines_of(&placement);
    (images, placement, lines, picture)
}

#[test]
fn a_page_prepared_off_the_loop_has_a_clear_strip_and_the_loops_identity() {
    use crate::typeset::images::size::page_strip;
    let (images, placement, lines, picture) = page_shown();
    let caps = caps();
    let mut encoder = Encoder::with(Sending::default(), &caps);
    let jobs = encoder.still_jobs(&lines, 0..1, &images, &caps);
    assert_eq!(jobs.len(), 1, "the page near the view is listed");
    let (_, job) = &jobs[0];
    let (canvas, id) = super::super::still(job, &AtomicBool::new(false)).expect("no stop");
    let x = canvas.width() / 2;
    assert_eq!(
        canvas.get_pixel(x, picture as u32 - 1)[3],
        255,
        "the picture"
    );
    let strip = page_strip(20) as usize;
    for y in picture..picture + strip {
        assert_eq!(canvas.get_pixel(x, y as u32)[3], 0, "row {y} of the strip");
    }
    let mut fresh = Encoder::with(Sending::default(), &caps);
    let loop_id = fresh
        .id(&placement, &images, &caps, &mut Vec::new())
        .unwrap();
    assert_eq!(id, loop_id, "the still is the one the loop draws");
}

#[test]
fn a_page_with_links_has_their_frames_the_same_off_the_loop_and_on_it() {
    use crate::typeset::images::size::LinkFrameBox;
    let (images, plain, _, _) = page_shown();
    let frame = LinkFrameBox {
        at: (100, 40),
        size: (100, 24),
        line: 2,
        colour: [200, 0, 0],
    };
    let placement = Placement {
        link_frames: [frame].into(),
        ..plain.clone()
    };
    let lines = lines_of(&placement);
    let caps = caps();
    let mut encoder = Encoder::with(Sending::default(), &caps);
    let jobs = encoder.still_jobs(&lines, 0..1, &images, &caps);
    let (_, job) = &jobs[0];
    let (canvas, id) = super::super::still(job, &AtomicBool::new(false)).expect("no stop");
    assert_eq!(canvas.get_pixel(100, 40).0, [200, 0, 0, 255]);
    assert_eq!(canvas.get_pixel(199, 63).0, [200, 0, 0, 255]);
    assert_eq!(canvas.get_pixel(150, 52).0, [9, 9, 9, 255], "inside");
    let mut fresh = Encoder::with(Sending::default(), &caps);
    let mut on_loop = |placement: &Placement| {
        fresh
            .id(placement, &images, &caps, &mut Vec::new())
            .unwrap()
    };
    assert_eq!(on_loop(&placement), id, "both ways give one picture");
    assert_ne!(on_loop(&plain), id);
}
