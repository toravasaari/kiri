use super::*;
use crate::session::look::Look;
use crate::typeset::caps::Depth;
use crate::typeset::color::Color;
use crate::typeset::theme::Theme;

/// The look of a version of a document, told apart by `length`.
pub(super) fn look(length: u64) -> Change {
    Change::Changed(Look {
        modified: None,
        length,
    })
}

/// `document` followed with `then` to reload it, in a window of
/// 60 × 6, with `reads` and then `empty` polls without keys.
fn following(document: &Document, then: &mut Then, reads: &[&[u8]], empty: usize) -> Vec<String> {
    let how = (settings::Follow::On, FollowJump::First);
    following_in(6, how, document, then, reads, empty)
}

#[test]
fn following_reloads_a_change_without_a_key_and_keeps_the_block_at_the_top() {
    // The read of the keys, then a change seen on two polls in a row.
    let changes = [Change::Unchanged, look(1), look(1)];
    let mut then = Then::changing([Reloaded::Document(rows(10))], changes);
    let frames = following(&numbers(10), &mut then, &[b"jjjjjj"], 5);
    assert_eq!(then.asked, 1, "{frames:#?}");
    assert_eq!(frames.len(), 3, "{frames:#?}");
    assert!(at_top(&frames[1], "Line 4"), "{frames:#?}");
    assert!(at_top(&frames[2], "Row 4"), "{frames:#?}");
    assert!(
        status_row(&frames[2], 6).contains("reloaded"),
        "{frames:#?}"
    );
}

#[test]
fn a_pager_not_following_does_not_look_at_the_file_or_reload_it() {
    // The file changes on every look there would be, and none is asked for.
    let changes = [look(1), look(1), look(1), look(1)];
    let mut then = Then::changing([Reloaded::Document(rows(10))], changes);
    let how = (settings::Follow::Off, FollowJump::First);
    let frames = following_in(6, how, &numbers(10), &mut then, &[b""], 5);
    assert_eq!(then.asked, 0, "{frames:#?}");
    assert!(then.looked_at.is_empty(), "{:?}", then.looked_at);
}

#[test]
fn turning_follow_to_the_next_way_forgets_a_change_seen() {
    // The change is seen once, `F` goes on to auto, and the same look is a
    // first sight again: it reads nothing, as it would if it were not.
    let changes = [look(1), look(1)];
    let mut then = Then::changing([Reloaded::Document(rows(10))], changes);
    let frames = following(&numbers(10), &mut then, &[b"", b"F"], 3);
    assert_eq!(then.asked, 0, "{frames:#?}");
    assert!(then.looked_at.len() >= 2, "{:?}", then.looked_at);
}

/// `document` followed as `follow` says, jumping to the change `jump`
/// chooses, with `then` to reload it, in a window of 60 × `rows`, with
/// `reads` and then `empty` polls without keys.
fn following_in(
    rows: u16,
    how: (settings::Follow, FollowJump),
    document: &Document,
    then: &mut Then,
    reads: &[&[u8]],
    empty: usize,
) -> Vec<String> {
    let caps = Capabilities::ansi(80);
    following_on(caps, rows, how, document, then, reads, empty).frames()
}

/// As [`following_in`], on a terminal with `caps`, which is returned
/// for what it was asked and what it drew.
fn following_on(
    caps: Capabilities,
    rows: u16,
    (follow, jump): (settings::Follow, FollowJump),
    document: &Document,
    then: &mut Then,
    reads: &[&[u8]],
    empty: usize,
) -> Fake {
    let mut reads = reads.to_vec();
    reads.extend(std::iter::repeat_n(b"".as_slice(), empty));
    let mut terminal = Fake::new(60, rows, &reads);
    let mut inputs = Inputs::new(caps);
    run_document(
        document,
        &mut inputs,
        Options {
            pager: PagerSettings {
                follow,
                jump,
                ..PagerSettings::new(SearchCase::Smart)
            },
            files: Some(then),
            ..Options::new(SearchCase::Smart)
        },
        &mut terminal,
    );
    terminal
}

/// Following on auto, jumping to the first change.
const AUTO: (settings::Follow, FollowJump) = (settings::Follow::Auto, FollowJump::First);

/// `numbers(count)` with each line of `changed` written anew.
pub(super) fn numbers_changed(count: usize, changed: &[usize]) -> Document {
    let source: String = (1..=count)
        .map(|n| match changed.contains(&n) {
            true => format!("Line {n} changed\n\n"),
            false => format!("Line {n}\n\n"),
        })
        .collect();
    crate::typeset::parse::parse(&source)
}

#[test]
fn auto_following_moves_the_view_to_a_change_below_it() {
    // A change seen on two polls, to Line 30, far below the view.
    let changes = [look(1), look(1)];
    let new = numbers_changed(40, &[30]);
    let mut then = Then::changing([Reloaded::Document(new)], changes);
    let frames = following_in(21, AUTO, &numbers(40), &mut then, &[], 3);
    let screens = replay(&frames);
    assert_eq!(then.asked, 1, "{screens:#?}");
    assert!(at_top_of(&screens[0], "Line 1"), "{screens:#?}");
    let last = screens.last().unwrap();
    // Three rows of what comes before it above it.
    assert_eq!(
        screen_row_of(last, 21, "Line 30 changed"),
        Some(4),
        "{screens:#?}"
    );
    assert_eq!(screen_row_of(last, 21, "Line 29"), Some(2), "{screens:#?}");
}

