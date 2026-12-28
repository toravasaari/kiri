use super::*;
use crate::typeset::caps::Capabilities;
use crate::typeset::driver;
use crate::typeset::images::{ImageError, Source};
use crate::typeset::inputs::Inputs;
use crate::typeset::parse::parse;
use crate::typeset::reading::engine::{Reading, Weight};

fn key(name: &str) -> ImageKey {
    ImageKey::from(name)
}

fn pixels(names: &[&str]) -> Vec<Gone> {
    names.iter().map(|name| Gone::Pixels(key(name))).collect()
}

fn keys(names: &[&str]) -> Vec<ImageKey> {
    names.iter().map(|name| key(name)).collect()
}

fn raster(width: u32, height: u32) -> Source {
    Source::Raster((image::RgbaImage::new(width, height)).into())
}

/// A store that holds each of `held`, a picture of that many pixels, at
/// four bytes a pixel.
fn holding(held: &[(&str, u32)]) -> Images {
    let mut images = Images::new();
    for &(name, pixels) in held {
        images.insert(key(name), Ok(raster(pixels, 1)));
    }
    images
}

/// The note of pictures `placed`, those of `in_view` in view, with
/// `may_go` letting them go.
fn note(placed: &[&str], in_view: &[&str], may_go: &[&str]) -> Note {
    Note {
        placed: (placed.iter())
            .map(|name| (key(name), in_view.contains(name)))
            .collect(),
        may_go: keys(may_go),
        cut: false,
    }
}

/// A copy of the picture `name` of `bytes` bytes, as the cache weighs it,
/// held by a layout when `in_use`. Its print and size tell it from another
/// copy of the same picture by the bytes.
fn copy(name: &str, bytes: u64, in_use: bool) -> Weight {
    Weight {
        key: (key(name), 1, (u32::try_from(bytes).unwrap_or(0), 1)),
        bytes,
        in_use,
        hole: false,
        missed: false,
        earlier: false,
    }
}

/// Reading mode's copies `weights`, with reading mode on.
fn copies(weights: Vec<Weight>) -> Copies {
    Copies::new(weights, true)
}

/// Kitty in 80 columns of cells of 10 × 20 pixels, with pictures `names`
/// held, each 400 × 300 pixels, 15 rows high.
fn kitty_holding(names: &[&str], reading: bool) -> Inputs {
    let mut inputs = Inputs::new(Capabilities {
        cell_pixels: Some((10, 20)),
        ..Capabilities::kitty(80)
    });
    if reading {
        inputs.reading = Some(Reading::fixture());
    }
    for name in names {
        inputs.images.insert(key(name), Ok(raster(400, 300)));
    }
    inputs
}

/// Pictures `a.png` to `c.png`, with forty lines of text between each two.
fn three_far_apart() -> String {
    let text: Vec<String> = (1..=40).map(|n| format!("Line {n}.")).collect();
    let text = text.join("\n\n");
    format!("![a](a.png)\n\n{text}\n\n![b](b.png)\n\n{text}\n\n![c](c.png)\n")
}

/// The first line of `lines` that shows `name`.
fn line_of(lines: &[Line], name: &str) -> usize {
    (lines.iter())
        .position(|line| in_view(std::slice::from_ref(line), 0..1).contains(&&key(name)))
        .unwrap_or_else(|| panic!("a line shows {name}"))
}

#[test]
fn a_note_has_the_pictures_of_the_lines_in_view_first_then_by_distance() {
    for reading in [false, true] {
        let inputs = kitty_holding(&["a.png", "b.png", "c.png"], reading);
        let lines = driver::layout(&parse(&three_far_apart()), &inputs);
        let at = line_of(&lines, "b.png");
        let note = Note::of(
            &lines,
            at..at + 3,
            keys(&["b.png"]),
            (&inputs.images, &Copies::default(), u64::MAX),
        );
        assert_eq!(note.placed[0], (key("b.png"), true), "reading: {reading}");
        assert_eq!(note.in_view().collect::<Vec<_>>(), [&key("b.png")]);
        let mut rest: Vec<&ImageKey> = note.placed[1..].iter().map(|(key, _)| key).collect();
        rest.sort_by_key(|key| key.to_string());
        assert_eq!(rest, [&key("a.png"), &key("c.png")], "reading: {reading}");
        assert_eq!(note.may_go, keys(&["b.png"]));
        // What a frame of those lines shows is the same picture.
        assert_eq!(in_view(&lines, at..at + 3), [&key("b.png")]);
    }
}

#[test]
fn a_page_with_two_pictures_one_in_view_gives_that_one_first() {
    // Reading mode draws both pictures into the pixels of one page.
    let inputs = kitty_holding(&["a.png", "b.png"], true);
    let text: Vec<String> = (1..=40).map(|n| format!("Line {n}.")).collect();
    let source = format!("![a](a.png)\n\n{}\n\n![b](b.png)\n", text.join("\n\n"));
    let lines = driver::layout(&parse(&source), &inputs);
    let last = lines.len();
    let note = Note::of(
        &lines,
        last - 2..last,
        Vec::new(),
        (&inputs.images, &Copies::default(), u64::MAX),
    );
    assert_eq!(
        note.placed,
        [(key("b.png"), true), (key("a.png"), false)],
        "the picture in view first"
    );
    let note = Note::of(
        &lines,
        0..2,
        Vec::new(),
        (&inputs.images, &Copies::default(), u64::MAX),
    );
    assert_eq!(note.placed, [(key("a.png"), true), (key("b.png"), false)]);
}

