//! The hook before a wait for keys: what `before_wait` makes of a layout
//! that has work left, and of one that has none.

use super::reading::reading_on;
use super::replaced::{pages, replaced};
use super::*;
use crate::pager::idle::{Before, before_wait};
use crate::session::state::State;
use crate::testing::long;
use crate::typeset::driver::{Content, laid_measured};
use crate::typeset::parse::file;

const ROWS: usize = 20;

/// A layout of a large file that has work left near its top, and the
/// layout of a small one that has none.
fn layouts() -> (Laid, Laid) {
    let inputs = Inputs::new(Capabilities::kitty(80));
    let code: String = (0..3000).map(|n| format!("fn row_{n}() {{}}\n")).collect();
    let (large, small) = (file(&code, Some("rust")), file("fn a() {}\n", Some("rust")));
    let large = laid_measured(Content::Document(&large), 0, &inputs);
    let small = laid_measured(Content::Document(&small), 0, &inputs);
    (large, small)
}

/// The state of a stream for which nothing came.
fn nothing_came() -> State {
    State::new(SearchCase::Smart)
}

/// [`before_wait`] of `effect` for `laid`, whose view is at the top.
fn hooked(effect: &Effect, laid: &Laid, state: &mut State, terminal: &mut Fake) -> Before {
    before_wait(effect, laid, (0, ROWS), state, terminal).unwrap()
}

#[test]
fn a_wait_for_keys_with_work_left_and_no_key_is_idle() {
    let (large, _) = layouts();
    assert!(
        large.pending(extend::near(0, ROWS), extend::COLOUR_BUDGET),
        "the layout has work"
    );
    let mut terminal = Fake::new(80, 24, &[b""]);
    let before = hooked(&Effect::Read, &large, &mut nothing_came(), &mut terminal);
    assert!(matches!(before, Before::Idle));
    // The read did not wait.
    assert_eq!(terminal.waits, [Duration::ZERO]);
}

#[test]
fn a_wait_for_keys_with_work_left_and_a_key_gives_the_key() {
    let (large, _) = layouts();
    let mut terminal = Fake::new(80, 24, &[b"j"]);
    let before = hooked(&Effect::Read, &large, &mut nothing_came(), &mut terminal);
    match before {
        Before::Keys(Msg::Input(bytes, _)) => assert_eq!(bytes, b"j"),
        _ => panic!("the key that was waiting is the next message"),
    }
    assert_eq!(terminal.waits, [Duration::ZERO]);
}

#[test]
fn a_wait_with_no_work_left_and_an_effect_that_is_no_wait_are_carried_out() {
    let (large, small) = layouts();
    assert!(
        !small.pending(extend::near(0, ROWS), extend::COLOUR_BUDGET),
        "the layout has none"
    );
    let mut terminal = Fake::new(80, 24, &[b"j"]);
    let done = hooked(&Effect::Read, &small, &mut nothing_came(), &mut terminal);
    assert!(matches!(done, Before::Carry));
    let other = hooked(
        &Effect::CheckSent,
        &large,
        &mut nothing_came(),
        &mut terminal,
    );
    assert!(matches!(other, Before::Carry));
    // Neither read the terminal, so the key is still there.
    assert!(terminal.waits.is_empty());
}

#[test]
fn files_that_came_go_before_the_work_of_the_layout_and_after_a_key() {
    let (large, small) = layouts();
    for laid in [&large, &small] {
        let mut state = nothing_came();
        state.arrivals.came([replaced(1, pages(2))]);
        let mut terminal = Fake::new(80, 24, &[b"j", b"", b"k"]);
        let key = hooked(&Effect::Read, laid, &mut state, &mut terminal);
        assert!(matches!(key, Before::Keys(_)), "a key comes first");
        let other = hooked(&Effect::CheckSent, laid, &mut state, &mut terminal);
        assert!(matches!(other, Before::Carry));
        match hooked(&Effect::Read, laid, &mut state, &mut terminal) {
            Before::Files(files) => assert_eq!(files.len(), 1),
            _ => panic!("no key waits: the file is taken in"),
        }
        assert_eq!(terminal.waits, [Duration::ZERO; 2]);
        // The next one waits for the gap, and the layout does its work.
        state.arrivals.came([replaced(0, pages(2))]);
        let next = hooked(&Effect::Read, laid, &mut state, &mut terminal);
        assert!(!matches!(next, Before::Files(_)), "within the gap");
    }
}

