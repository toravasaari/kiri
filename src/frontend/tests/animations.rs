//! Animated images through the route: what the terminal is told follows
//! from who plays, and from the reader starting an animation.

use std::time::Duration;

use super::{paged, pictured};
use crate::frontend::sim::Sim;
use crate::images::Source;
use crate::session::settings::InitialLoad;
use crate::session::state::REST;
use crate::typeset::caps::{Capabilities, Graphics, KittyGraphics, Playback, Showing};
use crate::typeset::images::animation::{Animation, Frame, Plays};

/// A clip of three frames of a second each.
fn clip() -> Source {
    let frames = [[255, 0, 0, 255], [0, 255, 0, 255], [0, 0, 255, 255]]
        .into_iter()
        .map(|rgba| Frame {
            image: image::RgbaImage::from_pixel(20, 20, image::Rgba(rgba)),
            gap: Duration::from_secs(1),
        })
        .collect();
    Source::Animated(std::sync::Arc::new(Animation {
        frames,
        plays: Plays::Forever,
        over_budget: false,
    }))
}

/// The pager on `caps` for a document with the animation `anim.gif`, until
/// it quits at 4 s; with `start`, a click on the animation at 1 s starts it.
fn played(caps: Capabilities, start: bool) -> String {
    let sim = Sim::new(40, 12)
        .caps(caps)
        .file("doc.md", &pictured("anim.gif"))
        .loads("anim.gif", Duration::ZERO, Ok(clip()));
    let sim = paged(sim, InitialLoad::Wait);
    // The image is on the third row, under the text and a blank row.
    let click = "\x1b[<0;3;3M\x1b[<0;3;3m";
    let sim = if start { sim.keys(1000, click) } else { sim };
    let ran = sim.keys(4000, "q").kiri(&["doc.md"]).quiet();
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    ran.frames().concat()
}

fn ghostty() -> Capabilities {
    let mut caps = Capabilities::kitty(40);
    caps.graphics = Graphics::Kitty(KittyGraphics {
        max_image_cells: crate::typeset::caps::MAX_CELLS,
        terminal: Some("ghostty 1.1.3".into()),
        showing: Showing::Placeholders,
    });
    caps.playback = Playback::Redraw;
    caps
}

#[test]
fn kitty_gets_every_frame_and_nothing_plays_until_the_reader_starts_it() {
    let out = played(Capabilities::kitty(40), false);
    assert_eq!(out.matches("\x1b_Ga=f,").count(), 0, "{out:?}");
    assert!(!out.contains(",s=3"), "{out:?}");
    let out = played(Capabilities::kitty(40), true);
    assert_eq!(out.matches("\x1b_Ga=f,").count(), 2, "{out:?}");
    // The file loops forever and the setting says 3 plays: a loop count of 4.
    assert_eq!(out.matches(",c=1,s=3,v=4\x1b\\").count(), 1, "{out:?}");
}

#[test]
fn ghostty_shows_the_first_frame_until_the_reader_starts_it_and_then_the_frames() {
    let still = played(ghostty(), false);
    assert_eq!(still.matches("\x1b_Ga=T,").count(), 1, "{still:?}");
    let out = played(ghostty(), true);
    assert!(out.matches("\x1b_Ga=T,").count() >= 3, "{out:?}");
    assert!(!out.contains("\x1b_Ga=a,") && !out.contains("\x1b_Ga=f,"));
}

#[test]
fn an_animation_that_plays_is_not_warned_of() {
    let mut caps = Capabilities::kitty(60);
    caps.cell_pixels = Some((10, 20));
    let sim = Sim::new(60, 12)
        .caps(caps)
        .reading_by_default()
        .file("doc.md", "![only](a.gif)\n")
        .loads("a.gif", Duration::ZERO, Ok(clip()));
    let ran = paged(sim, InitialLoad::Wait)
        .keys(1000, "\tp")
        .keys(2500, "q")
        .kiri(&["doc.md"])
        .quiet();
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    // No frame has the warning mark or the note, and the animation was
    // started by the reader: it plays in reading mode.
    let frames = ran.frames();
    assert!(
        frames.iter().all(|frame| !frame.contains('⚠')),
        "{frames:?}"
    );
    assert!(
        frames
            .iter()
            .all(|frame| !frame.contains("only the first frame shows")),
        "{frames:?}"
    );
    let out = frames.concat();
    assert!(
        out.contains("\x1b_Ga=f,") && out.contains(",s=3,"),
        "{out:?}"
    );
}

