//! Settings that change the route, as the simulated frontend gets them
//! resolved: paging from the flag, the variable or the file; diagrams off;
//! reading mode on a terminal that draws no images. Which flag or variable
//! sets which setting is `config`'s tests (`src/config/tests.rs`).

use std::time::Duration;

use super::pdf_late::{DIAGRAM, diagram, gone};
use super::{long, paragraphs};
use crate::config::{Environment, ImageMemory, Options, Origin, Setting};
use crate::frontend::Failure;
use crate::frontend::sim::{Ran, Sim, plain};
use crate::images::{ImageError, Source};
use crate::session::settings::{Follow, FollowJump, InitialLoad, Paging, Toc};
use crate::typeset::caps::Capabilities;

/// What kiri tells when reading mode is asked for on a terminal that does
/// not draw images.
const READING: &str =
    "kiri: reading mode needs pictures fine enough for text; showing the document as text\n";

#[test]
fn capital_p_prints_a_long_document() {
    let ran = Sim::new(40, 5)
        .file("long.md", &long())
        .settings(|settings| settings.paging = Paging::Never)
        .kiri(&["long.md"])
        .quiet();
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    assert!(ran.frames().is_empty(), "not paged: {:?}", ran.out);
    assert!(plain(&ran.out).contains("Line 10"), "{:?}", ran.out);
}

/// A diagram file of `pdf_late`, whose drawing fails as the sim script gives
/// it, with a draw command set for mermaid.
fn failing_diagram(sim: Sim) -> Sim {
    let sim = sim.caps(Capabilities::kitty(40));
    let sim = sim.file("a.mmd", DIAGRAM);
    let sim = sim.loads_key(diagram(), Duration::from_millis(100), Err(gone()));
    sim.settings(|settings| {
        let command = ["draw", "{input}", "{output}"].map(str::to_owned);
        (settings.diagram_commands).insert("mermaid".to_owned(), command.to_vec());
    })
}

#[test]
fn a_diagram_that_fails_to_draw_is_told_after_the_pager_leaves_and_after_its_file_when_printed() {
    // Paged, with the diagram loaded in the pager: the pager shows its
    // place, and what fails is told once the pager has left its screen.
    let paged = super::paged(failing_diagram(Sim::new(40, 12)), InitialLoad::Background);
    let paged = paged.stderr_terminal();
    let paged = paged.keys(500, "q").kiri(&["a.mmd"]);
    assert!(
        matches!(paged.result, Some(Err(Failure::Told))),
        "{:?}",
        paged.result
    );
    assert!(!paged.frames().is_empty(), "not paged: {:?}", paged.out);
    assert!(
        !paged.told_before_the_pager_left().contains("gone"),
        "{:?}",
        paged.err
    );
    let told = paged.told_after_the_pager_left();
    // The progress line is wiped by the message, which ends the told part.
    assert!(
        told.ends_with("kiri: a.mmd: gone: file not found\n"),
        "{told:?}"
    );
    assert_eq!(told.matches("gone").count(), 1, "{told:?}");

    // Printed: there is no terminal to read keys from, so the diagram is
    // told after its own file, where its place is in the output.
    let printed = failing_diagram(Sim::new(40, 12)).no_keys();
    let printed = printed.kiri(&["a.mmd"]);
    assert!(
        matches!(printed.result, Some(Err(Failure::Told))),
        "{:?}",
        printed.result
    );
    assert!(printed.frames().is_empty(), "paged: {:?}", printed.out);
    assert_eq!(printed.err.matches("gone").count(), 1, "{:?}", printed.err);
    // The message comes after the file's own output, not before it.
    let stream = printed.stream();
    assert!(
        stream.ends_with("kiri: a.mmd: gone: file not found\n"),
        "{stream:?}"
    );
}

#[test]
fn diagram_files_that_are_not_drawn_are_paged_when_they_are_long_alone_or_together() {
    let source: String = (1..=10).map(|n| format!("    A{n} --> B{n}\n")).collect();
    let source = format!("flowchart TD\n{source}");
    for files in [&["diagram.mmd"][..], &["diagram.mmd", "second.mmd"][..]] {
        let ran = Sim::new(40, 5)
            .file("diagram.mmd", &source)
            .file("second.mmd", &source)
            .settings(|settings| settings.diagrams = false)
            .keys(10, "q")
            .kiri(files)
            .quiet();
        assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
        assert!(!ran.frames().is_empty(), "{files:?} paged: {:?}", ran.out);
        // The first of several is under its header, which fills the window.
        assert!(ran.texts()[0].contains("diagram.mmd"), "{:?}", ran.texts());
    }

    // Short enough for the window, they are printed.
    let ran = Sim::new(40, 60)
        .file("diagram.mmd", &source)
        .file("second.mmd", &source)
        .settings(|settings| settings.diagrams = false)
        .kiri(&["diagram.mmd", "second.mmd"])
        .quiet();
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    assert!(ran.frames().is_empty(), "not paged: {:?}", ran.out);
    assert_eq!(
        plain(&ran.out).matches("A1 --> B1").count(),
        2,
        "{:?}",
        ran.out
    );
}

