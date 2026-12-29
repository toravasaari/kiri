//! The tests of the simulated frontend itself, for its parts that test code relies on.

use super::*;
use crate::images::{ImageError, Source};
use crate::typeset::caps::Capabilities;
use std::time::Duration;

#[test]
fn a_link_is_its_text_and_not_its_target() {
    let text = plain("\x1b]8;;https://example.com\x1b\\link\x1b]8;;\x1b\\");
    assert_eq!(text, "link");
}

#[test]
fn a_graphics_sequence_and_a_bell_ended_string_leave_no_text() {
    assert_eq!(plain("a\x1b_Gi=31;OK\x1b\\b"), "ab");
    assert_eq!(plain("a\x1b]0;title\x07b"), "ab");
    assert_eq!(plain("a\x1bP>|kitty(0.47.1)\x1b\\b"), "ab");
}

#[test]
fn a_csi_sequence_ends_at_its_final_byte() {
    assert_eq!(plain("a\x1b[0;1mb\x1b[5;1Hc\x1b[?2026hd"), "abcd");
}

/// A window of 40 × 12 on kitty, with `doc.md` holding `Above`, the
/// image `a.png` and `Below`, paged, with its image loading in the
/// background.
fn pictured() -> Sim {
    Sim::new(40, 12)
        .caps(Capabilities::kitty(40))
        .file("doc.md", "Above\n\n![a](a.png)\n\nBelow\n")
        .settings(|settings| {
            settings.paging = crate::session::settings::Paging::Always;
            settings.initial_load = crate::session::settings::InitialLoad::Background;
        })
}

fn red() -> Result<Source, ImageError> {
    let pixel = image::Rgba([255, 0, 0, 255]);
    Ok(Source::Raster(
        (image::RgbaImage::from_pixel(20, 20, pixel)).into(),
    ))
}

#[test]
fn a_load_the_script_brings_to_the_route_comes_on_the_virtual_clock() {
    let ran = pictured()
        .loads("a.png", Duration::from_millis(300), red())
        .keys(2000, "q")
        .kiri(&["doc.md"]);
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    // The band that stands for the picture, and then the picture, sent
    // once it has come.
    let (before, after) = ran.out.split_at(ran.out.find("\x1b_Ga=T").expect("sent"));
    assert!(before.contains("\x1b_Ga=t"), "{before:?}");
    assert_eq!(after.matches("\x1b_Ga=T").count(), 1, "{after:?}");
    assert!(
        ran.elapsed >= Duration::from_millis(300),
        "{:?}",
        ran.elapsed
    );
    assert_eq!(ran.err, "");
}

#[test]
fn what_is_told_is_split_at_the_time_the_pager_left_its_screen() {
    let missing = Err(ImageError::Missing("a.png".into()));
    let ran = pictured()
        .loads("a.png", Duration::from_millis(300), missing)
        .keys(2000, "q")
        .kiri(&["doc.md"]);
    assert_eq!(ran.told_before_the_pager_left(), "");
    assert_eq!(
        ran.told_after_the_pager_left(),
        "kiri: a.png: file not found\n"
    );
    // Printed, it is all told, and nothing after.
    let ran = Sim::new(40, 12).file("doc.md", "A\n").kiri(&["doc.md"]);
    assert_eq!(ran.told_after_the_pager_left(), "");
}

#[test]
#[should_panic(expected = "would never end")]
fn a_wait_for_a_load_the_script_says_nothing_of_ends_the_test() {
    let _ = pictured()
        .settings(|settings| {
            settings.initial_load = crate::session::settings::InitialLoad::Wait;
        })
        .stderr_terminal()
        .kiri(&["doc.md"]);
}