/// 60 frames of 300 × 300 pixels: some 22 MB on cells of 10 × 20 pixels, and
/// over the budget, some 220 MB, on cells of 32 × 64. The width of the window
/// and the length of the page make no difference.
fn long_clip() -> Source {
    let frame = Frame {
        image: image::RgbaImage::from_pixel(300, 300, image::Rgba([255, 0, 0, 255])),
        gap: Duration::from_millis(100),
    };
    Source::Animated(std::sync::Arc::new(Animation {
        frames: vec![frame; 60],
        plays: Plays::Forever,
        over_budget: false,
    }))
}

/// Cells on which the long animation fits, and cells on which it does not.
const SMALL: (u16, u16) = (10, 20);
const LARGE: (u16, u16) = (32, 64);

/// The long animation in reading mode at 60 columns on cells of `cell`
/// pixels, the pager open until 2.5 s, with `more` done to the run.
fn long_run(cell: (u16, u16), more: impl FnOnce(Sim) -> Sim) -> crate::frontend::sim::Ran {
    let mut caps = Capabilities::kitty(60);
    caps.cell_pixels = Some(cell);
    let sim = Sim::new(60, 12)
        .caps(caps)
        .reading_by_default()
        .file("doc.md", "![long](a.gif)\n")
        .loads("a.gif", Duration::ZERO, Ok(long_clip()));
    let sim = paged(sim, InitialLoad::Wait).keys(2500, "q");
    more(sim).kiri(&["doc.md"])
}

#[test]
fn a_picture_left_still_is_told_when_the_pager_quits_as_it_was_last_laid_out() {
    let ran = long_run(LARGE, |sim| sim);
    assert!(ran.err.contains("its frames would take"), "{:?}", ran.err);
}

#[test]
fn turning_reading_mode_off_takes_the_note_back() {
    // Text layout plays every animation: nothing is told when it quits.
    let ran = long_run(LARGE, |sim| sim.keys(1000, "M")).quiet();
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
}

#[test]
fn what_the_picture_takes_is_the_cells_it_is_on_and_not_the_width_of_the_window() {
    // On small cells it fits, and a narrower window does not change that.
    let ran = long_run(SMALL, |sim| sim.resize(1000, 30, 12)).quiet();
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    // On large cells it does not, and a narrower window does not change that.
    let ran = long_run(LARGE, |sim| sim.resize(1000, 30, 12));
    assert!(ran.err.contains("its frames would take"), "{:?}", ran.err);
}

/// A sixel terminal on which kiri plays animations by drawing their frames.
fn sixel() -> Capabilities {
    let mut caps = Capabilities::sixel(40);
    caps.playback = Playback::Redraw;
    caps
}

/// What `out` writes from each sixel on to the next: the first part, before
/// any sixel, left out.
fn from_each_sixel(out: &str) -> Vec<&str> {
    out.split("\x1bP").skip(1).collect()
}

#[test]
fn on_sixel_each_frame_drawn_asks_for_the_cursor_and_kitty_and_ghostty_ask_nothing() {
    let out = played(sixel(), true);
    let sixels = from_each_sixel(&out);
    // The still, and then a frame each second, the first frame's pixels
    // being the still's: green at 2 s and blue at 3 s.
    assert_eq!(sixels.len(), 3, "{out:?}");
    assert!(!sixels[0].contains("\x1b[6n"), "{out:?}");
    for frame in &sixels[1..] {
        assert_eq!(frame.matches("\x1b[6n").count(), 1, "{frame:?}");
    }
    // Nothing asks while nothing plays.
    assert!(!played(sixel(), false).contains("\x1b[6n"));
    for caps in [Capabilities::kitty(40), ghostty()] {
        assert!(!played(caps, true).contains("\x1b[6n"));
    }
}

/// Ten frames of 100 ms that play once, frame `i` in a red of `25 × i` and
/// a blue of `250 − 25 × i`.
fn ten_frames() -> Source {
    frames_of(10)
}

/// `count` frames of 100 ms that play once, frame `i` as frame `i % 10` of
/// [`ten_frames`].
fn frames_of(count: usize) -> Source {
    let frames = (0..10u8)
        .cycle()
        .take(count)
        .map(|i| Frame {
            image: image::RgbaImage::from_pixel(
                20,
                20,
                image::Rgba([25 * i, 0, 250 - 25 * i, 255]),
            ),
            gap: Duration::from_millis(100),
        })
        .collect();
    Source::Animated(std::sync::Arc::new(Animation {
        frames,
        plays: Plays::Times(1),
        over_budget: false,
    }))
}

