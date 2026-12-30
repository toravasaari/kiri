//! Reading mode's copies of the pictures of many files, past the budget: they
//! do not grow with the files the reader goes to, and the files are not laid
//! out anew at each move. The rule is that of
//! [`crate::session::eviction::drops_layout`].

use std::cell::Cell;
use std::rc::Rc;

use proptest::prelude::*;

use super::*;
use crate::load::testing::Expecting;
use crate::testing::props_config;
use crate::typeset::driver::layouts_begun;

/// The files of the stream, one picture each.
const FILES: usize = 40;

/// The bytes of a picture of 400 x 300 pixels.
const PICTURE: u64 = 400 * 300 * 4;

/// The pictures the budget holds.
const BUDGET: u64 = 4;

/// The most copies that layouts may hold at once, in pictures: far fewer than
/// the files, as the budget, its quarter of growth and what a new layout holds.
/// Zoom makes the copies larger than their pictures, and then a picture is as
/// large as the largest copy; it also makes them smaller, and then more of them
/// fit in the budget and each is a part of a picture.
const HELD: u64 = 20;

fn files() -> Vec<File> {
    (0..FILES)
        .map(|n| File {
            name: format!("{n}.md"),
            document: crate::typeset::parse::parse(&format!(
                "![{n}]({n}.png)\n\n{}",
                "A paragraph.\n\n".repeat(3)
            ))
            .into(),
        })
        .collect()
}

/// What the reader, or the window, does.
#[derive(Debug, Clone, Copy)]
enum Event {
    Keys(&'static [u8]),
    Resize(u16, u16),
    /// A file is opened as a view over the stream, and closed again after the
    /// keys pressed in it.
    Visit,
}

/// The most copies that layouts held at once in a run of `events`, in pictures
/// as [`HELD`] has them, and how many layouts it began after its first.
fn ran(events: &[Event]) -> (u64, usize) {
    let (held, begun, _) = ran_within(events, BUDGET);
    (held, begun)
}

/// [`ran`] with a budget of `budget` pictures, and the last screen of the run.
fn ran_within(events: &[Event], budget: u64) -> (u64, usize, String) {
    let files = files();
    let base = Content::Files(&files);
    let mut inputs = super::reading::reading_on(screen_caps(80));
    let mut terminal = Fake::new(80, 24, &[]);
    let started = Expecting::default();
    let coming = started.clone();
    let first = Rc::new(Cell::new(0));
    let noted = first.clone();
    terminal.hook = Some(Box::new(move |read| {
        if read == 0 {
            noted.set(layouts_begun());
        }
        if !coming.0.borrow().is_empty() {
            let picture = image::RgbaImage::new(400, 300);
            coming
                .take()
                .1
                .come(Ok(crate::images::Source::Raster(picture.into())));
        }
    }));
    let mut then = Then::new([]).opening(
        (events.iter())
            .filter(|event| matches!(event, Event::Visit))
            .map(|_| Reloaded::Document(rows(3))),
    );
    let mut options = Options {
        files: Some(&mut then),
        ..Options::new(SearchCase::Smart)
    };
    options.image_budget = usize::try_from(budget * PICTURE).expect("in memory");
    options.planner = Some(Box::new(move |_, _, _, _| {
        (0..FILES)
            .map(|n| crate::images::Job {
                key: ImageKey::from(format!("{n}.png")).in_document(n),
                ..crate::images::Job::image("photo.png", std::path::Path::new("/photos"))
            })
            .collect()
    }));
    let mut loads = Loads::with(Box::new(started));
    let names: Vec<String> = (0..FILES).map(|n| format!("{n}.md")).collect();
    let session = Session::new(names.iter().map(String::as_str));
    let mut rig = Driver::new(
        base,
        None,
        session,
        &mut inputs,
        options,
        &mut loads,
        &mut terminal,
    );
    // Gives the keys queued, and a `?`, which ends the round; then closes
    // the help that it opens.
    let give = |rig: &mut Driver<'_, '_, '_, Fake>| {
        rig.tools.terminal.keys.push_back(b"?".to_vec());
        while !rig.tools.terminal.keys.is_empty() {
            assert!(rig.round().unwrap(), "quit");
        }
        rig.state.dismiss();
    };
    for &event in events {
        match event {
            Event::Keys(keys) => {
                let reads = [keys, b"", b""].map(<[u8]>::to_vec);
                rig.tools.terminal.keys.extend(reads);
            }
            Event::Resize(columns, rows) => {
                (rig.tools.terminal.sizes).push_back(window(columns, rows));
                rig.tools.terminal.keys.push_back(Vec::new());
            }
            Event::Visit => {
                give(&mut rig);
                let view = rig.open_view(Path::new("other.md"), Input::Markdown);
                view.expect("the file opens");
                let reads = [&b"j"[..], b"", b"\x7f", b""].map(<[u8]>::to_vec);
                rig.tools.terminal.keys.extend(reads);
            }
        }
        give(&mut rig);
    }
    while rig.round().unwrap() {}
    drop(rig);
    loads.halt();
    let held = terminal.copied.iter().map(|copies| {
        let held = copies.weights.iter().filter(|copy| copy.in_use);
        let held: Vec<u64> = held.map(|copy| copy.bytes).collect();
        let picture = held.iter().copied().fold(PICTURE, u64::max);
        held.iter().sum::<u64>().div_ceil(picture)
    });
    let last = terminal.seen().last().expect("a frame").text();
    (held.max().unwrap_or(0), layouts_begun() - first.get(), last)
}