#[test]
fn the_pictures_in_view_are_protected_even_when_they_alone_are_over_the_budget() {
    let images = holding(&[("a", 100), ("b", 100), ("c", 100)]);
    let top = note(&["a", "b", "c"], &["a", "b"], &["a", "b", "c"]);
    let protected = protected((&images, &Copies::default()), 100, Some(&top), &[]);
    assert_eq!(protected, keys(&["a", "b"]).into_iter().collect());
}

#[test]
fn after_the_view_come_the_return_screen_and_then_the_nearest_while_they_fit() {
    // 400 bytes each; a budget of 1200 bytes holds three.
    let images = holding(&[("a", 100), ("r", 100), ("n1", 100), ("n2", 100)]);
    let top = note(&["a", "n1", "n2"], &["a"], &["a", "n1", "n2"]);
    let protected = protected(
        (&images, &Copies::default()),
        1200,
        Some(&top),
        &keys(&["r"]),
    );
    assert_eq!(protected, keys(&["a", "r", "n1"]).into_iter().collect());
    // Without a note of the top, as in its first round, the return screen.
    let protected = super::protected((&images, &Copies::default()), 1200, None, &keys(&["r"]));
    assert_eq!(protected, keys(&["r"]).into_iter().collect());
}

#[test]
fn a_large_picture_stops_the_walk_outwards() {
    let images = holding(&[("a", 10), ("large", 1000), ("small", 10)]);
    let top = note(&["a", "large", "small"], &["a"], &["a", "large", "small"]);
    let protected = protected((&images, &Copies::default()), 1000, Some(&top), &[]);
    assert_eq!(protected, keys(&["a"]).into_iter().collect());
}

#[test]
fn a_picture_let_go_of_counts_the_bytes_it_had() {
    let mut images = holding(&[("a", 100), ("gone", 100), ("n", 100)]);
    images.evict(&key("gone"));
    let top = note(&["a", "gone", "n"], &["a"], &["a", "gone", "n"]);
    let protected = protected((&images, &Copies::default()), 800, Some(&top), &[]);
    assert_eq!(protected, keys(&["a", "gone"]).into_iter().collect());
}

#[test]
fn nothing_goes_while_the_store_is_within_the_budget() {
    let images = holding(&[("a", 100), ("b", 100)]);
    let top = note(&["a", "b"], &["a"], &["a", "b"]);
    assert!(
        evictions(
            (&images, &Copies::default(), 0),
            800,
            (&[Some(&top)], &HashSet::new())
        )
        .is_empty()
    );
    assert!(
        !evictions(
            (&images, &Copies::default(), 0),
            799,
            (&[Some(&top)], &HashSet::new())
        )
        .is_empty()
    );
}

#[test]
fn the_pictures_shown_longest_ago_go_first() {
    let images = holding(&[("a", 100), ("b", 100), ("c", 100), ("d", 100)]);
    images.touch([&key("c")]);
    images.touch([&key("b")]);
    images.touch([&key("d")]);
    images.touch([&key("a")]);
    // `d` is the nearest and fits the budget with `a`, in view; `b`, last
    // in the walk, would go first by distance, but it was shown after `c`.
    let top = note(&["a", "d", "c", "b"], &["a"], &["a", "b", "c", "d"]);
    // 1600 bytes in all; 800 to fit, so two go: `c` and then `b`.
    assert_eq!(
        evictions(
            (&images, &Copies::default(), 0),
            800,
            (&[Some(&top)], &HashSet::new())
        ),
        pixels(&["c", "b"])
    );
}

#[test]
fn among_pictures_never_shown_those_not_laid_out_go_first_then_the_farthest() {
    let images = holding(&[
        ("a", 100),
        ("near", 100),
        ("far", 100),
        ("x", 100),
        ("y", 100),
    ]);
    images.touch([&key("a")]);
    // `x` and `y` are in a stretch not laid out yet, `y` the last.
    let top = note(
        &["a", "near", "far"],
        &["a"],
        &["a", "near", "x", "far", "y"],
    );
    let gone = evictions(
        (&images, &Copies::default(), 0),
        400,
        (&[Some(&top)], &HashSet::new()),
    );
    assert_eq!(gone, pixels(&["y", "x", "far", "near"]));
}

#[test]
fn the_covered_views_go_first_the_deepest_first_and_the_return_screen_last() {
    let images = holding(&[
        ("deep", 100),
        ("under", 100),
        ("back", 100),
        ("top", 100),
        ("top2", 100),
    ]);
    // The covered views' pictures were shown after the top's.
    images.touch([&key("top2")]);
    images.touch([&key("top")]);
    images.touch([&key("deep"), &key("under"), &key("back")]);
    let deep = note(&["deep"], &["deep"], &["deep"]);
    let under = note(&["back", "under"], &["back"], &["back", "under"]);
    let top = note(&["top", "top2"], &["top"], &["top", "top2"]);
    let deck = [Some(&deep), Some(&under), Some(&top)];
    // 2000 bytes; a budget of 1200 lets two go.
    assert_eq!(
        evictions(
            (&images, &Copies::default(), 0),
            1200,
            (&deck, &HashSet::new())
        ),
        pixels(&["deep", "under"])
    );
    // A smaller one lets the top's own go after, but not the return
    // screen, which fits, nor what is in view.
    assert_eq!(
        evictions(
            (&images, &Copies::default(), 0),
            800,
            (&deck, &HashSet::new())
        ),
        pixels(&["deep", "under", "top2"])
    );
}

