//! The pager's side of animated images and of the pictures built off the loop:
//! what the loop does with the animations the state engine decided on.
//!
//! The state engine's part is in `src/session/animation.rs`. This tells the
//! encoder who plays them, carries out the commands it gives for a terminal
//! that plays frames itself, and has the frames of a picture that starts
//! built: all at once for a terminal that plays them, a piece at a time for
//! what kiri plays itself, which starts with the first frame.
//!
//! Each draw also has the stills of the pictures near the view prepared off
//! the loop (`src/load/stills.rs`), and hands those that came to the encoder,
//! which sends one as it was prepared when it draws its placement
//! (`take_stills`, in `poll` and at the start of `draw`). A picture's first
//! showing waits empty for its still; a poll that takes a still while one
//! waits has the frame drawn again.
//!
//! The loop has the state engine's `Animator` start with the number of
//! plays the setting `animation_plays` allows, takes the animations among
//! the lines of each layout and has the encoder send them as the terminal
//! is to play them, and carries out the commands that replay and stop an
//! animation. After each layout it also replaces the notes the layout left
//! in the warnings (`State::note`).
//!
//! Where the terminal is asked after each frame of an animation whether it
//! has handled it (sixel), the loop counts each answer as owed, makes the
//! next frame wait for it. Before the pager quits it reads the answers still
//! owed, those for images and for the size of the cells too (`read_owed`).

use std::io::{self, Write};
use std::ops::Range;

use super::{Terminal, Tools};
use crate::images::Loads;
use crate::load::{Delivery, Fresh, Still};
use crate::present::encoder::{Command, Encoder, Near};
use crate::present::keys::Key;
use crate::present::output::{AfterFrame, Writer};
use crate::present::presenter::Presenter;
use crate::session::animation::{self, ANSWER_WAIT, Pacing};
use crate::session::eviction;
use crate::session::frame::Frame;
use crate::session::state::State;
use crate::session::step::{Msg, Pager};
use crate::typeset::caps::{Capabilities, Playback};
use crate::typeset::images::ImageKey;
use crate::typeset::images::build::FramesJob;
use crate::typeset::images::size::Placement;
use crate::typeset::style::Line;

/// How many screens above the view the budget of image memory keeps images.
const KEPT_BEHIND: usize = 1;

/// How many screens below the view it keeps them: readers scroll towards
/// the end more often than back. Two screens are 2 × the window's rows in
/// lines; `layouts::NEAR` is how far, in lines, the pager lays out round
/// the view, 256 each way, and these stay within it up to a window of 128
/// rows. Further out, lines that are only measured place no images.
const KEPT_AHEAD: usize = 2;

/// The lines of a document of `total` lines that are near a view of `rows`
/// rows, where `visible` are on the screen: [`KEPT_BEHIND`] screens above
/// it to [`KEPT_AHEAD`] below it, clamped to the document.
fn near_span(visible: &Range<usize>, rows: usize, total: usize) -> Range<usize> {
    let start = visible.start.saturating_sub(KEPT_BEHIND * rows);
    start..visible.end.saturating_add(KEPT_AHEAD * rows).min(total)
}

/// Has `state` animate on a terminal with `caps`, as `pacing` says.
pub(super) fn begin(state: &mut State, pacing: Pacing, caps: &Capabilities) {
    state.pacing = (pacing, caps.playback == Playback::Redraw);
    state.document_mut().animation = state.animator();
}

/// Takes the animations among the images of the new `lines`, and has the
/// encoder send them as `state` says they play; what the layout says of the
/// pictures it leaves on their first frame is taken for the documents
/// numbered `numbers`, which are the view on top's.
pub(super) fn plan<T: super::Terminal>(
    tools: &mut Tools<'_, '_, '_, T>,
    state: &mut State,
    (lines, numbers): (&[Line], std::ops::Range<usize>),
) {
    let inputs = &*tools.inputs;
    let playback = inputs.caps.playback;
    let clips = match playback {
        Playback::None => Default::default(),
        _ => animation::clips(lines, &inputs.images),
    };
    state.document_mut().animation.know(clips);
    let now = tools.terminal.now();
    told(&tools.inputs.images, state, numbers, now);
}

