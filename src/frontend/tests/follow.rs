//! Following a file in the simulated frontend: a followed file is paged
//! even when short, the pager reads it again when it changes without a key,
//! and standard input and several files have nothing to follow. Which flag
//! or variable sets which setting is `config`'s tests.

use super::{ended_showing, fresh, long, paragraphs};
use crate::frontend::sim::{Sim, plain};
use crate::session::settings::{Follow, FollowJump, Paging};

#[test]
fn following_pages_a_short_file() {
    // `-f` and `--follow on`, and `--fa` and `--follow auto`, set the same
    // settings; the configuration file's `follow` is the setting alone.
    for (follow, word) in [(Follow::On, " follow "), (Follow::Auto, " auto ")] {
        let ran = Sim::new(40, 24)
            .file("document.md", &paragraphs(3))
            .follow(follow, FollowJump::First)
            .keys(10, "q")
            .kiri(&["document.md"])
            .quiet();
        assert!(
            matches!(ran.result, Some(Ok(()))),
            "{follow:?}: {:?}",
            ran.result
        );
        assert!(!ran.frames().is_empty(), "{follow:?}: {:?}", ran.out);
        let first = &ran.texts()[0];
        assert!(first.contains(word), "{follow:?}: {first}");
    }
    let ran = Sim::new(40, 24)
        .file("document.md", &paragraphs(3))
        .settings(|settings| settings.follow = Follow::On)
        .keys(10, "q")
        .kiri(&["document.md"])
        .quiet();
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    assert!(!ran.frames().is_empty(), "{:?}", ran.out);
    assert!(ran.texts()[0].contains(" follow "), "{:?}", ran.texts());
}

#[test]
fn following_still_prints_with_paging_never() {
    // `-f -P` on the command line, and the same two in the file.
    let ran = Sim::new(40, 24)
        .file("document.md", &paragraphs(3))
        .follow(Follow::On, FollowJump::First)
        .settings(|settings| settings.paging = Paging::Never)
        .kiri(&["document.md"])
        .quiet();
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    assert!(ran.frames().is_empty(), "{:?}", ran.out);
    assert!(plain(&ran.out).contains("Line 3"), "{:?}", ran.out);

    let ran = Sim::new(40, 24)
        .file("document.md", &paragraphs(3))
        .settings(|settings| {
            settings.paging = Paging::Never;
            settings.follow = Follow::On;
        })
        .kiri(&["document.md"])
        .quiet();
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    assert!(ran.frames().is_empty(), "{:?}", ran.out);
    assert!(plain(&ran.out).contains("Line 3"), "{:?}", ran.out);
}

#[test]
fn kiri_follow_pages_a_short_file_and_leaves_standard_input_quiet() {
    // `KIRI_FOLLOW=on` is the setting `follow` on.
    let ran = Sim::new(40, 24)
        .file("document.md", &paragraphs(3))
        .settings(|settings| settings.follow = Follow::On)
        .keys(10, "q")
        .kiri(&["document.md"])
        .quiet();
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    assert!(!ran.frames().is_empty(), "{:?}", ran.out);
    assert!(ran.texts()[0].contains(" follow "), "{:?}", ran.texts());

    let ran = Sim::new(40, 5)
        .stdin(&long())
        .settings(|settings| {
            settings.follow = Follow::On;
            settings.paging = Paging::Always;
        })
        .keys(10, "q")
        .kiri(&["-"])
        .quiet();
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    let texts = ran.texts();
    assert!(texts[0].contains("Line 1"), "{texts:?}");
    assert!(
        !texts.iter().any(|text| text.contains("follow")),
        "{texts:?}"
    );
}

#[test]
fn follow_reads_the_file_again_when_it_changes_without_a_key() {
    // `--follow on` and `-f` set the same.
    let ran = Sim::new(40, 5)
        .file("long.md", &long())
        .follow(Follow::On, FollowJump::First)
        .write(50, "long.md", &fresh())
        .keys(3000, "q")
        .kiri(&["long.md"])
        .quiet();
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    let texts = ran.texts();
    assert!(texts[0].contains("Line 1"), "{texts:?}");
    assert!(texts[0].contains(" follow "), "{texts:?}");
    let last = texts.last().expect("a frame");
    assert!(last.contains("Fresh 1"), "{texts:?}");
    assert!(last.contains("reloaded"), "{texts:?}");
    // A file read at once never waits, so without a key the pager does not
    // say it is reloading.
    assert!(
        !texts.iter().any(|text| text.contains("reloading")),
        "{texts:?}"
    );
}