/// The ten frames on sixel, started at 1 s, the pager quitting at `quit` ms,
/// with `terminal` done to the script, such as how the terminal answers.
fn paced(quit: u64, terminal: impl FnOnce(Sim) -> Sim) -> crate::frontend::sim::Ran {
    paced_frames(ten_frames(), quit, terminal)
}

/// [`paced`] with the frames of `animation`.
fn paced_frames(
    animation: Source,
    quit: u64,
    terminal: impl FnOnce(Sim) -> Sim,
) -> crate::frontend::sim::Ran {
    let sim = Sim::new(40, 12)
        .caps(sixel())
        .file("doc.md", &pictured("anim.gif"))
        .loads("anim.gif", Duration::ZERO, Ok(animation));
    let sim = paged(terminal(sim), InitialLoad::Wait);
    let click = "\x1b[<0;3;3M\x1b[<0;3;3m";
    let ran = sim
        .keys(1000, click)
        .keys(quit, "q")
        .kiri(&["doc.md"])
        .quiet();
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    ran
}

/// The frames of [`ten_frames`] that `out` draws as sixels, by their red,
/// in percent as a sixel's colour has it, with where each starts in `out`.
fn drawn_frames(out: &str) -> Vec<(usize, usize)> {
    (out.match_indices("\x1bP").map(|(at, _)| at))
        .map(|at| {
            let colour = &out[at..];
            let start = colour.find("#0;2;").expect("a colour") + "#0;2;".len();
            let red: f64 = colour[start..].split(';').next().unwrap().parse().unwrap();
            let frame = (red * 255.0 / 100.0 / 25.0).round() as usize;
            (frame, at)
        })
        .collect()
}

#[test]
fn a_terminal_that_answers_late_gets_fewer_frames_none_out_of_order() {
    let frames = |ran: &crate::frontend::sim::Ran| -> Vec<usize> {
        drawn_frames(&ran.out)
            .into_iter()
            .map(|(frame, _)| frame)
            .collect()
    };
    // Answered at once, every frame is drawn after the first, which is the
    // still's.
    let prompt = frames(&paced(3000, |sim| sim));
    assert_eq!(prompt, (0..10).collect::<Vec<_>>(), "{prompt:?}");
    // Answered after 250 ms, the frames due meanwhile are dropped: fewer,
    // in order, and the play still ends on its last frame.
    let late = frames(&paced(3000, |sim| {
        sim.answers_after(Duration::from_millis(250))
    }));
    assert!(late.len() < prompt.len() - 3, "{late:?}");
    assert!(
        late.is_sorted() && late.windows(2).all(|w| w[0] < w[1]),
        "{late:?}"
    );
    assert_eq!(late.last(), Some(&9), "{late:?}");
}

#[test]
fn an_answer_between_two_frame_times_draws_the_due_frame_at_once() {
    // Each answer comes 150 ms after its frame: the next frame, due 100 ms
    // after it, waits for the answer and is drawn as it comes, not at the
    // frame time after.
    let ran = paced(3000, |sim| sim.answers_after(Duration::from_millis(150)));
    let drawn = drawn_frames(&ran.out);
    let times: Vec<Duration> = drawn.iter().map(|(_, at)| ran.time_of(*at)).collect();
    assert!(drawn.len() >= 4, "{drawn:?}");
    for pair in times[1..].windows(2) {
        assert_eq!(pair[1] - pair[0], Duration::from_millis(150), "{times:?}");
    }
}

#[test]
fn a_terminal_that_never_answers_gets_a_frame_after_each_timeout() {
    let ran = paced(4500, |sim| sim.never_answers());
    let drawn = drawn_frames(&ran.out);
    let times: Vec<Duration> = drawn.iter().map(|(_, at)| ran.time_of(*at)).collect();
    // The still, and then a frame each time the wait for an answer ends,
    // which is the newest one due: the play goes on, to its last frame.
    assert!(drawn.len() >= 3, "{drawn:?}");
    for pair in times[1..].windows(2) {
        let gap = pair[1] - pair[0];
        assert!(gap >= Duration::from_millis(900), "{times:?}");
    }
    assert_eq!(drawn.last().map(|(frame, _)| *frame), Some(9), "{drawn:?}");
}

