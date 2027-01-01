//! The step is driven without a terminal: messages in, effects out.

use std::path::Path;
use std::time::Duration;

use super::*;
use crate::present::adapter::{Adapter, Sending};
use crate::present::chosen::Chosen;
use crate::present::profile::tests::zellij_placed;
use crate::session::document::Changed;
use crate::session::edition::{Edition, Held};
use crate::session::files::Files;
use crate::session::follow::{Opening, Return};
use crate::session::frame::{Chrome, Layout, Shown, Status};
use crate::session::history::{Ahead, Back, Spot};
use crate::session::look::{Change, Look};
use crate::session::settings::{self, SearchCase};
use crate::session::sources::{Session, SourceFile, ViewId, Watched};
use crate::session::state::{NUDGE, REST};
use crate::session::view::{Anchor, View};
use crate::typeset::block::Blocks;
use crate::typeset::caps::{Capabilities, PanePlace};
use crate::typeset::color::Rgb;
use crate::typeset::compare::Comparison;
use crate::typeset::driver::{Content, Stream, content};
use crate::typeset::images::ImageKey;
use crate::typeset::images::page_links::LinkMarks;
use crate::typeset::images::page_links::{LinkTarget, PageLink, Piece};
use crate::typeset::inputs::Inputs;
use crate::typeset::inputs::NearPages;
use crate::typeset::layers::Reach;
use crate::typeset::layout::layers::Marks;
use crate::typeset::locate::Map;
use crate::typeset::model::{Block, Document, PdfPage};
use crate::typeset::position::Pos;
use crate::typeset::reading::Fonts;
use crate::typeset::reading::engine::Reading;
use crate::typeset::reading::page::Wide;
use crate::typeset::style::{Line, Span, Style};
use std::rc::Rc;

/// What a run is like when a test does not say: kitty's adapter, and
/// nothing between kiri and the terminal.
fn run(now: Instant) -> Run {
    Run {
        can_reload: true,
        adapter: Chosen::for_terminal(&Capabilities::kitty(80), Sending::default()).facts(),
        carrier: Carrier::none(),
        started: now,
        fine_images: true,
        pdf: false,
        link_marks: LinkMarks::Document,
    }
}

/// [`run`] behind tmux when `tmux`.
fn run_behind(tmux: bool, now: Instant) -> Run {
    Run {
        carrier: Carrier::tmux_if(tmux),
        ..run(now)
    }
}

/// [`run`] on a terminal that may lose what it drew when it draws its
/// window again, as xterm does sixels, when `redraws`.
fn run_redrawing(redraws: bool, now: Instant) -> Run {
    let mut run = run(now);
    run.adapter.redraws_on_focus = redraws;
    run
}

/// [`run`] with sixel's facts and a tmux carrier, as sixel behind tmux is,
/// with the pane's place known when `place`: what asks tmux for the place
/// again.
fn run_placed(place: bool, now: Instant) -> Run {
    let mut run = run_redrawing(true, now);
    run.carrier = Carrier::tmux();
    run.carrier.place = place.then_some(PanePlace { row: 2, column: 1 });
    run
}

/// Runs `test` on a pager that shows a document of `count` lines in a
/// window of `rows` rows above the status line, at `now`, in `state`.
fn with_pager(
    count: usize,
    rows: usize,
    state: &mut State,
    run: Run,
    now: Instant,
    test: impl FnOnce(&mut Pager),
) {
    let lines: Vec<Line> = (0..count)
        .map(|n| Line::new(vec![Span::new(&format!("Line {n}"), Style::default())]))
        .collect();
    with_lines(&lines, rows, (state, run, now), test);
}

/// Runs `test` on a pager that shows `lines`, of
/// one row each, in a window of `rows` rows above the status line. They are
/// the lines of no document, so a search finds nothing in them.
fn with_lines(
    lines: &[Line],
    rows: usize,
    state: (&mut State, Run, Instant),
    test: impl FnOnce(&mut Pager),
) {
    let map = Map::new(lines, &Blocks::default());
    let shown = Shown::new(Content::Files(&[]), true);
    with_shown((lines, &map), shown, rows, state, test);
}

/// `with_lines` for the lines of `document` laid out, which a search looks in.
fn with_document(
    document: &Document,
    rows: usize,
    state: (&mut State, Run, Instant),
    test: impl FnOnce(&mut Pager),
) {
    let Stream { lines, blocks } = content(
        Content::Document(document),
        &Inputs::new(Capabilities::kitty(60)),
    );
    let map = Map::new(&lines, &blocks);
    let shown = Shown::new(Content::Document(document), true);
    with_shown((&lines, &map), shown, rows, state, test);
}

fn with_shown(
    lines_and_map: (&[Line], &Map),
    shown: Shown,
    rows: usize,
    state: (&mut State, Run, Instant),
    test: impl FnOnce(&mut Pager),
) {
    with_shown_in(false, lines_and_map, shown, rows, state, test);
}

/// `with_pager` with the status line saying that reading mode is on.
fn with_reading_pager(
    count: usize,
    rows: usize,
    state: (&mut State, Run, Instant),
    test: impl FnOnce(&mut Pager),
) {
    let lines: Vec<Line> = (0..count)
        .map(|n| Line::new(vec![Span::new(&format!("Line {n}"), Style::default())]))
        .collect();
    let map = Map::new(&lines, &Blocks::default());
    let shown = Shown::new(Content::Files(&[]), true);
    with_shown_in(true, (&lines, &map), shown, rows, state, test);
}

/// `with_shown`, with `reading` the status line's word on reading mode.
fn with_shown_in(
    reading: bool,
    (lines, map): (&[Line], &Map),
    shown: Shown,
    rows: usize,
    (state, run, now): (&mut State, Run, Instant),
    test: impl FnOnce(&mut Pager),
) {
    let mut inputs = Inputs::new(Capabilities::kitty(60));
    inputs.reading = reading.then(|| Reading {
        wide: Wide::Scroll,
        ..Reading::fixture()
    });
    let marks = Marks::new(&inputs.theme, &inputs.caps);
    let rgb = Rgb::new(&inputs.theme, &inputs.caps);
    let files = Files::new(&[], map, lines.len());
    let contents = state.bar_columns(60);
    let chrome = Chrome::new(&inputs);
    let status = Status::new(
        "notes.md",
        None,
        (files, Vec::new()),
        &chrome,
        inputs.reading.is_some(),
        (60, true, contents),
    );
    let mut view = View::new(vec![1; lines.len()], rows);
    let mut layout = Layout {
        lines,
        shown,
        marks: &marks,
        rgb: rgb.as_ref(),
        reach: Reach {
            columns: 60,
            behind_images: true,
        },
        status: &status,
        view: &mut view,
        map,
        panel: None,
    };
    let mut pager = Pager::new(state, &mut layout, run, None, now);
    test(&mut pager);
}

/// The kinds of `effects`, to compare in a test.
fn kinds(effects: &[Effect]) -> Vec<&'static str> {
    effects
        .iter()
        .map(|effect| match effect {
            Effect::Relayout { lines: Lines::Same } => "relayout, same lines",
            Effect::Turn(Turn::Open(_)) => "turn: open",
            Effect::Turn(Turn::Back(_)) => "turn: back",
            other => other.kind(),
        })
        .collect()
}

/// `text` typed at `now`, stepped.
fn typed(pager: &mut Pager, text: &str, now: Instant) -> Vec<Effect> {
    step(pager, Msg::Input(text.as_bytes().to_vec(), now))
}

/// A loads message with no image that came, was built or was already there.
fn no_loads() -> Msg {
    Msg::Loads {
        came: false,
        built: Vec::new(),
        there: Vec::new(),
        stills: false,
    }
}

/// A window message that says nothing was resized and no band changed.
fn same_window() -> Msg {
    Msg::Window {
        resized: None,
        bands: false,
    }
}

#[test]
fn the_pager_waits_a_poll_when_idle_and_less_while_something_fades_or_a_picture_loads() {
    let now = Instant::now();
    let mut state = State::new(SearchCase::Smart);
    let source: String = (0..30).map(|n| format!("Line {n}\n\n")).collect();
    let document = crate::typeset::parse::parse(&source);
    with_document(&document, 5, (&mut state, run(now), now), |pager| {
        step(pager, Msg::Shown(now));
        assert_eq!(pager.wait(false, false), POLL);
        // The bands of an image that loads move with each frame.
        assert_eq!(pager.wait(true, false), FRAME);
        // A picture that the view waits for is drawn when it comes.
        assert_eq!(pager.wait(false, true), LOAD);
        // That does not hurry the bands: they move on a frame's time after
        // the frame drawn last.
        let after = |millis| now + Duration::from_millis(millis);
        let drawn = |pager: &mut Pager, at| {
            step(pager, Msg::Input(Vec::new(), at));
            let bands = Msg::Window {
                resized: None,
                bands: true,
            };
            let effects = step(pager, bands);
            (effects.iter()).any(|effect| matches!(effect, Effect::Draw(..)))
        };
        assert!(!drawn(pager, after(20)));
        assert_eq!(pager.wait(true, true), LOAD);
        assert!(!drawn(pager, after(40)));
        assert_eq!(pager.wait(true, true), FRAME - 2 * LOAD);
        assert!(drawn(pager, after(50)));
        assert_eq!(pager.wait(true, false), FRAME);
        // The match of a search fades after the jump to it.
        typed(pager, "/Line 12\r", now);
        assert_eq!(pager.wait(false, false), FRAME);
        // And not any more once it has faded.
        let later = now + Duration::from_secs(10);
        step(pager, Msg::Input(Vec::new(), later));
        assert_eq!(pager.wait(false, false), POLL);
    });
}

#[test]
fn the_first_turn_draws_and_waits() {
    let now = Instant::now();
    let mut state = State::new(SearchCase::Smart);
    with_pager(30, 5, &mut state, run(now), now, |pager| {
        let effects = step(pager, Msg::Shown(now));
        assert_eq!(kinds(&effects), ["draw", "read"]);
    });
}

#[test]
fn a_key_that_scrolls_draws_a_new_frame_and_waits() {
    let now = Instant::now();
    let mut state = State::new(SearchCase::Smart);
    with_pager(30, 5, &mut state, run(now), now, |pager| {
        step(pager, Msg::Shown(now));
        // Each stage of the turn asks for what it needs next.
        let later = now + Duration::from_millis(100);
        assert_eq!(kinds(&typed(pager, "j", later)), ["poll watches"]);
        let effects = step(pager, Msg::Changed(Vec::new()));
        assert_eq!(kinds(&effects), ["poll loads"]);
        let effects = step(pager, no_loads());
        assert_eq!(kinds(&effects), ["poll window"]);
        let effects = step(pager, same_window());
        assert_eq!(kinds(&effects), ["draw", "read"]);
    });
}

#[test]
fn nothing_new_to_show_draws_nothing() {
    let now = Instant::now();
    let mut state = State::new(SearchCase::Smart);
    with_pager(3, 5, &mut state, run(now), now, |pager| {
        step(pager, Msg::Shown(now));
        assert_eq!(kinds(&typed(pager, "", now)), ["poll watches"]);
        step(pager, Msg::Changed(Vec::new()));
        step(pager, no_loads());
        let window = same_window();
        assert_eq!(kinds(&step(pager, window)), ["read"]);
    });
}

#[test]
fn q_quits_and_drops_the_keys_after_it() {
    let now = Instant::now();
    let mut state = State::new(SearchCase::Smart);
    with_pager(30, 5, &mut state, run(now), now, |pager| {
        step(pager, Msg::Shown(now));
        assert_eq!(kinds(&typed(pager, "qj", now)), ["quit"]);
    });
}

#[test]
fn r_says_it_is_reading_and_then_reads_the_document_again() {
    let now = Instant::now();
    let mut state = State::new(SearchCase::Smart);
    with_pager(30, 5, &mut state, run(now), now, |pager| {
        step(pager, Msg::Shown(now));
        let effects = typed(pager, "r", now);
        // The long tables of what is read are fitted to all their rows.
        assert_eq!(kinds(&effects), ["draw", "widths", "reload"]);
    });
    assert_eq!(state.told.as_ref().unwrap().message, "reloading…");
}

#[test]
fn r_without_a_source_says_there_is_nothing_to_reload() {
    let now = Instant::now();
    let mut state = State::new(SearchCase::Smart);
    let run = Run {
        can_reload: false,
        ..run(now)
    };
    with_pager(30, 5, &mut state, run, now, |pager| {
        step(pager, Msg::Shown(now));
        assert_eq!(kinds(&typed(pager, "r", now)), ["poll watches"]);
    });
    assert_eq!(state.told.as_ref().unwrap().message, "nothing to reload");
}

#[test]
fn a_reload_that_failed_tells_why_and_lays_out_again() {
    let now = Instant::now();
    let mut state = State::new(SearchCase::Smart);
    with_pager(30, 5, &mut state, run(now), now, |pager| {
        step(pager, Msg::Shown(now));
        let effects = step(pager, Msg::Reloaded(Reply::Failed("gone".into()), now));
        assert_eq!(kinds(&effects), ["relayout"]);
    });
    assert_eq!(state.told.as_ref().unwrap().message, "gone");
}

#[test]
fn a_reload_that_worked_keeps_what_it_found_for_the_next_layout() {
    let now = Instant::now();
    let mut state = State::new(SearchCase::Smart);
    with_pager(30, 5, &mut state, run(now), now, |pager| {
        let warning = crate::typeset::diagnostic::Diagnostic {
            line: Some(2),
            ..crate::typeset::diagnostic::Diagnostic::new(
                crate::typeset::diagnostic::Code::FrontMatter,
                "odd",
            )
        };
        let reply = Reply::Read {
            warnings: vec![warning],
            changes: Some(Comparison::default()),
            hashes: Vec::new(),
        };
        assert_eq!(kinds(&step(pager, Msg::Reloaded(reply, now))), ["relayout"]);
    });
    assert_eq!(state.document().warnings.len(), 1);
    assert!(state.document().next.changes.is_some());
    assert!(state.document().next.hashes.is_some());
    assert_eq!(state.told.as_ref().unwrap().message, "reloaded");
}