#[test]
fn the_fa_flag_follows_on_auto_and_moves_the_view_to_a_change_in_the_file() {
    // The view moving with `Follow::Auto` is pinned by the pager's tests;
    // this is that the flag means it.
    let changed = long().replace("Line 9\n", "Line 9 changed\n");
    let ran = Sim::new(40, 5)
        .file("long.md", &long())
        .follow(Follow::Auto, FollowJump::First)
        .write(50, "long.md", &changed)
        .keys(3000, "q")
        .kiri(&["long.md"])
        .quiet();
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    let texts = ran.texts();
    let last = texts.last().expect("a frame");
    assert!(last.contains("Line 9 changed"), "{texts:?}");
    assert!(!last.contains("Line 1 "), "{texts:?}");
    assert!(last.contains(" auto "), "{texts:?}");
}

#[test]
fn standard_input_and_several_files_have_nothing_to_follow() {
    let ran = Sim::new(40, 5)
        .stdin(&long())
        .follow(Follow::On, FollowJump::First)
        .settings(|settings| settings.paging = Paging::Always)
        .keys(10, "q")
        .kiri(&["-"])
        .quiet();
    ended_showing(&ran, "nothing to follow");

    let ran = Sim::new(40, 5)
        .file("long.md", &long())
        .file("document.md", &paragraphs(3))
        .follow(Follow::On, FollowJump::First)
        .keys(10, "q")
        .kiri(&["long.md", "document.md"])
        .quiet();
    ended_showing(&ran, "nothing to follow");

    let ran = Sim::new(40, 5)
        .stdin(&long())
        .follow(Follow::Auto, FollowJump::First)
        .settings(|settings| settings.paging = Paging::Always)
        .keys(10, "q")
        .kiri(&["-"])
        .quiet();
    ended_showing(&ran, "nothing to follow");
}

#[test]
fn following_from_the_configuration_file_is_quiet_where_there_is_nothing_to_follow() {
    let ran = Sim::new(40, 5)
        .stdin(&long())
        .settings(|settings| {
            settings.paging = Paging::Always;
            settings.follow = Follow::On;
        })
        .keys(10, "q")
        .kiri(&["-"])
        .quiet();
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    let texts = ran.texts();
    assert!(texts[0].contains("Line 1"), "{texts:?}");
    assert!(
        !texts.iter().any(|text| text.contains("nothing to follow")),
        "{texts:?}"
    );

    let ran = Sim::new(40, 5)
        .file("long.md", &long())
        .file("document.md", &paragraphs(3))
        .settings(|settings| settings.follow = Follow::On)
        .keys(10, "q")
        .kiri(&["long.md", "document.md"])
        .quiet();
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    let texts = ran.texts();
    assert!(texts[0].contains("long.md [1/2]"), "{texts:?}");
    assert!(
        !texts.iter().any(|text| text.contains("nothing to follow")),
        "{texts:?}"
    );
}

/// A comma-separated file whose header row has more cells than kiri shows.
fn too_wide() -> String {
    format!("{}\n1,2\n", ",".repeat(100_001))
}

#[test]
fn a_followed_file_that_cannot_be_read_is_told_once_and_not_read_again_until_it_changes() {
    let ran = Sim::new(60, 5)
        .file("table.csv", "a,b\n1,2\n")
        .follow(Follow::On, FollowJump::First)
        .write(50, "table.csv", &too_wide())
        .keys(500, "j")
        .keys(1500, "q")
        .kiri(&["table.csv"])
        .quiet();
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    let texts = ran.texts();
    let told = texts
        .iter()
        .position(|text| text.contains("too wide"))
        .unwrap_or_else(|| panic!("{texts:?}"));
    let key = texts
        .iter()
        .rposition(|text| !text.contains("too wide"))
        .filter(|&at| at > told)
        .unwrap_or_else(|| panic!("a key clears it: {texts:?}"));
    // Told once: the file looks as it did when it failed, so it is not read
    // again, and nothing says `reloaded` either.
    assert_eq!(
        texts
            .iter()
            .filter(|text| text.contains("too wide"))
            .count(),
        texts[told..key].len(),
        "{texts:?}"
    );
    assert!(
        texts[key..]
            .iter()
            .all(|text| !text.contains("too wide") && !text.contains("reloaded")),
        "{texts:?}"
    );
}

#[test]
fn a_followed_file_that_failed_is_read_when_it_is_written_again() {
    let ran = Sim::new(60, 5)
        .file("table.csv", "a,b\n1,2\n")
        .follow(Follow::On, FollowJump::First)
        .write(50, "table.csv", &too_wide())
        .keys(500, "j")
        .write(800, "table.csv", "kiwi,lime\n3,4\n")
        .keys(2000, "q")
        .kiri(&["table.csv"])
        .quiet();
    ended_showing(&ran, "too wide");
    let texts = ran.texts();
    let last = texts.last().expect("a frame");
    assert!(last.contains("reloaded"), "{texts:?}");
    // `kiwi` is nowhere else, and the old table is gone.
    assert!(last.contains("kiwi"), "{texts:?}");
    assert!(!last.contains("\u{2502} a \u{2502}"), "{texts:?}");
}