#[test]
fn the_pager_tells_that_reading_mode_is_not_shown_for_a_file_alone_and_for_several() {
    for files in [&["long.md"][..], &["long.md", "document.md"][..]] {
        let ran = Sim::new(40, 8)
            .file("long.md", &long())
            .file("document.md", &paragraphs(3))
            .asks_reading()
            .settings(|settings| settings.paging = Paging::Always)
            .keys(10, "q")
            .kiri(files);
        assert!(
            matches!(ran.result, Some(Ok(()))),
            "{files:?}: {:?}",
            ran.result
        );
        assert_eq!(ran.err, READING, "{files:?}");
        let first = &ran.texts()[0];
        assert!(
            first.contains("\u{26a0} reading mode"),
            "{files:?}: {first}"
        );
    }
}

#[test]
fn reading_mode_is_told_for_a_diagram_alone_paged_with_always() {
    let ran = Sim::new(40, 8)
        .file("flow.mmd", "flowchart TD\n")
        .asks_reading()
        .settings(|settings| settings.paging = Paging::Always)
        .keys(10, "q")
        .kiri(&["flow.mmd"]);
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    assert_eq!(ran.err, READING);
    assert!(
        ran.texts()[0].contains("\u{26a0} reading mode"),
        "{:?}",
        ran.texts()
    );
}

#[test]
fn reading_mode_is_not_told_for_a_diagram_alone_that_is_printed_in_a_terminal() {
    // With paging on `auto`, the diagram fits the window and is printed.
    let ran = Sim::new(40, 24)
        .file("flow.mmd", "flowchart TD\n")
        .asks_reading()
        .kiri(&["flow.mmd"]);
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    assert!(ran.frames().is_empty(), "{:?}", ran.out);
    assert_eq!(ran.err, "");
    assert!(plain(&ran.out).contains("flowchart TD"), "{:?}", ran.out);
}

#[test]
fn reading_mode_that_is_not_asked_for_is_not_told_when_it_is_not_shown() {
    // The setting is on, as it is by default, but nobody asked for it.
    for paging in [Paging::Always, Paging::Never] {
        let ran = Sim::new(40, 8)
            .file("long.md", &long())
            .settings(move |settings| {
                settings.reading = true;
                settings.paging = paging;
            })
            .keys(10, "q")
            .kiri(&["long.md"]);
        assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
        assert_eq!(ran.err, "", "{paging:?}");
        if paging == Paging::Always {
            let first = &ran.texts()[0];
            assert!(!first.contains("reading mode"), "{first}");
        }
    }
}

#[test]
fn reading_mode_that_is_asked_to_be_off_is_not_told_when_it_is_not_shown() {
    let ran = Sim::new(40, 8)
        .file("long.md", &long())
        .asks_no_reading()
        .settings(|settings| settings.paging = Paging::Always)
        .keys(10, "q")
        .kiri(&["long.md"]);
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    assert_eq!(ran.err, "");
}

/// Two headings, one with a heading under it, and a paragraph each.
const HEADED: &str = "# Alpha\n\n## Beta\n\ntext\n\n# Gamma\n\nmore\n";

#[test]
fn toc_off_hides_the_contents_bar_in_a_wide_window_until_t_shows_it() {
    let ran = Sim::new(120, 12)
        .file("a.md", HEADED)
        .settings(|settings| {
            settings.toc = Toc::Off;
            settings.paging = Paging::Always;
        })
        .keys(10, "T")
        .keys(20, "q")
        .kiri(&["a.md"])
        .quiet();
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    let screens = ran.shown();
    assert_eq!(screens.len(), 2, "{:?}", ran.out);
    assert!(!screens[0].text().contains('▾'), "{}", screens[0].text());
    assert!(screens[1].text().contains('▾'), "{}", screens[1].text());
}