/// What the layout left on its first frame, told like any image warning, in
/// place of what the layout before said: for the documents numbered
/// `numbers`. A layout that goes on while it is shown has all it leaves
/// only when it is whole.
pub(super) fn told(
    images: &crate::images::Images,
    state: &mut State,
    numbers: std::ops::Range<usize>,
    now: std::time::Instant,
) {
    let notes = images.notes_in(numbers);
    let notes = notes.into_iter().map(|(_, note)| note);
    state.document_mut().note(notes.collect(), now);
}

/// Carries out `commands`: tells the terminal what they say, and flushes;
/// has the frames of a picture built in `source`'s loads, or the build
/// stopped. The frames are built with the pictures' `marks` as they are
/// now, after the press that gave the commands. A picture that is shown at no
/// place drawn yet, as after a scroll the draw has not followed, is put in
/// the state's `deferred` to be built after the draw.
pub(super) fn carry(
    commands: &[Command],
    pager: &mut Pager,
    writer: &mut Writer,
    source: &mut super::Origin<'_, '_>,
    out: &mut impl Write,
) -> io::Result<()> {
    writer.show_marks(pager.state.document().animation.marks(pager.now()));
    let redraw = pager.state.document().animation.redraws();
    let deferred = &mut pager.state.document_mut().deferred;
    for command in commands {
        match command {
            Command::Build(picture) => {
                deferred.retain(|key| key != picture);
                let jobs = writer.frame_jobs(picture);
                match jobs.is_empty() {
                    true => deferred.push(picture.clone()),
                    false => start_build(source, picture.clone(), jobs, writer, redraw),
                }
            }
            Command::Cancel(picture) => {
                deferred.retain(|key| key != picture);
                source.loads.cancel_build(picture);
            }
            command => writer.control(command, out)?,
        }
    }
    out.flush()
}

/// Stops what the animations of a view that was covered were doing:
/// tells the terminal what `commands` say, and stops the builds they
/// cancel. It is for a writer made after the view was covered.
pub(super) fn stop_below(
    commands: Vec<Command>,
    writer: &mut Writer,
    source: &mut super::Origin<'_, '_>,
    out: &mut impl Write,
) -> io::Result<()> {
    if commands.is_empty() {
        return Ok(());
    }
    for command in commands {
        match command {
            Command::Build(_) => {}
            Command::Cancel(picture) => source.loads.cancel_build(&picture),
            command => writer.control(&command, out)?,
        }
    }
    out.flush()
}

/// Takes what loads have come, and the frames that were built: the
/// frames go to the encoder, and the message tells which pictures they are
/// of, with whether they could be built.
pub(super) fn poll(source: &mut super::Origin<'_, '_>, writer: &mut Writer) -> Msg {
    source.arrived.extend(source.loads.poll());
    // A still that came for a placement in view that waits for it is drawn.
    let stills = take_stills(source.loads, writer) && writer.waiting();
    source.prepared = writer.prepared_bytes();
    // Pictures over the budget end the round as pictures that came do.
    let came = !source.arrived.is_empty() || std::mem::take(&mut source.lets_go);
    let mut built = Vec::new();
    for finished in source.loads.poll_builds() {
        for (placement, frames) in finished.frames {
            writer.install_frames(placement, finished.picture.clone(), frames);
        }
        built.push((finished.picture, finished.ok));
    }
    // What kiri plays itself comes a piece at a time, from the first frame.
    let (fresh, there) = source.loads.poll_frames();
    for fresh in fresh {
        let Fresh {
            picture,
            place,
            signature,
            at,
            frames,
            slices,
        } = fresh;
        writer.append_frames(place, picture, signature, at, frames, slices);
    }
    Msg::Loads {
        came,
        built,
        there,
        stills,
    }
}

/// Hands the stills that `loads` prepared off the loop, and that have come,
/// to `writer`'s encoder, which sends each when it draws its placement, and
/// tells it those that failed. Whether any came.
fn take_stills(loads: &mut Loads, writer: &mut Writer) -> bool {
    let came = loads.poll_stills();
    let any = !came.is_empty();
    for still in came {
        match still {
            Still::Ready(ready) => writer.take_ready(ready),
            Still::Failed(place) => writer.still_failed(place),
        }
    }
    any
}

/// A draw's work on the stills prepared off the loop, with `near` the lines
/// near the view: takes those that came, tells `writer` what is near, has
/// `loads` prepare the stills of the placements near the view that `writer`
/// lists and stop those it no longer lists, and takes again those that a
/// lane made at once.
fn prepare_stills(loads: &mut Loads, writer: &mut Writer, near: Near<'_>) {
    take_stills(loads, writer);
    writer.near(std::slice::from_ref(&near));
    let jobs = writer.still_jobs(near.lines, near.visible);
    loads.want_stills(jobs, writer.preparing_still());
    take_stills(loads, writer);
}