#[test]
fn a_view_with_no_note_yet_lets_none_of_its_own_go() {
    let images = holding(&[("base", 100), ("new", 100), ("new2", 100)]);
    let base = note(&["base"], &["base"], &["base"]);
    // The base's return screen does not fit a budget of 300 bytes.
    let gone = evictions(
        (&images, &Copies::default(), 0),
        300,
        (&[Some(&base), None], &HashSet::new()),
    );
    assert_eq!(gone, pixels(&["base"]));
}

#[test]
fn a_picture_let_go_of_is_held_unless_it_is_protected() {
    let mut images = holding(&[("a", 1), ("gone", 1), ("back", 1)]);
    images.evict(&key("gone"));
    images.evict(&key("back"));
    let protected: HashSet<ImageKey> = keys(&["back"]).into_iter().collect();
    assert!(held((&images, &Copies::default()), &protected, &key("a")));
    assert!(held(
        (&images, &Copies::default()),
        &protected,
        &key("gone")
    ));
    assert!(!held(
        (&images, &Copies::default()),
        &protected,
        &key("back")
    ));
    assert!(!held(
        (&images, &Copies::default()),
        &protected,
        &key("never")
    ));
}

#[test]
fn a_picture_let_go_of_and_not_protected_is_left_out_of_what_is_wanted() {
    let mut images = holding(&[("a", 1), ("gone", 1), ("back", 1)]);
    images.evict(&key("gone"));
    images.evict(&key("back"));
    let planned = keys(&["a", "gone", "back", "new"]);
    let planned: Vec<&ImageKey> = planned.iter().collect();
    let may_go = [true; 4];
    let wanted = wanted(
        &planned,
        &may_go,
        &keys(&["new"]),
        (&images, &Copies::default()),
        || keys(&["back"]).into_iter().collect(),
    );
    assert_eq!(
        wanted,
        [(3, Need::Measure), (0, Need::Kept), (2, Need::Missing)]
    );
}

#[test]
fn with_nothing_let_go_of_what_is_wanted_walks_no_lines() {
    let images = holding(&[("a", 1)]);
    let planned = keys(&["a", "new"]);
    let planned: Vec<&ImageKey> = planned.iter().collect();
    let wanted = wanted(
        &planned,
        &[false; 2],
        &[],
        (&images, &Copies::default()),
        || panic!("the protected set is made only when a picture was let go of"),
    );
    assert_eq!(wanted, [(0, Need::Kept), (1, Need::Missing)]);
}

#[test]
fn a_round_would_let_go_only_of_the_tops_pictures_past_the_budget() {
    let images = holding(&[("a", 100), ("near", 100), ("back", 100)]);
    let top = || note(&["a", "near"], &["a"], &["a", "near"]);
    // 1200 bytes. Within a budget of 1200 the lines are not looked at.
    let unwalked = || -> Note { panic!("no note is made within the budget") };
    assert!(!lets_go(
        (&images, &Copies::default(), 0),
        1200,
        unwalked,
        (&keys(&["back"]), [])
    ));
    // With 800, `near` fits beside `a`, unless the return screen is kept
    // first.
    assert!(!lets_go(
        (&images, &Copies::default(), 0),
        800,
        top,
        (&[], [])
    ));
    assert!(lets_go(
        (&images, &Copies::default(), 0),
        800,
        top,
        (&keys(&["back"]), [])
    ));
    // Only what is in view: nothing would go.
    let alone = || note(&["a"], &["a"], &["a"]);
    assert!(!lets_go(
        (&images, &Copies::default(), 0),
        100,
        alone,
        (&[], [])
    ));
}

#[test]
fn a_return_screen_picture_that_does_not_fit_leaves_the_near_ones_protected() {
    // 4, 200 and 20 bytes: the return screen's picture is too large for a
    // budget of 100, and the top's near picture still fits.
    let images = holding(&[("v", 1), ("r", 50), ("n", 5)]);
    let top = note(&["v", "n"], &["v"], &["v", "n"]);
    let protected = protected(
        (&images, &Copies::default()),
        100,
        Some(&top),
        &keys(&["r"]),
    );
    assert_eq!(protected, keys(&["v", "n"]).into_iter().collect());
}

/// A store holding `held` as [`holding`] does, with `sized` measured as
/// pictures of that many pixels and never read.
fn holding_and_sized(held: &[(&str, u32)], sized: &[(&str, u32)]) -> Images {
    let mut images = holding(held);
    for &(name, pixels) in sized {
        let measured = crate::typeset::images::Measured {
            size: (pixels, 1),
            unit: crate::typeset::images::size::Unit::Pixel,
            bytes: u64::from(pixels) * 4,
            print: None,
        };
        images.sized(key(name), measured);
    }
    images
}

#[test]
fn a_picture_that_may_go_is_measured_first_and_one_that_may_not_is_decoded() {
    let images = Images::new();
    let planned = keys(&["photo", "diagram"]);
    let planned: Vec<&ImageKey> = planned.iter().collect();
    let wanted = wanted(
        &planned,
        &[true, false],
        &[],
        (&images, &Copies::default()),
        || panic!("nothing was let go of"),
    );
    assert_eq!(wanted, [(0, Need::Measure), (1, Need::Missing)]);
}