#[test]
fn a_late_answer_is_never_taken_for_the_next_frames() {
    // Each answer comes 1.5 s after its frame, after the wait for it ended
    // and the next frame was drawn: it is that frame's answer only in
    // order, and does not release it, so frames stay a timeout apart.
    let ran = paced(6000, |sim| sim.answers_after(Duration::from_millis(1500)));
    let drawn = drawn_frames(&ran.out);
    let times: Vec<Duration> = drawn.iter().map(|(_, at)| ran.time_of(*at)).collect();
    assert!(drawn.len() >= 3, "{drawn:?}");
    for pair in times[1..].windows(2) {
        let gap = pair[1] - pair[0];
        assert!(gap >= Duration::from_millis(990), "{times:?}");
    }
}

#[test]
fn a_lost_answer_does_not_slow_the_animation_for_the_rest_of_the_run() {
    // The answer to the second frame never comes, or comes cut in two with
    // a read between that takes its first piece for a key: until it is
    // taken to be lost, a frame a second, and then all of them again.
    let lost = |sim: Sim| sim.loses_answer(1);
    let cut = |sim: Sim| sim.cuts_answer(1, Duration::from_millis(1500));
    for (name, terminal) in [("lost", &lost as &dyn Fn(Sim) -> Sim), ("cut", &cut)] {
        let ran = paced_frames(frames_of(150), 12_000, terminal);
        let times: Vec<Duration> = (drawn_frames(&ran.out).iter())
            .map(|(_, at)| ran.time_of(*at))
            .collect();
        let after = |second: u64| {
            (times.iter())
                .filter(|time| **time >= Duration::from_secs(second))
                .count()
        };
        // The last 2 s of the run have a frame every 100 ms.
        assert!(after(10) >= 18, "{name}: {times:?}");
    }
}

#[test]
fn every_answer_owed_is_read_before_the_pager_quits() {
    // The frame at 1.6 s is answered at 2.1 s: `q` at 1.9 s waits for it,
    // and nothing is left for the shell.
    let ran = paced(1900, |sim| sim.answers_after(Duration::from_millis(500)));
    assert!(ran.out.contains("\x1b[6n"), "{:?}", ran.out);
    assert_eq!(ran.answers_left, 0);
    assert!(
        ran.elapsed >= Duration::from_millis(2100),
        "{:?}",
        ran.elapsed
    );
    // An answer that never comes is waited for a second at most.
    let ran = paced(1900, |sim| sim.never_answers());
    assert!(
        ran.elapsed <= Duration::from_millis(2900),
        "{:?}",
        ran.elapsed
    );
}

#[test]
fn an_answer_for_an_image_or_the_cells_is_read_before_the_pager_quits() {
    // kitty answers 500 ms late. Each quit comes after a query and before
    // its answer: once the reader is at rest, behind tmux the check of the
    // image that was sent and without it that of the view, and the size of
    // the cells, which a window that does not tell its pixels asks for.
    let kitty = |tmux| Capabilities {
        cell_pixels: Some((10, 20)),
        carrier: crate::typeset::caps::Carrier::tmux_if(tmux),
        ..Capabilities::kitty(40)
    };
    const LATE: Duration = Duration::from_millis(500);
    type Script = fn(Sim) -> Sim;
    let ran = |tmux, quit, script: Script, answers: Script| {
        let sim = Sim::new(40, 12)
            .caps(kitty(tmux))
            .file("doc.md", &pictured("red.png"))
            .loads("red.png", Duration::ZERO, Ok(ten_frames()));
        let sim = answers(script(paged(sim, InitialLoad::Wait)));
        let ran = sim.keys(quit, "q").kiri(&["doc.md"]).quiet();
        assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
        ran
    };
    let rest = u64::try_from(REST.as_millis()).unwrap();
    let cases: [(&str, bool, u64, Script, &str); 3] = [
        ("sent", true, rest + 200, |sim| sim, "\x1b_Ga=p,U=1,"),
        ("at rest", false, rest + 200, |sim| sim, "\x1b_Ga=p,U=1,"),
        (
            "cells",
            false,
            1300,
            |sim| sim.resize(1000, 30, 12),
            "\x1b[16t",
        ),
    ];
    for (name, tmux, quit, script, query) in cases {
        let answers = ran(tmux, quit, script, |sim| sim.answers_after(LATE));
        assert!(answers.out.contains(query), "{name}: {:?}", answers.out);
        assert_eq!(answers.answers_left, 0, "{name}");
        let most = Duration::from_millis(quit) + LATE;
        assert!(answers.elapsed <= most, "{name}: {:?}", answers.elapsed);
        // An answer that never comes is waited for a second at most.
        let never = ran(tmux, quit, script, |sim| sim.never_answers());
        let most = Duration::from_millis(quit + 1000);
        assert!(never.elapsed <= most, "{name}: {:?}", never.elapsed);
    }
}