/// Has `source`'s loads build the frames of `picture` from `jobs`: a piece
/// at a time when kiri plays the frames itself (`redraw`), so that it plays
/// from the first; otherwise all at once, for a terminal that plays them.
/// Where the adapter slices ahead, the build does it too.
fn start_build(
    source: &mut super::Origin<'_, '_>,
    picture: ImageKey,
    jobs: Vec<(Placement, FramesJob)>,
    writer: &Writer,
    redraw: bool,
) {
    let delivery = match redraw {
        true => Delivery::Pieces,
        false => Delivery::Whole,
    };
    // What the adapter makes of the frames' rows is made on the same thread,
    // after the frames.
    let ahead = writer.preparing(&jobs);
    source.loads.build_as(picture, jobs, delivery, &ahead);
}

/// Draws `frame` with the animations on the frames they are on. After it,
/// an animation that was sent anew stands on its first frame, whatever it
/// was doing, and is told to go on. The frames of the pictures that waited
/// for this draw are built in `source`'s loads. The stills prepared off the
/// loop that came are taken before the draw, and those of the pictures near
/// the view are started; those that a lane makes at once are taken for this
/// draw too.
pub(super) fn draw(
    frame: &Frame,
    pager: &mut Pager,
    (writer, presenter): (&mut Writer, &mut Presenter),
    source: &mut super::Origin<'_, '_>,
    out: &mut impl Terminal,
) -> io::Result<()> {
    let now = pager.now();
    writer.show_marks(pager.state.document().animation.marks(now));
    writer.show_frames(pager.state.document().animation.frames(now));
    let scene = frame.scene(pager.layout.view.rows(), pager.layout.window());
    // The document's area is the one with images today.
    let (lines, view) = (pager.layout.lines, &pager.layout.view);
    let visible = view.visible();
    let span = near_span(&visible, view.rows(), lines.len());
    let shifted = visible.start.saturating_sub(span.start)..visible.end.saturating_sub(span.start);
    let near = Near {
        lines: &lines[span],
        visible: shifted,
        drawn: &frame.lines,
    };
    prepare_stills(source.loads, writer, near);
    // The pictures in view were shown now, which the budget of decoded
    // pictures lets go of last.
    writer.images().touch(eviction::in_view(lines, visible));
    out.drew(&scene, &|line| writer.rows(line));
    out.holds(writer.images(), &|| source.copies());
    presenter.view_at(pager.layout.view.top(), pager.layout.lines, |line| {
        writer.rows(line)
    });
    presenter.present(&scene, writer, out)?;
    // The answer to the query after a frame is read among the keys; the
    // next frame waits for it.
    let asked = writer.ask_after_frame(out)?;
    if asked != AfterFrame::Nothing {
        pager.state.decoder.owe_report(now);
    }
    if asked == AfterFrame::Frame {
        pager.state.document_mut().animation.asked(now);
    }
    for key in writer.take_fresh() {
        for command in pager.state.document_mut().animation.sent(&key, now) {
            writer.control(&command, out)?;
        }
    }
    // The stills sent are let go, and the budget weighs those that wait.
    source.prepared = writer.prepared_bytes();
    let redraw = pager.state.document().animation.redraws();
    build_deferred(
        &mut pager.state.document_mut().deferred,
        writer,
        source,
        redraw,
    );
    Ok(())
}

/// Reads every answer the terminal still owes before it is another
/// program's, as when the pager quits, or the answers would reach that
/// program as keys typed: `^[[12;1R` at the shell's prompt. They are the
/// answers to the queries after frames, for the size of the cells and for
/// the images `encoder` checked, which are waited for as long as one is
/// owed, for [`ANSWER_WAIT`] at most. Images that an answer lets go of are
/// deleted, which the caller flushes.
///
/// The size of the cells is kept in `pager` for the next layout. Keys typed
/// meanwhile go unheeded. A read or a write that fails, as when a signal
/// came, ends the wait: the caller meets it again.
pub(super) fn read_owed(pager: &mut Pager, encoder: &mut Encoder, terminal: &mut impl Terminal) {
    let end = terminal.now() + ANSWER_WAIT;
    while pager.state.decoder.owed_at(terminal.now()) > 0 || encoder.owes_answers(terminal.now()) {
        let left = end.saturating_duration_since(terminal.now());
        if left.is_zero() {
            break;
        }
        let Ok(bytes) = terminal.read(left) else {
            break;
        };
        let keys = pager.state.decoder.keys(&bytes);
        pager.state.keep_answer(&keys);
        for key in keys {
            match key {
                Key::Checked(id, _) => encoder.answered(id),
                Key::CursorReport { owed: 0 } if encoder.cells_taken(terminal).is_err() => return,
                _ => {}
            }
        }
    }
}