#[test]
fn toc_on_shows_the_bar_where_the_document_keeps_40_columns() {
    // At 70 columns, auto leaves the document too narrow for the bar; on
    // shows it, since the document keeps 47 columns.
    for toc in [Toc::Auto, Toc::On] {
        let ran = Sim::new(70, 12)
            .file("a.md", HEADED)
            .settings(move |settings| {
                settings.toc = toc;
                settings.paging = Paging::Always;
            })
            .keys(10, "q")
            .kiri(&["a.md"])
            .quiet();
        assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
        let first = ran.shown()[0].text();
        assert_eq!(first.contains('▾'), toc == Toc::On, "{toc:?}: {first}");
    }
}

/// `count` sections, each of a heading and a line, the line of `changed`
/// being `edited`.
fn sections(count: usize, changed: usize, edited: &str) -> String {
    (0..count)
        .map(|n| {
            let line = if n == changed { edited } else { "line" };
            format!("# H{n:02}\n\n{line}\n\n")
        })
        .collect()
}

#[test]
fn a_reload_while_the_bar_previews_leaves_esc_putting_the_place_back() {
    use crate::session::settings::{Follow, FollowJump};
    let run = |keys: &[(u64, &str)]| {
        let mut sim = Sim::new(120, 12)
            .file("a.md", &sections(30, 99, ""))
            .follow(Follow::On, FollowJump::First)
            .settings(|settings| {
                settings.toc_preview = true;
                settings.paging = Paging::Always;
            })
            .write(500, "a.md", &sections(30, 20, "edited line"));
        for &(ms, keys) in keys {
            sim = sim.keys(ms, keys);
        }
        sim.kiri(&["a.md"]).quiet()
    };
    // The reload comes while the selection has moved the view to the end.
    let back = run(&[
        (10, "jjj"),
        (20, "t"),
        (30, "G"),
        (3000, "\x1b"),
        (4000, "q"),
    ]);
    let kept = run(&[(10, "jjj"), (4000, "q")]);
    assert!(matches!(back.result, Some(Ok(()))), "{:?}", back.result);
    // The document's rows above the status line, which says "reloaded" for
    // a while. The bar's list is not compared: the selection moved it, and
    // it stays where it is until the heading the reader is in needs it to
    // move.
    let rows = |ran: &crate::frontend::sim::Ran| {
        let text = ran.shown().last().unwrap().text();
        let lines: Vec<&str> = text.lines().collect();
        let page = lines[..lines.len() - 1].iter();
        let page = page.map(|line| line.split_once('▕').map_or(*line, |(_, page)| page));
        page.collect::<Vec<_>>().join("\n")
    };
    assert_eq!(rows(&back), rows(&kept));
}

/// A picture of one colour, 1000 × 1000 pixels, as a load brings it.
fn picture(pixel: [u8; 4]) -> Result<Source, ImageError> {
    let pixel = image::Rgba(pixel);
    Ok(Source::Raster(
        (image::RgbaImage::from_pixel(1000, 1000, pixel)).into(),
    ))
}

#[test]
fn the_image_memory_setting_is_the_budget_the_pager_keeps_images_within() {
    // A picture at the top and one far below, of two colours, so that they
    // are two images. Read down to the end, the first is far from the view
    // while the reader is still on the page. A budget of nothing lets it go
    // before the last frame; with the default, it is kept until then. Zero is
    // under the setting's least of 16 MB, which these pictures, sent at about
    // 400 kB each, do not reach.
    let document = format!("![a](a.png)\n\n{}![b](b.png)\n\nBelow\n", paragraphs(40));
    let run = |memory: Option<u64>| {
        let mut sim = Sim::new(40, 12)
            .caps(Capabilities::kitty(40))
            .file("doc.md", &document)
            .settings(move |settings| {
                settings.paging = Paging::Always;
                settings.initial_load = InitialLoad::Background;
                if let Some(megabytes) = memory {
                    settings.image_memory = ImageMemory(megabytes);
                }
            })
            .loads("a.png", Duration::ZERO, picture([0, 128, 255, 255]))
            .loads("b.png", Duration::ZERO, picture([255, 128, 0, 255]));
        for n in 0..40 {
            sim = sim.keys(100 + 10 * n, " ");
        }
        sim.keys(1000, "q").kiri(&["doc.md"]).quiet()
    };
    // Whether the picture sent first is deleted in a frame before the last.
    let let_go_while_reading = |ran: &Ran| {
        let command = ran
            .out
            .split("\x1b_Ga=T,")
            .nth(1)
            .expect("a picture is sent");
        let id = command
            .split("i=")
            .nth(1)
            .and_then(|rest| rest.split(',').next());
        let delete = format!("a=d,d=I,i={},", id.expect("the picture's id"));
        let frames = ran.frames();
        frames[..frames.len() - 1]
            .iter()
            .any(|frame| frame.contains(&delete))
    };
    let small = run(Some(0));
    assert!(matches!(small.result, Some(Ok(()))), "{:?}", small.result);
    assert!(let_go_while_reading(&small), "not let go while reading");
    let default = run(None);
    assert!(
        matches!(default.result, Some(Ok(()))),
        "{:?}",
        default.result
    );
    assert!(
        !let_go_while_reading(&default),
        "let go while reading, with the default"
    );
}