#[test]
fn auto_following_tints_the_change_it_went_to_and_fades_the_tint_out() {
    let new = numbers_changed(40, &[30]);
    let mut then = Then::new([Reloaded::Document(new)]);
    let terminal = following_on(
        known_colours(),
        21,
        AUTO,
        &numbers(40),
        &mut then,
        &[b"r"],
        90,
    );
    let screens = terminal.screens();
    let tint = |screen: &[String], text: &str| background(&screen_row_style(screen, text));
    // Grey text on a black page: 15 % of 200 is 30; a line on the page has
    // no background of its own.
    let first = &screens[2];
    assert_eq!(
        tint(first, "Line 30 changed"),
        Some("30;30;30".to_owned()),
        "{screens:#?}"
    );
    // Only the change: the line above is on the page.
    assert_eq!(tint(first, "Line 29"), None, "{screens:#?}");
    // The tint reaches the end of the row.
    let row = unstyled(screen_row(first, 4));
    assert_eq!(row.chars().count(), 60, "{row:?}");
    // A second later it begins to fade, and is gone after two more.
    let tints: Vec<_> = screens[2..]
        .iter()
        .map(|screen| tint(screen, "Line 30 changed"))
        .collect();
    let levels: Vec<u8> = tints
        .iter()
        .map(|tint| {
            tint.as_ref()
                .map_or(0, |tint| tint.split(';').next().unwrap().parse().unwrap())
        })
        .collect();
    assert!(
        levels.windows(2).all(|pair| pair[0] >= pair[1]),
        "{levels:?}"
    );
    assert_eq!(levels[0], 30);
    assert_eq!(*levels.last().unwrap(), 0);
    // A step of the fade every frame for the three seconds from the
    // reload's read, and polls again after them.
    let waits = &terminal.waits[1..];
    let frames = waits.iter().take_while(|&&wait| wait == FRAME).count();
    assert_eq!(frames, 60, "{waits:?}");
    assert_eq!(waits[frames], POLL, "{waits:?}");
}

/// The frames drawn while following `old` as `how` says, reloaded to
/// `new` by `r`, on a terminal with `caps`, with `empty` polls after it.
fn reloaded_to(
    caps: Capabilities,
    how: (settings::Follow, FollowJump),
    (old, new): (&Document, Document),
    reads: &[&[u8]],
    empty: usize,
) -> Fake {
    let mut then = Then::new([Reloaded::Document(new)]);
    following_on(caps, 21, how, old, &mut then, reads, empty)
}

#[test]
fn a_change_already_in_view_is_tinted_too() {
    let new = numbers_changed(40, &[8]);
    let terminal = reloaded_to(known_colours(), AUTO, (&numbers(40), new), &[b"r"], 3);
    let screens = terminal.screens();
    assert!(at_top_of(&screens[2], "Line 1"), "{screens:#?}");
    let tint = background(&screen_row_style(&screens[2], "Line 8 changed"));
    assert_eq!(tint, Some("30;30;30".to_owned()), "{screens:#?}");
}

#[test]
fn a_csv_written_again_with_other_line_breaks_is_a_change_and_is_tinted() {
    // A CSV's table is the bytes of its source: the same cells written
    // with `\r\n` are another table, so follow on auto tints it.
    let rows: String = (1..=8).map(|row| format!("Row {row},{row}\n")).collect();
    let source = format!("Name,Count\n{rows}");
    use crate::typeset::parse::csv::{Separator, parse};
    let csv = |source: &str| parse(source, Separator::Comma).unwrap();
    let new = csv(&source.replace('\n', "\r\n"));
    let terminal = reloaded_to(known_colours(), AUTO, (&csv(&source), new), &[b"r"], 3);
    let screens = terminal.screens();
    let tint = background(&screen_row_style(&screens[2], "Row 3"));
    assert_eq!(tint, Some("30;30;30".to_owned()), "{screens:#?}");
    // The same bytes again are no change.
    let same = reloaded_to(
        known_colours(),
        AUTO,
        (&csv(&source), csv(&source)),
        &[b"r"],
        3,
    );
    let screens = same.screens();
    assert_eq!(background(&screen_row_style(&screens[2], "Row 3")), None);
}

#[test]
fn a_removal_is_not_tinted_and_nothing_fades() {
    let terminal = reloaded_to(
        known_colours(),
        AUTO,
        (&numbers(40), numbers(39)),
        &[b"r"],
        90,
    );
    let frames = terminal.frames();
    for frame in &frames {
        assert!(!document_part(frame, 21).contains("48;2"), "{frame:?}");
    }
    assert!(
        !terminal.waits[1..5].contains(&FRAME),
        "{:?}",
        terminal.waits
    );
}