#[test]
fn the_progress_line_shows_on_a_standard_error_that_is_a_terminal() {
    let ran = pictured()
        .settings(|settings| {
            settings.initial_load = crate::session::settings::InitialLoad::Wait;
        })
        .loads("a.png", Duration::from_millis(300), red())
        .stderr_terminal()
        .keys(2000, "q")
        .kiri(&["doc.md"]);
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    let line = crate::term::progress::line(0, 1);
    let hint = crate::term::progress::HINT;
    assert_eq!(
        ran.err,
        format!("\r\x1b[2K{line}{hint}\r\x1b[2K"),
        "shown, and wiped"
    );
}

#[test]
#[should_panic(expected = ".stdin, .piped, .no_keys and .settings are for Sim::kiri")]
fn run_refuses_stdin() {
    Sim::new(40, 5).stdin("x").keys(10, "q").run();
}

#[test]
#[should_panic(expected = ".stdin, .piped, .no_keys and .settings are for Sim::kiri")]
fn run_refuses_piped() {
    Sim::new(40, 5).piped().run();
}

#[test]
#[should_panic(expected = ".stdin, .piped, .no_keys and .settings are for Sim::kiri")]
fn run_refuses_no_keys() {
    Sim::new(40, 5).no_keys().run();
}

#[test]
#[should_panic(expected = ".stdin, .piped, .no_keys and .settings are for Sim::kiri")]
fn run_refuses_settings() {
    Sim::new(40, 5).settings(|_| {}).run();
}

#[test]
#[should_panic(expected = ".stdin, .piped, .no_keys and .settings are for Sim::kiri")]
fn run_refuses_settings_fail() {
    Sim::new(40, 5).settings_fail("x").run();
}

#[test]
#[should_panic(expected = "as are .loads and .stderr_terminal")]
fn run_refuses_loads() {
    let image = Err(ImageError::Remote);
    Sim::new(40, 5).loads("a.png", Duration::ZERO, image).run();
}

#[test]
#[should_panic(expected = "as are .loads and .stderr_terminal")]
fn run_refuses_stderr_terminal() {
    Sim::new(40, 5).stderr_terminal().run();
}

/// `doc.md` with a heading and the picture `a.png`, shown on `recorded`: the
/// probe's recorded answers go through `detect` to the capabilities, and the
/// pager draws with them. The picture comes at once.
fn on(recorded: crate::term::testing::Recorded) -> Ran {
    Sim::new(40, 12)
        .terminal(recorded)
        .file("doc.md", "# Title\n\n![a](a.png)\n")
        .settings(|settings| {
            settings.paging = crate::session::settings::Paging::Always;
            settings.initial_load = crate::session::settings::InitialLoad::Background;
        })
        .loads("a.png", Duration::from_millis(100), red())
        .keys(1000, "q")
        .kiri(&["doc.md"])
}

#[test]
fn recorded_answers_become_the_capabilities_the_pager_draws_with() {
    use crate::term::testing::Recorded;
    // kitty: the heading in text sizing, the picture in kitty's protocol.
    let kitty = on(Recorded::Kitty).out;
    assert!(kitty.contains("\x1b]66;"), "kitty, text sizing: {kitty:?}");
    assert!(kitty.contains("\x1b_Ga=T"), "kitty, picture: {kitty:?}");
    // Ghostty: the same pictures, a heading that is not sized.
    let ghostty = on(Recorded::Ghostty).out;
    assert!(!ghostty.contains("\x1b]66;"), "ghostty: {ghostty:?}");
    assert!(
        ghostty.contains("\x1b_Ga=T"),
        "ghostty, picture: {ghostty:?}"
    );
    // xterm: the picture in sixel, none in kitty's protocol.
    let xterm = on(Recorded::Xterm).out;
    assert!(xterm.contains("\x1bP0;1;0q"), "xterm, sixel: {xterm:?}");
    assert!(!xterm.contains("\x1b_G"), "xterm: {xterm:?}");
    // kitty behind tmux: the picture as unicode placeholders under an
    // image id of the run's own, and no text sizing. The wrapping in
    // passthrough is done on the real output, where the sim has none.
    let tmux = on(Recorded::TmuxKitty).out;
    assert!(tmux.contains("\x1b_Ga=T,U=1"), "tmux, picture: {tmux:?}");
    assert!(tmux.contains('\u{10eeee}'), "tmux, placeholders: {tmux:?}");
    assert!(!tmux.contains("\x1b]66;"), "tmux, text sizing: {tmux:?}");
    // foot behind tmux: named sixel, but this fixture has no pane place, so
    // no picture.
    let foot = on(Recorded::TmuxFootSixel).out;
    assert!(
        foot.contains("[image: a]"),
        "foot behind tmux, text: {foot:?}"
    );
    assert!(!foot.contains("\x1bP"), "foot behind tmux: {foot:?}");
}