/// Builds the frames of the pictures that waited for a draw, now that
/// `writer` has the places drawn: with no place still, the build comes to
/// nothing, as one that was never deferred does.
fn build_deferred(
    deferred: &mut Vec<ImageKey>,
    writer: &mut Writer,
    source: &mut super::Origin<'_, '_>,
    redraw: bool,
) {
    for picture in std::mem::take(deferred) {
        let jobs = writer.frame_jobs(&picture);
        start_build(source, picture, jobs, writer, redraw);
    }
}

#[cfg(test)]
mod tests {
    use std::rc::Rc;

    use image::RgbaImage;

    use super::*;
    use crate::present::adapter::Sending;
    use crate::present::output::Page;
    use crate::typeset::images::size::{Frame, Shows, Size};
    use crate::typeset::images::{Images, Source};

    /// A kitty terminal of cells of 10 × 20 pixels, plain or through tmux.
    fn kitty(tmux: bool) -> Capabilities {
        let mut caps = Capabilities {
            cell_pixels: Some((10, 20)),
            playback: Playback::None,
            ..Capabilities::kitty(80)
        };
        if tmux {
            caps.carrier = crate::typeset::caps::Carrier::tmux();
        }
        caps
    }

    /// `pixels` as `p.png` over 2 × 2 cells at `at`, and a line of text
    /// with the lines that place it after it.
    fn shown(pixels: RgbaImage, at: (i32, i32)) -> (Images, Placement, Vec<Line>) {
        let mut images = Images::new();
        let (width, height) = pixels.dimensions();
        images.insert("p.png", Ok(Source::Raster(pixels.into())));
        let size = Size {
            width,
            height,
            columns: 2,
            rows: 2,
        };
        let mut placement = Placement::block(ImageKey::from("p.png"), size, Shows::Image);
        placement.at = at;
        let shared = Rc::new(placement.clone());
        let rows = (0..2).map(|row| Line::image(Rc::clone(&shared), row));
        let lines = std::iter::once(Line::blank()).chain(rows).collect();
        (images, placement, lines)
    }

    /// A draw's work on the stills, with the line of text alone in view.
    fn draw_stills(loads: &mut Loads, writer: &mut Writer, lines: &[Line]) {
        let near = Near {
            lines,
            visible: 0..1,
            drawn: lines,
        };
        prepare_stills(loads, writer, near);
    }

    #[test]
    fn a_still_that_finished_between_two_wakes_is_taken_by_the_next_draw() {
        let caps = kitty(false);
        let red = RgbaImage::from_pixel(20, 40, image::Rgba([200, 0, 0, 255]));
        let (images, placement, lines) = shown(red, (0, 0));
        let (mut loads, held) = Loads::held_builds();
        let mut encoder = Encoder::with(Sending::default(), &caps);
        // A draw with the picture near the view: it is being prepared.
        let mut writer = Writer::new(&images, &caps, Page::default(), &mut encoder);
        draw_stills(&mut loads, &mut writer, &lines);
        drop(writer);
        assert_eq!(encoder.ready_stills(), 0);
        assert_eq!(loads.preparing_stills(), 1);
        // It is done before the next wake, which is a draw.
        held.release();
        let mut writer = Writer::new(&images, &caps, Page::default(), &mut encoder);
        take_stills(&mut loads, &mut writer);
        drop(writer);
        assert_eq!(encoder.ready_stills(), 1);
        let mut out = Vec::new();
        encoder.id(&placement, &images, &caps, &mut out).unwrap();
        assert_eq!(encoder.ready_stills(), 0, "sent, and let go");
        let mut fresh = Encoder::with(Sending::default(), &caps);
        let mut on_the_loop = Vec::new();
        fresh
            .id(&placement, &images, &caps, &mut on_the_loop)
            .unwrap();
        assert_eq!(out, on_the_loop);
    }