#[test]
fn only_auto_following_tints_a_change() {
    let on = (settings::Follow::On, FollowJump::First);
    let new = numbers_changed(40, &[8]);
    let terminal = reloaded_to(known_colours(), on, (&numbers(40), new), &[b"r"], 3);
    for frame in terminal.frames() {
        assert!(!document_part(&frame, 21).contains("48;2"), "{frame:?}");
    }
}

#[test]
fn without_colours_known_as_rgb_nothing_is_tinted() {
    let new = numbers_changed(40, &[8]);
    let terminal = reloaded_to(
        Capabilities::ansi(80),
        AUTO,
        (&numbers(40), new),
        &[b"r"],
        3,
    );
    for frame in terminal.frames() {
        assert!(!document_part(&frame, 21).contains("48;2"), "{frame:?}");
    }
    // Nor does the pager wait a frame for it.
    assert!(
        !terminal.waits[1..5].contains(&FRAME),
        "{:?}",
        terminal.waits
    );
}

#[test]
fn the_tint_stays_on_the_same_lines_when_the_view_scrolls() {
    let new = numbers_changed(40, &[30]);
    let terminal = reloaded_to(
        known_colours(),
        AUTO,
        (&numbers(40), new),
        &[b"r", b"kk"],
        3,
    );
    let screens = terminal.screens();
    let last = screens.last().unwrap();
    // Two rows up, the change is two rows lower than it was.
    assert_eq!(
        screen_row_of(last, 21, "Line 30 changed"),
        Some(6),
        "{screens:#?}"
    );
    assert_eq!(
        background(&screen_row_style(last, "Line 30 changed")),
        Some("30;30;30".to_owned()),
        "{screens:#?}"
    );
    assert_eq!(
        background(&screen_row_style(last, "Line 31")),
        None,
        "{screens:#?}"
    );
}

#[test]
fn a_new_reload_replaces_the_tint_still_fading() {
    let first = numbers_changed(40, &[5]);
    let second = numbers_changed(40, &[5, 7]);
    let mut then = Then::new([Reloaded::Document(first), Reloaded::Document(second)]);
    // The second reload comes half a second after the first.
    let waits = [b"".as_slice(); 9];
    let reads = [&[b"r".as_slice()][..], &waits, &[b"r"]].concat();
    let terminal = following_on(
        known_colours(),
        21,
        AUTO,
        &numbers(40),
        &mut then,
        &reads,
        3,
    );
    let screens = terminal.screens();
    let last = screens.last().unwrap();
    // Line 5 is the same as it was, and not the change of this reload.
    assert_eq!(
        background(&screen_row_style(last, "Line 7 changed")),
        Some("30;30;30".to_owned()),
        "{screens:#?}"
    );
    assert_eq!(
        background(&screen_row_style(last, "Line 5 changed")),
        None,
        "{screens:#?}"
    );
}

#[test]
fn a_tint_is_mixed_over_the_background_a_line_has() {
    let old = crate::typeset::parse::parse("Text.\n\n```\ncode\n```\n");
    let new = crate::typeset::parse::parse("Text.\n\n```\ncode changed\n```\n");
    let terminal = reloaded_to(known_colours(), AUTO, (&old, new), &[b"r"], 3);
    let screens = terminal.screens();
    let before = background(&screen_row_style(&screens[0], "code"));
    let after = background(&screen_row_style(&screens[2], "code changed"));
    let level = |bg: &Option<String>| -> u8 {
        bg.as_ref()
            .map_or(0, |bg| bg.split(';').next().unwrap().parse().unwrap())
    };
    // The code block's own background, lighter by the tint.
    assert!(before.is_some(), "{screens:#?}");
    assert!(level(&after) > level(&before), "{before:?} {after:?}");
}

#[test]
fn r_moves_to_a_change_while_following_is_auto() {
    let new = numbers_changed(40, &[30]);
    let mut then = Then::new([Reloaded::Document(new)]);
    let frames = following_in(21, AUTO, &numbers(40), &mut then, &[b"r"], 1);
    let screens = replay(&frames);
    assert_eq!(then.asked, 1, "{screens:#?}");
    let last = screens.last().unwrap();
    assert_eq!(
        screen_row_of(last, 21, "Line 30 changed"),
        Some(4),
        "{screens:#?}"
    );
}

#[test]
fn r_keeps_the_place_while_following_is_on() {
    let new = numbers_changed(40, &[30]);
    let mut then = Then::new([Reloaded::Document(new)]);
    let on = (settings::Follow::On, FollowJump::First);
    let frames = following_in(21, on, &numbers(40), &mut then, &[b"r"], 1);
    let screens = replay(&frames);
    assert_eq!(then.asked, 1, "{screens:#?}");
    assert!(at_top_of(screens.last().unwrap(), "Line 1"), "{screens:#?}");
}