#[test]
#[ignore = "slow"]
fn a_layout_dropped_for_its_copies_keeps_the_row_and_the_place() {
    // The reader is inside a file when the pictures of others come and the
    // layout is dropped for its copies: the new one has the same rows, also
    // after a window made narrow and wide again.
    let narrow_and_wide = [Event::Resize(50, 24), Event::Resize(80, 24)];
    let mut events = vec![Event::Keys(b":n"); 3];
    events.extend([Event::Keys(b"j"); 3]);
    events.extend(narrow_and_wide);
    events.extend([Event::Keys(b":n"); 12]);
    events.extend([Event::Keys(b":p"); 6]);
    events.extend([Event::Keys(b"j"); 3]);
    events.extend(narrow_and_wide);
    let (_, kept, wanted) = ran_within(&events, FILES as u64 * 2);
    let (_, dropped, shown) = ran_within(&events, BUDGET);
    assert!(
        dropped > kept,
        "no layout was dropped: {dropped} and {kept}"
    );
    // The status line may have more to say in one of the two.
    let rows = |screen: &str| {
        let mut rows: Vec<String> = screen.lines().map(str::to_owned).collect();
        rows.pop();
        rows
    };
    assert_eq!(rows(&shown), rows(&wanted));
}

/// Asserts that a run of `events` keeps the copies few and begins few layouts:
/// at most one for each third move, and one for each event that lays out anew.
fn assert_bounded(events: &[Event]) {
    assert_bounded_by(HELD, events);
}

/// [`assert_bounded`] with at most `pictures` of copies held.
fn assert_bounded_by(pictures: u64, events: &[Event]) {
    let (held, begun) = ran(events);
    assert!(
        held <= pictures,
        "{held} pictures of copies held, at most {pictures}"
    );
    let anew = (events.iter())
        .filter(|event| !matches!(event, Event::Keys(b":n" | b":p" | b"j" | b" ")))
        .count();
    let most = events.len() / 3 + 2 * anew + 3;
    assert!(begun <= most, "{begun} layouts, at most {most}");
}

#[test]
#[ignore = "slow"]
fn going_through_many_files_holds_few_copies_and_lays_out_few_times() {
    assert_bounded(&[Event::Keys(b":n"); FILES - 1]);
}

/// `zoom` pressed to its end, and then every file gone to.
fn zoomed(zoom: &'static [u8]) -> Vec<Event> {
    let mut events = vec![Event::Keys(zoom); 7];
    events.extend([Event::Keys(b":n"); FILES - 1]);
    events
}

#[test]
#[ignore = "slow"]
fn at_the_largest_zoom_few_copies_are_held() {
    assert_bounded(&zoomed(b"z"));
}

#[test]
#[ignore = "slow"]
fn at_the_smallest_zoom_few_copies_are_held() {
    // The copies of all the files are ten pictures there, half of `HELD`.
    assert_bounded_by(8, &zoomed(b"Z"));
}

#[test]
#[ignore = "slow"]
fn a_view_opened_on_the_way_holds_few_copies_and_lays_out_few_times() {
    let mut events = vec![Event::Keys(b":n"); FILES - 1];
    for at in [30, 20, 10] {
        events.insert(at, Event::Visit);
    }
    assert_bounded(&events);
}

fn event() -> impl Strategy<Value = Event> {
    prop_oneof![
        60 => Just(Event::Keys(b":n")),
        3 => Just(Event::Keys(b":p")),
        2 => Just(Event::Keys(b" ")),
        1 => Just(Event::Keys(b"j")),
        1 => Just(Event::Keys(b"G")),
        1 => Just(Event::Keys(b"gg")),
        1 => Just(Event::Keys(b"z")),
        1 => Just(Event::Keys(b"Z")),
        1 => Just(Event::Keys(b"V")),
        1 => Just(Event::Resize(60, 24)),
        1 => Just(Event::Resize(80, 30)),
        1 => Just(Event::Resize(80, 24)),
        1 => Just(Event::Visit),
    ]
}

proptest! {
    #![proptest_config(proptest::test_runner::Config {
        cases: props_config().cases / 4,
        ..props_config()
    })]

    /// The rule: whatever the reader does, the copies held do not grow with
    /// the files gone to, and the files are not laid out anew at each move.
    #[test]
    #[ignore = "slow"]
    fn whatever_is_done_the_copies_stay_few_and_the_layouts_too(
        events in prop::collection::vec(event(), 40..70),
    ) {
        assert_bounded(&events);
    }
}