#[test]
fn a_picture_held_or_noted_is_never_measured() {
    // `held` has pixels; `near` and `far` were measured, `near` is
    // protected; `failed` failed; `new` has nothing.
    let mut images = holding_and_sized(&[("held", 1)], &[("near", 1), ("far", 1)]);
    images.insert(key("failed"), Err(crate::images::ImageError::UnknownFormat));
    let planned = keys(&["held", "near", "far", "failed", "new"]);
    let planned: Vec<&ImageKey> = planned.iter().collect();
    let wanted = wanted(
        &planned,
        &[true; 5],
        &[],
        (&images, &Copies::default()),
        || keys(&["near"]).into_iter().collect(),
    );
    assert_eq!(
        wanted,
        [
            (0, Need::Kept),
            (1, Need::Missing),
            (3, Need::Kept),
            (4, Need::Measure)
        ]
    );
}

#[test]
fn a_picture_that_may_go_and_has_no_size_yet_stops_the_walk_outwards() {
    // `unsized` is not measured yet: what it will take is not known, so the
    // set keeps to what is, and `small` past it is not protected.
    let images = holding(&[("a", 10), ("small", 10)]);
    let top = note(
        &["a", "unsized", "small"],
        &["a"],
        &["a", "unsized", "small"],
    );
    let protected = protected((&images, &Copies::default()), 1000, Some(&top), &[]);
    assert_eq!(protected, keys(&["a"]).into_iter().collect());
    // One that may not go, as a diagram that has not come, counts nothing.
    let top = note(&["a", "diagram", "small"], &["a"], &["a", "small"]);
    let protected = super::protected((&images, &Copies::default()), 1000, Some(&top), &[]);
    assert_eq!(
        protected,
        keys(&["a", "diagram", "small"]).into_iter().collect()
    );
}

#[test]
fn a_note_walks_outwards_only_until_the_pictures_past_the_view_pass_the_budget() {
    let inputs = kitty_holding(&["a.png", "b.png", "c.png"], false);
    let lines = driver::layout(&parse(&three_far_apart()), &inputs);
    let at = line_of(&lines, "a.png");
    let all = keys(&["a.png", "b.png", "c.png"]);
    let picture = 400 * 300 * 4;
    let names = |note: &Note| {
        (note.placed.iter())
            .map(|(key, _)| key.to_string())
            .collect::<Vec<_>>()
    };
    // `b.png` alone fits beside the view; `c.png` passes the budget and is
    // the last the walk takes.
    let note = Note::of(
        &lines,
        at..at + 1,
        all.clone(),
        (&inputs.images, &Copies::default(), picture),
    );
    assert_eq!(
        (names(&note), note.cut),
        (vec!["a.png".into(), "b.png".into(), "c.png".into()], true)
    );
    // With none to spare, the walk ends at the first past the view.
    let note = Note::of(
        &lines,
        at..at + 1,
        all.clone(),
        (&inputs.images, &Copies::default(), 0),
    );
    assert_eq!(
        (names(&note), note.cut),
        (vec!["a.png".into(), "b.png".into()], true)
    );
    // A budget that holds them all walks every line.
    let note = Note::of(
        &lines,
        at..at + 1,
        all.clone(),
        (&inputs.images, &Copies::default(), u64::MAX),
    );
    assert!(!note.cut);
    assert_eq!(note.placed.len(), 3);
}

#[test]
fn a_note_ends_at_a_picture_that_may_go_and_has_no_size_yet() {
    // `b.png` is not measured yet: the protected set stops there, and so
    // does the note.
    let mut inputs = kitty_holding(&["a.png", "c.png"], false);
    inputs
        .images
        .wait(key("b.png"), crate::typeset::images::Placeholder::Rows(15));
    let lines = driver::layout(&parse(&three_far_apart()), &inputs);
    let at = line_of(&lines, "a.png");
    let all = keys(&["a.png", "b.png", "c.png"]);
    let note = Note::of(
        &lines,
        at..at + 1,
        all,
        (&inputs.images, &Copies::default(), u64::MAX),
    );
    assert!(note.cut);
    assert_eq!(note.placed, [(key("a.png"), true), (key("b.png"), false)]);
}

#[test]
fn a_note_cut_short_may_place_the_pictures_it_did_not_reach() {
    let mut cut = note(&["a"], &["a"], &["a", "far"]);
    let far: HashSet<ImageKey> = keys(&["far"]).into_iter().collect();
    assert!(!cut.places(&far));
    cut.cut = true;
    assert!(cut.places(&far));
    // Only a picture that may go: no other is let go of.
    assert!(!cut.places(&keys(&["other"]).into_iter().collect()));
}

#[test]
fn the_total_is_the_decoded_pictures_and_every_copy_those_in_use_too() {
    let images = holding(&[("a", 100), ("b", 50)]);
    assert_eq!(total(&images, &Copies::default(), 0), 600);
    let some = copies(vec![copy("a", 30, true), copy("b", 20, false)]);
    assert_eq!(total(&images, &some, 0), 650);
}

#[test]
fn the_total_counts_the_prepared_stills_as_a_sum_of_their_own() {
    let images = holding(&[("a", 100), ("b", 50)]);
    assert_eq!(total(&images, &Copies::default(), 70), 670);
    let some = copies(vec![copy("a", 30, true)]);
    assert_eq!(total(&images, &some, 70), 700);
}