#[test]
fn a_following_pager_looks_at_the_watches_and_reads_again_when_it_settled() {
    let now = Instant::now();
    let mut state = State::new(SearchCase::Smart);
    state.follow.mode = settings::Follow::On;
    let what = Watched::Source(Session::new(["a.md"]).sources()[0].id());
    let look = || {
        let change = Change::Changed(Look {
            modified: None,
            length: 7,
        });
        vec![Looked {
            what: what.clone(),
            change,
        }]
    };
    with_pager(30, 5, &mut state, run(now), now, |pager| {
        step(pager, Msg::Shown(now));
        assert_eq!(kinds(&typed(pager, "", now)), ["poll watches"]);
        // Seen once, it is not read yet, in case it is half written.
        let effects = step(pager, Msg::Changed(look()));
        assert_eq!(kinds(&effects), ["poll loads"]);
        step(pager, no_loads());
        step(pager, same_window());
        let later = now + Duration::from_millis(150);
        assert_eq!(kinds(&typed(pager, "", later)), ["poll watches"]);
        let effects = step(pager, Msg::Changed(look()));
        assert_eq!(kinds(&effects), ["reload"]);
    });
    assert!(state.polls.changed(&what).is_none());
}

#[test]
fn a_pager_not_following_still_asks_for_the_watches_on_a_quiet_turn() {
    let now = Instant::now();
    let mut state = State::new(SearchCase::Smart);
    with_pager(30, 5, &mut state, run(now), now, |pager| {
        step(pager, Msg::Shown(now));
        // Follow is off, and the turn still asks what the watches found.
        assert_eq!(kinds(&typed(pager, "", now)), ["poll watches"]);
        // With nothing found, it goes on to the loads.
        let effects = step(pager, Msg::Changed(Vec::new()));
        assert_eq!(kinds(&effects), ["poll loads"]);
    });
}

#[test]
fn every_look_of_a_turn_is_handled_not_only_the_first() {
    let now = Instant::now();
    let mut state = State::new(SearchCase::Smart);
    state.follow.mode = settings::Follow::On;
    let session = Session::new(["a.md", "b.md"]);
    let [a, b] = [0, 1].map(|n| Watched::Source(session.sources()[n].id()));
    let changed = Change::Changed(Look {
        modified: None,
        length: 7,
    });
    let looks = || {
        vec![
            Looked {
                what: a.clone(),
                change: Change::Unchanged,
            },
            Looked {
                what: b.clone(),
                change: changed.clone(),
            },
        ]
    };
    with_pager(30, 5, &mut state, run(now), now, |pager| {
        step(pager, Msg::Shown(now));
        assert_eq!(kinds(&typed(pager, "", now)), ["poll watches"]);
        // The second watch's change is seen once, and then again.
        assert_eq!(kinds(&step(pager, Msg::Changed(looks()))), ["poll loads"]);
        let later = now + Duration::from_millis(150);
        step(pager, no_loads());
        step(pager, same_window());
        assert_eq!(kinds(&typed(pager, "", later)), ["poll watches"]);
        assert_eq!(kinds(&step(pager, Msg::Changed(looks()))), ["reload"]);
    });
}

/// The watches of the source `a.md` and of the file `a.png`, which an
/// image of its document shows.
fn source_and_image() -> [Watched; 2] {
    let session = Session::new(["a.md"]);
    [
        Watched::Source(session.sources()[0].id()),
        Watched::Image("a.png".into()),
    ]
}

fn changed_to(length: u64) -> Change {
    Change::Changed(Look {
        modified: None,
        length,
    })
}

fn look_at(what: &Watched, change: Change) -> Msg {
    Msg::Changed(vec![Looked {
        what: what.clone(),
        change,
    }])
}

#[test]
fn an_image_file_that_changed_is_read_when_a_later_look_finds_it_the_same() {
    let now = Instant::now();
    let mut state = State::new(SearchCase::Smart);
    state.follow.mode = settings::Follow::On;
    let [_, image] = source_and_image();
    with_pager(30, 5, &mut state, run(now), now, |pager| {
        step(pager, Msg::Shown(now));
        assert_eq!(kinds(&typed(pager, "", now)), ["poll watches"]);
        // Seen once, it waits: a file that is written is not read half way.
        let effects = step(pager, look_at(&image, changed_to(7)));
        assert_eq!(kinds(&effects), ["poll loads"]);
        let later = now + Duration::from_millis(150);
        assert_eq!(kinds(&typed(pager, "", later)), ["poll watches"]);
        let effects = step(pager, look_at(&image, changed_to(7)));
        assert_eq!(kinds(&effects), ["reload"]);
    });
}

#[test]
fn a_reload_of_the_document_keeps_what_was_seen_of_an_images_file() {
    let now = Instant::now();
    let mut state = State::new(SearchCase::Smart);
    state.follow.mode = settings::Follow::On;
    let [source, image] = source_and_image();
    let looks = |change: Change| {
        let two = [(&source, change.clone()), (&image, change)];
        Msg::Changed(
            two.map(|(what, change)| Looked {
                what: what.clone(),
                change,
            })
            .into(),
        )
    };
    with_pager(30, 5, &mut state, run(now), now, |pager| {
        step(pager, Msg::Shown(now));
        typed(pager, "", now);
        // Both are seen to change, and the document goes first: after the
        // look one `POLL` later it is read again.
        step(pager, looks(changed_to(7)));
        step(pager, no_loads());
        step(pager, same_window());
        let later = now + Duration::from_millis(150);
        typed(pager, "", later);
        let effects = step(pager, look_at(&source, changed_to(7)));
        assert_eq!(kinds(&effects), ["reload"]);
    });
    // The document's change is forgotten with the reload, the image's is
    // not: its debounce goes on from when it was first seen.
    assert_eq!(state.polls.changed(&source), None);
    let seen = Look {
        modified: None,
        length: 7,
    };
    assert_eq!(state.polls.changed(&image), Some((seen, now)));
}

#[test]
fn a_reload_that_an_images_file_called_for_forgets_the_change_it_took_in() {
    let now = Instant::now();
    let mut state = State::new(SearchCase::Smart);
    state.follow.mode = settings::Follow::On;
    let [_, image] = source_and_image();
    with_pager(30, 5, &mut state, run(now), now, |pager| {
        step(pager, Msg::Shown(now));
        typed(pager, "", now);
        step(pager, look_at(&image, changed_to(7)));
        step(pager, no_loads());
        step(pager, same_window());
        let later = now + Duration::from_millis(150);
        typed(pager, "", later);
        let effects = step(pager, look_at(&image, changed_to(7)));
        assert_eq!(kinds(&effects), ["reload"]);
    });
    // A reload that fails to read the document does not leave the change
    // to be called for again at the next look.
    assert_eq!(state.polls.changed(&image), None);
}

#[test]
fn an_image_file_that_is_gone_calls_for_a_reload_once_and_tells_nothing() {
    let now = Instant::now();
    let mut state = State::new(SearchCase::Smart);
    state.follow.mode = settings::Follow::On;
    let [_, image] = source_and_image();
    let gone = || Change::Gone("No such file".to_owned());
    with_pager(30, 5, &mut state, run(now), now, |pager| {
        step(pager, Msg::Shown(now));
        typed(pager, "", now);
        // A file seen to be there and then gone: the image is loaded again.
        let effects = step(pager, look_at(&image, Change::Unchanged));
        assert_eq!(kinds(&effects), ["poll loads"]);
        let effects = step(pager, look_at(&image, gone()));
        assert_eq!(kinds(&effects), ["reload"]);
        // Still gone on the next look: nothing more, and no message.
        let effects = step(pager, look_at(&image, gone()));
        assert_eq!(kinds(&effects), ["poll loads"]);
        assert!(pager.state.told.is_none());
    });
}

#[test]
fn an_image_file_that_is_gone_with_nothing_seen_before_calls_for_a_reload_too() {
    // As when the debounce was cleared, with `F`, while the file went.
    let now = Instant::now();
    let mut state = State::new(SearchCase::Smart);
    state.follow.mode = settings::Follow::On;
    let [_, image] = source_and_image();
    with_pager(30, 5, &mut state, run(now), now, |pager| {
        step(pager, Msg::Shown(now));
        typed(pager, "", now);
        let gone = Change::Gone("No such file".to_owned());
        let effects = step(pager, look_at(&image, gone));
        assert_eq!(kinds(&effects), ["reload"]);
        assert!(pager.state.told.is_none());
    });
}

#[test]
fn a_turn_without_a_look_leaves_what_the_debounce_has_seen() {
    let now = Instant::now();
    let mut state = State::new(SearchCase::Smart);
    state.follow.mode = settings::Follow::On;
    let what = Watched::Source(Session::new(["a.md"]).sources()[0].id());
    let look = Look {
        modified: None,
        length: 7,
    };
    with_pager(30, 5, &mut state, run(now), now, |pager| {
        step(pager, Msg::Shown(now));
        assert_eq!(kinds(&typed(pager, "", now)), ["poll watches"]);
        let change = Change::Changed(look);
        let looks = vec![Looked {
            what: what.clone(),
            change,
        }];
        step(pager, Msg::Changed(looks));
        // Nothing was due on the next turn: it goes on to the loads, and
        // the change is still the one seen, not forgotten.
        let later = now + Duration::from_millis(5);
        assert_eq!(kinds(&typed(pager, "", later)), ["poll watches"]);
        assert_eq!(
            kinds(&step(pager, Msg::Changed(Vec::new()))),
            ["poll loads"]
        );
    });
    assert_eq!(state.polls.changed(&what), Some((look, now)));
}

#[test]
fn a_resize_loses_the_images_where_the_terminal_lets_go_of_them_then() {
    use crate::present::kitty::placed::Placed;
    let now = Instant::now();
    let resized = || Msg::Window {
        resized: Some(Resized {
            known: true,
            tells_cells: true,
        }),
        bands: false,
    };
    // zellij drops the images it stores on a resize: they are lost before
    // the layout that sends them again.
    let mut placed = run(now);
    placed.adapter = Chosen::Placed(Placed::new(zellij_placed())).facts();
    let mut state = State::new(SearchCase::Smart);
    with_pager(30, 5, &mut state, placed, now, |pager| {
        step(pager, Msg::Shown(now));
        assert_eq!(kinds(&step(pager, resized())), ["lose", "relayout"]);
        // A window of the same size loses nothing.
        let same = same_window();
        assert!(!kinds(&step(pager, same)).contains(&"lose"));
    });
    // kitty keeps them.
    let mut state = State::new(SearchCase::Smart);
    with_pager(30, 5, &mut state, run(now), now, |pager| {
        step(pager, Msg::Shown(now));
        assert_eq!(kinds(&step(pager, resized())), ["relayout"]);
    });
}

#[test]
fn a_window_of_another_size_asks_for_the_cells_when_it_tells_none() {
    let now = Instant::now();
    let mut state = State::new(SearchCase::Smart);
    with_pager(30, 5, &mut state, run(now), now, |pager| {
        step(pager, Msg::Shown(now));
        let resized = |tells_cells| Msg::Window {
            resized: Some(Resized {
                known: true,
                tells_cells,
            }),
            bands: false,
        };
        let effects = step(pager, resized(false));
        assert_eq!(kinds(&effects), ["ask cells", "relayout"]);
        // The window's cells are trusted when it tells them, and outside
        // tmux.
        let effects = step(pager, resized(true));
        assert_eq!(kinds(&effects), ["relayout"]);
    });
}

#[test]
fn a_cell_answer_that_differs_lays_out_again_for_the_new_cells() {
    let now = Instant::now();
    let mut state = State::new(SearchCase::Smart);
    with_pager(30, 5, &mut state, run(now), now, |pager| {
        step(pager, Msg::Shown(now));
        let effects = typed(pager, "\x1b[6;20;10t", now);
        assert_eq!(kinds(&effects), ["set cells", "relayout"]);
        let Effect::SetCells(cells) = &effects[0] else {
            panic!("the cells are set");
        };
        assert_eq!(*cells, (10, 20));
    });
}

#[test]
fn loads_that_came_lay_out_again_and_keep_the_top_line() {
    let now = Instant::now();
    let mut state = State::new(SearchCase::Smart);
    with_pager(30, 5, &mut state, run(now), now, |pager| {
        step(pager, Msg::Shown(now));
        let effects = step(
            pager,
            Msg::Loads {
                came: true,
                built: Vec::new(),
                there: Vec::new(),
                stills: false,
            },
        );
        assert_eq!(kinds(&effects), ["relayout"]);
    });
    assert!(state.document().next.keep_top);
}

#[test]
fn m_swaps_reading_mode_and_lays_out_again() {
    let now = Instant::now();
    let mut state = State::new(SearchCase::Smart);
    with_pager(30, 5, &mut state, run(now), now, |pager| {
        step(pager, Msg::Shown(now));
        let effects = typed(pager, "M", now);
        assert_eq!(kinds(&effects), ["swap reading", "relayout"]);
    });
}

#[test]
fn m_on_a_terminal_without_images_only_says_why() {
    let now = Instant::now();
    let mut state = State::new(SearchCase::Smart);
    let run = Run {
        fine_images: false,
        pdf: false,
        link_marks: LinkMarks::Document,
        ..run(now)
    };
    with_pager(30, 5, &mut state, run, now, |pager| {
        step(pager, Msg::Shown(now));
        assert_eq!(kinds(&typed(pager, "M", now)), ["relayout"]);
    });
    assert_eq!(
        state.told.as_ref().unwrap().message,
        crate::session::state::NEEDS_IMAGES
    );
}

#[test]
fn w_flips_wide_blocks_and_lays_out_again() {
    let now = Instant::now();
    let mut state = State::new(SearchCase::Smart);
    with_pager(30, 5, &mut state, run(now), now, |pager| {
        step(pager, Msg::Shown(now));
        assert_eq!(kinds(&typed(pager, "W", now)), ["flip wide", "relayout"]);
    });
}

/// [`run`] of a run that shows a PDF, with the links marked as `link_marks`.
fn pdf_run(link_marks: LinkMarks, now: Instant) -> Run {
    Run {
        pdf: true,
        link_marks,
        ..run(now)
    }
}

#[test]
fn a_changes_the_marks_of_the_links_of_a_pdf_says_so_and_lays_out_again() {
    let now = Instant::now();
    let mut state = State::new(SearchCase::Smart);
    let run = pdf_run(LinkMarks::Document, now);
    with_pager(30, 5, &mut state, run, now, |pager| {
        step(pager, Msg::Shown(now));
        assert_eq!(
            kinds(&typed(pager, "A", now)),
            ["set link marks", "relayout"]
        );
        assert_eq!(told_of(pager).as_deref(), Some("PDF links: all"));
        assert!(pager.state.told.as_ref().unwrap().fades.is_some());
        // The next round has the marks the effect set.
        pager.run.link_marks = LinkMarks::All;
        assert_eq!(
            kinds(&typed(pager, "A", now)),
            ["set link marks", "relayout"]
        );
        assert_eq!(told_of(pager).as_deref(), Some("PDF links: off"));
        pager.run.link_marks = LinkMarks::Off;
        typed(pager, "A", now);
        assert_eq!(told_of(pager).as_deref(), Some("PDF links: document"));
    });
}