/// The environment of a user whose configuration file is `/c.toml` and whose
/// configuration directory, with its themes, is `/h/.config/kiri`.
fn user() -> Environment {
    Environment {
        home: Some("/h".into()),
        kiri_config: Some("/c.toml".into()),
        ..Environment::default()
    }
}

#[test]
fn the_configuration_file_is_read_through_the_platform_before_the_files() {
    let ran = Sim::new(40, 5)
        .file("/c.toml", "paging = \"never\"\n")
        .file("long.md", &long())
        .resolves(Options::default(), user())
        .kiri(&["long.md"])
        .quiet();
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    // The file says never: printed, not paged.
    assert!(ran.frames().is_empty(), "not paged: {:?}", ran.out);
    assert!(plain(&ran.out).contains("Line 10"), "{:?}", ran.out);
    let opened: Vec<&str> = ran.opened.iter().map(|(path, _)| path.as_str()).collect();
    assert_eq!(opened.first(), Some(&"/c.toml"), "{opened:?}");
    assert!(opened.contains(&"long.md"), "{opened:?}");
}

#[test]
fn the_options_win_over_the_configuration_file() {
    let options = Options {
        paging: Some(Setting::new(Paging::Always, Origin::Flag("--paging"))),
        ..Options::default()
    };
    let ran = Sim::new(40, 5)
        .file("/c.toml", "paging = \"never\"\n")
        .file("long.md", &long())
        .resolves(options, user())
        .keys(10, "q")
        .kiri(&["long.md"])
        .quiet();
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    assert!(!ran.frames().is_empty(), "paged: {:?}", ran.out);
}

#[test]
fn a_theme_the_file_names_that_is_not_there_lists_the_themes_on_the_disk() {
    let ran = Sim::new(40, 5)
        .file("/c.toml", "theme = \"minee\"\n")
        .file("/h/.config/kiri/themes/mine.toml", "")
        .file("long.md", &long())
        .resolves(Options::default(), user())
        .kiri(&["long.md"]);
    assert!(matches!(ran.result, Some(Err(_))), "{:?}", ran.result);
    assert!(
        ran.err
            .contains("theme `minee` is not one of the themes: dark, light, mine"),
        "{:?}",
        ran.err
    );
    assert!(ran.out.is_empty(), "no document shown: {:?}", ran.out);
}

#[test]
fn a_configuration_file_that_is_named_and_not_there_is_told() {
    let ran = Sim::new(40, 5)
        .file("long.md", &long())
        .resolves(Options::default(), user())
        .kiri(&["long.md"]);
    assert!(matches!(ran.result, Some(Err(_))), "{:?}", ran.result);
    assert!(
        ran.err.contains("/c.toml: No such file or directory"),
        "{:?}",
        ran.err
    );
}

#[test]
fn settings_that_the_script_makes_read_no_file() {
    let ran = Sim::new(40, 5)
        .file("long.md", &long())
        .settings(|settings| settings.paging = Paging::Never)
        .kiri(&["long.md"])
        .quiet();
    // The change took effect: printed, not paged.
    assert!(ran.frames().is_empty(), "not paged: {:?}", ran.out);
    let opened: Vec<&str> = ran.opened.iter().map(|(path, _)| path.as_str()).collect();
    assert_eq!(opened, ["long.md"], "{opened:?}");
}

#[test]
#[should_panic(expected = ".resolves and .follow")]
fn resolves_and_follow_are_two_ways_to_the_follow_setting() {
    let _ = Sim::new(40, 5)
        .file("long.md", &long())
        .resolves(Options::default(), user())
        .follow(Follow::On, FollowJump::First)
        .kiri(&["long.md"]);
}

#[test]
#[should_panic(expected = ".resolves and .reading_by_default")]
fn resolves_and_reading_by_default_are_two_ways_to_the_reading_setting() {
    let _ = Sim::new(40, 5)
        .file("long.md", &long())
        .resolves(Options::default(), user())
        .reading_by_default()
        .kiri(&["long.md"]);
}