/// A sixel terminal behind tmux 3.8, in a pane at the top left of the
/// client's screen, with cells of 10 × 20 pixels.
fn sixel_behind_tmux(columns: u16) -> Capabilities {
    use crate::typeset::caps::Carrier;
    Capabilities {
        carrier: Carrier {
            name: Some("tmux 3.8".into()),
            ..Carrier::tmux_at(1, 1)
        },
        ..Capabilities::sixel(columns)
    }
}

/// A document with text and a picture, in reading mode as kiri has it by
/// default, behind tmux with sixel, paged as `paging` says.
fn behind_tmux(paging: crate::session::settings::Paging) -> Ran {
    Sim::new(40, 12)
        .caps(sixel_behind_tmux(40))
        .file("doc.md", "# Title\n\nSome text.\n\n![a](a.png)\n")
        .reading_by_default()
        .settings(move |settings| {
            settings.paging = paging;
            settings.initial_load = crate::session::settings::InitialLoad::Background;
        })
        .loads("a.png", Duration::from_millis(100), red())
        .keys(1000, "q")
        .kiri(&["doc.md"])
}

#[test]
fn behind_tmux_the_pager_places_sixel_through_the_passthrough() {
    let paged = behind_tmux(crate::session::settings::Paging::Always).out;
    // Reading mode draws the text as pictures too, and each tile goes in a
    // passthrough with the move to its cell.
    assert!(paged.contains("\x1bPtmux;\x1b\x1b["), "{paged:?}");
    assert!(paged.contains("\x1b\x1bP0;1;0q"), "{paged:?}");
    assert!(!paged.contains("Some text"), "{paged:?}");
    assert!(!paged.contains("[image: a]"), "{paged:?}");
}

#[test]
fn printed_behind_tmux_sixel_is_blocks_and_reading_mode_is_off() {
    // `-P`: no frame to place the tiles in, so the text layout with the
    // picture in block characters (a red cell, as the picture is red), and
    // no sixel at all.
    let printed = behind_tmux(crate::session::settings::Paging::Never).out;
    assert!(printed.contains("Some text"), "{printed:?}");
    assert!(
        printed.contains("\x1b[48;2;255;0;0m  \x1b[39;49m"),
        "{printed:?}"
    );
    assert!(!printed.contains("[image: a]"), "{printed:?}");
    assert!(!printed.contains("\x1bP"), "{printed:?}");
}

#[test]
fn auto_pages_a_short_document_behind_tmux_with_sixel() {
    use crate::session::settings::Paging;
    let ran = behind_tmux(Paging::Auto);
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    assert!(!ran.frames().is_empty(), "paged: {:?}", ran.out);
    assert!(ran.out.contains("\x1b\x1bP0;1;0q"), "{:?}", ran.out);
    // The same run, as `auto` prints it where the pager is not wanted,
    // `-P`, has alt text; the two agree on what is drawn.
    let printed = behind_tmux(Paging::Never);
    assert!(printed.frames().is_empty(), "{:?}", printed.out);
}