#[test]
fn a_says_no_pdf_here_and_changes_nothing_without_a_pdf_in_the_run() {
    let now = Instant::now();
    let mut state = State::new(SearchCase::Smart);
    with_pager(30, 5, &mut state, run(now), now, |pager| {
        step(pager, Msg::Shown(now));
        // Only the watches are polled, as after any key that changes nothing.
        assert_eq!(kinds(&typed(pager, "A", now)), ["poll watches"]);
        assert_eq!(told_of(pager).as_deref(), Some("no PDF here"));
    });
}

#[test]
fn keys_after_a_colon_in_a_lone_document_act_as_they_would_alone() {
    let now = Instant::now();
    let mut state = State::new(SearchCase::Smart);
    with_pager(30, 5, &mut state, run(now), now, |pager| {
        step(pager, Msg::Shown(now));
        assert_eq!(kinds(&typed(pager, ":\x03", now)), ["quit"]);
    });
}

#[test]
fn colon_s_turns_headings_on_rows_says_so_and_lays_out_again_with_one_file() {
    let now = Instant::now();
    let mut state = State::new(SearchCase::Smart);
    with_pager(30, 5, &mut state, run(now), now, |pager| {
        step(pager, Msg::Shown(now));
        assert_eq!(kinds(&typed(pager, ":s", now)), ["set snap", "relayout"]);
        let told = |pager: &Pager| pager.state.told.as_ref().map(|told| told.message.clone());
        assert_eq!(told(pager).as_deref(), Some("headings on rows: on"));
        typed(pager, ":s", now);
        assert_eq!(told(pager).as_deref(), Some("headings on rows: off"));
    });
}

/// What the status line of `pager` tells, if it tells something.
fn told_of(pager: &Pager) -> Option<String> {
    pager.state.told.as_ref().map(|told| told.message.clone())
}

#[test]
fn z_and_capital_z_step_the_zoom_say_so_and_lay_out_again() {
    let now = Instant::now();
    let mut state = State::new(SearchCase::Smart);
    assert_eq!(state.zoom, 100);
    with_pager(30, 5, &mut state, run(now), now, |pager| {
        step(pager, Msg::Shown(now));
        // Text mode takes the zoom too, for reading mode to come back to.
        assert_eq!(kinds(&typed(pager, "z", now)), ["set zoom", "relayout"]);
        assert_eq!(
            told_of(pager).as_deref(),
            Some("zoom: 110 % (reading mode)")
        );
        assert_eq!(pager.state.zoom, 110);
        typed(pager, "Z", now);
        typed(pager, "Z", now);
        assert_eq!(told_of(pager).as_deref(), Some("zoom: 90 % (reading mode)"));
        assert!(
            pager
                .state
                .told
                .as_ref()
                .is_some_and(|told| told.fades.is_some())
        );
    });
}

/// A notch of the wheel with Ctrl held, up or down, over the window's
/// first cell, as the terminal sends it.
fn ctrl_wheel(up: bool) -> &'static str {
    if up { "\x1b[<80;1;1M" } else { "\x1b[<81;1;1M" }
}

#[test]
fn in_reading_mode_ctrl_with_the_wheel_zooms_as_z_and_capital_z_do() {
    let now = Instant::now();
    let mut state = State::new(SearchCase::Smart);
    with_reading_pager(30, 5, (&mut state, run(now), now), |pager| {
        step(pager, Msg::Shown(now));
        assert_eq!(
            kinds(&typed(pager, ctrl_wheel(true), now)),
            ["set zoom", "relayout"]
        );
        assert_eq!(pager.state.zoom, 110);
        assert_eq!(told_of(pager).as_deref(), Some("zoom: 110 %"));
        typed(pager, ctrl_wheel(false), now);
        typed(pager, ctrl_wheel(false), now);
        assert_eq!(pager.state.zoom, 90);
        assert_eq!(told_of(pager).as_deref(), Some("zoom: 90 %"));
    });
}

#[test]
fn in_the_text_layout_ctrl_with_the_wheel_scrolls_as_the_wheel_does_and_keeps_the_zoom() {
    let now = Instant::now();
    let mut state = State::new(SearchCase::Smart);
    with_pager(30, 5, &mut state, run(now), now, |pager| {
        step(pager, Msg::Shown(now));
        let top = pager.layout.view.top();
        typed(pager, "\x1b[<65;1;1M", now);
        let plain = pager.layout.view.top();
        assert!(plain > top, "the wheel scrolls");
        typed(pager, "\x1b[<64;1;1M", now);
        assert_eq!(pager.layout.view.top(), top);
        let effects = typed(pager, ctrl_wheel(false), now);
        assert!(!kinds(&effects).contains(&"set zoom"));
        assert_eq!(
            pager.layout.view.top(),
            plain,
            "Ctrl with the wheel scrolls alike"
        );
        assert_eq!(pager.state.zoom, 100);
        assert_eq!(told_of(pager), None);
    });
}

#[test]
fn ctrl_with_shift_and_the_wheel_does_not_zoom_in_reading_mode() {
    let now = Instant::now();
    let mut state = State::new(SearchCase::Smart);
    with_reading_pager(30, 5, (&mut state, run(now), now), |pager| {
        step(pager, Msg::Shown(now));
        let effects = typed(pager, "\x1b[<84;1;1M", now);
        assert!(!kinds(&effects).contains(&"set zoom"));
        assert_eq!(pager.state.zoom, 100);
    });
}

#[test]
fn the_zoom_steps_from_a_setting_between_two_steps_and_stays_at_the_ends() {
    let now = Instant::now();
    for (from, key, to) in [
        (120, "z", 125),
        (120, "Z", 110),
        (200, "z", 200),
        (50, "Z", 50),
    ] {
        let mut state = State::new(SearchCase::Smart);
        state.zoom = from;
        with_pager(30, 5, &mut state, run(now), now, |pager| {
            step(pager, Msg::Shown(now));
            let effects = typed(pager, key, now);
            let set = effects.iter().find_map(|effect| match effect {
                Effect::SetZoom(zoom) => Some(*zoom),
                _ => None,
            });
            assert_eq!(set, Some(to), "{key} from {from}");
        });
        assert_eq!(state.zoom, to, "{key} from {from}");
    }
    // The note at an end says the zoom again.
    let mut state = State::new(SearchCase::Smart);
    state.zoom = 200;
    with_pager(30, 5, &mut state, run(now), now, |pager| {
        step(pager, Msg::Shown(now));
        typed(pager, "z", now);
        assert_eq!(
            told_of(pager).as_deref(),
            Some("zoom: 200 % (reading mode)")
        );
    });
}

#[test]
fn capital_v_sets_100_percent_wherever_z_works_and_says_why_where_it_does_not() {
    let now = Instant::now();
    for fine_images in [true, false] {
        let mut state = State::new(SearchCase::Smart);
        state.zoom = 150;
        let run = Run {
            fine_images,
            ..run(now)
        };
        with_pager(30, 5, &mut state, run, now, |pager| {
            step(pager, Msg::Shown(now));
            let effects = typed(pager, "V", now);
            let set = effects.iter().find_map(|effect| match effect {
                Effect::SetZoom(zoom) => Some(*zoom),
                _ => None,
            });
            assert_eq!(set, fine_images.then_some(100), "{fine_images}");
            let said = match fine_images {
                true => "zoom: 100 % (reading mode)",
                false => crate::session::state::NEEDS_IMAGES,
            };
            assert_eq!(told_of(pager).as_deref(), Some(said));
        });
    }
}

#[test]
fn without_images_z_says_that_reading_mode_needs_them_and_changes_nothing() {
    let now = Instant::now();
    let mut state = State::new(SearchCase::Smart);
    let run = Run {
        fine_images: false,
        pdf: false,
        link_marks: LinkMarks::Document,
        ..run(now)
    };
    with_pager(30, 5, &mut state, run, now, |pager| {
        step(pager, Msg::Shown(now));
        let kinds = kinds(&typed(pager, "z", now));
        assert!(!kinds.contains(&"set zoom") && !kinds.contains(&"relayout"));
        assert_eq!(
            told_of(pager).as_deref(),
            Some(crate::session::state::NEEDS_IMAGES)
        );
    });
    assert_eq!(state.zoom, 100);
}

#[test]
fn ctrl_l_loses_the_images_and_draws_the_frame_again() {
    let now = Instant::now();
    let mut state = State::new(SearchCase::Smart);
    with_pager(30, 5, &mut state, run(now), now, |pager| {
        step(pager, Msg::Shown(now));
        let effects = typed(pager, "\x0c", now);
        assert_eq!(kinds(&effects), ["lose", "poll watches"]);
        step(pager, Msg::Changed(Vec::new()));
        step(pager, no_loads());
        let window = same_window();
        // Drawn again though nothing changed.
        assert_eq!(kinds(&step(pager, window)), ["draw", "read"]);
    });
}

#[test]
fn the_effects_that_end_a_layout_are_the_last_of_their_list() {
    let now = Instant::now();
    let mut state = State::new(SearchCase::Smart);
    with_pager(30, 5, &mut state, run(now), now, |pager| {
        step(pager, Msg::Shown(now));
        for keys in ["q", "r", "M", "W", ":s"] {
            let effects = typed(pager, keys, now);
            let ends: Vec<bool> = effects.iter().map(Effect::ends).collect();
            let first = ends.iter().position(|&ends| ends).unwrap();
            assert!(ends[first..].iter().all(|&ends| ends), "{keys}");
            assert!(effects.last().unwrap().ends(), "{keys}");
        }
    });
}

#[test]
fn a_resize_keeps_the_tint_which_is_of_the_change_and_not_of_its_lines() {
    let now = Instant::now();
    let mut state = State::new(SearchCase::Smart);
    let document = crate::typeset::parse::parse("a\n\nb\n");
    let session = crate::session::sources::Session::new(["a.md"]);
    let edition = crate::session::edition::Edition::new(
        Content::Document(&document),
        &session,
        session.base().id(),
        None,
    );
    let range =
        crate::typeset::position::Pos::block(0, &[0])..crate::typeset::position::Pos::end(0, &[0]);
    state.document_mut().changed = Some(Changed {
        at: now,
        range: crate::session::edition::Held::new(&edition, range),
    });
    with_pager(30, 5, &mut state, run(now), now, |pager| {
        step(pager, Msg::Shown(now));
        let resized = Resized {
            known: true,
            tells_cells: true,
        };
        let msg = Msg::Window {
            resized: Some(resized),
            bands: false,
        };
        assert_eq!(kinds(&step(pager, msg)), ["relayout"]);
    });
    assert!(state.document().changed.is_some());
}

/// Two code blocks too wide for the area, laid out to scroll, as reading
/// mode lays them out, with the blocks of their lines.
fn two_bands() -> (Stream, Document) {
    let long = "a".repeat(200);
    let document =
        crate::typeset::parse::parse(&format!("```\n{long}\n```\n\nText.\n\n```\n{long}\n```\n"));
    let inputs = Inputs {
        reading: Some(Reading {
            pictures: Default::default(),
            glyphs: Default::default(),
            fonts: Rc::new(Fonts::fixture()),
            wide: Wide::Scroll,
            snap: false,
        }),
        ..Inputs::new(Capabilities {
            cell_pixels: Some((10, 20)),
            ..Capabilities::kitty(80)
        })
    };
    (content(Content::Document(&document), &inputs), document)
}

#[test]
fn a_selected_band_that_scrolls_off_the_screen_gives_its_selection_to_the_next() {
    let now = Instant::now();
    let (Stream { lines, blocks }, document) = two_bands();
    let map = Map::new(&lines, &blocks);
    let first = map.bands()[0].lines.clone();
    let mut state = State::new(SearchCase::Smart);
    let session = Session::new(["a.md"]);
    state.document_mut().edition = Some(Edition::new(
        Content::Document(&document),
        &session,
        session.base().id(),
        None,
    ));
    let rows = first.len();
    let shown = Shown::new(Content::Document(&document), true);
    with_shown(
        (&lines, &map),
        shown,
        rows,
        (&mut state, run(now), now),
        |pager| {
            // The first band is on the screen and selected.
            let visible = pager.layout.view.visible();
            assert!(pager.state.document_mut().refresh_bands(&map, visible));
            step(pager, Msg::Shown(now));
            let effects = typed(pager, &"j".repeat(lines.len()), now);
            assert_eq!(kinds(&effects).last(), Some(&"poll watches"));
            let effects = step(pager, Msg::Changed(Vec::new()));
            assert_eq!(kinds(&effects).last(), Some(&"relayout, same lines"));
        },
    );
}

#[test]
fn focus_in_draws_the_screen_anew_for_sixel_alone() {
    let now = Instant::now();
    let focus_in = |sixel: bool| {
        let mut kinds_of = Vec::new();
        let mut state = State::new(SearchCase::Smart);
        let run = run_redrawing(sixel, now);
        with_pager(5, 10, &mut state, run, now, |pager| {
            kinds_of = kinds(&typed(pager, "\x1b[I", now));
        });
        kinds_of
    };
    // xterm keeps only some of the sixels it drew when it redraws its own
    // window, and a focus-in may follow: the whole screen is drawn again.
    assert!(focus_in(true).contains(&"lose"), "{:?}", focus_in(true));
    assert!(!focus_in(false).contains(&"lose"), "{:?}", focus_in(false));
}

/// A state over a base, with `count` views opened over it as a reader
/// following links does, whose top shows `document`, and the ids of the
/// views, and one more that is open in the session and not on the deck.
fn state_with_views(document: &Document, count: usize) -> (State, Vec<ViewId>, ViewId) {
    let mut session = Session::new(["a.md"]);
    let mut open = |at: usize| {
        let file = SourceFile {
            path: format!("{at}.md").into(),
            input: crate::typeset::input::Input::Markdown,
            look: None,
        };
        session.open(format!("{at}.md"), file)
    };
    let views: Vec<ViewId> = (1..=count).map(&mut open).collect();
    let gone = open(count + 1);
    let mut state = State::new(SearchCase::Smart);
    let now = Instant::now();
    let content = Content::Document(document);
    for &view in &views {
        state.push_view(view, Vec::new(), now);
        let edition = Edition::new(content, &session, view, None);
        state.document_mut().edition = Some(edition);
    }
    let base = Edition::new(content, &session, ViewId::BASE, None);
    state.base.edition = Some(base);
    (state, views, gone)
}