#[test]
fn auto_following_does_not_move_to_a_change_in_view() {
    let new = numbers_changed(40, &[8]);
    let mut then = Then::new([Reloaded::Document(new)]);
    let frames = following_in(21, AUTO, &numbers(40), &mut then, &[b"jj", b"r"], 1);
    let screens = replay(&frames);
    let last = screens.last().unwrap();
    assert!(at_top_of(last, "Line 2"), "{screens:#?}");
    assert!(
        screen_row_of(last, 21, "Line 8 changed").is_some(),
        "{screens:#?}"
    );
}

#[test]
fn auto_following_does_not_move_from_inside_a_change_taller_than_the_window() {
    // Lines 10 to 25 changed: 31 lines in a view of 20 rows. The
    // reader is at Line 15, inside them.
    let changed: Vec<usize> = (10..=25).collect();
    let new = numbers_changed(40, &changed);
    let mut then = Then::new([Reloaded::Document(new)]);
    let down = [b"j".as_slice(); 28].concat();
    let frames = following_in(21, AUTO, &numbers(40), &mut then, &[&down, b"r"], 1);
    assert!(at_top(&frames[1], "Line 15"), "{frames:#?}");
    assert!(
        at_top(frames.last().unwrap(), "Line 15 changed"),
        "{frames:#?}"
    );
}

#[test]
fn auto_following_does_not_move_when_the_start_of_a_change_is_shown() {
    // Lines 8 to 30 changed; Line 8 is on the first page.
    let changed: Vec<usize> = (8..=30).collect();
    let new = numbers_changed(40, &changed);
    let mut then = Then::new([Reloaded::Document(new)]);
    let frames = following_in(21, AUTO, &numbers(40), &mut then, &[b"r"], 1);
    let screens = replay(&frames);
    assert!(at_top_of(screens.last().unwrap(), "Line 1"), "{screens:#?}");
}

#[test]
fn auto_following_does_not_move_after_a_reload_that_changed_nothing() {
    let mut then = Then::new([Reloaded::Document(numbers(40))]);
    let frames = following_in(21, AUTO, &numbers(40), &mut then, &[b"jjjj", b"r"], 1);
    let screens = replay(&frames);
    assert_eq!(then.asked, 1, "{screens:#?}");
    assert!(at_top_of(screens.last().unwrap(), "Line 3"), "{screens:#?}");
}

#[test]
fn auto_following_moves_to_the_change_the_setting_chooses() {
    let long = "Line 30 changed into a paragraph long enough to take two \
                    lines or more of the window";
    let source: String = (1..=40)
        .map(|n| match n {
            15 => "Line 15 changed\n\n".to_owned(),
            30 => format!("{long}\n\n"),
            n => format!("Line {n}\n\n"),
        })
        .collect();
    for (jump, shown) in [
        (FollowJump::First, "Line 15 changed"),
        (FollowJump::Last, "Line 30 changed"),
        (FollowJump::Most, "Line 30 changed"),
    ] {
        let new = crate::typeset::parse::parse(&source);
        let mut then = Then::new([Reloaded::Document(new)]);
        let auto = (settings::Follow::Auto, jump);
        let frames = following_in(21, auto, &numbers(40), &mut then, &[b"r"], 1);
        let screens = replay(&frames);
        let last = screens.last().unwrap();
        assert_eq!(
            screen_row_of(last, 21, shown),
            Some(4),
            "{jump:?}: {screens:#?}"
        );
    }
    // Most is the first of changes that take as many rows.
    let new = numbers_changed(40, &[15, 30]);
    let mut then = Then::new([Reloaded::Document(new)]);
    let most = (settings::Follow::Auto, FollowJump::Most);
    let frames = following_in(21, most, &numbers(40), &mut then, &[b"r"], 1);
    let screens = replay(&frames);
    let last = screens.last().unwrap();
    assert_eq!(
        screen_row_of(last, 21, "Line 15 changed"),
        Some(4),
        "{screens:#?}"
    );
}

#[test]
fn auto_following_moves_to_a_removal_as_the_setting_chooses() {
    // Line 15 changed and Line 30 removed.
    let source: String = (1..=40)
        .filter(|&n| n != 30)
        .map(|n| match n {
            15 => "Line 15 changed\n\n".to_owned(),
            n => format!("Line {n}\n\n"),
        })
        .collect();
    for (jump, shown) in [
        // The removal is the last change, at Line 31 now after it.
        (FollowJump::Last, "Line 31"),
        // A removal counts as no rows.
        (FollowJump::Most, "Line 15 changed"),
    ] {
        let new = crate::typeset::parse::parse(&source);
        let mut then = Then::new([Reloaded::Document(new)]);
        let auto = (settings::Follow::Auto, jump);
        let frames = following_in(21, auto, &numbers(40), &mut then, &[b"r"], 1);
        let screens = replay(&frames);
        let last = screens.last().unwrap();
        assert_eq!(
            screen_row_of(last, 21, shown),
            Some(4),
            "{jump:?}: {screens:#?}"
        );
    }
    // A removal alone is the change of the most rows.
    let source: String = (1..=40)
        .filter(|&n| n != 30)
        .map(|n| format!("Line {n}\n\n"))
        .collect();
    let mut then = Then::new([Reloaded::Document(crate::typeset::parse::parse(&source))]);
    let most = (settings::Follow::Auto, FollowJump::Most);
    let frames = following_in(21, most, &numbers(40), &mut then, &[b"r"], 1);
    let screens = replay(&frames);
    let last = screens.last().unwrap();
    assert_eq!(screen_row_of(last, 21, "Line 31"), Some(4), "{screens:#?}");
}