#[test]
#[ignore = "slow"]
fn a_reading_layout_that_is_not_whole_is_idle_work_and_a_whole_one_is_not() {
    let inputs = reading_on(Capabilities::kitty_with_cells(80));
    let document = crate::typeset::parse::parse(&long(9000));
    let mut laid = crate::typeset::driver::begun_measured(Content::Document(&document), 0, &inputs);
    assert!(!laid.is_whole());
    assert!(crate::pager::idle::pending(&laid, (0, ROWS)));
    let mut terminal = Fake::new(80, 24, &[b""]);
    let before = hooked(&Effect::Read, &laid, &mut nothing_came(), &mut terminal);
    assert!(matches!(before, Before::Idle), "no key waits: idle");
    let mut terminal = Fake::new(80, 24, &[b"j"]);
    let before = hooked(&Effect::Read, &laid, &mut nothing_came(), &mut terminal);
    assert!(matches!(before, Before::Keys(_)), "a key comes first");
    // Laid out whole, with the first page back near the view, the layout
    // has nothing left for the idle time.
    laid.extend(Content::Document(&document), &inputs, usize::MAX);
    assert!(laid.is_whole());
    laid.show(Content::Document(&document), &inputs, extend::near(0, ROWS));
    assert!(!crate::pager::idle::pending(&laid, (0, ROWS)));
    let mut terminal = Fake::new(80, 24, &[b"j"]);
    let done = hooked(&Effect::Read, &laid, &mut nothing_came(), &mut terminal);
    assert!(matches!(done, Before::Carry));
}

#[test]
#[ignore = "slow"]
fn the_loop_lays_a_long_reading_document_out_in_the_idle_time_and_then_waits() {
    let document = crate::typeset::parse::parse(&long(9000));
    let idle = 6;
    let mut keys: Vec<&[u8]> = vec![&b""[..]; idle];
    keys.extend([&b"G"[..], b"q"]);
    let mut terminal = Fake::new(80, 24, &keys);
    let mut inputs = reading_on(Capabilities::kitty_with_cells(80));
    let options = Options {
        reading: Some(super::reading::reading()),
        ..Options::new(SearchCase::Smart)
    };
    run_document(&document, &mut inputs, options, &mut terminal);
    let idle_reads = terminal.waits.iter().filter(|wait| wait.is_zero()).count();
    assert!(idle_reads > 0, "the layout is laid out while no key waits");
    assert!(idle_reads < idle, "and it ends: the layout is whole");
}

#[test]
#[ignore = "slow"]
fn what_an_image_on_a_late_page_left_is_told_when_the_layout_is_whole() {
    use crate::images::Source;
    use crate::typeset::images::animation::{Animation, Frame, Plays};
    // An animation over the frame budget on a page that the first frame does
    // not lay out: it is left on its first frame, which the status line warns
    // of once the layout has laid its page out, in the idle time.
    let text = long(6000);
    let document = crate::typeset::parse::parse(&format!("{text}![wide](wide.gif)\n\n{text}"));
    let frame = Frame {
        image: image::RgbaImage::from_pixel(300, 180, image::Rgba([255, 0, 0, 255])),
        gap: Duration::from_millis(100),
    };
    let animation = Animation {
        frames: vec![frame; 80],
        plays: Plays::Forever,
        over_budget: false,
    };
    let mut inputs = reading_on(Capabilities::kitty_with_cells(80));
    inputs.caps.cell_pixels = Some((32, 64));
    inputs.images.insert(
        "wide.gif",
        Ok(Source::Animated(std::sync::Arc::new(animation))),
    );
    let options = Options {
        reading: Some(super::reading::reading()),
        ..Options::new(SearchCase::Smart)
    };
    // Reads with no key until the layout is whole, then the last frame.
    let mut keys: Vec<&[u8]> = vec![&b""[..]; 40];
    keys.push(b"q");
    let mut terminal = Fake::new(80, 24, &keys);
    run_document(&document, &mut inputs, options, &mut terminal);
    let frames = terminal.frames();
    assert!(
        !frames[0].contains('⚠'),
        "the first frame cannot know of the late page"
    );
    let last = frames.last().unwrap();
    assert!(last.contains('⚠'), "the warning is told: {last}");
}