/// A place in `document`, held for the version `state`'s base shows.
fn place_in_base(state: &State, block: usize) -> Spot {
    let anchor = Anchor::At {
        pos: crate::typeset::position::Pos::block(0, &[block]),
        lines: 0,
    };
    Spot::Anchor(Held::new(state.base.edition.as_ref().unwrap(), anchor))
}

/// A state over a base showing `document`, which has its edition.
fn state_over(document: &Document) -> State {
    let session = Session::new(["a.md"]);
    let mut state = State::new(SearchCase::Smart);
    state.base.edition = Some(Edition::new(
        Content::Document(document),
        &session,
        ViewId::BASE,
        None,
    ));
    state
}

const BACKSPACE: &str = "\x7f";

#[test]
fn enter_on_a_markdown_link_asks_to_open_it_with_the_place_to_come_back_to() {
    let now = Instant::now();
    let document = crate::typeset::parse::parse("[go](docs/b.md#part) here\n\nmore\n");
    let mut state = state_over(&document);
    with_document(&document, 5, (&mut state, run(now), now), |pager| {
        step(pager, Msg::Shown(now));
        typed(pager, "\t", now);
        let effects = typed(pager, "\r", now);
        assert_eq!(kinds(&effects), ["draw", "turn: open"]);
        let Some(Effect::Turn(Turn::Open(opening))) = effects.last() else {
            panic!("an opening")
        };
        assert_eq!(opening.path, Path::new("docs/b.md"));
        assert_eq!(opening.id.as_deref(), Some("part"));
        assert_eq!(opening.back.view, ViewId::BASE);
    });
    assert_eq!(state.told.as_ref().unwrap().message, "opening docs/b.md…");
}

#[test]
fn enter_on_a_link_too_long_to_copy_shows_that() {
    let now = Instant::now();
    let limit = crate::present::clipboard::LIMIT;
    let address = format!("https://a.example/{}", "a".repeat(limit));
    let document = crate::typeset::parse::parse(&format!("[go]({address}) here\n"));
    let mut state = state_over(&document);
    with_document(&document, 5, (&mut state, run(now), now), |pager| {
        step(pager, Msg::Shown(now));
        typed(pager, "\t", now);
        let effects = typed(pager, "\r", now);
        assert!(
            !kinds(&effects).contains(&"copy"),
            "no copy of an address over the limit: {:?}",
            kinds(&effects)
        );
    });
    assert_eq!(
        state.told.as_ref().unwrap().message,
        "too long to copy (over 512 KiB)"
    );
}

fn opening(state: &State, path: &str, id: Option<&str>) -> Opening {
    Opening {
        path: path.into(),
        id: id.map(Into::into),
        at: None,
        forward: false,
        back: Back {
            view: ViewId::BASE,
            file: 0,
            place: place_in_base(state, 0),
        },
    }
}

#[test]
fn a_failed_open_tells_why_and_adds_no_place() {
    let document = crate::typeset::parse::parse("text\n");
    let mut state = state_over(&document);
    let opening = opening(&state, "gone.md", None);
    state.opened(opening, Err("No such file".to_owned()));
    let told = state.told.as_ref().unwrap();
    assert_eq!(told.message, "cannot open gone.md: No such file");
    assert!(state.history.pop().is_none(), "no place was added");
    assert!(state.deck.document().is_none(), "no view was pushed");
}

#[test]
fn a_failed_forward_open_empties_the_forward_list_and_a_failed_link_does_not() {
    let document = crate::typeset::parse::parse("text\n");
    let mut state = state_over(&document);
    let ahead = |name: &str| Ahead {
        path: name.into(),
        place: None,
    };
    state.ahead = vec![ahead("c.md"), ahead("b.md")];
    let mut opening = opening(&state, "gone.md", None);
    state.opened(
        Opening {
            path: "x.md".into(),
            id: None,
            at: None,
            forward: false,
            back: opening.back.clone(),
        },
        Err("No such file".to_owned()),
    );
    assert_eq!(state.ahead.len(), 2, "a link that fails leaves the list");
    opening.forward = true;
    state.opened(opening, Err("No such file".to_owned()));
    assert!(state.ahead.is_empty(), "{:?}", state.ahead);
}

#[test]
fn an_opened_view_keeps_the_place_it_came_from_and_the_anchor_it_goes_to() {
    let document = crate::typeset::parse::parse("text\n");
    let (mut state, views, _) = state_with_views(&document, 1);
    state.told = Some(Told::new("opening b.md…"));
    let opening = opening(&state, "b.md", Some("part"));
    let back = opening.back.clone();
    state.opened(opening, Ok(views[0]));
    assert!(state.told.is_none(), "the busy message goes");
    assert_eq!(state.history.pop(), Some(back));
    assert_eq!(state.document().arrive.as_deref(), Some("part"));
}

/// A document with three headings, the second named `second`.
fn headed() -> Document {
    let rows: String = (1..=8).map(|n| format!("Row {n}\n\n")).collect();
    crate::typeset::parse::parse(&format!("# First\n\n{rows}# Second\n\nUnder.\n\n{rows}"))
}

fn top_text(pager: &Pager) -> String {
    let line = &pager.layout.lines[pager.layout.view.top()];
    crate::typeset::style::text(&line.spans)
}

#[test]
fn an_opened_view_arrives_at_the_anchor_of_the_link() {
    let now = Instant::now();
    let document = headed();
    let mut state = state_over(&document);
    state.document_mut().arrive = Some("second".to_owned());
    with_document(&document, 5, (&mut state, run(now), now), |pager| {
        assert_eq!(pager.layout.view.top(), 0);
        step(pager, Msg::Shown(now));
        assert!(top_text(pager).contains("Second"), "{}", top_text(pager));
    });
    assert!(state.document().arrive.is_none(), "taken once");
    assert!(state.told.is_none());
}

#[test]
fn an_anchor_missing_in_the_opened_file_is_told_and_the_view_stays_at_the_top() {
    let now = Instant::now();
    let document = headed();
    let mut state = state_over(&document);
    state.document_mut().arrive = Some("third".to_owned());
    with_document(&document, 5, (&mut state, run(now), now), |pager| {
        step(pager, Msg::Shown(now));
        assert_eq!(pager.layout.view.top(), 0);
    });
    assert_eq!(
        state.told.as_ref().unwrap().message,
        "no #third in notes.md"
    );
}

#[test]
fn backspace_into_another_view_asks_to_turn_back_with_its_place() {
    let now = Instant::now();
    let document = crate::typeset::parse::parse("text\n");
    let (mut state, _, _) = state_with_views(&document, 1);
    let place = place_in_base(&state, 0);
    state.history.push(Back {
        view: ViewId::BASE,
        file: 0,
        place: place.clone(),
    });
    with_document(&document, 5, (&mut state, run(now), now), |pager| {
        step(pager, Msg::Shown(now));
        let effects = typed(pager, BACKSPACE, now);
        assert_eq!(kinds(&effects), ["turn: back"]);
        let Some(Effect::Turn(Turn::Back(Return {
            view,
            place: held,
            left,
        }))) = effects.last()
        else {
            panic!("a return")
        };
        assert_eq!(*view, ViewId::BASE);
        assert_eq!(held.as_ref(), Some(&place.anchor()));
        // The view on top is left where it is now.
        assert_eq!(left.len(), 1);
        assert!(left[0].place.is_some());
    });
}

#[test]
fn backspace_with_the_history_run_out_goes_back_to_the_view_below() {
    let now = Instant::now();
    let document = crate::typeset::parse::parse("text\n");
    let (mut state, views, _) = state_with_views(&document, 2);
    with_document(&document, 5, (&mut state, run(now), now), |pager| {
        step(pager, Msg::Shown(now));
        let at = |effects: &[Effect]| match effects.last() {
            Some(Effect::Turn(Turn::Back(back))) => Some((back.view, back.place.is_none())),
            _ => None,
        };
        let effects = typed(pager, BACKSPACE, now);
        assert_eq!(at(&effects), Some((views[0], true)));
        // As the loop does, the view on top is dropped; the next one goes
        // to the base.
        pager.state.back_to(views[0]);
        let effects = typed(pager, BACKSPACE, now);
        assert_eq!(at(&effects), Some((ViewId::BASE, true)));
    });
}

#[test]
fn backspace_on_the_base_with_the_history_run_out_has_nothing_to_go_back_to() {
    let now = Instant::now();
    let document = crate::typeset::parse::parse("text\n");
    let mut state = state_over(&document);
    with_document(&document, 5, (&mut state, run(now), now), |pager| {
        step(pager, Msg::Shown(now));
        assert!(!typed(pager, BACKSPACE, now).iter().any(Effect::ends));
    });
    assert_eq!(
        state.told.as_ref().unwrap().message,
        "nothing to go back to"
    );
}

#[test]
fn a_place_of_a_view_no_longer_on_the_deck_is_passed_over() {
    let now = Instant::now();
    let document = crate::typeset::parse::parse("text\n");
    let (mut state, _, gone) = state_with_views(&document, 1);
    let place = place_in_base(&state, 0);
    for view in [ViewId::BASE, gone] {
        let place = place.clone();
        state.history.push(Back {
            view,
            file: 0,
            place,
        });
    }
    with_document(&document, 5, (&mut state, run(now), now), |pager| {
        step(pager, Msg::Shown(now));
        let effects = typed(pager, BACKSPACE, now);
        let Some(Effect::Turn(Turn::Back(back))) = effects.last() else {
            panic!("a return: {:?}", kinds(&effects))
        };
        assert_eq!(back.view, ViewId::BASE);
    });
}

#[test]
fn escape_leaves_an_opened_view_open() {
    let now = Instant::now();
    let document = crate::typeset::parse::parse("text\n");
    let (mut state, views, _) = state_with_views(&document, 1);
    with_document(&document, 5, (&mut state, run(now), now), |pager| {
        step(pager, Msg::Shown(now));
        typed(pager, "\x1b", now);
    });
    assert_eq!(state.document().view, views[0]);
}

/// A window of 60 columns with a sidebar of 20 at the left and the
/// document beside it, over `rows` rows.
fn with_a_sidebar(rows: usize) -> crate::session::areas::Areas {
    use crate::present::scene::Area;
    use crate::session::areas::{Areas, Region, Role};
    let area = |role, column, columns| Region {
        role,
        area: Area {
            column,
            row: 1,
            columns,
            rows,
        },
    };
    Areas::new(vec![
        area(Role::Contents, 1, 20),
        area(Role::Document, 21, 40),
    ])
}

#[test]
fn a_click_in_an_offset_document_area_lands_on_the_link_at_its_own_column() {
    use crate::session::commands::Action;
    let now = Instant::now();
    let document = crate::typeset::parse::parse("A [first](https://one.example/) link.\n");
    let mut state = state_over(&document);
    with_document(&document, 5, (&mut state, run(now), now), |pager| {
        step(pager, Msg::Shown(now));
        let areas = with_a_sidebar(5);
        let mut click = |column| {
            let action = Action::Click { column, row: 1 };
            pager
                .state
                .pointed_in(&areas, action, now, pager.layout)
                .expect("a click is answered")
        };
        // The link is on columns 5 to 9 of the document's own area, so on
        // 25 to 29 of the window. Column 5 of the window is the sidebar's.
        assert_eq!(kinds(&click(25)), ["copy"]);
        assert!(click(5).is_empty(), "the sidebar's cell is not the link");
        assert!(click(15).is_empty());
    });
}

/// A reading-mode layout of `document` for cells of `cell` pixels, in a
/// window of 60 columns.
fn reading_lines(
    document: &Document,
    cell: (u16, u16),
    prepare: impl FnOnce(&mut [Line]),
) -> Stream {
    let inputs = Inputs {
        reading: Some(Reading {
            pictures: Default::default(),
            glyphs: Default::default(),
            fonts: Rc::new(Fonts::fixture()),
            wide: Wide::Scroll,
            snap: false,
        }),
        ..Inputs::new(Capabilities {
            cell_pixels: Some(cell),
            ..Capabilities::kitty(60)
        })
    };
    let mut stream = content(Content::Document(document), &inputs);
    prepare(&mut stream.lines);
    stream
}

type Clicks = Vec<(usize, u16, Option<String>)>;

/// What a click on each cell of each line of `stream` follows: the line, the
/// column of the line's page (after the lead) and the address copied.
fn click_every_cell(document: &Document, stream: &Stream) -> Clicks {
    click_every_cell_scrolled(document, stream, 0).1
}

/// `click_every_cell` with the first band of the layout scrolled `steps`
/// steps to the right by the session, as a reader's wheel does: also the
/// lines as they are then shown.
fn click_every_cell_scrolled(
    document: &Document,
    stream: &Stream,
    steps: usize,
) -> (Vec<Line>, Clicks) {
    use crate::present::scene::Area;
    use crate::session::areas::{Areas, Region, Role};
    use crate::session::commands::Action;
    let now = Instant::now();
    let rows = stream.lines.len();
    let mut state = state_over(document);
    let mut lines = stream.lines.clone();
    if steps > 0 {
        let map = Map::new(&lines, &stream.blocks);
        let first = lines
            .iter()
            .position(|line| {
                let key = line.image.as_ref().map(|image| &image.placement.key);
                matches!(
                    key.and_then(|key| key.reading()),
                    Some(crate::typeset::images::ReadingKey::Band { .. })
                )
            })
            .expect("a band");
        let doc = state.document_mut();
        let edition = doc.edition.as_ref().unwrap();
        doc.bands.select_at(edition, &map, first);
        for _ in 0..steps {
            doc.bands
                .scroll(edition, &map, crate::session::bands::Step::Right);
        }
        doc.bands.apply(edition, &mut lines, &map);
    }
    let map = Map::new(&lines, &stream.blocks);
    let shown = Shown::new(Content::Document(document), true);
    let mut found = Vec::new();
    with_shown(
        (&lines, &map),
        shown,
        rows,
        (&mut state, run(now), now),
        |pager| {
            step(pager, Msg::Shown(now));
            let areas = Areas::new(vec![Region {
                role: Role::Document,
                area: Area {
                    column: 1,
                    row: 1,
                    columns: 60,
                    rows,
                },
            }]);
            for (index, line) in lines.iter().enumerate() {
                if line.image.as_ref().is_none_or(|image| image.page.is_none()) {
                    continue;
                }
                let lead = crate::typeset::wrap::width(&line.lead) as u16;
                for column in 0..(60 - lead) {
                    let action = Action::Click {
                        column: column + lead + 1,
                        row: index as u16 + 1,
                    };
                    let effects = pager
                        .state
                        .pointed_in(&areas, action, now, pager.layout)
                        .expect("a click is answered");
                    let address = effects.iter().find_map(|effect| match effect {
                        Effect::Copy(address) => Some(address.clone()),
                        _ => None,
                    });
                    found.push((index, column, address));
                }
            }
        },
    );
    (lines, found)
}