#[test]
fn auto_following_shows_a_change_at_the_end_on_the_last_page() {
    // The last line of the last page, above the two rows of the margin.
    let new = numbers_changed(40, &[40]);
    let mut then = Then::new([Reloaded::Document(new)]);
    let frames = following_in(21, AUTO, &numbers(40), &mut then, &[b"r"], 1);
    let screens = replay(&frames);
    let last = screens.last().unwrap();
    assert_eq!(
        screen_row_of(last, 21, "Line 40 changed"),
        Some(18),
        "{screens:#?}"
    );
    // A removal at the end, too.
    let mut then = Then::new([Reloaded::Document(numbers(39))]);
    let frames = following_in(21, AUTO, &numbers(40), &mut then, &[b"r"], 1);
    let screens = replay(&frames);
    let last = screens.last().unwrap();
    assert_eq!(screen_row_of(last, 21, "Line 39"), Some(18), "{screens:#?}");
}

/// Whether the status line of `frame`, in a window of 6 rows, tells
/// that the pager follows the document.
fn follows(frame: &str) -> bool {
    status_row(frame, 6).contains(" follow   ")
}

/// Whether the status line of `frame`, in a window of 6 rows, tells
/// that the pager follows the document and moves to a change.
fn follows_auto(frame: &str) -> bool {
    status_row(frame, 6).contains(" auto   ")
}

#[test]
fn capital_f_goes_from_off_to_on_to_auto_and_back_to_off() {
    // F, a change seen on two polls, F to auto, where the next change
    // is seen once, and F to off, where the last one is not asked
    // about.
    let changes = [look(1), look(1), look(2), look(3)];
    let mut then = Then::changing([Reloaded::Document(rows(10))], changes);
    let reads: &[&[u8]] = &[b"F", b"", b"F", b"F", b""];
    let frames = reloading_with(Capabilities::ansi(80), &numbers(10), &mut then, reads, 0);
    assert_eq!(then.asked, 1, "{frames:#?}");
    assert_eq!(then.changes.len(), 1, "{frames:#?}");
    assert_eq!(frames.len(), 5, "{frames:#?}");
    assert!(!follows(&frames[0]), "{frames:#?}");
    assert!(!follows_auto(&frames[0]), "{frames:#?}");
    assert!(follows(&frames[1]), "{frames:#?}");
    assert!(at_top(&frames[2], "Row 1"), "{frames:#?}");
    assert!(follows(&frames[2]), "{frames:#?}");
    assert!(follows_auto(&frames[3]), "{frames:#?}");
    assert!(!follows(&frames[3]), "{frames:#?}");
    assert!(!follows(&frames[4]), "{frames:#?}");
    assert!(!follows_auto(&frames[4]), "{frames:#?}");
}

#[test]
fn the_status_line_tells_following_from_the_start() {
    let mut then = Then::new([]);
    let frames = following(&numbers(10), &mut then, &[], 0);
    assert!(follows(&frames[0]), "{frames:#?}");
}

#[test]
fn without_a_file_to_follow_capital_f_says_so_until_the_next_key() {
    let frames = shown(&numbers(10), 60, 6, &[b"F", b"j"]);
    assert_eq!(frames.len(), 3, "{frames:#?}");
    assert!(status_row(&frames[1], 6).contains("nothing to follow"));
    assert!(!status_row(&frames[2], 6).contains("follow"), "{frames:#?}");
}

#[test]
fn following_from_the_start_without_a_file_says_there_is_nothing_to_follow() {
    let mut terminal = Fake::new(60, 6, &[b"j"]);
    let mut inputs = Inputs::new(Capabilities::ansi(80));
    let options = Options {
        pager: PagerSettings {
            follow: settings::Follow::On,
            ..PagerSettings::new(SearchCase::Smart)
        },
        ..Options::new(SearchCase::Smart)
    };
    let document = numbers(10);
    run_document(&document, &mut inputs, options, &mut terminal);
    let frames = terminal.frames();
    assert_eq!(frames.len(), 2, "{frames:#?}");
    assert!(status_row(&frames[0], 6).contains("nothing to follow"));
    assert!(!status_row(&frames[1], 6).contains("follow"), "{frames:#?}");
}

#[test]
fn following_waits_a_poll_s_time_for_a_change_to_look_the_same_while_keys_come_fast() {
    // A change seen on the reads of two keys 5 ms apart, and then on
    // a poll without keys.
    let changes = [look(1), look(1), look(1)];
    let mut then = Then::changing([Reloaded::Document(rows(10))], changes);
    let mut terminal = Fake::new(60, 6, &[b"j", b"j", b""]);
    terminal.typing = Some(Duration::from_millis(5));
    let mut inputs = Inputs::new(Capabilities::ansi(80));
    let document = numbers(10);
    let options = Options {
        pager: PagerSettings {
            follow: settings::Follow::On,
            ..PagerSettings::new(SearchCase::Smart)
        },
        files: Some(&mut then),
        ..Options::new(SearchCase::Smart)
    };
    run_document(&document, &mut inputs, options, &mut terminal);
    let frames = terminal.frames();
    assert_eq!(then.asked, 1, "{frames:#?}");
    assert_eq!(frames.len(), 4, "{frames:#?}");
    assert!(at_top(&frames[2], "Line 2"), "{frames:#?}");
    assert!(at_top(&frames[3], "Row 2"), "{frames:#?}");
}