#[test]
#[ignore = "slow"]
fn a_picture_of_the_first_page_is_held_while_the_loop_lays_the_rest_out_and_when_it_ends() {
    use crate::images::Source;
    let text = long(6000);
    let document = crate::typeset::parse::parse(&format!("![a](a.png)\n\n{text}"));
    let mut inputs = reading_on(Capabilities::kitty_with_cells(80));
    inputs.images.insert(
        "a.png",
        Ok(Source::Raster(
            (image::RgbaImage::from_pixel(40, 20, image::Rgba([255, 0, 0, 255]))).into(),
        )),
    );
    let options = Options {
        reading: Some(super::reading::reading()),
        ..Options::new(SearchCase::Smart)
    };
    let mut keys: Vec<&[u8]> = vec![&b""[..]; 40];
    keys.push(b"q");
    let mut terminal = Fake::new(80, 24, &keys);
    run_document(&document, &mut inputs, options, &mut terminal);
    // The pages after the first let it go if it were not kept: the layout
    // ended with the picture scaled once and still held.
    let cache = inputs.reading.as_ref().unwrap().pictures.borrow();
    assert_eq!(cache.scaled(), 1, "scaled once, not again for a later page");
    assert_eq!(cache.len(), 1, "held when the layout is whole");
}

/// A run of `document` in reading mode in a window of 80 × 24, with `keys`
/// read in turn: the frames it drew, and how many blocks it handed to the
/// layout of pages.
fn reading_run(document: &Document, keys: &[&[u8]]) -> (Vec<String>, usize) {
    let mut inputs = reading_on(Capabilities::kitty_with_cells(80));
    let options = Options {
        reading: Some(super::reading::reading()),
        ..Options::new(SearchCase::Smart)
    };
    let mut terminal = Fake::new(80, 24, keys);
    let before = crate::typeset::reading::pen::handed();
    run_document(document, &mut inputs, options, &mut terminal);
    let handed = crate::typeset::reading::pen::handed() - before;
    (terminal.frames(), handed)
}

#[test]
#[ignore = "slow"]
fn a_g_that_waits_for_the_layout_is_read_between_pieces_and_q_ends_it_early() {
    // Some 12 pages: `G` waits for all of them.
    let document = crate::typeset::parse::parse(&long(18_000));
    let mut whole: Vec<&[u8]> = vec![b"G"];
    whole.extend(vec![&b""[..]; 30]);
    whole.push(b"q");
    let (_, all) = reading_run(&document, &whole);
    // The same with a `q` after the first piece the wait does.
    let (frames, handed) = reading_run(&document, &[b"G", b"", b"q"]);
    assert!(
        handed * 2 < all,
        "q read between pieces: {handed} blocks handed, the whole layout takes {all}"
    );
    // A frame was drawn while it waited, and said that the layout goes on.
    assert!(
        (frames.iter()).any(|frame| frame.contains("laying out")),
        "a frame during the wait: {frames:?}"
    );
}

/// The animated image `anim.gif` of three frames, in the inputs, below
/// `paragraphs_before` paragraphs, for reading mode.
fn animation_far_down(paragraphs_before: usize) -> (Document, Inputs) {
    let text = long(paragraphs_before);
    let document = crate::typeset::parse::parse(&format!("{text}![anim](anim.gif)\n"));
    let mut inputs = reading_on(Capabilities::kitty_with_cells(80));
    inputs.images.insert(
        "anim.gif",
        Ok(super::animations::clip(
            Duration::from_secs(1),
            crate::typeset::images::animation::Plays::Forever,
        )),
    );
    (document, inputs)
}

/// What a run of `document` in reading mode writes when `keys` come.
fn written(document: &Document, mut inputs: Inputs, keys: &[&[u8]]) -> String {
    let options = Options {
        reading: Some(super::reading::reading()),
        ..Options::new(SearchCase::Smart)
    };
    let mut terminal = Fake::new(80, 24, keys);
    run_document(document, &mut inputs, options, &mut terminal);
    String::from_utf8(terminal.out.clone()).unwrap()
}