#[test]
fn the_prepared_stills_count_toward_the_budget() {
    let images = holding(&[("a", 100), ("x", 100)]);
    // `x` is placed nowhere, so it is not protected.
    let top = note(&["a"], &["a"], &["a", "x"]);
    // 800 bytes of pictures fit the budget; with 300 of prepared stills they
    // do not, and a picture goes, not a still.
    assert!(
        evictions(
            (&images, &Copies::default(), 0),
            800,
            (&[Some(&top)], &HashSet::new())
        )
        .is_empty()
    );
    assert_eq!(
        evictions(
            (&images, &Copies::default(), 300),
            800,
            (&[Some(&top)], &HashSet::new())
        ),
        pixels(&["x"])
    );
    let walked = || note(&["a"], &["a"], &["a", "x"]);
    assert!(!lets_go(
        (&images, &Copies::default(), 0),
        800,
        walked,
        (&[], [])
    ));
    assert!(lets_go(
        (&images, &Copies::default(), 300),
        800,
        walked,
        (&[], [])
    ));
}

#[test]
fn the_copies_count_toward_the_budget() {
    let images = holding(&[("a", 100), ("x", 100)]);
    // `x` is placed nowhere, so it is not protected.
    let top = note(&["a"], &["a"], &["a", "x"]);
    // 800 bytes of pictures fit the budget; with 300 of copies they do not.
    let held = copies(vec![copy("a", 300, true)]);
    assert!(
        evictions(
            (&images, &Copies::default(), 0),
            800,
            (&[Some(&top)], &HashSet::new())
        )
        .is_empty()
    );
    assert_eq!(
        evictions((&images, &held, 0), 800, (&[Some(&top)], &HashSet::new())),
        pixels(&["x"])
    );
    let walked = || note(&["a"], &["a"], &["a", "x"]);
    assert!(!lets_go(
        (&images, &Copies::default(), 0),
        800,
        walked,
        (&[], [])
    ));
    assert!(lets_go((&images, &held, 0), 800, walked, (&[], [])));
}

/// The copies of `gone`, in the order they go.
fn copies_of(gone: &[Gone]) -> Vec<(String, u64)> {
    (gone.iter())
        .filter_map(|gone| match gone {
            Gone::Copy((key, _, (bytes, _))) => Some((key.to_string(), u64::from(*bytes))),
            Gone::Pixels(_) => None,
        })
        .collect()
}

#[test]
fn a_pictures_decoded_pixels_go_before_its_copy_in_one_list_oldest_first() {
    let images = holding(&[("a", 100), ("b", 100)]);
    images.touch([&key("a")]);
    images.touch([&key("b")]);
    let top = note(&["a", "b"], &[], &["a", "b"]);
    let held = copies(vec![copy("b", 100, false), copy("a", 200, false)]);
    let gone = evictions((&images, &held, 0), 0, (&[Some(&top)], &HashSet::new()));
    let own = |name: &str, bytes| Gone::Copy((key(name), 1, (bytes, 1)));
    let expected = vec![
        Gone::Pixels(key("a")),
        own("a", 200),
        Gone::Pixels(key("b")),
        own("b", 100),
    ];
    assert_eq!(gone, expected);
}

#[test]
fn spares_of_the_scale_before_and_in_no_note_go_before_the_decoded_pictures() {
    let images = holding(&[("a", 100)]);
    images.touch([&key("a")]);
    // `a` is out of view, so its decoded pixels may go.
    let top = note(&[], &[], &["a"]);
    let older = Weight {
        earlier: true,
        ..copy("a", 50, false)
    };
    let unnoted = copy("z", 70, false);
    let now = copy("a", 60, false);
    let held = copies(vec![now, older, unnoted]);
    // 400 + 180 bytes: the two go, and the copy of the same scale stays.
    let gone = evictions(
        (&images, &held, 0),
        400 + 60,
        (&[Some(&top)], &HashSet::new()),
    );
    assert_eq!(
        copies_of(&gone),
        [("z".to_owned(), 70), ("a".to_owned(), 50)]
    );
    assert_eq!(gone.len(), 2);
}

#[test]
fn a_spare_of_an_earlier_scale_goes_before_the_decoded_pixels_of_its_picture() {
    let images = holding(&[("a", 100)]);
    images.touch([&key("a")]);
    let top = note(&[], &[], &["a"]);
    let older = Weight {
        earlier: true,
        ..copy("a", 50, false)
    };
    let held = copies(vec![copy("a", 60, false), older]);
    // 400 + 110 bytes against 460: the earlier copy alone is enough.
    let gone = evictions((&images, &held, 0), 460, (&[Some(&top)], &HashSet::new()));
    assert_eq!(copies_of(&gone), [("a".to_owned(), 50)]);
    assert_eq!(gone.len(), 1);
}

#[test]
fn a_copy_a_layout_holds_is_counted_and_never_goes() {
    let images = holding(&[("a", 100)]);
    let top = note(&[], &[], &["a"]);
    let held = copies(vec![copy("a", 300, true), copy("z", 70, true)]);
    let gone = evictions((&images, &held, 0), 0, (&[Some(&top)], &HashSet::new()));
    assert_eq!(gone, pixels(&["a"]));
}