#[test]
fn a_followed_file_is_looked_at_once_a_poll_however_many_keys_come() {
    // Keys 5 ms apart for four reads, and then a poll without keys: the
    // file is looked at on the first turn and on the turn a poll's time
    // later, two of the five looks the reads' turns could take.
    let mut then = Then::changing([], std::iter::repeat_n(Change::Unchanged, 5));
    let mut terminal = Fake::new(60, 6, &[b"j", b"j", b"j", b"j", b""]);
    terminal.typing = Some(Duration::from_millis(5));
    let mut inputs = Inputs::new(Capabilities::ansi(80));
    let document = numbers(10);
    let options = Options {
        pager: PagerSettings {
            follow: settings::Follow::On,
            ..PagerSettings::new(SearchCase::Smart)
        },
        files: Some(&mut then),
        ..Options::new(SearchCase::Smart)
    };
    run_document(&document, &mut inputs, options, &mut terminal);
    let frames = terminal.frames();
    assert_eq!(then.changes.len(), 3, "{frames:#?}");
    assert_eq!(then.asked, 0, "{frames:#?}");
}

#[test]
fn following_waits_until_a_change_looks_the_same_on_two_polls() {
    // Still being written on the second poll, then done.
    let changes = [look(1), look(2), look(2)];
    let mut then = Then::changing([Reloaded::Document(rows(10))], changes);
    let frames = following(&numbers(10), &mut then, &[], 5);
    assert_eq!(then.asked, 1, "{frames:#?}");
    assert_eq!(frames.len(), 2, "{frames:#?}");
    assert!(at_top(&frames[1], "Row 1"), "{frames:#?}");
    // A change that is not seen again is not read.
    let changes = [look(1), Change::Unchanged, look(2)];
    let mut then = Then::changing([], changes);
    let frames = following(&numbers(10), &mut then, &[], 5);
    assert_eq!(then.asked, 0, "{frames:#?}");
}

#[test]
fn without_following_a_change_is_not_read() {
    let changes = [look(1), look(1), look(1)];
    let mut then = Then::changing([], changes);
    let frames = reloading_with(Capabilities::ansi(80), &numbers(10), &mut then, &[], 5);
    assert_eq!(then.asked, 0, "{frames:#?}");
    assert_eq!(then.changes.len(), 3, "{frames:#?}");
}

#[test]
fn following_a_document_that_is_gone_keeps_it_and_tells_why_once() {
    let gone = || Change::Gone("No such file or directory".to_owned());
    let mut then = Then::changing([], [gone(), gone(), gone(), gone()]);
    let frames = following(&numbers(10), &mut then, &[b"", b"", b"j"], 3);
    let screens = replay(&frames);
    assert_eq!(then.asked, 0, "{screens:#?}");
    assert_eq!(screens.len(), 3, "{screens:#?}");
    assert!(at_top_of(&screens[1], "Line 1"), "{screens:#?}");
    assert!(
        screen_row(&screens[1], 6).contains("No such file"),
        "{screens:#?}"
    );
    // A key clears it, and it is not told again while still gone.
    assert!(!screen_row(&screens[2], 6).contains("No such file"));
}

#[test]
fn following_reads_a_document_back_once_it_is_there_again() {
    let gone = Change::Gone("No such file or directory".to_owned());
    let changes = [gone, look(1), look(1)];
    let mut then = Then::changing([Reloaded::Document(rows(10))], changes);
    let frames = following(&numbers(10), &mut then, &[], 5);
    assert_eq!(then.asked, 1, "{frames:#?}");
    let last = frames.last().unwrap();
    assert!(at_top(last, "Row 1"), "{frames:#?}");
    assert!(status_row(last, 6).contains("reloaded"), "{frames:#?}");
}

#[test]
fn following_tells_why_a_change_could_not_be_read() {
    let why = Reloaded::Failed("not UTF-8 text".to_owned());
    let mut then = Then::changing([why], [look(1), look(1)]);
    let frames = following(&numbers(10), &mut then, &[], 5);
    let screens = replay(&frames);
    assert_eq!(then.asked, 1, "{screens:#?}");
    let last = screens.last().unwrap();
    assert!(at_top_of(last, "Line 1"), "{screens:#?}");
    assert!(
        screen_row(last, 6).contains("not UTF-8 text"),
        "{screens:#?}"
    );
}