#[test]
fn a_followed_file_that_a_pipe_takes_the_place_of_is_not_read() {
    // To open a pipe that nobody writes to would wait for ever.
    let ran = Sim::new(60, 5)
        .file("a.md", "Alpha.\n")
        .device("pipe", "Piped.\n")
        .follow(Follow::On, FollowJump::First)
        .rename(50, "pipe", "a.md")
        .keys(1500, "q")
        .kiri(&["a.md"])
        .quiet();
    ended_showing(&ran, "not a regular file");
    let texts = ran.texts();
    assert!(
        texts.iter().all(|text| !text.contains("Piped.")),
        "{texts:?}"
    );
}

#[test]
fn a_link_to_a_pipe_is_not_opened() {
    let ran = Sim::new(60, 5)
        .caps(crate::typeset::caps::Capabilities {
            cell_pixels: Some((10, 20)),
            ..crate::typeset::caps::Capabilities::kitty(60)
        })
        .file("a.md", "[Alpha](pipe.md)\n")
        .device("pipe.md", "Piped.\n")
        .follow(Follow::On, FollowJump::First)
        .keys(50, "\t")
        .keys(100, "\r")
        .keys(1500, "q")
        .kiri(&["a.md"])
        .quiet();
    ended_showing(&ran, "not a regular file");
    let texts = ran.texts();
    assert!(
        texts.iter().all(|text| !text.contains("Piped.")),
        "{texts:?}"
    );
}

/// A CSV of fruit with `rows` rows below its header.
fn fruit(rows: usize) -> String {
    let mut table = String::from("fruit,count\n");
    for row in 1..=rows {
        table.push_str(&format!("kiwi {row},{row}\n"));
    }
    table
}

#[test]
fn a_search_in_a_followed_csv_keeps_its_match_and_counts_the_rows_that_arrive() {
    let ran = Sim::new(60, 12)
        .file("table.csv", &fruit(3))
        .follow(Follow::On, FollowJump::First)
        .keys(10, "/")
        .keys(20, "kiwi\r")
        .keys(30, "n")
        .write(500, "table.csv", &fruit(5))
        .keys(2500, "n")
        .keys(3000, "q")
        .kiri(&["table.csv"])
        .quiet();
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    let texts = ran.texts();
    let at = |count: &str| {
        (texts.iter())
            .position(|text| text.contains(count))
            .unwrap_or_else(|| panic!("{count}: {texts:?}"))
    };
    let (first, second) = (at("/kiwi 1/3"), at("/kiwi 2/3"));
    // The reload keeps the match the reader was at, so the next is the
    // third, and counts the new rows.
    let (reloaded, next) = (at("reloaded"), at("/kiwi 3/5"));
    assert!(
        first < second && second < reloaded && reloaded < next,
        "{texts:?}"
    );
    assert!(texts[reloaded].contains("kiwi 5"), "{texts:?}");
}

#[test]
fn a_reload_reads_the_html_at_the_level_of_the_settings() {
    // The reload reads the file as opening it does: at GitHub's level a
    // `<center>` shows as a dim tag, at "all" it centres and shows no tag.
    let last_frame = |all: bool| {
        let ran = Sim::new(40, 5)
            .file("doc.md", "First\n")
            .follow(Follow::On, FollowJump::First)
            .settings(move |settings| {
                if all {
                    settings.markdown_html = crate::typeset::parse::HtmlLevel::All;
                }
            })
            .write(50, "doc.md", "<center>Centred</center>\n")
            .keys(3000, "q")
            .kiri(&["doc.md"])
            .quiet();
        assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
        ran.texts().last().expect("a frame").clone()
    };
    let github = last_frame(false);
    assert!(github.contains("<center>"), "{github:?}");
    let all = last_frame(true);
    assert!(
        all.contains("Centred") && !all.contains("<center>"),
        "{all:?}"
    );
}

#[test]
fn a_followed_file_written_without_a_pause_is_read_again_while_it_is_written() {
    let mut sim = Sim::new(40, 24)
        .file("document.md", &paragraphs(3))
        .follow(Follow::On, FollowJump::First);
    // A line more every 80 ms for two and a half seconds, and the reader
    // quits before the writing stops.
    for at in 1..=30 {
        sim = sim.write(at * 80, "document.md", &paragraphs(3 + at as usize));
    }
    let ran = sim.keys(2300, "q").kiri(&["document.md"]).quiet();
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    let opened = ran.opened.iter();
    let reads = opened.filter(|(path, _)| path == "document.md").count();
    assert_eq!(reads, 3, "{:?}", ran.opened);
}