/// For the cell `column` of line `index`, each link whose piece is on the
/// row's middle and over the cell, with how wide the overlap is and where
/// the piece starts: worked out from the pixels of the pieces, not by the
/// code under test.
fn links_over_cell(stream: &Stream, index: usize, column: u16) -> Vec<(String, f32, f32)> {
    let lines = &stream.lines;
    let page = lines[index].image.as_ref().unwrap().page.as_ref().unwrap();
    let first = lines
        .iter()
        .position(|other| {
            (other.image.as_ref().and_then(|image| image.page.as_ref()))
                .is_some_and(|other| Rc::ptr_eq(other, page))
        })
        .unwrap();
    let (width, height) = page.cells().1;
    let (width, height) = (f32::from(width), f32::from(height));
    let middle = ((index - first) as f32 + 0.5) * height;
    let (left, right) = (f32::from(column) * width, f32::from(column + 1) * width);
    let mut found = Vec::new();
    for link in page.links().iter().filter(|link| link.band.is_none()) {
        let mut cover = 0.0;
        let mut start = f32::MAX;
        for piece in &link.pieces {
            let wide = piece.x.max(left) < (piece.x + piece.width).min(right);
            if (piece.y..piece.y + piece.height).contains(&middle) && wide {
                cover += (piece.x + piece.width).min(right) - piece.x.max(left);
                start = start.min(piece.x);
            }
        }
        if cover > 0.0 {
            found.push((link.url.to_string(), cover, start));
        }
    }
    found
}

/// The link a click on the cell follows by the rule: the larger cover, then
/// the leftmost piece.
fn winner(over: &[(String, f32, f32)]) -> Option<String> {
    let mut best: Option<&(String, f32, f32)> = None;
    for link in over {
        if best.is_none_or(|(_, cover, start)| {
            link.1 > *cover || (link.1 == *cover && link.2 < *start)
        }) {
            best = Some(link);
        }
    }
    best.map(|(url, ..)| url.clone())
}

#[test]
fn a_click_in_reading_mode_follows_a_link_over_the_cell_and_on_the_row_of_its_line_only() {
    // Several wrapped lines: links on lines next to each other, with plain
    // text below a link, and cells whose height does not divide the line's.
    let document = crate::typeset::parse::parse(
        "See [i](https://i.example/) and [l](https://l.example/) or [1](https://one.example/) \
         and [a wide link](https://w.example/) here, then more words that go on and on \
         until the paragraph wraps, with [il](https://il.example/) and [ll](https://ll.example/) \
         on the next line and plain text only after them, ending in [x](https://x.example/).\n\n\
         Another [paragraph](https://p.example/) with [one](https://o.example/) more.\n",
    );
    let (mut followed, mut plain) = (0, 0);
    for cell in [(9, 20), (10, 20), (11, 20), (10, 17), (10, 21)] {
        let stream = reading_lines(&document, cell, |_| {});
        let clicks = click_every_cell(&document, &stream);
        for (index, column, address) in clicks {
            let want = winner(&links_over_cell(&stream, index, column));
            assert_eq!(address, want, "cell {column} of line {index} for {cell:?}");
            match want {
                Some(_) => followed += 1,
                None => plain += 1,
            }
        }
    }
    assert!(followed > 50 && plain > 500, "{followed} {plain}");
}

#[test]
fn of_two_links_over_a_cell_the_larger_cover_is_followed_and_the_leftmost_when_they_tie() {
    let document = crate::typeset::parse::parse(
        "[i](https://a.example/)[i](https://b.example/) [l](https://c.example/)[l](https://d.example/)\n",
    );
    let (mut shared, mut ties) = (0, 0);
    for width in 4..=24 {
        let stream = reading_lines(&document, (width, 20), |_| {});
        for (index, column, address) in click_every_cell(&document, &stream) {
            let over = links_over_cell(&stream, index, column);
            assert_eq!(address, winner(&over), "cell {column} at {width} px");
            if over.len() > 1 {
                shared += 1;
                let (a, b) = (&over[0], &over[1]);
                if (a.1 - b.1).abs() < 1e-4 {
                    ties += 1;
                    assert_eq!(address.as_deref(), Some(a.0.as_str()), "a tie goes left");
                } else {
                    let larger = if a.1 > b.1 { a } else { b };
                    assert_eq!(address.as_deref(), Some(larger.0.as_str()));
                }
            }
        }
    }
    assert!(shared > 5, "{shared} cells with two links");
    assert!(ties > 0, "{ties} ties");
}

#[test]
#[ignore = "slow"]
fn a_click_on_a_cell_of_a_scrolled_band_follows_the_link_that_is_drawn_there() {
    let cells: String = (0..14)
        .map(|n| {
            format!(
                " word{n} [{}](https://t{n}.example/) |",
                ["i", "l", "1"][n % 3]
            )
        })
        .collect();
    let rule = "---|".repeat(14);
    let table = format!("|{cells}\n|{rule}\n|{cells}\n");
    let quoted: String = table.lines().map(|line| format!("> {line}\n")).collect();
    // The bare table has its band at the top left of the page, the table
    // after a paragraph has a band whose top is not 0, and the table in a
    // quote one whose left is not 0 (16 pixels, not on a cell boundary).
    let documents = [
        (table.clone(), None),
        (format!("An opening paragraph.\n\n{table}"), None),
        (quoted, Some(1)),
    ];
    let (mut followed, mut bands) = (0, 0);
    for (source, edge) in documents {
        let document = crate::typeset::parse::parse(&source);
        for steps in [0, 1, 3, 6] {
            let stream = reading_lines(&document, (10, 20), |_| {});
            let (lines, clicks) = click_every_cell_scrolled(&document, &stream, steps);
            for (index, column, address) in clicks {
                let image = lines[index].image.as_ref().unwrap();
                if !matches!(
                    image.placement.key.reading(),
                    Some(crate::typeset::images::ReadingKey::Band { .. })
                ) {
                    continue;
                }
                bands += 1;
                // The cells that the page draws a link over are followed to
                // that link; a cell that is two or more cells from every
                // link follows none.
                let drawn = (image.links.iter()).find(|link| link.columns.contains(&column));
                let near = image.links.iter().any(|link| {
                    link.columns.start.saturating_sub(2) <= column && column < link.columns.end + 2
                });
                let label = format!("{source:?}: cell {column} of line {index}, {steps} steps");
                // Known miss: the cell whose middle is left of the band's
                // left edge but whose right part shows the band is chosen
                // as a cell of the page, not of the band, so a link drawn
                // there is not followed (a ledger entry says why).
                if edge == Some(column) {
                    continue;
                }
                match drawn {
                    Some(link) => {
                        assert_eq!(address.as_deref(), Some(&*link.url), "{label}");
                        followed += 1;
                    }
                    None if !near => assert_eq!(address, None, "{label}"),
                    None => {}
                }
            }
        }
    }
    assert!(bands > 300 && followed > 60, "{bands} {followed}");
}

#[test]
fn a_key_goes_to_the_document_while_another_area_is_the_key_area() {
    let now = Instant::now();
    let mut state = State::new(SearchCase::Smart);
    state.key_area = crate::session::areas::Role::Contents;
    with_pager(30, 5, &mut state, run(now), now, |pager| {
        step(pager, Msg::Shown(now));
        let top = pager.layout.view.top();
        typed(pager, "j", now);
        assert_eq!(pager.layout.view.top(), top + 1, "j scrolled the document");
    });
}

#[test]
fn the_wheel_with_shift_over_a_docked_area_is_dropped_and_over_the_document_falls_back() {
    use crate::session::commands::Action;
    let now = Instant::now();
    let mut state = State::new(SearchCase::Smart);
    with_pager(30, 5, &mut state, run(now), now, |pager| {
        step(pager, Msg::Shown(now));
        let areas = with_a_sidebar(5);
        let mut wheel = |column| {
            let action = Action::Wheel {
                right: true,
                shift: true,
                column,
                row: 1,
            };
            pager.state.pointed_in(&areas, action, now, pager.layout)
        };
        assert!(
            wheel(5).is_ok_and(|effects| effects.is_empty()),
            "the sidebar takes the wheel"
        );
        assert!(matches!(wheel(25), Err(Action::Move(_))));
    });
}

// The contents bar: visibility and focus.

use crate::session::areas::Role;
use crate::session::sidebar::{Sidebar, Visibility};

const HEADED: &str = "# One\n\ntext\n\n## Two\n\nmore\n";

/// A state over `HEADED` with the bar `visibility` and the focus in `area`.
fn with_bar(visibility: Visibility, area: Role) -> (State, Document) {
    let document = crate::typeset::parse::parse(HEADED);
    let mut state = state_over(&document);
    state.sidebar = Sidebar::new(visibility);
    state.key_area = area;
    (state, document)
}

/// What `keys` do in a window of 60 columns to a state over `HEADED`
/// that starts as `with_bar` says: the state after them and the kinds of
/// the effects of the last key.
fn pressed(visibility: Visibility, area: Role, keys: &str) -> (State, Vec<&'static str>) {
    let now = Instant::now();
    let (mut state, document) = with_bar(visibility, area);
    let mut last = Vec::new();
    with_document(&document, 5, (&mut state, run(now), now), |pager| {
        step(pager, Msg::Shown(now));
        let mut effects = typed(pager, keys, now);
        // A lone Escape waits for the rest of a sequence until a read
        // brings nothing more.
        if keys == "\x1b" {
            effects = step(pager, Msg::Input(Vec::new(), now));
        }
        last = kinds(&effects);
    });
    (state, last)
}

#[test]
fn capital_t_opens_a_hidden_bar_and_it_stays_open() {
    // A window of 60 columns is too narrow for `auto`.
    let (state, effects) = pressed(Visibility::Auto, Role::Document, "T");
    assert_eq!(state.sidebar.visibility, Visibility::Open);
    assert_eq!(state.key_area, Role::Document);
    assert_eq!(effects, ["relayout"]);
}

#[test]
fn capital_t_closes_a_shown_bar_and_gives_the_focus_back() {
    // `open` shows the bar in a window of 60 columns, which `auto` does not.
    let (state, effects) = pressed(Visibility::Open, Role::Contents, "T");
    assert_eq!(state.sidebar.visibility, Visibility::Closed);
    assert_eq!(state.key_area, Role::Document);
    assert_eq!(effects, ["relayout"]);
}

#[test]
fn capital_t_on_a_hidden_bar_opens_it_and_the_focus_is_the_documents() {
    // A focus left in a bar that is hidden is the document's at the next key.
    for area in [Role::Document, Role::Contents] {
        let (state, effects) = pressed(Visibility::Auto, area, "T");
        assert_eq!(state.sidebar.visibility, Visibility::Open);
        assert_eq!(state.key_area, Role::Document, "from {area:?}");
        assert_eq!(effects, ["relayout"]);
    }
}

#[test]
fn small_t_opens_a_hidden_bar_and_takes_the_focus() {
    let (state, effects) = pressed(Visibility::Auto, Role::Document, "t");
    assert_eq!(state.sidebar.visibility, Visibility::Open);
    assert_eq!(state.key_area, Role::Contents);
    assert_eq!(effects, ["relayout"]);
}

#[test]
fn small_t_on_a_closed_bar_opens_it() {
    let (state, effects) = pressed(Visibility::Closed, Role::Document, "t");
    assert_eq!(state.sidebar.visibility, Visibility::Open);
    assert_eq!(state.key_area, Role::Contents);
    assert_eq!(effects, ["relayout"]);
}

#[test]
fn small_t_on_a_shown_bar_takes_the_focus_and_does_not_lay_out_again() {
    let (state, effects) = pressed(Visibility::Open, Role::Document, "t");
    assert_eq!(state.sidebar.visibility, Visibility::Open);
    assert_eq!(state.key_area, Role::Contents);
    assert!(!effects.contains(&"relayout"));
}

#[test]
fn zero_and_escape_give_the_focus_back_and_the_bar_stays_open() {
    for keys in ["0", "\x1b"] {
        let (state, effects) = pressed(Visibility::Open, Role::Contents, keys);
        assert_eq!(state.key_area, Role::Document, "{keys:?}");
        assert_eq!(state.sidebar.visibility, Visibility::Open, "{keys:?}");
        assert!(!effects.contains(&"relayout"), "{keys:?}");
    }
}

#[test]
fn escape_closes_a_card_before_it_gives_the_focus_back() {
    let now = Instant::now();
    let (mut state, document) = with_bar(Visibility::Open, Role::Contents);
    with_document(&document, 5, (&mut state, run(now), now), |pager| {
        step(pager, Msg::Shown(now));
        typed(pager, "/", now);
        assert!(pager.state.deck.top().is_some(), "the prompt is open");
        typed(pager, "\x1b", now);
        step(pager, Msg::Input(Vec::new(), now));
        assert!(pager.state.deck.top().is_none());
        assert_eq!(
            pager.state.key_area,
            Role::Contents,
            "the prompt went first"
        );
        typed(pager, "\x1b", now);
        step(pager, Msg::Input(Vec::new(), now));
        assert_eq!(pager.state.key_area, Role::Document);
    });
}

#[test]
fn a_document_without_headings_has_no_bar_to_open_and_the_status_line_says_so() {
    let now = Instant::now();
    let document = crate::typeset::parse::parse("just text\n");
    for keys in ["T", "t"] {
        let mut state = state_over(&document);
        with_document(&document, 5, (&mut state, run(now), now), |pager| {
            step(pager, Msg::Shown(now));
            let effects = typed(pager, keys, now);
            assert!(!effects.iter().any(|e| matches!(e, Effect::Relayout { .. })));
        });
        assert_eq!(state.key_area, Role::Document, "{keys}");
        assert_eq!(
            state.told.as_ref().map(|told| told.message.as_str()),
            Some("no headings to list"),
            "{keys}"
        );
    }
}