#[test]
fn with_reading_mode_off_the_copies_go_before_the_decoded_pictures() {
    let images = holding(&[("a", 100)]);
    let top = note(&[], &[], &["a"]);
    let weights = vec![copy("a", 200, false)];
    // 400 + 200 bytes against 400: reading mode's own order lets the pixels
    // of the picture go first, the cells layout the copy.
    let on = copies(weights.clone());
    let off = Copies::new(weights, false);
    assert_eq!(
        evictions((&images, &on, 0), 400, (&[Some(&top)], &HashSet::new())),
        pixels(&["a"])
    );
    let gone = evictions((&images, &off, 0), 400, (&[Some(&top)], &HashSet::new()));
    assert_eq!(copies_of(&gone), [("a".to_owned(), 200)]);
    assert_eq!(gone.len(), 1);
}

#[test]
fn the_copies_that_are_left_go_last_whatever_their_picture_is() {
    // A picture in view is protected, yet its spare copy goes when nothing
    // else does.
    let images = holding(&[("a", 100)]);
    let top = note(&["a"], &["a"], &["a"]);
    let held = copies(vec![copy("a", 300, false)]);
    let gone = evictions((&images, &held, 0), 400, (&[Some(&top)], &HashSet::new()));
    assert_eq!(copies_of(&gone), [("a".to_owned(), 300)]);
}

/// `images` with the pixels of `name` let go of, and the print they had.
fn let_go_of(mut images: Images, name: &str) -> (Images, u64) {
    let print = images.print(&key(name)).expect("a print");
    assert!(images.evict(&key(name)).is_some());
    (images, print)
}

/// A spare copy of `name` of `bytes` bytes, scaled from the pixels of
/// `print` in a layout of the scale of now.
fn copy_of(name: &str, print: u64, bytes: u64) -> Weight {
    Weight {
        key: (key(name), print, (u32::try_from(bytes).unwrap_or(0), 1)),
        ..copy(name, bytes, false)
    }
}

#[test]
fn a_picture_let_go_of_with_a_copy_of_now_is_held_even_when_protected() {
    let (images, print) = let_go_of(holding(&[("a", 100)]), "a");
    let protected: HashSet<ImageKey> = keys(&["a"]).into_iter().collect();
    let held = copies(vec![copy_of("a", print, 40)]);
    assert_eq!(by_copy((&images, &held), &key("a")), Some(40));
    assert!(super::held((&images, &held), &protected, &key("a")));
    let planned = [&key("a")];
    let wanted = super::wanted(&planned, &[true], &[], (&images, &held), || {
        protected.clone()
    });
    assert_eq!(wanted, [(0, Need::Kept)], "not read again");
    // Without its copy it is read again.
    let none = copies(Vec::new());
    assert!(!super::held((&images, &none), &protected, &key("a")));
    let wanted = super::wanted(&planned, &[true], &[], (&images, &none), || {
        protected.clone()
    });
    assert_eq!(wanted, [(0, Need::Missing)]);
}

#[test]
fn a_copy_of_another_print_or_scale_or_a_hole_holds_nothing() {
    let (images, print) = let_go_of(holding(&[("a", 100)]), "a");
    let protected: HashSet<ImageKey> = keys(&["a"]).into_iter().collect();
    let earlier = Weight {
        earlier: true,
        ..copy_of("a", print, 40)
    };
    let hole = Weight {
        hole: true,
        ..copy_of("a", print, 40)
    };
    for weight in [copy_of("a", print + 1, 40), earlier, hole] {
        let held = copies(vec![weight.clone()]);
        assert_eq!(by_copy((&images, &held), &key("a")), None, "{weight:?}");
        assert!(!super::held((&images, &held), &protected, &key("a")));
    }
    // A picture that has its pixels, or was only measured, is not held by
    // a copy either.
    let images = holding_and_sized(&[("b", 100)], &[("c", 100)]);
    let print = images.print(&key("b")).expect("a print");
    let held = copies(vec![copy_of("b", print, 40), copy_of("c", 0, 40)]);
    assert_eq!(by_copy((&images, &held), &key("b")), None);
    assert_eq!(by_copy((&images, &held), &key("c")), None);
}

#[test]
fn a_picture_missed_at_some_size_is_not_held_by_its_copy_at_another() {
    // Shown in two places at two sizes, it has a copy of one: the other
    // place shows a box until it is read.
    let (images, print) = let_go_of(holding(&[("a", 100)]), "a");
    let protected: HashSet<ImageKey> = keys(&["a"]).into_iter().collect();
    let missed = Weight {
        missed: true,
        ..copy_of("a", print, 40)
    };
    let held = copies(vec![missed]);
    assert_eq!(by_copy((&images, &held), &key("a")), None);
    assert!(!super::held((&images, &held), &protected, &key("a")));
}

#[test]
fn in_cells_mode_a_picture_let_go_of_is_not_held_by_its_copy() {
    let (images, print) = let_go_of(holding(&[("a", 100)]), "a");
    let protected: HashSet<ImageKey> = keys(&["a"]).into_iter().collect();
    let off = Copies::new(vec![copy_of("a", print, 40)], false);
    assert_eq!(by_copy((&images, &off), &key("a")), None);
    assert!(!super::held((&images, &off), &protected, &key("a")));
}