#[test]
fn auto_pages_files_behind_tmux_with_sixel_several_and_an_image_alone() {
    use crate::session::settings::Paging;
    let paged = |files: &[&str]| {
        let ran = Sim::new(40, 12)
            .caps(sixel_behind_tmux(40))
            .file("a.md", "# A\n\nText.\n")
            .file("b.md", "# B\n\nText.\n")
            .file(
                "a.svg",
                "<svg xmlns='http://www.w3.org/2000/svg' width='20' height='20'/>",
            )
            .reading_by_default()
            .settings(|settings| {
                settings.paging = Paging::Auto;
                settings.initial_load = crate::session::settings::InitialLoad::Background;
            })
            .keys(1000, "q")
            .kiri(files)
            .quiet();
        !ran.frames().is_empty()
    };
    assert!(paged(&["a.md", "b.md"]));
    assert!(paged(&["a.svg"]));
}

#[test]
fn auto_prints_a_short_document_behind_tmux_with_kitty_and_outside_tmux() {
    use crate::session::settings::Paging;
    let behind_tmux = Capabilities {
        carrier: crate::typeset::caps::Carrier::tmux_at(1, 1),
        ..Capabilities::kitty(40)
    };
    for caps in [behind_tmux, Capabilities::sixel(40)] {
        let ran = Sim::new(40, 12)
            .caps(caps)
            .file("doc.md", "Some text.\n")
            .settings(|settings| {
                settings.paging = Paging::Auto;
                settings.reading = false;
            })
            .kiri(&["doc.md"])
            .quiet();
        assert!(ran.frames().is_empty(), "{:?}", ran.out);
    }
}

#[test]
fn a_recorded_terminal_on_a_pipe_gets_plain_text() {
    use crate::term::testing::Recorded;
    let ran = Sim::new(40, 12)
        .terminal(Recorded::Kitty)
        .piped()
        .file("doc.md", "# Title\n\n[link](https://example.com)\n")
        .kiri(&["doc.md"]);
    assert!(!ran.out.contains('\x1b'), "{:?}", ran.out);
    assert!(ran.out.contains("Title"), "{:?}", ran.out);
}

#[test]
#[should_panic(expected = ".terminal and .caps both name the terminal")]
fn a_recorded_terminal_and_caps_together_are_refused() {
    let _ = Sim::new(40, 12)
        .caps(Capabilities::kitty(40))
        .terminal(crate::term::testing::Recorded::Kitty)
        .file("doc.md", "A\n")
        .kiri(&["doc.md"]);
}

#[test]
fn the_pager_of_run_has_its_animations_played_as_its_caps_say() {
    use crate::typeset::images::animation::{Animation, Frame, Plays};
    let frames = [[255, 0, 0, 255], [0, 255, 0, 255], [0, 0, 255, 255]]
        .into_iter()
        .map(|rgba| Frame {
            image: image::RgbaImage::from_pixel(20, 20, image::Rgba(rgba)),
            gap: Duration::from_secs(1),
        })
        .collect();
    let clip = Source::Animated(std::sync::Arc::new(Animation {
        frames,
        plays: Plays::Forever,
        over_budget: false,
    }));
    let text = "Above\n\n![a clip](clip.gif)\n\nBelow\n";
    // The clip comes with the reload at 10 ms; a click on it at 1 s starts
    // it. Kitty plays the frames itself: the second and the third are
    // sent once, and the pager does not draw them again and again.
    let click = "\x1b[<0;3;3M\x1b[<0;3;3m";
    let ran = Sim::new(40, 12)
        .caps(Capabilities::kitty(40))
        .file("doc.md", text)
        .show("doc.md")
        .reload_brings("clip.gif", Duration::from_millis(100), Ok(clip))
        .keys(10, "r")
        .keys(1000, click)
        .keys(4000, "q")
        .run();
    assert_eq!(ran.out.matches("\x1b_Ga=f,").count(), 2, "{:?}", ran.out);
}

/// A terminal of the script `keys` that answers as `answers` says.
fn answering(
    answers: Option<Duration>,
    keys: Vec<(Duration, world::Act)>,
) -> terminal::SimTerminal {
    let world = std::rc::Rc::new(world::World::new(world::Disk::default(), 40, 12));
    world.answering.set(answers);
    terminal::SimTerminal::new(world, keys)
}