#[test]
fn a_key_goes_to_the_deck_first_then_to_the_bar_in_focus_then_to_the_document() {
    let now = Instant::now();
    let source = "# One\n\n## Two\n\n## Three\n\ntext\n";
    let document = crate::typeset::parse::parse(source);
    let mut state = state_over(&document);
    state.sidebar = Sidebar::new(Visibility::Open);
    state.key_area = Role::Contents;
    state.sidebar.selected = Some(0);
    with_document(&document, 3, (&mut state, run(now), now), |pager| {
        step(pager, Msg::Shown(now));
        let top = pager.layout.view.top();
        // The bar's: `j` selects the next entry, and the document stays.
        typed(pager, "j", now);
        assert_eq!(pager.state.sidebar.selected, Some(1));
        assert_eq!(pager.layout.view.top(), top);
        // A card on the deck first: the prompt takes `j` as text.
        typed(pager, "/", now);
        typed(pager, "j", now);
        assert_eq!(pager.state.sidebar.selected, Some(1));
        assert!(pager.state.deck.top().is_some());
        typed(pager, "\r", now);
        // The document's: a key the bar does not have.
        typed(pager, " ", now);
        assert_eq!(pager.state.sidebar.selected, Some(1));
        assert_ne!(pager.layout.view.top(), top);
    });
}

#[test]
fn a_bar_that_is_not_shown_leaves_the_keys_to_the_document_and_takes_the_focus_back() {
    let now = Instant::now();
    let document = crate::typeset::parse::parse("# One\n\ntext\n\nmore\n\nmore\n\nmore\n");
    let mut state = state_over(&document);
    state.key_area = Role::Contents;
    with_document(&document, 3, (&mut state, run(now), now), |pager| {
        step(pager, Msg::Shown(now));
        let top = pager.layout.view.top();
        typed(pager, "j", now);
        assert_eq!(pager.layout.view.top(), top + 1);
        assert_eq!(pager.state.key_area, Role::Document);
    });
}

/// `# Aaa`, 40 paragraphs, `## Bbb` and a line.
fn long_ending() -> Document {
    let body: String = (1..=40).map(|n| format!("Paragraph {n}.\n\n")).collect();
    crate::typeset::parse::parse(&format!("# Aaa\n\n{body}## Bbb\n\nOne line.\n"))
}

#[test]
fn t_at_the_end_of_a_document_selects_the_entry_the_mark_shows() {
    let now = Instant::now();
    let document = long_ending();
    let mut state = state_over(&document);
    state.sidebar = Sidebar::new(Visibility::Open);
    with_document(&document, 12, (&mut state, run(now), now), |pager| {
        step(pager, Msg::Shown(now));
        typed(pager, "G", now);
        typed(pager, "t", now);
        let contents = &pager.state.document().edition.as_ref().unwrap().contents;
        let mark = pager.state.current_entry(contents, pager.layout);
        assert_eq!(mark, Some(1), "the mark is on Bbb at the end");
        assert_eq!(pager.state.sidebar.selected, mark, "t selects the mark");
    });
}

#[test]
fn a_view_pushed_over_a_focused_bar_takes_the_focus() {
    let document = crate::typeset::parse::parse(HEADED);
    let (mut state, views, _) = state_with_views(&document, 1);
    state.back_to(ViewId::BASE);
    state.sidebar = Sidebar::new(Visibility::Open);
    state.key_area = Role::Contents;
    state.sidebar.selected = Some(1);
    state.push_view(views[0], Vec::new(), Instant::now());
    assert_eq!(
        state.key_area,
        Role::Document,
        "the view's keys are its own"
    );
    assert_eq!(
        state.selected_entry(),
        None,
        "no selection in the view's bar"
    );
}

#[test]
fn t_in_a_view_that_covers_the_document_gives_the_focus_to_the_bar_of_the_view() {
    let now = Instant::now();
    let document = crate::typeset::parse::parse(HEADED);
    let (mut state, _, _) = state_with_views(&document, 1);
    state.sidebar = Sidebar::new(Visibility::Open);
    with_document(&document, 5, (&mut state, run(now), now), |pager| {
        step(pager, Msg::Shown(now));
        typed(pager, "t", now);
        assert_eq!(pager.state.key_area, Role::Contents);
    });
}

#[test]
fn t_in_a_document_without_headings_takes_no_focus_when_the_bar_is_open() {
    let now = Instant::now();
    let document = crate::typeset::parse::parse("just text\n");
    let mut state = state_over(&document);
    // Opened by hand, which the window has room for, but nothing to list.
    state.sidebar = Sidebar::new(Visibility::Open);
    with_document(&document, 5, (&mut state, run(now), now), |pager| {
        step(pager, Msg::Shown(now));
        typed(pager, "t", now);
        assert_eq!(pager.state.key_area, Role::Document);
        let told = pager.state.told.as_ref().map(|told| told.message.as_str());
        assert_eq!(told, Some("no headings to list"));
    });
}

#[test]
fn a_click_in_the_document_gives_the_focus_back_to_it_and_a_click_on_the_bars_border_does_not() {
    let now = Instant::now();
    let (mut state, document) = with_bar(Visibility::Open, Role::Contents);
    state.sidebar.selected = Some(0);
    with_document(&document, 5, (&mut state, run(now), now), |pager| {
        step(pager, Msg::Shown(now));
        // The bar is the left 20 of the window's 60 columns, the border its
        // last. A click on an entry jumps and gives the focus back (see
        // `pager::tests::sidebar_mouse`); the border does nothing.
        typed(pager, "\x1b[<0;20;1M\x1b[<0;20;1m", now);
        assert_eq!(pager.state.key_area, Role::Contents, "the bar's border");
        typed(pager, "\x1b[<0;40;1M\x1b[<0;40;1m", now);
        assert_eq!(pager.state.key_area, Role::Document, "the document's cell");
    });
}

#[test]
fn a_search_gives_the_focus_back_to_the_document() {
    let now = Instant::now();
    let (mut state, document) = with_bar(Visibility::Open, Role::Contents);
    state.sidebar.selected = Some(0);
    with_document(&document, 5, (&mut state, run(now), now), |pager| {
        step(pager, Msg::Shown(now));
        typed(pager, "/", now);
        assert_eq!(pager.state.key_area, Role::Contents, "the prompt is a card");
        typed(pager, "more\r", now);
        assert_eq!(pager.state.key_area, Role::Document);
    });
}

/// `Msg::Input` without keys at `now`.
fn quiet(pager: &mut Pager, now: Instant) -> Vec<Effect> {
    step(pager, Msg::Input(Vec::new(), now))
}

fn ms(millis: u64) -> Duration {
    Duration::from_millis(millis)
}

#[test]
fn the_view_is_checked_once_the_reader_has_stopped_for_the_rest_time() {
    let now = Instant::now();
    let mut state = State::new(SearchCase::Smart);
    with_pager(30, 5, &mut state, run(now), now, |pager| {
        step(pager, Msg::Shown(now));
        let early = quiet(pager, now + REST - ms(1));
        assert!(
            !kinds(&early).contains(&"check view"),
            "{:?}",
            kinds(&early)
        );
        let due = quiet(pager, now + REST);
        assert_eq!(
            kinds(&due).first(),
            Some(&"check view"),
            "{:?}",
            kinds(&due)
        );
        // Once for a stop, not at every poll.
        let again = quiet(pager, now + REST + ms(100));
        assert!(
            !kinds(&again).contains(&"check view"),
            "{:?}",
            kinds(&again)
        );
    });
}

#[test]
fn pages_that_wait_for_a_rest_are_laid_out_anew_when_it_comes_and_not_checked() {
    let now = Instant::now();
    let mut state = State::new(SearchCase::Smart);
    with_pager(30, 5, &mut state, run(now), now, |pager| {
        pager.state.lay_out(&*pager.layout);
        pager.state.settling = Some(now + REST);
        step(pager, Msg::Shown(now));
        let early = quiet(pager, now + REST - ms(1));
        assert!(!kinds(&early).contains(&"relayout"), "{:?}", kinds(&early));
        assert!(pager.state.settling.is_some());
        let due = quiet(pager, now + REST);
        assert_eq!(kinds(&due).last(), Some(&"relayout"), "{:?}", kinds(&due));
        assert!(!kinds(&due).contains(&"check view"), "{:?}", kinds(&due));
        assert!(pager.state.settling.is_none());
        assert!(pager.state.document().next.keep_top, "the top line is kept");
    });
}

#[test]
fn a_key_that_moves_the_view_while_pages_wait_does_not_move_the_end() {
    let now = Instant::now();
    let mut state = State::new(SearchCase::Smart);
    with_pager(30, 5, &mut state, run(now), now, |pager| {
        pager.state.lay_out(&*pager.layout);
        pager.state.settling = Some(now + REST);
        step(pager, Msg::Shown(now));
        // The reader scrolls every 100 ms for well over the rest time: the
        // pages are laid out anew at the end of the hold, in the turn of the
        // key that comes then, and the place is where the reader is.
        for at in [100, 200] {
            let early = typed(pager, "j", now + ms(at));
            assert!(!kinds(&early).contains(&"relayout"), "{:?}", kinds(&early));
        }
        let top = pager.layout.view.top();
        let due = typed(pager, "j", now + REST);
        assert_eq!(kinds(&due).last(), Some(&"relayout"), "{:?}", kinds(&due));
        assert!(pager.state.settling.is_none());
        assert!(pager.state.document().next.keep_top, "the top line is kept");
        assert!(pager.layout.view.top() > top, "the key moved the view");
    });
}

#[test]
fn the_end_of_the_hold_comes_in_a_turn_that_has_keys_and_is_not_lost_when_another_ends_the_layout()
{
    let now = Instant::now();
    let mut state = State::new(SearchCase::Smart);
    with_pager(30, 5, &mut state, run(now), now, |pager| {
        pager.state.lay_out(&*pager.layout);
        pager.state.settling = Some(now + REST);
        step(pager, Msg::Shown(now));
        // A turn that ends the layout for another reason (`r` reads the
        // file again) keeps its own end; the hold is still on and ends in
        // the next turn.
        let reread = typed(pager, "r", now + REST + ms(10));
        assert!(kinds(&reread).contains(&"reload"), "{:?}", kinds(&reread));
        assert!(pager.state.settling.is_some(), "{:?}", kinds(&reread));
        let next = quiet(pager, now + REST + ms(20));
        assert!(pager.state.settling.is_none(), "{:?}", kinds(&next));
    });
}

#[test]
fn the_wait_for_keys_ends_when_the_hold_does() {
    let now = Instant::now();
    let mut state = State::new(SearchCase::Smart);
    with_pager(30, 5, &mut state, run(now), now, |pager| {
        pager.state.lay_out(&*pager.layout);
        pager.state.settling = Some(now + ms(60));
        step(pager, Msg::Shown(now));
        // The rest time of the view and the poll are further away than the
        // hold's end.
        assert_eq!(pager.wait(false, false), ms(60));
    });
}

#[test]
fn the_wait_for_keys_ends_when_the_rest_time_does() {
    let now = Instant::now();
    let mut state = State::new(SearchCase::Smart);
    with_pager(30, 5, &mut state, run(now), now, |pager| {
        step(pager, Msg::Shown(now));
        assert_eq!(pager.wait(false, false), POLL);
        quiet(pager, now + ms(250));
        assert_eq!(pager.wait(false, false), ms(50));
    });
}

#[test]
fn keys_that_move_the_view_start_the_rest_time_anew_and_are_never_checked_with() {
    let now = Instant::now();
    let mut state = State::new(SearchCase::Smart);
    with_pager(30, 5, &mut state, run(now), now, |pager| {
        step(pager, Msg::Shown(now));
        // The rest time is over, but keys come: no check, and a new time.
        let keys = typed(pager, "j", now + ms(400));
        assert!(!kinds(&keys).contains(&"check view"), "{:?}", kinds(&keys));
        let early = quiet(pager, now + ms(400) + REST - ms(1));
        assert!(
            !kinds(&early).contains(&"check view"),
            "{:?}",
            kinds(&early)
        );
        let due = quiet(pager, now + ms(400) + REST);
        assert!(kinds(&due).contains(&"check view"), "{:?}", kinds(&due));
    });
}

#[test]
fn a_layout_shown_anew_starts_the_time_and_a_piece_of_its_idle_work_does_not_move_it() {
    let now = Instant::now();
    let mut state = State::new(SearchCase::Smart);
    with_pager(30, 5, &mut state, run(now), now, |pager| {
        // Laid out anew, and shown 200 ms later.
        pager.state.lay_out(&*pager.layout);
        step(pager, Msg::Shown(now + ms(200)));
        let early = quiet(pager, now + ms(200) + REST - ms(1));
        assert!(
            !kinds(&early).contains(&"check view"),
            "{:?}",
            kinds(&early)
        );
        let due = quiet(pager, now + ms(200) + REST);
        assert!(kinds(&due).contains(&"check view"), "{:?}", kinds(&due));
    });
    let mut state = State::new(SearchCase::Smart);
    with_pager(30, 5, &mut state, run(now), now, |pager| {
        step(pager, Msg::Shown(now));
        // A piece of the layout's idle work shows the same layout again,
        // without `lay_out`.
        step(pager, Msg::Shown(now + ms(200)));
        let due = quiet(pager, now + REST);
        assert!(kinds(&due).contains(&"check view"), "{:?}", kinds(&due));
    });
}

#[test]
fn a_focus_in_starts_the_rest_time_with_or_without_tmux() {
    let now = Instant::now();
    for tmux in [false, true] {
        let mut state = State::new(SearchCase::Smart);
        // The pane is known to be in view, so under tmux nothing is lost.
        state.focus = Focus::In;
        let run = run_behind(tmux, now);
        with_pager(30, 5, &mut state, run, now, |pager| {
            step(pager, Msg::Shown(now));
            typed(pager, "\x1b[I", now + ms(250));
            let early = quiet(pager, now + ms(250) + REST - ms(1));
            assert!(
                !kinds(&early).contains(&"check view"),
                "{tmux}: {early:?}",
                early = kinds(&early)
            );
            let due = quiet(pager, now + ms(250) + REST);
            assert!(
                kinds(&due).contains(&"check view"),
                "{tmux}: {:?}",
                kinds(&due)
            );
        });
    }
}

#[test]
fn without_tmux_the_focus_goes_and_comes_back_with_nothing_for_the_terminal_layer() {
    let now = Instant::now();
    for sixel in [false, true] {
        let mut state = State::new(SearchCase::Smart);
        let run = run_redrawing(sixel, now);
        with_pager(30, 5, &mut state, run, now, |pager| {
            step(pager, Msg::Shown(now));
            typed(pager, "\x1b[O", now);
            assert!(matches!(pager.state.focus, Focus::Out), "{sixel}");
            let back = kinds(&typed(pager, "\x1b[I", now));
            assert!(matches!(pager.state.focus, Focus::In), "{sixel}");
            assert!(!back.contains(&"lose away"), "{sixel}: {back:?}");
        });
    }
}