    #[test]
    fn a_poll_tells_the_budget_the_bytes_of_the_stills_that_wait() {
        let caps = kitty(false);
        let red = RgbaImage::from_pixel(20, 40, image::Rgba([200, 0, 0, 255]));
        let (images, _, lines) = shown(red, (0, 0));
        let mut loads = Loads::inline_builds();
        let mut encoder = Encoder::with(Sending::default(), &caps);
        let mut writer = Writer::new(&images, &caps, Page::default(), &mut encoder);
        draw_stills(&mut loads, &mut writer, &lines);
        let waiting = writer.prepared_bytes();
        assert!(waiting > 0, "a still waits");
        let mut source = super::super::Origin {
            files: None,
            loads: &mut loads,
            started: std::time::Instant::now(),
            watcher: Default::default(),
            arrived: Vec::new(),
            replaced: Vec::new(),
            window: None,
            planner: None,
            settings: None,
            place: None,
            missing_fonts: None,
            hidden: false,
            wraps_copy: false,
            planned: Vec::new(),
            planned_for: None,
            planned_room: None,
            copied: super::super::copies::Copied::of(None),
            budget: 1_000_000,
            prepared: 0,
            return_screen: Vec::new(),
            seen: Default::default(),
            lets_go: false,
        };
        poll(&mut source, &mut writer);
        assert_eq!(source.prepared, waiting);
        assert_eq!(source.room(), 1_000_000 - waiting);
    }

    #[test]
    fn a_still_prepared_on_the_lane_is_sent_byte_for_byte_as_one_made_on_the_loop() {
        let red = RgbaImage::from_pixel(20, 40, image::Rgba([200, 0, 0, 255]));
        let clear = RgbaImage::from_pixel(10, 10, image::Rgba([255, 0, 0, 128]));
        let frame = Frame {
            color: crate::typeset::color::Color::Rgb(1, 2, 3),
            rows: 0..1,
            picture: None,
        };
        let cases = [
            ("opaque", red.clone(), (0, 0), None),
            ("transparent", clear, (5, 5), None),
            ("selected", red, (0, 0), Some(frame)),
        ];
        for (name, pixels, at, selected) in cases {
            for (tmux, run) in [
                (false, None),
                (true, None),
                (false, Some(7)),
                (true, Some(7)),
            ] {
                let sending = || Sending {
                    image_run: run,
                    ..Sending::default()
                };
                let caps = kitty(tmux);
                let (images, mut placement, mut lines) = shown(pixels.clone(), at);
                if let Some(frame) = &selected {
                    placement.frame = Some(frame.clone());
                    let shared = Rc::new(placement.clone());
                    lines = std::iter::once(Line::blank())
                        .chain((0..2).map(|row| Line::image(Rc::clone(&shared), row)))
                        .collect();
                }
                let mut loads = Loads::inline_builds();
                let mut encoder = Encoder::with(sending(), &caps);
                let mut writer = Writer::new(&images, &caps, Page::default(), &mut encoder);
                draw_stills(&mut loads, &mut writer, &lines);
                drop(writer);
                assert_eq!(
                    encoder.ready_stills(),
                    1,
                    "{name}, tmux {tmux}, run {run:?}"
                );
                let mut out = Vec::new();
                encoder.id(&placement, &images, &caps, &mut out).unwrap();
                let mut fresh = Encoder::with(sending(), &caps);
                let mut on_the_loop = Vec::new();
                fresh
                    .id(&placement, &images, &caps, &mut on_the_loop)
                    .unwrap();
                assert!(out == on_the_loop, "{name}, tmux {tmux}, run {run:?}");
                assert_eq!(
                    encoder.image_bytes(),
                    fresh.image_bytes(),
                    "{name}, run {run:?}"
                );
            }
        }
    }

    #[test]
    fn near_is_one_screen_back_and_two_ahead_clamped_to_the_document() {
        // A window of 10 rows with lines 50 to 59 on it.
        assert_eq!(near_span(&(50..60), 10, 500), 40..80);
        assert_eq!(near_span(&(3..13), 10, 500), 0..33);
        assert_eq!(near_span(&(50..60), 10, 70), 40..70);
        assert_eq!(near_span(&(0..0), 10, 0), 0..0);
    }
}