#[test]
fn the_tint_stays_when_the_same_document_is_laid_out_again() {
    // `W`, `B` and an answer of the cell size lay the same document out anew; the
    // tint is of the change, not of the lines it was on. `M` here only lays out
    // the same text again: this terminal draws no images, so reading mode
    // needs a terminal that does (the round trip to reading mode is pinned in
    // `the_tint_stays_through_a_round_trip_to_reading_mode_and_back`).
    let answer: &[u8] = b"\x1b[6;16;8t";
    for key in [b"W".as_slice(), b"B", b"M", answer] {
        let new = numbers_changed(40, &[30]);
        let terminal = reloaded_to(known_colours(), AUTO, (&numbers(40), new), &[b"r", key], 3);
        let screens = terminal.screens();
        let tint = |screen: &[String]| background(&screen_row_style(screen, "Line 30 changed"));
        assert!(tint(&screens[2]).is_some(), "{screens:#?}");
        let last = screens.last().unwrap();
        assert!(tint(last).is_some(), "{key:?} {screens:#?}");
        // Only the change: the line above has the page's background, if any.
        let above = background(&screen_row_style(last, "Line 29"));
        assert_ne!(tint(last), above, "{key:?} {screens:#?}");
    }
}

#[test]
fn a_change_in_a_list_tints_only_the_item_that_changed() {
    let old = crate::typeset::parse::parse("Intro\n\n- one\n- two\n- three\n");
    let new = crate::typeset::parse::parse("Intro\n\n- one\n- TWO\n- three\n");
    let terminal = reloaded_to(known_colours(), AUTO, (&old, new), &[b"r"], 3);
    let screens = terminal.screens();
    let tint = |text: &str| background(&screen_row_style(&screens[2], text));
    assert_eq!(tint("TWO"), Some("30;30;30".to_owned()), "{screens:#?}");
    assert_eq!(tint("one"), None, "{screens:#?}");
    assert_eq!(tint("three"), None, "{screens:#?}");
}

/// The paragraphs "Line 1" to "Line 12" with `edit` applied to their
/// numbers' text.
fn lines_with(edit: impl Fn(usize) -> Option<String>) -> Document {
    let source: String = (1..=12)
        .filter_map(|n| edit(n).map(|text| format!("{text}\n\n")))
        .collect();
    crate::typeset::parse::parse(&source)
}

/// Whether the top line is `top` after a followed reload from `numbers(12)`
/// to `new`, when the reader scrolled six lines down, to "Line 4".
fn top_after_following(new: Document, top: &str) -> bool {
    let changes = [Change::Unchanged, look(1), look(1)];
    let mut then = Then::changing([Reloaded::Document(new)], changes);
    let how = (settings::Follow::On, FollowJump::First);
    let terminal = following_on(
        Capabilities::ansi(80),
        6,
        how,
        &numbers(12),
        &mut then,
        &[b"jjjjjj"],
        5,
    );
    let screens = terminal.screens();
    assert_eq!(screens.len(), 3, "{screens:#?}");
    assert!(at_top_of(&screens[1], "Line 4"), "{screens:#?}");
    at_top_of(&screens[2], top)
}

#[test]
fn a_followed_reload_keeps_the_top_when_a_block_is_inserted_above_it() {
    let new = lines_with(|n| {
        Some(if n == 1 {
            "Inserted\n\nLine 1".into()
        } else {
            format!("Line {n}")
        })
    });
    assert!(top_after_following(new, "Line 4"));
}

#[test]
fn a_followed_reload_keeps_the_top_when_a_block_above_it_changed() {
    let new = lines_with(|n| {
        Some(if n == 2 {
            "Line 2 changed".into()
        } else {
            format!("Line {n}")
        })
    });
    assert!(top_after_following(new, "Line 4"));
}

#[test]
fn a_followed_reload_keeps_the_top_when_a_block_above_it_is_removed() {
    let new = lines_with(|n| (n != 2).then(|| format!("Line {n}")));
    assert!(top_after_following(new, "Line 4"));
}

#[test]
fn a_followed_reload_goes_to_the_block_after_a_top_block_that_is_removed() {
    let new = lines_with(|n| (n != 4).then(|| format!("Line {n}")));
    assert!(top_after_following(new, "Line 5"));
}

#[test]
fn a_followed_reload_stays_on_a_top_block_that_changed() {
    let new = lines_with(|n| {
        Some(if n == 4 {
            "Line 4 changed".into()
        } else {
            format!("Line {n}")
        })
    });
    assert!(top_after_following(new, "Line 4 changed"));
}

/// A kitty terminal with known colours that draws images, for reading mode.
fn drawing_known_colours() -> Capabilities {
    let known = known_colours();
    let mut caps = Capabilities {
        cell_pixels: Some((10, 20)),
        ..Capabilities::kitty(60)
    };
    caps.colours = Depth::True;
    caps.foreground = known.foreground;
    caps.background = known.background;
    caps.palette[0] = known.palette[0];
    caps.palette[3] = known.palette[3];
    caps
}