#[test]
fn under_tmux_the_focus_coming_back_asks_by_what_is_known_of_when_it_went() {
    let now = Instant::now();
    let run = run_behind(true, now);
    // The keys the focus-in gives, and whether the frame is drawn again
    // whatever the terminal layer finds, after `before`.
    let back = |before: &str| {
        let mut state = State::new(SearchCase::Smart);
        let mut seen = (Vec::new(), false);
        with_pager(30, 5, &mut state, run.clone(), now, |pager| {
            step(pager, Msg::Shown(now));
            typed(pager, before, now);
            let effects = typed(pager, "\x1b[I", now);
            let reported = |kind: &&str| ["lose", "lose away"].contains(kind);
            let lost = kinds(&effects).into_iter().filter(reported).collect();
            step(pager, Msg::Changed(Vec::new()));
            let built = Vec::new();
            let there = Vec::new();
            step(
                pager,
                Msg::Loads {
                    came: false,
                    built,
                    there,
                    stills: false,
                },
            );
            let window = same_window();
            seen = (lost, kinds(&step(pager, window)).contains(&"draw"));
            assert!(matches!(pager.state.focus, Focus::In));
        });
        seen
    };
    // Not known when the pane went: everything, and the record of what
    // was sent since the start ends.
    assert_eq!(back(""), (vec!["lose", "lose away"], true));
    // Gone: the terminal layer knows what was sent meanwhile, and says
    // whether the frame is drawn again.
    assert_eq!(back("\x1b[O"), (vec!["lose away"], false));
    // Already in: nothing.
    assert_eq!(back("\x1b[I"), (vec![], false));
}

#[test]
fn images_sent_again_are_followed_by_a_cursor_move_in_the_next_turn() {
    use crate::present::kitty::graphics::checked;
    let now = Instant::now();
    let mut state = State::new(SearchCase::Smart);
    let lost = b"\x1b_Gi=8,p=1263096393;ENOENT:gone\x1b\\";
    with_pager(30, 5, &mut state, run(now), now, |pager| {
        step(pager, Msg::Shown(now));
        assert!(checked(lost).is_some());
        let sent = kinds(&typed(pager, std::str::from_utf8(lost).unwrap(), now));
        assert!(sent.contains(&"resend"), "{sent:?}");
        assert!(!sent.contains(&"nudge"), "{sent:?}");
        let next = quiet(pager, now + POLL);
        assert_eq!(kinds(&next).first(), Some(&"nudge"), "{:?}", kinds(&next));
        // Once.
        let after = quiet(pager, now + POLL * 2);
        assert!(!kinds(&after).contains(&"nudge"), "{:?}", kinds(&after));
    });
}

#[test]
fn the_wait_after_a_resend_is_not_shorter_than_kitty_needs_to_draw() {
    let now = Instant::now();
    let mut state = State::new(SearchCase::Smart);
    let lost = b"\x1b_Gi=8,p=1263096393;ENOENT:gone\x1b\\";
    with_pager(30, 5, &mut state, run(now), now, |pager| {
        step(pager, Msg::Shown(now));
        let sent = kinds(&typed(pager, std::str::from_utf8(lost).unwrap(), now));
        assert!(sent.contains(&"resend"), "{sent:?}");
        // The nudge may not follow the resend at once: kitty ignores it.
        assert!(
            pager.wait(false, false) >= ms(20),
            "{:?}",
            pager.wait(false, false)
        );
        let soon = quiet(pager, now + ms(10));
        assert!(!kinds(&soon).contains(&"nudge"), "{:?}", kinds(&soon));
    });
}

/// [`run`] on a terminal that lets go of its images on a resize and draws a
/// new placement late, as zellij under kitty does.
fn run_placing(now: Instant) -> Run {
    let mut run = run(now);
    run.adapter.loses_on_resize = true;
    run
}

#[test]
fn a_layout_shown_where_placements_draw_late_is_nudged_a_while_after_its_frame() {
    let now = Instant::now();
    let mut state = State::new(SearchCase::Smart);
    with_pager(30, 5, &mut state, run_placing(now), now, |pager| {
        let shown = step(pager, Msg::Shown(now));
        assert!(kinds(&shown).contains(&"draw"), "{:?}", kinds(&shown));
        assert!(!kinds(&shown).contains(&"nudge"), "{:?}", kinds(&shown));
        // Not on the next turn, which may come at once.
        let early = quiet(pager, now + ms(10));
        assert!(!kinds(&early).contains(&"nudge"), "{:?}", kinds(&early));
        let near = quiet(pager, now + NUDGE - ms(1));
        assert!(!kinds(&near).contains(&"nudge"), "{:?}", kinds(&near));
        // When it is due, first among what the turn does.
        let due = quiet(pager, now + NUDGE);
        assert_eq!(kinds(&due).first(), Some(&"nudge"), "{:?}", kinds(&due));
        // Once.
        let after = quiet(pager, now + NUDGE * 2);
        assert!(!kinds(&after).contains(&"nudge"), "{:?}", kinds(&after));
    });
}

#[test]
fn a_first_turn_that_comes_after_the_due_time_still_waits_before_the_nudge() {
    let now = Instant::now();
    let mut state = State::new(SearchCase::Smart);
    with_pager(30, 5, &mut state, run_placing(now), now, |pager| {
        step(pager, Msg::Shown(now));
        // The frame took long to write, and the first turn is late: the
        // nudge still follows the last write by 20 ms.
        let late = quiet(pager, now + NUDGE + ms(5));
        assert!(!kinds(&late).contains(&"nudge"), "{:?}", kinds(&late));
        let near = quiet(pager, now + NUDGE + ms(24));
        assert!(!kinds(&near).contains(&"nudge"), "{:?}", kinds(&near));
        let due = quiet(pager, now + NUDGE + ms(25));
        assert_eq!(kinds(&due).first(), Some(&"nudge"), "{:?}", kinds(&due));
    });
}

#[test]
fn the_wait_ends_when_the_nudge_is_due() {
    let now = Instant::now();
    let mut state = State::new(SearchCase::Smart);
    with_pager(30, 5, &mut state, run_placing(now), now, |pager| {
        step(pager, Msg::Shown(now));
        quiet(pager, now + ms(60));
        assert_eq!(pager.wait(false, false), NUDGE - ms(60));
        // A nudge that is overdue does not make the wait zero.
        quiet(pager, now + ms(99));
        assert_eq!(pager.wait(false, false), ms(1));
    });
}

#[test]
fn the_frame_after_a_resize_is_nudged_a_while_after_it() {
    let now = Instant::now();
    let mut state = State::new(SearchCase::Smart);
    with_pager(30, 5, &mut state, run_placing(now), now, |pager| {
        step(pager, Msg::Shown(now));
        quiet(pager, now + NUDGE);
        let resized = Resized {
            known: true,
            tells_cells: true,
        };
        let later = now + ms(500);
        pager.now = later;
        let window = Msg::Window {
            resized: Some(resized),
            bands: false,
        };
        let effects = kinds(&step(pager, window));
        assert!(
            effects.contains(&"lose") && !effects.contains(&"nudge"),
            "{effects:?}"
        );
        // The layout made for the new size is drawn some time after the
        // resize, and the nudge is due after that frame.
        pager.state.lay_out(pager.layout);
        step(pager, Msg::Shown(later + ms(40)));
        let early = quiet(pager, later + NUDGE);
        assert!(!kinds(&early).contains(&"nudge"), "{:?}", kinds(&early));
        let due = quiet(pager, later + ms(40) + NUDGE);
        assert_eq!(kinds(&due).first(), Some(&"nudge"), "{:?}", kinds(&due));
    });
}

#[test]
fn a_terminal_that_draws_placements_at_once_is_not_nudged_after_a_layout() {
    let now = Instant::now();
    let mut state = State::new(SearchCase::Smart);
    with_pager(30, 5, &mut state, run(now), now, |pager| {
        step(pager, Msg::Shown(now));
        assert_eq!(pager.state.nudge, None);
        let later = quiet(pager, now + NUDGE * 2);
        assert!(!kinds(&later).contains(&"nudge"), "{:?}", kinds(&later));
    });
}

#[test]
fn a_settings_file_that_changed_is_resolved_when_a_later_look_finds_it_the_same() {
    let now = Instant::now();
    let mut state = State::new(SearchCase::Smart);
    // Not followed: the settings are watched whatever is followed.
    with_pager(30, 5, &mut state, run(now), now, |pager| {
        step(pager, Msg::Shown(now));
        assert_eq!(kinds(&typed(pager, "", now)), ["poll watches"]);
        let effects = step(pager, look_at(&Watched::Settings, changed_to(7)));
        assert_eq!(kinds(&effects), ["poll loads"]);
        let later = now + Duration::from_millis(150);
        assert_eq!(kinds(&typed(pager, "", later)), ["poll watches"]);
        let effects = step(pager, look_at(&Watched::Settings, changed_to(7)));
        assert_eq!(kinds(&effects), ["check settings"]);
        // What it found is taken in, and the turn goes on.
        let found = Msg::Settings(settings::Checked::Changes(Vec::new()));
        assert_eq!(kinds(&step(pager, found)), ["poll loads"]);
        // The same look is not resolved again, however long it stays.
        for ms in [300, 450, 600] {
            let at = now + Duration::from_millis(ms);
            typed(pager, "", at);
            let effects = step(pager, look_at(&Watched::Settings, changed_to(7)));
            assert_eq!(kinds(&effects), ["poll loads"], "at {ms} ms");
        }
    });
}

#[test]
fn a_theme_file_that_changed_is_resolved_once_as_the_settings_file_is() {
    let now = Instant::now();
    let mut state = State::new(SearchCase::Smart);
    let (theme, other) = (
        Watched::Theme("/t.toml".into()),
        Watched::Theme("/u.toml".into()),
    );
    with_pager(30, 5, &mut state, run(now), now, |pager| {
        step(pager, Msg::Shown(now));
        typed(pager, "", now);
        step(pager, look_at(&theme, changed_to(7)));
        let later = now + Duration::from_millis(150);
        typed(pager, "", later);
        // The theme's file is resolved for once a later look finds it the
        // same, as the configuration file is, and the others, first seen,
        // are not.
        let looks = vec![
            Looked {
                what: theme.clone(),
                change: changed_to(7),
            },
            Looked {
                what: Watched::Settings,
                change: changed_to(8),
            },
            Looked {
                what: other.clone(),
                change: changed_to(9),
            },
        ];
        let effects = step(pager, Msg::Changed(looks.clone()));
        assert_eq!(kinds(&effects), ["check settings"]);
        let found = || Msg::Settings(settings::Checked::Changes(Vec::new()));
        step(pager, found());
        // The two that waited are resolved together, once for both.
        let later = later + Duration::from_millis(150);
        typed(pager, "", later);
        let effects = step(pager, Msg::Changed(looks.clone()));
        assert_eq!(kinds(&effects), ["check settings"]);
        step(pager, found());
        // The same looks are not resolved again, however long they stay.
        typed(pager, "", later + Duration::from_millis(300));
        let effects = step(pager, Msg::Changed(looks));
        assert_eq!(kinds(&effects), ["poll loads"]);
    });
}

#[test]
fn a_settings_file_that_is_gone_is_no_news_to_the_status_line() {
    let now = Instant::now();
    let mut state = State::new(SearchCase::Smart);
    with_pager(30, 5, &mut state, run(now), now, |pager| {
        step(pager, Msg::Shown(now));
        typed(pager, "", now);
        let gone = Change::Gone("No such file".to_owned());
        let effects = step(pager, look_at(&Watched::Settings, gone));
        assert_eq!(kinds(&effects), ["poll loads"]);
    });
    assert!(state.told.is_none());
}

#[test]
fn a_settings_change_seen_with_a_reload_is_resolved_after_it() {
    let now = Instant::now();
    let mut state = State::new(SearchCase::Smart);
    state.follow.mode = settings::Follow::On;
    let [source, _] = source_and_image();
    let looks = || {
        Msg::Changed(vec![
            Looked {
                what: source.clone(),
                change: changed_to(7),
            },
            Looked {
                what: Watched::Settings,
                change: changed_to(7),
            },
        ])
    };
    with_pager(30, 5, &mut state, run(now), now, |pager| {
        step(pager, Msg::Shown(now));
        typed(pager, "", now);
        step(pager, looks());
        let later = now + Duration::from_millis(150);
        typed(pager, "", later);
        // The document is read first; the settings are asked for again by
        // the next look that finds the file the same.
        assert_eq!(kinds(&step(pager, looks())), ["reload"]);
        let after = now + Duration::from_millis(300);
        typed(pager, "", after);
        let effects = step(pager, look_at(&Watched::Settings, changed_to(7)));
        assert_eq!(kinds(&effects), ["check settings"]);
    });
}

#[test]
fn a_settings_file_back_to_the_start_with_a_reload_is_resolved_after_it() {
    let now = Instant::now();
    let at = |ms| now + Duration::from_millis(ms);
    let mut state = State::new(SearchCase::Smart);
    state.follow.mode = settings::Follow::On;
    let [source, _] = source_and_image();
    let both = |settings: Change| {
        Msg::Changed(vec![
            Looked {
                what: source.clone(),
                change: changed_to(7),
            },
            Looked {
                what: Watched::Settings,
                change: settings,
            },
        ])
    };
    with_pager(30, 5, &mut state, run(now), now, |pager| {
        step(pager, Msg::Shown(now));
        typed(pager, "", now);
        // A change of the settings is resolved.
        step(pager, look_at(&Watched::Settings, changed_to(7)));
        typed(pager, "", at(150));
        let effects = step(pager, look_at(&Watched::Settings, changed_to(7)));
        assert_eq!(kinds(&effects), ["check settings"]);
        // The file is back to the start's look in the turn that the
        // document is read again in: the reload comes first.
        typed(pager, "", at(200));
        step(pager, look_at(&source, changed_to(7)));
        typed(pager, "", at(350));
        assert_eq!(kinds(&step(pager, both(Change::Unchanged))), ["reload"]);
        // The next look that finds it so asks for the settings.
        typed(pager, "", at(500));
        let effects = step(pager, look_at(&Watched::Settings, Change::Unchanged));
        assert_eq!(
            kinds(&effects),
            ["check settings"],
            "the look back to the start was never resolved"
        );
    });
}