#[test]
fn a_quit_does_not_wait_for_an_answer_lost_long_before() {
    // The answer to the second frame is lost; the play is over by 2 s, and
    // `q` comes at 8 s, after the lost answer is taken to be lost: nothing
    // is owed, and the pager leaves at once.
    let ran = paced(8000, |sim| sim.loses_answer(1));
    assert_eq!(ran.answers_left, 0);
    assert!(
        ran.elapsed <= Duration::from_millis(8100),
        "{:?}",
        ran.elapsed
    );
}

/// The ten frames in reading mode on sixel, the picture in the page started
/// at 1 s, with Tab and `p`, the pager quitting at 3 s.
fn read_on_sixel() -> crate::frontend::sim::Ran {
    let sim = Sim::new(40, 12)
        .caps(sixel())
        .reading_by_default()
        .file("doc.md", &pictured("anim.gif"))
        .loads("anim.gif", Duration::ZERO, Ok(ten_frames()));
    let sim = paged(sim, InitialLoad::Wait);
    let ran = sim
        .keys(1000, "\t")
        .keys(1100, "p")
        .keys(3000, "q")
        .kiri(&["doc.md"])
        .quiet();
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    ran
}

/// What each frame of the running animation of [`read_on_sixel`] writes:
/// the frames that ask for the cursor's position, as the frames of a sixel
/// animation do.
fn animation_frames(ran: &crate::frontend::sim::Ran) -> Vec<&str> {
    let frames = ran.frames();
    frames
        .into_iter()
        .filter(|f| f.contains("\x1b[6n"))
        .collect()
}

#[test]
fn on_sixel_a_picture_in_a_page_of_reading_mode_plays_in_it() {
    let ran = read_on_sixel();
    let frames = animation_frames(&ran);
    // Each frame of the ten, a second tenth after the other, and the
    // picture is on one row of the page.
    assert_eq!(frames.len(), 10, "{:?}", ran.out);
    // The rows a frame moves the cursor to, in any column.
    let rows = |frame: &str| -> Vec<String> {
        let moves = frame.split("\x1b[").skip(1);
        moves
            .filter_map(|m| m.split_once('H'))
            .filter_map(|(at, _)| at.split_once(';'))
            .filter(|(row, column)| [row, column].iter().all(|n| n.parse::<u16>().is_ok()))
            .map(|(row, _)| row.to_owned())
            .collect()
    };
    // The text and the other rows of the page are not written again: the
    // frame moves only to the picture's row, in whatever column.
    for frame in &frames {
        let mut rows = rows(frame);
        rows.dedup();
        assert_eq!(rows, ["3"], "{frame:?}");
    }
    // That row is the picture's slice, which is another each frame, and the
    // still's cells beside it, which are the same.
    let sixels: Vec<Vec<&str>> = frames.iter().map(|f| from_each_sixel(f)).collect();
    for frame in &sixels {
        assert_eq!(frame.len(), 2, "{frame:?}");
    }
    let pictures: std::collections::HashSet<&str> = sixels.iter().map(|f| f[0]).collect();
    assert_eq!(pictures.len(), 10, "each frame has its own slice");
    let beside: std::collections::HashSet<&str> = sixels.iter().map(|f| f[1]).collect();
    assert_eq!(beside.len(), 1, "the still's cells are the kept ones");
}

#[test]
fn on_sixel_when_a_picture_in_a_page_ends_its_row_is_written_whole_again() {
    let ran = read_on_sixel();
    let frames = ran.frames();
    let played = animation_frames(&ran);
    let last = frames.last().expect("frames");
    // The row of the picture is written once more after its last frame, as
    // one sixel, the part as it stands with the picture ended: no inset,
    // no slice of a frame, and nothing asks for the cursor.
    assert!(last.contains(";1H"), "the picture's row: {last:?}");
    assert_eq!(last.matches("\x1bP").count(), 1, "{last:?}");
    assert!(!last.contains("\x1b[6n"), "{last:?}");
    let slices: Vec<&str> = played.iter().flat_map(|f| from_each_sixel(f)).collect();
    for sixel in from_each_sixel(last) {
        assert!(!slices.contains(&sixel), "a frame stays up: {sixel:?}");
    }
}