/// The screens and the frames of a reload in reading mode that changes one
/// paragraph, on a page of `theme`, in a window of 160 columns, whose page is
/// the 101 cells from column 29.
fn reloaded_in_reading_mode(theme: Theme) -> (Vec<Seen>, Vec<String>) {
    let mut then = Then::new([Reloaded::Document(numbers_changed(40, &[3]))]);
    let reads: Vec<&[u8]> = [&b"M"[..], b"", b"r"]
        .into_iter()
        .chain(std::iter::repeat_n(&b""[..], 70))
        .collect();
    let mut terminal = Fake::new(160, 21, &reads);
    let mut caps = drawing_known_colours();
    caps.width = 160;
    let mut inputs = Inputs::new(caps);
    inputs.theme = theme;
    let options = Options {
        pager: PagerSettings {
            follow: settings::Follow::Auto,
            ..PagerSettings::new(SearchCase::Smart)
        },
        files: Some(&mut then),
        reading: Some(super::reading::reading()),
        ..Options::new(SearchCase::Smart)
    };
    run_document(&numbers(40), &mut inputs, options, &mut terminal);
    (terminal.seen().to_vec(), terminal.frames().to_vec())
}

/// For each row of `screen` that is tinted in its first cell, which cells
/// are: grey text of 200 mixed 15 % into a black page is 30.
fn tinted_cells(screen: &Seen) -> Vec<Vec<bool>> {
    let tinted = |cell: &crate::present::seen::Cell| cell.style.bg == Some(Color::Rgb(30, 30, 30));
    (screen.rows.iter())
        .filter(|row| row.cells.first().is_some_and(tinted))
        .map(|row| row.cells.iter().map(tinted).collect())
        .collect()
}

#[test]
fn a_reload_in_reading_mode_tints_the_change_behind_the_page_without_sending_it_again() {
    let (screens, frames) = reloaded_in_reading_mode(Theme::default());
    let first = (screens.iter())
        .position(|screen| !tinted_cells(screen).is_empty())
        .expect("a tinted screen");
    // From edge to edge, the page's cells too, and not the whole page.
    let rows = tinted_cells(&screens[first]);
    assert!(rows.len() < 5, "{rows:?}");
    for cells in rows {
        assert_eq!(cells, [true; 160]);
    }
    // The tint fades out in many frames, and none of them sends a picture.
    assert!(
        !sent_ids(&frames[first]).is_empty(),
        "the page that changed"
    );
    assert!(frames.len() > first + 30, "{} frames", frames.len());
    for frame in &frames[first + 1..] {
        assert_eq!(sent_ids(frame), [0; 0]);
    }
    // At its end no row of the page has a background, only the status line.
    let last = screens.last().expect("a screen");
    let coloured = (last.rows[..20].iter())
        .flat_map(|row| &row.cells)
        .filter(|cell| cell.style.bg.is_some());
    assert_eq!(coloured.count(), 0, "{}", last.text());
}

#[test]
fn a_reload_in_reading_mode_tints_the_margins_round_an_opaque_page() {
    let black = Theme {
        background: Some(Color::Rgb(0, 0, 0)),
        ..Theme::default()
    };
    let (screens, _) = reloaded_in_reading_mode(black);
    let rows = (screens.iter())
        .map(tinted_cells)
        .find(|rows| !rows.is_empty())
        .expect("a tinted screen");
    for cells in rows {
        let page = 29..130;
        for (at, tinted) in cells.into_iter().enumerate() {
            assert_eq!(tinted, !page.contains(&at), "cell {at}");
        }
    }
}

#[test]
fn the_tint_stays_through_a_round_trip_to_reading_mode_and_back() {
    on_both(|| {
        let mut then = Then::new([Reloaded::Document(numbers_changed(40, &[30]))]);
        let reads: &[&[u8]] = &[b"r", b"M", b"", b"M", b"", b""];
        let mut terminal = Fake::new(60, 21, reads);
        let mut inputs = Inputs::new(drawing_known_colours());
        let options = Options {
            pager: PagerSettings {
                follow: settings::Follow::Auto,
                ..PagerSettings::new(SearchCase::Smart)
            },
            files: Some(&mut then),
            reading: Some(super::reading::reading()),
            ..Options::new(SearchCase::Smart)
        };
        run_document(&numbers(40), &mut inputs, options, &mut terminal);
        let seen = terminal.seen();
        assert!(seen.iter().any(|seen| seen.text().contains("⟦page")));
        let tint = |seen: &Seen| {
            let row = seen.rows.iter().position(|row| {
                (row.cells
                    .iter()
                    .map(|cell| cell.text.as_str())
                    .collect::<String>())
                .contains("Line 30 changed")
            })?;
            let colours = seen.rows[row].cells.iter().map(|cell| cell.style.bg);
            colours.flatten().next().map(|colour| format!("{colour:?}"))
        };
        let text: Vec<_> = (seen.iter())
            .filter(|seen| {
                !seen.text().contains("⟦page") && seen.text().contains("Line 30 changed")
            })
            .collect();
        assert!(text.len() >= 2, "the text before and after");
        let (first, last) = (text[0], text[text.len() - 1]);
        assert!(tint(first).is_some(), "{:?}", first.text());
        assert_eq!(tint(last), tint(first), "{:?}", last.text());
    });
}