#[test]
fn a_picture_a_copy_holds_weighs_what_the_copy_does() {
    // 400 bytes each; the copy of `a` 40. With 840 bytes, `b` in view, then
    // `a` and `c` fit when `a` weighs its copy, and only `a` when it weighs
    // its pixels.
    let (images, print) = let_go_of(holding(&[("a", 100), ("b", 100), ("c", 100)]), "a");
    let top = note(&["b", "a", "c"], &["b"], &["a", "b", "c"]);
    let held = copies(vec![copy_of("a", print, 40)]);
    let protected = super::protected((&images, &held), 840, Some(&top), &[]);
    assert_eq!(protected, keys(&["a", "b", "c"]).into_iter().collect());
    let none = copies(Vec::new());
    let protected = super::protected((&images, &none), 840, Some(&top), &[]);
    assert_eq!(protected, keys(&["a", "b"]).into_iter().collect());
}

#[test]
fn a_note_weighs_a_picture_a_copy_holds_by_the_copy() {
    // From `a.png`, `b.png` and then `c.png`: with `b.png` held by a copy of
    // 1000 bytes, both fit a budget of a picture and the copy, and the walk
    // reaches every line.
    let mut inputs = kitty_holding(&["a.png", "b.png", "c.png"], false);
    let lines = driver::layout(&parse(&three_far_apart()), &inputs);
    let print = inputs.images.print(&key("b.png")).expect("a print");
    inputs.images.evict(&key("b.png"));
    let at = line_of(&lines, "a.png");
    let all = keys(&["a.png", "b.png", "c.png"]);
    let budget = 400 * 300 * 4 + 1000;
    let held = copies(vec![copy_of("b.png", print, 1000)]);
    let note = Note::of(
        &lines,
        at..at + 1,
        all.clone(),
        (&inputs.images, &held, budget),
    );
    assert!(!note.cut);
    let none = copies(Vec::new());
    let note = Note::of(&lines, at..at + 1, all, (&inputs.images, &none, budget));
    assert!(note.cut);
}

#[test]
fn showing_adds_the_copies_of_one_image_among_many() {
    let (images, print) = let_go_of(holding(&[("a", 100), ("b", 100)]), "a");
    let mut missed = copy_of("c", print, 5);
    missed.missed = true;
    let held = copies(vec![
        copy_of("b", print, 7),
        copy_of("a", print, 40),
        missed,
        copy_of("a", print, 2),
        copy_of("a", print + 1, 9),
    ]);
    assert_eq!(held.showing(&key("a"), print), Some(42));
    assert_eq!(held.showing(&key("a"), print + 1), Some(9));
    assert_eq!(held.showing(&key("b"), print), Some(7));
    assert_eq!(held.showing(&key("c"), print), None);
    assert_eq!(held.showing(&key("d"), print), None);
    assert_eq!(by_copy((&images, &held), &key("a")), Some(42));
}

#[test]
fn the_pictures_have_the_budget_less_the_prepared_stills_to_protect_in() {
    let images = holding(&[("a", 100), ("x", 100)]);
    // `a` is in view and `x` is placed beside the view and may go.
    let top = note(&["a", "x"], &["a"], &["x"]);
    // 800 bytes of pictures and 300 of stills are over the budget of 800.
    // Both pictures fit it, but not the 500 bytes that the stills leave, so
    // `x` is not protected and goes.
    assert_eq!(
        evictions(
            (&images, &Copies::default(), 300),
            800,
            (&[Some(&top)], &HashSet::new())
        ),
        pixels(&["x"])
    );
}

/// The key of page `number` of document `document` at `width` pixels.
fn page(document: usize, number: usize, width: u32) -> ImageKey {
    ImageKey::Page {
        document,
        number,
        width,
    }
}

/// A store of the pages `keys`, each 400 bytes.
fn pages_held(keys: &[ImageKey]) -> Images {
    let mut images = Images::new();
    for key in keys {
        images.insert(key.clone(), Ok(raster(10, 10)));
    }
    images
}

#[test]
fn a_page_that_nothing_plans_goes_before_any_planned_one() {
    // The planned page was never shown, the old one was just now.
    let (planned, old) = (page(0, 1, 720), page(0, 2, 800));
    let images = pages_held(&[planned.clone(), old.clone()]);
    images.touch([&old]);
    let top = Note {
        may_go: vec![planned.clone()],
        ..Note::default()
    };
    let unplanned = unplanned_pictures(&images, [&planned], Some(&top));
    let held = (&images, &Copies::default(), 0);
    let gone = evictions(held, 400, (&[Some(&top)], &unplanned));
    assert_eq!(gone, [Gone::Pixels(old)]);
}

#[test]
fn the_old_width_that_stands_in_for_a_page_in_view_is_not_unplanned() {
    // Page 1 is in view and has not come at 720: 800 is the nearest to it.
    // Page 2 has come, and document 1 is not of the plan.
    let came = page(0, 2, 720);
    let held = [
        page(0, 1, 800),
        page(0, 1, 1000),
        came.clone(),
        page(0, 2, 800),
        page(1, 1, 800),
    ];
    let images = pages_held(&held);
    let top = Note {
        placed: vec![(page(0, 1, 720), true), (came.clone(), true)],
        ..Note::default()
    };
    let planned = [page(0, 1, 720), came];
    let unplanned = unplanned_pictures(&images, &planned, Some(&top));
    assert_eq!(
        unplanned,
        HashSet::from([page(0, 1, 1000), page(0, 2, 800)])
    );
}