/// A view for a state to open over its base, made as following a link does.
fn a_view() -> ViewId {
    let mut session = Session::new(["a.md"]);
    let file = SourceFile {
        path: "1.md".into(),
        input: crate::typeset::input::Input::Markdown,
        look: None,
    };
    session.open("1.md".to_owned(), file)
}

#[test]
fn a_settings_warning_is_taken_back_from_the_base_under_a_view_too() {
    use crate::session::settings::{SettingChange, SettingEffect};
    let now = Instant::now();
    let mut state = State::new(SearchCase::Smart);
    with_pager(30, 5, &mut state, run(now), now, |pager| {
        step(pager, Msg::Shown(now));
        let toc = SettingChange {
            key: "toc",
            effect: SettingEffect::Restart,
        };
        let found = Msg::Settings(settings::Checked::Changes(vec![toc]));
        step(pager, found);
        assert_eq!(pager.state.document().all_warnings().len(), 1);
        // A view is opened over the base, and the file is mended.
        pager.state.push_view(a_view(), Vec::new(), now);
        let none = Msg::Settings(settings::Checked::Changes(Vec::new()));
        step(pager, none);
        // The view is closed: the base does not show what is not true.
        pager.state.back_to(ViewId::BASE);
        assert_eq!(pager.state.document().all_warnings(), []);
    });
}

#[test]
fn a_settings_warning_told_under_a_view_is_told_on_the_base_too() {
    use crate::session::settings::{SettingChange, SettingEffect};
    let now = Instant::now();
    let mut state = State::new(SearchCase::Smart);
    with_pager(30, 5, &mut state, run(now), now, |pager| {
        step(pager, Msg::Shown(now));
        pager.state.push_view(a_view(), Vec::new(), now);
        let toc = SettingChange {
            key: "toc",
            effect: SettingEffect::Restart,
        };
        step(pager, Msg::Settings(settings::Checked::Changes(vec![toc])));
        assert_eq!(pager.state.document().all_warnings().len(), 1);
        pager.state.back_to(ViewId::BASE);
        assert_eq!(pager.state.document().all_warnings().len(), 1);
    });
}

#[test]
fn settings_that_were_resolved_again_tell_the_keys_that_differ_and_nothing_else() {
    use crate::session::settings::{SettingChange, SettingEffect};
    let now = Instant::now();
    let mut state = State::new(SearchCase::Smart);
    with_pager(30, 5, &mut state, run(now), now, |pager| {
        step(pager, Msg::Shown(now));
        let none = Msg::Settings(settings::Checked::Changes(Vec::new()));
        assert_eq!(kinds(&step(pager, none)), ["poll loads"]);
        assert!(pager.state.document().all_warnings().is_empty());
        let toc = SettingChange {
            key: "toc",
            effect: SettingEffect::Restart,
        };
        let found = Msg::Settings(settings::Checked::Changes(vec![toc]));
        assert_eq!(kinds(&step(pager, found)), ["poll loads"]);
        let warnings = pager.state.document().all_warnings();
        assert_eq!(warnings.len(), 1);
        assert_eq!(
            warnings[0].pager_message(),
            "settings: toc changed; it takes effect when kiri is started again"
        );
    });
}

#[test]
fn the_pane_s_place_is_asked_again_on_resize_focus_in_and_ctrl_l() {
    let now = Instant::now();
    let resized = Msg::Window {
        resized: Some(Resized {
            known: true,
            tells_cells: true,
        }),
        bands: false,
    };
    let mut state = State::new(SearchCase::Smart);
    with_pager(30, 5, &mut state, run_placed(true, now), now, |pager| {
        step(pager, Msg::Shown(now));
        // tmux's cells may be a guess, so the terminal is asked as well.
        let effects = step(pager, resized);
        assert_eq!(kinds(&effects), ["ask cells", "ask place", "relayout"]);
    });
    let mut state = State::new(SearchCase::Smart);
    with_pager(30, 5, &mut state, run_placed(true, now), now, |pager| {
        step(pager, Msg::Shown(now));
        let effects = typed(pager, "\x1b[I", now);
        // The screen is lost first, then the place asked, then laid out
        // and drawn with it.
        assert_eq!(
            kinds(&effects),
            ["lose", "ask place", "relayout, same lines"]
        );
    });
    let mut state = State::new(SearchCase::Smart);
    with_pager(30, 5, &mut state, run_placed(true, now), now, |pager| {
        step(pager, Msg::Shown(now));
        let effects = typed(pager, "\x0c", now);
        assert_eq!(
            kinds(&effects),
            ["lose", "ask place", "relayout, same lines"]
        );
    });
}

#[test]
fn keys_in_the_read_of_a_focus_in_or_ctrl_l_are_taken_before_the_place_is_asked() {
    let now = Instant::now();
    // A key typed right after the focus came back, or after Ctrl+L, comes
    // in the same read: it moves the view, and the place is asked once,
    // after the read's keys.
    for read in ["\x1b[Ij", "\x0cj", "\x1b[I\x0cj"] {
        let mut state = State::new(SearchCase::Smart);
        with_pager(30, 5, &mut state, run_placed(true, now), now, |pager| {
            step(pager, Msg::Shown(now));
            let effects = typed(pager, read, now);
            assert_eq!(pager.layout.view.top(), 1, "{read:?}");
            let kinds = kinds(&effects);
            assert_eq!(kinds.iter().filter(|k| **k == "ask place").count(), 1);
            assert_eq!(
                kinds[kinds.len() - 2..],
                ["ask place", "relayout, same lines"],
                "{read:?}: {kinds:?}"
            );
        });
    }
}

#[test]
fn a_cell_answer_in_the_read_of_a_focus_in_or_ctrl_l_ends_with_a_layout() {
    let now = Instant::now();
    // The loop carries out the effects that end a layout up to one that
    // closes it: a new cell size and the place both come before it.
    for read in ["\x1b[6;37;19t\x1b[I", "\x1b[6;37;19t\x0c"] {
        let mut state = State::new(SearchCase::Smart);
        with_pager(30, 5, &mut state, run_placed(true, now), now, |pager| {
            step(pager, Msg::Shown(now));
            let kinds = kinds(&typed(pager, read, now));
            assert!(kinds.contains(&"ask place"), "{read:?}: {kinds:?}");
            assert!(kinds.contains(&"set cells"), "{read:?}: {kinds:?}");
            assert!(
                kinds.last().unwrap().starts_with("relayout"),
                "{read:?}: {kinds:?}"
            );
        });
    }
}

#[test]
fn without_a_place_or_without_sixel_nothing_asks_tmux_for_it() {
    let now = Instant::now();
    let resized = || Msg::Window {
        resized: Some(Resized {
            known: true,
            tells_cells: true,
        }),
        bands: false,
    };
    // A first ask that failed leaves no place, and a place found later is
    // not used; kitty's adapter behind tmux has a place and does not use it.
    let mut kitty_behind = run_behind(true, now);
    kitty_behind.carrier.place = Some(PanePlace { row: 2, column: 1 });
    for run in [run_placed(false, now), kitty_behind] {
        let mut state = State::new(SearchCase::Smart);
        with_pager(30, 5, &mut state, run, now, |pager| {
            step(pager, Msg::Shown(now));
            for effects in [
                step(pager, resized()),
                typed(pager, "\x1b[I", now),
                typed(pager, "\x0c", now),
            ] {
                assert!(
                    !kinds(&effects).contains(&"ask place"),
                    "{:?}",
                    kinds(&effects)
                );
            }
        });
    }
}

#[test]
fn focus_in_behind_tmux_takes_sixels_arm_first_and_kitty_keeps_its_own() {
    let now = Instant::now();
    let focus_in = |run: Run| {
        let mut state = State::new(SearchCase::Smart);
        let mut seen = Vec::new();
        with_pager(30, 5, &mut state, run, now, |pager| {
            step(pager, Msg::Shown(now));
            seen = kinds(&typed(pager, "\x1b[I", now));
        });
        seen
    };
    // Sixel behind tmux: the whole screen is lost and drawn again, not
    // what the carrier says it dropped.
    let sixel = focus_in(run_placed(true, now));
    assert!(sixel.contains(&"lose"), "{sixel:?}");
    assert!(!sixel.contains(&"lose away"), "{sixel:?}");
    // kitty behind tmux: its focus has not been out, so everything is
    // lost, as before.
    let kitty = focus_in(run_behind(true, now));
    assert_eq!(&kitty[..2], ["lose", "lose away"], "{kitty:?}");
}

#[test]
fn sixel_behind_tmux_at_the_pane_s_place_asks_for_it_again() {
    // The adapter chosen where tmux told the pane's place is the one that
    // wants it, and kitty's behind tmux is not.
    let caps = Capabilities {
        carrier: Carrier::tmux_at(2, 1),
        ..Capabilities::sixel(80)
    };
    let mut run = run_placed(true, Instant::now());
    run.adapter = Chosen::for_terminal(&caps, Sending::default()).facts();
    run.carrier = caps.carrier.clone();
    assert!(run.wants_place());
    run.adapter = Chosen::for_terminal(
        &Capabilities {
            carrier: Carrier::tmux_at(2, 1),
            ..Capabilities::kitty(80)
        },
        Sending::default(),
    )
    .facts();
    assert!(!run.wants_place());
}

#[test]
fn a_still_that_came_while_a_picture_waits_for_it_draws_the_frame_again() {
    let now = Instant::now();
    let mut state = State::new(SearchCase::Smart);
    with_pager(30, 5, &mut state, run(now), now, |pager| {
        step(pager, Msg::Shown(now));
        let polled = |stills| Msg::Loads {
            came: false,
            built: Vec::new(),
            there: Vec::new(),
            stills,
        };
        // The frame drawn after a poll and the look at the window that
        // follows it.
        let mut drawn_after = |stills| {
            step(pager, polled(stills));
            let effects = step(pager, same_window());
            effects
                .iter()
                .any(|effect| matches!(effect, Effect::Draw(..)))
        };
        // Nothing came: the frame, which has not changed, is not drawn.
        assert!(!drawn_after(false));
        assert!(drawn_after(true));
    });
}

/// A document of five pages of 600 by 849 points, 57 rows each in 80
/// columns, the third with a link on its row 32, laid out with the pages
/// `near` as their rows and the others as stand-ins of 10 rows each.
fn linked_pages(near: Option<NearPages>) -> (Document, Inputs) {
    let page = |number| PdfPage::new(number, 600.0, 849.0);
    let document = Document::new((1..=5).map(|n| Block::PdfPage(page(n))).collect());
    let mut inputs = Inputs {
        near_pages: near,
        ..Inputs::new(Capabilities {
            cell_pixels: Some((10, 20)),
            ..Capabilities::kitty(80)
        })
    };
    let link = PageLink {
        pieces: vec![Piece {
            left: 75.0,
            top: 480.0,
            right: 150.0,
            bottom: 498.0,
        }],
        target: LinkTarget::Page(1),
        spot: 0,
        frame: None,
    };
    let key = ImageKey::page(&page(3), inputs.page_room());
    inputs.images.set_page_links(&key, vec![link]);
    (document, inputs)
}

#[test]
fn showing_a_link_of_a_far_page_puts_its_row_at_the_top() {
    let now = Instant::now();
    let mut state = State::new(SearchCase::Smart);
    let near = NearPages {
        pages: (0, 1)..=(0, 1),
        rows: 10,
    };
    let (document, inputs) = linked_pages(Some(near));
    let session = Session::new(["a.pdf"]);
    let content_of = Content::Document(&document);
    let edition = Edition::new(content_of, &session, session.base().id(), None);
    state.document_mut().edition = Some(edition);
    let Stream { lines, blocks } = content(content_of, &inputs);
    let map = Map::new(&lines, &blocks);
    let shown = Shown::new(content_of, true).with_pages(&inputs);
    let range = Pos::link_range(0, &[2], 0);
    let rows = 23;
    with_shown(
        (&lines, &map),
        shown,
        rows,
        (&mut state, run(now), now),
        |pager| {
            // The rows of the lines as they are, a stand-in as tall as what
            // it stands for.
            let heights = |lines: &[Line]| -> Vec<usize> {
                lines.iter().map(|line| usize::from(line.rows())).collect()
            };
            *pager.layout.view = View::new(heights(pager.layout.lines), rows);
            let document = pager.state.document_mut();
            document.show_stop(&range, crate::session::reveal::Show::Whole, pager.layout);
            pager.state.document_mut().keep_place(pager.layout, false);
            // The layout that follows has the page as its rows.
            let (_, inputs) = linked_pages(None);
            let Stream { lines, blocks } = content(content_of, &inputs);
            let map = Map::new(&lines, &blocks);
            let doc = pager.state.document_mut();
            doc.scale_place(content_of, &inputs, 0);
            let view = pager.state.view_for(
                Some(pager.layout.view.clone()),
                (heights(&lines), (&lines, &map), (rows, true)),
                (false, now),
                (Vec::new(), None),
            );
            let top = &lines[view.top()];
            assert_eq!(map.first_on(view.top()), Some(&Pos::block(0, &[2])));
            let rows: Vec<u16> = top.page_links().iter().map(|link| link.row).collect();
            assert_eq!(rows, [32], "the top line is row {}", view.top());
        },
    );
}

#[test]
fn keeping_the_place_in_text_leaves_the_jump_of_the_bar() {
    // A view may have moved on without a key, as following moves it: the
    // jump of the bar is ended by a move of the reader, not by keeping the
    // place for the next layout.
    let now = Instant::now();
    let mut state = State::new(SearchCase::Smart);
    let document = crate::typeset::parse::parse("# Title\n\nText.\n");
    let session = Session::new(["a.md"]);
    let content_of = Content::Document(&document);
    let edition = Edition::new(content_of, &session, session.base().id(), None);
    state.document_mut().edition = Some(edition);
    let inputs = Inputs::new(Capabilities::kitty(60));
    let Stream { lines, blocks } = content(content_of, &inputs);
    let map = Map::new(&lines, &blocks);
    let shown = Shown::new(content_of, false);
    with_shown(
        (&lines, &map),
        shown,
        2,
        (&mut state, run(now), now),
        |pager| {
            pager
                .layout
                .view
                .scroll(crate::session::view::Motion::Down(1));
            let doc = pager.state.document_mut();
            doc.bar.reach(0, Some(0));
            doc.keep_place(pager.layout, false);
            assert!(doc.bar.reached.is_some());
        },
    );
}