#[test]
#[ignore = "slow"]
fn an_animation_on_a_page_past_the_first_window_starts_once_the_page_is_laid() {
    let (document, inputs) = animation_far_down(6000);
    // `G` waits for the layout to reach the end, where the image is; `p`
    // starts the first animation on the screen.
    let mut keys: Vec<&[u8]> = vec![b"G"];
    keys.extend(vec![&b""[..]; 30]);
    keys.extend([&b"p"[..], b"", b"q"]);
    let out = written(&document, inputs, &keys);
    // Started: its frames are sent, with the first one's gap.
    assert_eq!(out.matches("\x1b_Ga=f,").count(), 2, "frames sent: {out:?}");
    assert!(out.contains(",r=1,z=1000\x1b\\"), "{out:?}");
}

#[test]
#[ignore = "slow"]
fn an_animation_on_a_page_the_idle_time_laid_is_known_when_the_view_comes_to_it() {
    let (document, inputs) = animation_far_down(6000);
    // The idle turns lay the document out before any key; the page of the
    // image is not laid again by `show` when `G` comes, so only the scan of
    // the lines that came knows its animation.
    let mut keys: Vec<&[u8]> = vec![&b""[..]; 400];
    keys.push(b"G");
    keys.extend(vec![&b""[..]; 30]);
    keys.extend([&b"p"[..], b"", b"q"]);
    let out = written(&document, inputs, &keys);
    assert_eq!(out.matches("\x1b_Ga=f,").count(), 2, "frames sent: {out:?}");
}

#[test]
#[ignore = "slow"]
fn an_animation_on_a_page_let_go_and_laid_again_is_still_known_and_starts() {
    let before = long(4000);
    let after = long(9000);
    let document =
        crate::typeset::parse::parse(&format!("{before}![anim](anim.gif)\n\nMARK\n\n{after}"));
    let (_, inputs) = animation_far_down(0);
    // `G` takes the view to the end, far from the page of the image, which
    // is let go; the search brings it back (the image is above the match,
    // so the view goes up a little), and `p` starts the animation.
    let mut keys: Vec<&[u8]> = vec![b"G"];
    keys.extend(vec![&b""[..]; 60]);
    keys.extend([&b"/MARK\r"[..], b"", b""]);
    keys.extend(vec![&b"k"[..]; 12]);
    keys.extend([&b"p"[..], b"", b"q"]);
    let out = written(&document, inputs, &keys);
    assert_eq!(out.matches("\x1b_Ga=f,").count(), 2, "frames sent: {out:?}");
}

/// The note `laying_out` gives for `content` laid out to about `lines` lines,
/// and the top-level block the layout is at.
fn laying_note_at(content: Content, lines: usize) -> (String, usize) {
    let inputs = Inputs::new(Capabilities::kitty(80));
    let mut laid = Laid::begin(content, 0, &inputs);
    laid.extend(content, &inputs, lines);
    assert!(!laid.is_whole(), "the layout is not whole");
    let frontier = laid.progress().and_then(|progress| progress.frontier());
    let block = frontier.and_then(|pos| pos.path.first().copied());
    (extend::laying_out(&laid, content), block.unwrap())
}

#[test]
fn the_laying_out_note_is_the_share_of_the_source_and_without_places_that_of_the_blocks() {
    // A long paragraph first: by blocks the layout is at one block of 100,
    // by bytes it is some way in.
    let source = format!(
        "{}\n\n{}",
        "word ".repeat(2000),
        "a paragraph\n\n".repeat(99)
    );
    let parsed = crate::typeset::parse::parse(&source);
    let (note, block) = laying_note_at(Content::Document(&parsed), 200);
    let place = parsed.places.byte_at(&[block], 0).unwrap();
    let share = place * 100 / parsed.places.source_size().unwrap();
    assert_eq!(note, format!("[laying out: {share}%]"));
    assert!(
        share > block,
        "the share by bytes is not that by blocks: {note}"
    );
    // The same blocks that do not know where they were written: the share
    // of the blocks before the frontier, as before.
    let bare = Document::new(parsed.blocks.clone());
    let (note, block) = laying_note_at(Content::Document(&bare), 200);
    let share = block * 100 / bare.blocks.len();
    assert_eq!(note, format!("[laying out: {share}%]"));
}