#[test]
fn a_round_would_let_go_of_a_page_that_nothing_plans() {
    // Page 1 is in view. Only what nothing plans can go beside it, which no
    // view's note names.
    let (shown, old) = (page(0, 1, 720), page(0, 2, 800));
    let images = pages_held(&[shown.clone(), old.clone()]);
    let top = || Note {
        placed: vec![(shown.clone(), true)],
        ..Note::default()
    };
    let held = (&images, &Copies::default(), 0);
    assert!(lets_go(held, 400, top, (&[], [&shown])));
    assert!(!lets_go(held, 400, top, (&[], [&shown, &old])));
}

#[test]
fn a_limit_in_one_pdf_stops_the_draw_ahead_of_that_pdf_alone() {
    // Page 1 of each of two PDFs is in view, and the page below each is
    // drawn ahead. A page of the first ran into a limit.
    let in_view = [page(0, 1, 720), page(1, 1, 720)];
    let ahead = [page(0, 2, 720), page(1, 2, 720)];
    let mut images = pages_held(&in_view);
    let failed = Err(ImageError::PageLimit("too slow".into()));
    images.insert(page(0, 3, 720), failed);
    let planned: Vec<&ImageKey> = in_view.iter().chain(&ahead).collect();
    let pages = loading::Pages {
        in_view: in_view.to_vec(),
        ahead: ahead.to_vec(),
        each: 400,
    };
    let wanted = (0..planned.len()).map(|at| (at, Need::Missing)).collect();
    // A budget for the two shown and one more.
    let held = (&images, 1200);
    let wanted = drawn_ahead(wanted, &planned, Some(pages), held);
    let wanted: Vec<usize> = wanted.into_iter().map(|(at, _)| at).collect();
    assert_eq!(wanted, [0, 1, 3]);
}

/// The key of the heading `Title` of document `document`, drawn for `cell`.
fn heading(document: usize, cell: (u16, u16)) -> ImageKey {
    ImageKey::heading(1, "Title", cell).in_document(document)
}

#[test]
fn old_headings_go_first_and_planned_ones_and_other_documents_stay() {
    // The page and the heading of document 0 are planned at the new cells;
    // its heading at the old cells is planned no more. Document 1, as a view
    // below the top has, keeps its heading at the old cells.
    let (shown, planned) = (page(0, 1, 720), heading(0, (10, 20)));
    let (old, other) = (heading(0, (8, 16)), heading(1, (8, 16)));
    let images = pages_held(&[shown.clone(), planned.clone(), old.clone(), other.clone()]);
    let top = || Note {
        may_go: vec![planned.clone()],
        ..Note::default()
    };
    let unplanned = unplanned_pictures(&images, [&shown, &planned], Some(&top()));
    assert!(unplanned.contains(&old), "{unplanned:?}");
    assert!(
        !unplanned.contains(&planned) && !unplanned.contains(&other),
        "{unplanned:?}"
    );
    // 1600 bytes held and 1200 allowed: the old heading alone brings them in.
    let held = (&images, &Copies::default(), 0);
    let gone = evictions(held, 1200, (&[Some(&top())], &unplanned));
    assert_eq!(gone, [Gone::Pixels(old.clone())]);
    // With no note naming pictures, the unplanned old heading alone ends the
    // round; once the plan names it too, nothing goes and the round goes on.
    assert!(lets_go(
        held,
        1200,
        Note::default,
        (&[], [&shown, &planned])
    ));
    assert!(!lets_go(
        held,
        1200,
        Note::default,
        (&[], [&shown, &planned, &old])
    ));
}

#[test]
fn old_headings_go_when_the_plan_names_only_headings() {
    // No page is planned, so the document is named by its heading alone.
    let (planned, old) = (heading(0, (10, 20)), heading(0, (8, 16)));
    let images = pages_held(&[planned.clone(), old.clone()]);
    let unplanned = unplanned_pictures(&images, [&planned], None);
    assert!(unplanned.contains(&old), "{unplanned:?}");
    assert!(!unplanned.contains(&planned), "{unplanned:?}");
}

#[test]
fn a_layout_goes_for_its_copies_once_they_grew_by_a_quarter_of_the_budget() {
    // A picture in view of 400 bytes, and copies of others.
    let images = holding(&[("seen", 100)]);
    let top = note(&["seen"], &["seen"], &[]);
    let deck = [Some(&top)];
    let others = |bytes: u64| copies(vec![copy("other", bytes, true)]);
    let drops = |fresh, held: &Copies, budget| {
        let held = (&images, held, 0);
        drops_layout(fresh, held, budget, (&deck, &HashSet::new()))
    };
    // Within the budget, however much they grew.
    assert!(!drops(0, &others(500), 1000));
    // Past it: not for a growth of a quarter, but for more, also when the
    // picture alone is over the budget.
    assert!(!drops(800, &others(1000), 800));
    assert!(drops(800, &others(1001), 800));
    assert!(drops(800, &others(1001), 100));
    assert!(!drops(1001, &others(1001), 800));
    // The copies of the pictures in view are needed, and are no growth.
    let needed = copies(vec![copy("seen", 900, true), copy("other", 200, true)]);
    assert!(!drops(0, &needed, 800));
    let grown = copies(vec![copy("seen", 900, true), copy("other", 201, true)]);
    assert!(drops(0, &grown, 800));
}