#[test]
fn the_terminal_answers_a_query_for_the_cursor_after_its_delay_on_the_clock() {
    use crate::pager::Terminal as _;
    use std::io::Write as _;
    let typed = vec![(Duration::from_secs(5), world::Act::Keys(b"q".to_vec()))];
    let mut terminal = answering(Some(Duration::from_millis(30)), typed);
    terminal.write_all(b"frame\x1b[6nframe\x1b[6n").unwrap();
    assert_eq!(terminal.world.answers_owed(), 2);
    // Not yet: nothing comes in 20 ms.
    assert_eq!(terminal.read(Duration::from_millis(20)).unwrap(), b"");
    // Both come at 30 ms, as one read, before the key.
    assert_eq!(
        terminal.read(Duration::from_secs(1)).unwrap(),
        b"\x1b[1;1R\x1b[1;1R"
    );
    assert_eq!(terminal.world.elapsed.get(), Duration::from_millis(30));
    assert_eq!(terminal.world.answers_owed(), 0);
    assert_eq!(terminal.read(Duration::from_secs(10)).unwrap(), b"q");
}

#[test]
fn a_terminal_that_never_answers_lets_the_clock_run_once_the_script_is_over() {
    use crate::pager::Terminal as _;
    use std::io::Write as _;
    let mut terminal = answering(None, Vec::new());
    terminal.write_all(b"\x1b[6n").unwrap();
    // Out of script the reader quits, and a wait for the answer that never
    // comes takes its time.
    assert_eq!(terminal.read(Duration::from_millis(400)).unwrap(), b"\x03");
    assert_eq!(terminal.world.elapsed.get(), Duration::from_millis(400));
    assert_eq!(terminal.world.answers_owed(), 0);
}

#[test]
fn an_answer_still_on_its_way_when_the_screen_is_left_is_counted() {
    let world = std::rc::Rc::new(world::World::new(world::Disk::default(), 40, 12));
    world.answering.set(Some(Duration::from_millis(50)));
    let mut terminal = Box::new(terminal::SimTerminal::new(
        std::rc::Rc::clone(&world),
        Vec::new(),
    ));
    std::io::Write::write_all(&mut terminal, b"\x1b[6n").unwrap();
    crate::frontend::Screen::close_then(terminal, Box::new(|| {}));
    assert_eq!(world.ran(0, None).answers_left, 1);
}

#[test]
fn the_terminal_loses_the_answer_the_script_says_and_cuts_the_one_it_says() {
    use crate::pager::Terminal as _;
    use std::io::Write as _;
    let typed = || vec![(Duration::from_secs(5), world::Act::Keys(b"q".to_vec()))];
    // The second answer is lost, the others come.
    let mut terminal = answering(Some(Duration::from_millis(10)), typed());
    terminal.world.mangled.set(Some((1, world::Mangle::Lost)));
    terminal.write_all(b"\x1b[6n\x1b[6n\x1b[6n").unwrap();
    assert_eq!(terminal.world.answers_owed(), 2);
    assert_eq!(
        terminal.read(Duration::from_secs(1)).unwrap(),
        b"\x1b[1;1R\x1b[1;1R"
    );
    // The first answer comes cut: its last byte 300 ms after the rest.
    let mut terminal = answering(Some(Duration::from_millis(10)), typed());
    terminal
        .world
        .mangled
        .set(Some((0, world::Mangle::Cut(Duration::from_millis(300)))));
    terminal.write_all(b"\x1b[6n").unwrap();
    assert_eq!(terminal.world.answers_owed(), 1);
    assert_eq!(terminal.read(Duration::from_secs(1)).unwrap(), b"\x1b[1;1");
    assert_eq!(terminal.read(Duration::from_millis(100)).unwrap(), b"");
    assert_eq!(terminal.read(Duration::from_secs(1)).unwrap(), b"R");
    assert_eq!(terminal.world.elapsed.get(), Duration::from_millis(310));
    assert_eq!(terminal.world.answers_owed(), 0);
}

