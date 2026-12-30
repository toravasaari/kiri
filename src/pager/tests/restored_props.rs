//! The rule of `View::restore`, as a property: a restored place lands on the
//! line it would land on in the whole layout, however far the layout has come
//! when the reader goes back.
//!
//! In reading mode a layout stops for the reader's keys at the end of a file.
//! The places are a few lines above the end of the last file laid out, where a
//! view has the line of the place and not yet a window of lines below it.

use proptest::prelude::*;

use super::animations::FOCUS_IN;
use super::reading::reading;
use super::replaced::{WINDOW, named, text};
use super::*;
use crate::session::sidebar::Visibility;
use crate::session::step::harness::Harness;
use crate::testing::props_config;

/// How the reader leaves the place and goes back to it.
#[derive(Clone, Copy, Debug)]
enum Way {
    /// A jump, the start of the stream, and Backspace.
    History,
    /// The first entry previewed from the contents bar, and `0`, which gives
    /// the focus back as Escape does, but without an empty read before it.
    Bar,
}

/// What the reader does between leaving the place and going back to it.
#[derive(Clone, Copy, Debug)]
struct Meanwhile {
    way: Way,
    /// The window is of so many columns and rows, and the layout begins anew.
    size: (u16, u16),
    /// So many times the layout goes on.
    idle: usize,
    /// The layout begins anew once more, of the same lines, when the view is
    /// on its way back.
    again: bool,
}

/// A reader of a stream of `files` texts, each of so many paragraphs, who has
/// left the place `up` rows above the start of file `file`.
fn left(files: &[usize], (file, up): (usize, usize), meanwhile: Meanwhile) -> Harness {
    let settings = PagerSettings {
        sidebar: Visibility::Auto,
        toc_preview: true,
        ..PagerSettings::new(SearchCase::Smart)
    };
    let texts = files.iter().map(|count| text("a", *count)).collect();
    let mut harness = Harness::new("", (110, WINDOW.1))
        .caps(Capabilities::kitty_with_cells(110))
        .settings(settings)
        .stream(named(texts))
        .reading(reading());
    for _ in 0..file {
        harness.keys(b":n").waited_out();
    }
    harness.keys(&b"k".repeat(up));
    match meanwhile.way {
        Way::History => harness.keys(b":1\r").keys(b"g"),
        Way::Bar => harness.keys(b"t").keys(b"g"),
    };
    let (columns, rows) = meanwhile.size;
    // An empty read may do idle work before it takes the size.
    harness.waited_out().resize(columns, rows).keys(FOCUS_IN);
    for _ in 0..meanwhile.idle {
        harness.idle();
    }
    harness
}

/// The layout goes on to its end.
fn whole(harness: &mut Harness) {
    while !harness.laid().is_whole() {
        harness.idle();
    }
}

/// The top once the reader has gone back.
fn back(harness: &mut Harness, meanwhile: Meanwhile) -> usize {
    match meanwhile.way {
        Way::History => harness.keys(b"\x7f"),
        Way::Bar => harness.keys(b"0"),
    };
    if meanwhile.again {
        let (columns, rows) = meanwhile.size;
        harness.resize(columns, rows + 1).keys(FOCUS_IN);
    }
    harness.waited_out().view().top()
}

fn meanwhile() -> impl Strategy<Value = Meanwhile> {
    let way = prop_oneof![Just(Way::History), Just(Way::Bar)];
    let size = (95..120u16, 6..24u16);
    (way, size, 0..4usize, any::<bool>()).prop_map(|(way, size, idle, again)| Meanwhile {
        way,
        size,
        idle,
        again,
    })
}

proptest! {
    #![proptest_config(props_config())]

    #[test]
    #[ignore = "slow"]
    fn a_restored_place_lands_where_it_does_in_the_whole_layout(
        files in proptest::collection::vec(40..90usize, 3..7),
        up in 1..20usize,
        meanwhile in meanwhile(),
    ) {
        // How far the layout comes does not depend on the place that is left.
        let mut probe = left(&files, (1, 0), meanwhile);
        let last = probe.laid().len() - 1;
        let map = probe.laid().map();
        let shown = (0..=last).rev().find_map(|line| map.first_on(line));
        // The start of the file after the last one laid out, or of the last.
        let file = (shown.expect("a place").file + 1).min(files.len() - 1);

        let mut wanted = left(&files, (file, up), meanwhile);
        whole(&mut wanted);
        let wanted = back(&mut wanted, meanwhile);
        let mut harness = left(&files, (file, up), meanwhile);
        let top = back(&mut harness, meanwhile);
        prop_assert_eq!(top, wanted, "{} rows above file {}", up, file);
        whole(&mut harness);
        prop_assert_eq!(harness.view().top(), wanted, "once it is whole");
    }
}