#[test]
fn an_update_opened_through_tmux_too_is_one_frame() {
    let wrapped = "\x1bPtmux;\x1b\x1b[?2026h\x1b\\";
    let out = format!("x\x1b[?2026h{wrapped}a\x1b[?2026l\x1b[?2026hb\x1b[?2026l");
    assert_eq!(
        frames_in(&out),
        [format!("{wrapped}a\x1b[?2026l"), "b\x1b[?2026l".to_owned()]
    );
}

#[test]
fn the_size_of_a_page_down_of_reading_mode_behind_tmux() {
    // S09 in reading mode, where nearly every row is a picture, a page down
    // in a window of 80 × 24 behind tmux: every row is written, and so the
    // tiles of every row go again after the update. A change of what is
    // sent again, or of how, shows here.
    let document = include_str!("../../../examples/S09-reading-mode.md");
    let ran = Sim::new(80, 24)
        .caps(sixel_behind_tmux(80))
        .file("S09.md", document)
        .reading_by_default()
        .settings(|settings| {
            settings.paging = crate::session::settings::Paging::Always;
            settings.initial_load = crate::session::settings::InitialLoad::Background;
        })
        .keys(1000, " ")
        .keys(2000, "q")
        .kiri(&["S09.md"]);
    let frames = ran.frames();
    assert_eq!(frames.len(), 2, "the first page and the next");
    let down = frames[1];
    let end = down.find("\x1b[?2026l").expect("the update's end");
    let summary = format!(
        "frame: {} bytes\nupdate: {} bytes\nafter it: {} bytes in {} tiles",
        down.len(),
        end,
        down.len() - end,
        down.matches("\x1bPtmux;").count(),
    );
    insta::assert_snapshot!(summary);
}

/// A document with a picture behind tmux with sixel, with no terminal to read
/// keys from, `images` as given.
fn keyless_behind_tmux(images: crate::session::settings::ImageMode) -> Ran {
    keyless_paged_behind_tmux(images, crate::session::settings::Paging::Auto)
}

/// As [`keyless_behind_tmux`], with `paging` as given.
fn keyless_paged_behind_tmux(
    images: crate::session::settings::ImageMode,
    paging: crate::session::settings::Paging,
) -> Ran {
    Sim::new(40, 12)
        .caps(sixel_behind_tmux(40))
        .file("doc.md", "# Title\n\nSome text.\n\n![a](a.png)\n")
        .no_keys()
        .settings(move |settings| {
            settings.images = images;
            settings.paging = paging;
            settings.reading = false;
            settings.headings = crate::typeset::inputs::Headings::Plain;
            settings.initial_load = crate::session::settings::InitialLoad::Background;
        })
        .loads("a.png", Duration::from_millis(100), red())
        .kiri(&["doc.md"])
}

#[test]
fn with_no_keys_images_auto_prints_blocks_behind_tmux_with_sixel() {
    use crate::session::settings::ImageMode;
    let ran = keyless_behind_tmux(ImageMode::Auto);
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    assert!(ran.out.contains("Some text"), "{:?}", ran.out);
    assert!(
        ran.out.contains("\x1b[48;2;255;0;0m  \x1b[39;49m"),
        "{:?}",
        ran.out
    );
    assert!(!ran.out.contains("[image: a]"), "{:?}", ran.out);
    assert!(!ran.out.contains("\x1bP"), "{:?}", ran.out);
    assert_eq!(ran.err, "");
}

#[test]
fn with_no_keys_images_on_keeps_the_pager_path_and_its_line() {
    use crate::session::settings::ImageMode;
    let ran = keyless_behind_tmux(ImageMode::On);
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    assert!(!ran.out.contains("[image: a]"), "{:?}", ran.out);
    assert_eq!(
        ran.err,
        "kiri: no terminal to read keys from, so the document is printed\n"
    );
}

#[test]
fn with_no_keys_p_and_images_auto_prints_blocks_and_tells_why() {
    use crate::session::settings::{ImageMode, Paging};
    let ran = keyless_paged_behind_tmux(ImageMode::Auto, Paging::Always);
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    assert!(
        ran.out.contains("\x1b[48;2;255;0;0m  \x1b[39;49m"),
        "{:?}",
        ran.out
    );
    assert!(!ran.out.contains("[image: a]"), "{:?}", ran.out);
    assert!(!ran.out.contains("\x1bP"), "{:?}", ran.out);
    assert_eq!(
        ran.err,
        "kiri: no terminal to read keys from, so the document is printed\n"
    );
}

#[test]
fn with_no_keys_p_and_images_on_still_forces_the_pictures() {
    use crate::session::settings::{ImageMode, Paging};
    let ran = keyless_paged_behind_tmux(ImageMode::On, Paging::Always);
    assert!(!ran.out.contains("[image: a]"), "{:?}", ran.out);
}

#[test]
fn with_no_images_the_pager_draws_no_blocks_either() {
    use crate::session::settings::{ImageMode, Paging};
    let run = |images| {
        Sim::new(40, 12)
            .caps(Capabilities::blocks(40))
            .file("doc.md", "# Title\n\nSome text.\n\n![a](a.png)\n")
            .keys(600, "q")
            .settings(move |settings| {
                settings.images = images;
                settings.paging = Paging::Always;
                settings.reading = false;
                settings.headings = crate::typeset::inputs::Headings::Plain;
                settings.initial_load = crate::session::settings::InitialLoad::Background;
            })
            .loads("a.png", Duration::from_millis(100), red())
            .kiri(&["doc.md"])
    };
    let off = run(ImageMode::Off);
    assert!(!off.out.contains("\x1b[48;2"), "{:?}", off.out);
    assert!(plain(&off.out).contains("[image: a]"), "{:?}", off.out);
    let auto = run(ImageMode::Auto);
    assert!(auto.out.contains("\x1b[48;2"), "{:?}", auto.out);
}

#[test]
fn with_no_images_nothing_is_drawn_in_blocks_either() {
    use crate::session::settings::ImageMode;
    // `--no-images` and `images: off` leave the picture's alt text, where
    // blocks would otherwise stand in for the sixel that is not placed.
    let ran = keyless_behind_tmux(ImageMode::Off);
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    assert!(ran.out.contains("[image: a]"), "{:?}", ran.out);
    assert!(!ran.out.contains("\x1b[48;2"), "{:?}", ran.out);
    assert!(!ran.out.contains("\x1bP"), "{:?}", ran.out);
}

/// What kiri writes in `mode` behind tmux when Tab and Enter copy a code
/// block, and then a link's address.
fn copied_behind_tmux(mode: crate::term::Mode) -> String {
    Sim::new(40, 12)
        .terminal(crate::term::testing::Recorded::TmuxKitty)
        .file("doc.md", "```\nhi\n```\n\n[a](https://a.example/)\n")
        .settings(move |settings| {
            settings.mode = mode;
            settings.paging = crate::session::settings::Paging::Always;
        })
        .keys(1000, "\t")
        .keys(1500, "\r")
        .keys(2000, "\t")
        .keys(2500, "\r")
        .keys(3000, "q")
        .kiri(&["doc.md"])
        .out
}

#[test]
fn a_copy_behind_tmux_goes_through_its_passthrough_in_ansi_mode_too() {
    // `hi`, wrapped.
    let code = "\x1bPtmux;\x1b\x1b]52;c;aGk=\x1b\x1b\\\x1b\\";
    for mode in [crate::term::Mode::Auto, crate::term::Mode::Ansi] {
        let out = copied_behind_tmux(mode);
        assert!(out.contains(code), "{mode:?}: {out:?}");
        assert_eq!(out.matches("\x1bPtmux;\x1b\x1b]52;").count(), 2, "{mode:?}");
    }
}
