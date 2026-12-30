//! Reading mode as the default: shown wherever the terminal draws images,
//! in the pager and when printing, and the text layout, without a word,
//! where it does not. The warning for a terminal that cannot show reading
//! mode when it was named is in `settings.rs`.

use super::{long, on_kitty, paragraphs};
use crate::config::Zoom;
use crate::frontend::sim::{Ran, Sim, plain};
use crate::images::Source;
use crate::session::settings::Paging;
use crate::typeset::caps::Capabilities;
use crate::typeset::input::Input;
use crate::typeset::reading::page::Wide;
use std::time::Duration;

/// The start of kitty's graphics sequences. The text layout draws none for
/// a document without pictures, and reading mode draws its text as images.
const GRAPHICS: &str = "\u{1b}_G";

fn ok(ran: &Ran) {
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
}

#[test]
fn the_pager_shows_reading_mode_by_default_on_a_terminal_that_draws_images() {
    let ran = (on_kitty(8).reading_by_default())
        .file("long.md", &long())
        .settings(|settings| settings.paging = Paging::Always)
        .keys(10, "q")
        .kiri(&["long.md"]);
    ok(&ran);
    assert!(ran.out.contains(GRAPHICS), "no image in {:?}", ran.out);
    assert_eq!(ran.err, "");
}

#[test]
fn printing_shows_reading_mode_by_default_on_a_terminal_that_draws_images() {
    let ran = (on_kitty(8).reading_by_default())
        .file("long.md", &long())
        .settings(|settings| settings.paging = Paging::Never)
        .kiri(&["long.md"]);
    ok(&ran);
    assert!(ran.frames().is_empty(), "paged: {:?}", ran.out);
    assert!(ran.out.contains(GRAPHICS), "no image in {:?}", ran.out);
    assert_eq!(ran.err, "");
}

#[test]
fn a_short_document_that_auto_paging_prints_is_shown_in_reading_mode_by_default() {
    let ran = (on_kitty(24).reading_by_default())
        .file("short.md", &paragraphs(2))
        .kiri(&["short.md"]);
    ok(&ran);
    assert!(ran.frames().is_empty(), "paged: {:?}", ran.out);
    assert!(ran.out.contains(GRAPHICS), "no image in {:?}", ran.out);
    assert_eq!(ran.err, "");
}

#[test]
fn a_terminal_without_images_shows_text_and_says_nothing_by_default() {
    let terminals = [
        ("ansi", Capabilities::ansi(40)),
        ("plain", Capabilities::plain(40)),
    ];
    for (name, caps) in terminals {
        for paging in [Paging::Always, Paging::Never] {
            let ran = (Sim::new(40, 8).caps(caps.clone()).reading_by_default())
                .file("long.md", &long())
                .settings(move |settings| settings.paging = paging)
                .keys(10, "q")
                .kiri(&["long.md"]);
            ok(&ran);
            assert_eq!(ran.err, "", "{name} {paging:?}");
            assert!(!ran.out.contains(GRAPHICS), "{name} {paging:?}");
            assert!(plain(&ran.out).contains("Line 1"), "{name} {paging:?}");
        }
    }
}

#[test]
fn output_into_a_pipe_is_text_and_says_nothing_by_default() {
    // Into a pipe the platform's capabilities are the plain ones.
    let ran = (Sim::new(40, 8).caps(Capabilities::plain(40)))
        .piped()
        .reading_by_default()
        .file("long.md", &long())
        .kiri(&["long.md"]);
    ok(&ran);
    assert_eq!(ran.err, "");
    assert!(!ran.out.contains(GRAPHICS), "{:?}", ran.out);
    assert!(plain(&ran.out).contains("Line 10"), "{:?}", ran.out);
}

#[test]
fn reading_mode_that_is_asked_for_by_name_is_told_in_print_mode_too() {
    let ran = (Sim::new(40, 8).asks_reading())
        .file("long.md", &long())
        .settings(|settings| settings.paging = Paging::Never)
        .kiri(&["long.md"]);
    ok(&ran);
    assert_eq!(
        ran.err,
        "kiri: reading mode needs pictures fine enough for text; showing the document as text\n"
    );
}

/// A report of `count` lines, as kiri writes its own.
fn report(count: usize) -> String {
    paragraphs(count)
}

#[test]
fn a_report_in_kitty_is_text_unless_reading_mode_is_asked_for() {
    let ran = (on_kitty(8).reading_by_default())
        .settings(|settings| settings.paging = Paging::Always)
        .keys(10, "q")
        .report(&report(10));
    ok(&ran);
    assert!(!ran.out.contains(GRAPHICS), "{:?}", ran.out);
    assert!(plain(&ran.out).contains("Line 1"), "{:?}", ran.out);
    // Printed, not paged.
    let ran = (on_kitty(8).reading_by_default())
        .settings(|settings| settings.paging = Paging::Never)
        .report(&report(10));
    ok(&ran);
    assert!(!ran.out.contains(GRAPHICS), "{:?}", ran.out);
    assert!(plain(&ran.out).contains("Line 10"), "{:?}", ran.out);
}

#[test]
fn a_report_in_kitty_is_reading_mode_when_it_is_asked_for_by_name() {
    for paging in [Paging::Always, Paging::Never] {
        let ran = (on_kitty(8).asks_reading())
            .settings(move |settings| settings.paging = paging)
            .keys(10, "q")
            .report(&report(10));
        ok(&ran);
        assert!(ran.out.contains(GRAPHICS), "{paging:?}: {:?}", ran.out);
    }
}

#[test]
fn a_report_asked_to_be_off_is_text() {
    let ran = (on_kitty(8).asks_no_reading())
        .settings(|settings| settings.paging = Paging::Always)
        .keys(10, "q")
        .report(&report(10));
    ok(&ran);
    assert!(!ran.out.contains(GRAPHICS), "{:?}", ran.out);
}

#[test]
fn m_turns_reading_mode_on_for_a_report_that_starts_as_text() {
    let ran = (on_kitty(8).reading_by_default())
        .settings(|settings| settings.paging = Paging::Always)
        .keys(10, "M")
        .keys(30, "q")
        .report(&report(10));
    ok(&ran);
    let frames = ran.frames();
    assert!(frames.len() >= 2, "{frames:?}");
    assert!(
        !frames[0].contains(GRAPHICS),
        "first frame: {:?}",
        frames[0]
    );
    assert!(
        frames[1..].iter().any(|frame| frame.contains(GRAPHICS)),
        "M shows no reading mode: {:?}",
        ran.out
    );
}

const TABLE: &str = "name,count\nalpha,1\nbeta,2\n";

#[test]
fn a_csv_file_alone_stays_in_the_text_layout_by_default() {
    for paging in [Paging::Always, Paging::Never] {
        let ran = (on_kitty(8).reading_by_default())
            .file("data.csv", TABLE)
            .settings(move |settings| settings.paging = paging)
            .keys(10, "q")
            .kiri(&["data.csv"]);
        ok(&ran);
        assert!(!ran.out.contains(GRAPHICS), "{paging:?}: {:?}", ran.out);
        assert!(plain(&ran.out).contains("alpha"), "{paging:?}");
        assert_eq!(ran.err, "");
    }
}

#[test]
fn a_file_shown_as_text_stays_in_the_text_layout_by_default() {
    let ran = (on_kitty(8).reading_by_default())
        .file("notes.txt", "one\ntwo\n")
        .format(Input::Text)
        .settings(|settings| settings.paging = Paging::Never)
        .kiri(&["notes.txt"]);
    ok(&ran);
    assert!(!ran.out.contains(GRAPHICS), "{:?}", ran.out);
    assert!(plain(&ran.out).contains("two"));
}

#[test]
fn a_csv_file_is_in_reading_mode_when_reading_mode_is_named() {
    let ran = (on_kitty(8).asks_reading())
        .file("data.csv", TABLE)
        .settings(|settings| settings.paging = Paging::Never)
        .kiri(&["data.csv"]);
    ok(&ran);
    assert!(ran.out.contains(GRAPHICS), "no image in {:?}", ran.out);
}

#[test]
fn a_csv_file_beside_a_document_is_in_reading_mode_with_it_by_default() {
    // Reading mode is one setting of the run, so a document among the
    // files keeps it for all of them.
    let ran = (on_kitty(8).reading_by_default())
        .file("data.csv", TABLE)
        .file("doc.md", &paragraphs(2))
        .settings(|settings| settings.paging = Paging::Never)
        .kiri(&["data.csv", "doc.md"]);
    ok(&ran);
    assert!(ran.out.contains(GRAPHICS), "no image in {:?}", ran.out);
}

#[test]
fn an_image_file_alone_on_a_terminal_without_images_is_not_told_of_reading_mode() {
    // The image is no document to read, and the terminal cannot show it.
    let ran = (Sim::new(40, 8).caps(Capabilities::ansi(40)).asks_reading())
        .file(
            "a.svg",
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"8\" height=\"8\"/>",
        )
        .kiri(&["a.svg"]);
    assert!(matches!(ran.result, Some(Err(_))), "{:?}", ran.result);
    assert_eq!(ran.err, "kiri: a.svg: the terminal cannot show images\n");
}

#[test]
fn wide_scroll_scrolls_a_wide_code_block_in_the_pager_and_wrap_wraps_it() {
    let code = format!("Text.\n\n```\n{}\n```\n", "a".repeat(200));
    let wide = |setting: Wide| {
        (on_kitty(10).file("wide.md", &code))
            .asks_reading()
            .settings(move |settings| {
                settings.wide = setting;
                settings.paging = Paging::Always;
            })
            .keys(10, "q")
            .kiri(&["wide.md"])
    };
    // The images sent: one for a part of the page, two when the band of
    // the code block scrolls beside it.
    let sent = |ran: &Ran| ran.out.matches("\x1b_Ga=T,U=1,").count();
    let wrapped = wide(Wide::Wrap);
    ok(&wrapped);
    assert_eq!(sent(&wrapped), 1, "{:?}", wrapped.out);
    let scrolling = wide(Wide::Scroll);
    ok(&scrolling);
    assert_eq!(sent(&scrolling), 2, "{:?}", scrolling.out);
    let again = wide(Wide::Wrap);
    ok(&again);
    assert_eq!(sent(&again), 1, "{:?}", again.out);
}

/// A PNG of 8 by 8 pixels, the picture a document shows in its text.
fn picture_file() -> Vec<u8> {
    let image = image::RgbaImage::from_pixel(8, 8, image::Rgba([255, 0, 0, 255]));
    let mut bytes = std::io::Cursor::new(Vec::new());
    image
        .write_to(&mut bytes, image::ImageFormat::Png)
        .expect("a PNG encodes");
    bytes.into_inner()
}

#[test]
fn m_loads_no_images_when_images_are_off() {
    let document = "![block](p.png)\n\nA line with a badge <img src=\"p.png\" width=\"24\" alt=\"badge\"> in it.\n";
    let ran = (Sim::new(80, 10).caps(Capabilities::kitty(80)))
        .file_of("p.png", &picture_file())
        .file("document.md", document)
        .settings(|settings| {
            settings.images = crate::session::settings::ImageMode::Off;
            settings.paging = Paging::Always;
        })
        // `M` once the first frame is drawn; `q` 300 ms later, when a picture
        // that was loading would have come. Nothing loads, so nothing comes.
        .keys(10, "M")
        .keys(310, "q")
        .kiri(&["document.md"]);
    ok(&ran);
    assert_eq!(ran.err, "");
    // Only the page of text: the pictures never load.
    assert_eq!(
        ran.out.matches("\x1b_Ga=T,U=1,").count(),
        1,
        "{:?}",
        ran.out
    );
}

#[test]
fn m_on_a_lone_file_loads_the_pictures_in_its_text() {
    let picture =
        Source::Raster((image::RgbaImage::from_pixel(8, 8, image::Rgba([255, 0, 0, 255]))).into());
    let document = "A line with a badge <img src=\"p.png\" width=\"24\" alt=\"badge\"> in it.\n";
    let ran = (Sim::new(80, 10).caps(Capabilities::kitty(80)))
        .file("document.md", document)
        .show("document.md")
        .reading()
        .inline_brings("p.png", Duration::from_millis(300), picture)
        // `M` once the first frame is drawn; `q` once the picture has come.
        .keys(10, "M")
        .keys(1000, "q")
        .run();
    assert_eq!(ran.err, "");
    // The page while the badge still loads, and then the page with the picture in it.
    assert_eq!(
        ran.out.matches("\x1b_Ga=T,U=1,").count(),
        2,
        "{:?}",
        ran.out
    );
}

#[test]
fn reading_mode_is_on_by_default_on_sixel() {
    let ran = (Sim::new(40, 8)
        .caps(Capabilities::sixel(40))
        .reading_by_default())
    .file("long.md", &long())
    .settings(|settings| settings.paging = Paging::Always)
    .keys(10, "q")
    .kiri(&["long.md"]);
    ok(&ran);
    assert!(ran.out.contains("\u{1b}P"), "no sixel in {:?}", ran.out);
    assert_eq!(ran.err, "");
}

// Pins only that a diagram shows as its source without images. It does not
// reach the gate in `given::drawn` (`draws_fine_images`): without images
// the loader returns early in `given.rs`, before that arm.
#[test]
fn a_diagram_is_text_without_images() {
    let ran = (Sim::new(40, 8).caps(Capabilities::ansi(40)).asks_reading())
        .file("flow.mmd", "flowchart TD\n")
        .settings(|settings| settings.paging = Paging::Never)
        .kiri(&["flow.mmd"]);
    ok(&ran);
    assert!(!ran.out.contains(GRAPHICS), "{:?}", ran.out);
    assert!(plain(&ran.out).contains("flowchart TD"), "{:?}", ran.out);
}

/// What `given::drawn` makes of a diagram file `flow.mmd` that no program
/// drew, on a terminal with `caps`: the hint it tells, if any.
fn hint_for_a_diagram_nobody_drew(caps: &Capabilities) -> Option<String> {
    use crate::config::{Config, Environment, Options, choose};
    use crate::frontend::adjusted::Adjusted;
    use crate::frontend::given::{Drawn, Given, Shown, drawn};
    use crate::typeset::model::Document;
    use crate::typeset::theme::Theme;
    let settings = choose(
        &Options::default(),
        &Environment::default(),
        &Config::default(),
    )
    .with_theme(Theme::default());
    let mut given = Given {
        name: "flow.mmd".into(),
        path: "flow.mmd".into(),
        file: None,
        shown: Shown::Diagram {
            language: "mermaid",
            source: "flowchart TD\n".into(),
            document: Document::new(Vec::new()),
        },
        warnings: Vec::new(),
        drawn: None,
        reload: None,
        pdf: None,
        kind: Default::default(),
    };
    let adjusted = Adjusted {
        paging: Paging::Never,
        diagrams: true,
        reading: false,
    };
    let fonts = std::sync::Arc::new(crate::typeset::fonts::Fonts::none());
    let mut images = crate::images::Images::new();
    match drawn(
        0,
        &mut given,
        &mut images,
        &settings,
        adjusted,
        caps,
        &fonts,
    ) {
        Some(Drawn::Hint(hint)) => Some(hint.message),
        _ => None,
    }
}

// The diagram is drawn before the pager opens, and the file is then shown as
// its picture alone.
#[cfg(feature = "mermaid")]
#[test]
fn a_drawn_diagram_file_keeps_the_lines_of_its_source_to_go_to() {
    use crate::typeset::images::ImageKey;
    let source = "flowchart TD\n  a --> b\n";
    let settings = crate::config::choose(
        &Default::default(),
        &crate::config::Environment::default(),
        &crate::config::Config::default(),
    )
    .with_theme(crate::frontend::sim::fixed_theme());
    let looks = crate::typeset::images::Looks {
        diagram_base: crate::typeset::images::diagram_look_for(
            &settings.theme,
            &Capabilities::kitty(40),
            settings.diagram_background_panel,
        ),
        // The fonts of the sim's platform, which the look holds.
        fonts: Some(std::sync::Arc::new(
            crate::typeset::fonts::Fonts::reading_fixture(),
        )),
        ..Default::default()
    };
    let key = ImageKey::rendered("mermaid", source).with_look(looks.diagram_look_loading());
    let picture = image::RgbaImage::from_pixel(20, 20, image::Rgba([0, 0, 0, 255]));
    let ran = on_kitty(10)
        .file("flow.mmd", source)
        .settings(|settings| settings.paging = Paging::Always)
        .loads_key(key, Duration::ZERO, Ok(Source::Raster(picture.into())))
        .keys(1000, ":2\r")
        .keys(2000, ":9\r")
        .keys(3000, "q")
        .kiri(&["flow.mmd"]);
    ok(&ran);
    let texts = ran.texts();
    // `:2` goes to the diagram, which is all there is: nothing is refused.
    assert!(
        texts.iter().all(|text| !text.contains("not shown")),
        "{texts:?}"
    );
    assert!(
        texts.iter().all(|text| !text.contains("no lines to go to")),
        "{texts:?}"
    );
    // The message fades, so it is not on the last frame.
    assert!(
        texts
            .iter()
            .any(|text| text.contains("no line 9, the last is 2")),
        "{texts:?}"
    );
}

// The gate of `given::drawn` (`draws_fine_images`): where the pictures are
// fine and no program draws a diagram, kiri says so; where they are too
// coarse to carry a diagram, as in blocks, it shows the source and says
// nothing. (A sim run cannot reach it: the sim's wait for the diagram never
// ends when the script brings no load for it.)
#[test]
fn a_diagram_with_no_program_says_so_where_the_pictures_are_fine_and_not_in_blocks() {
    for caps in [Capabilities::kitty(40), Capabilities::sixel(40)] {
        let hint = hint_for_a_diagram_nobody_drew(&caps);
        let hint = hint.unwrap_or_else(|| panic!("no hint on {:?}", caps.graphics));
        assert!(
            hint.contains("no program to draw Mermaid diagrams"),
            "{hint}"
        );
    }
    for caps in [Capabilities::blocks(40), Capabilities::ansi(40)] {
        assert_eq!(
            hint_for_a_diagram_nobody_drew(&caps),
            None,
            "{:?}",
            caps.graphics
        );
    }
}

#[test]
fn the_zoom_setting_sizes_the_text_printed_and_in_the_pager() {
    for paging in [Paging::Never, Paging::Always] {
        let shown = |zoom| {
            let ran = (on_kitty(8).reading_by_default())
                .file("long.md", &long())
                .settings(move |settings| {
                    settings.paging = paging;
                    settings.zoom = Zoom(zoom);
                })
                .keys(10, "q")
                .kiri(&["long.md"]);
            ok(&ran);
            ran.out
        };
        assert_eq!(shown(100), shown(100), "{paging:?}: the same run twice");
        assert_ne!(shown(100), shown(200), "{paging:?}");
    }
}

#[test]
fn z_in_the_pager_steps_from_the_zoom_setting() {
    let ran = (on_kitty(8).reading_by_default())
        .file("long.md", &long())
        .settings(|settings| {
            settings.paging = Paging::Always;
            settings.zoom = Zoom(120);
        })
        .keys(10, "z")
        .keys(400, "q")
        .kiri(&["long.md"]);
    ok(&ran);
    assert!(plain(&ran.out).contains("zoom: 125 %"), "{:?}", ran.out);
}

/// `source`, an inline formula, as the loader brings it: RaTeX's SVG.
fn drawn_formula(source: &str) -> crate::typeset::images::Source {
    use crate::typeset::diagrams::renderer::{BuiltIn, Renderer};
    use crate::typeset::diagrams::request::{INLINE_FORMULA, Request};
    let request = Request::new(INLINE_FORMULA, source, crate::typeset::theme::Paper::Dark);
    let svg = BuiltIn.render(&request).unwrap().text();
    crate::typeset::images::decode(
        svg.as_bytes(),
        crate::typeset::images::DEFAULT_MAX_FILE_SIZE,
        &crate::typeset::fonts::Fonts::none(),
    )
    .unwrap()
}

// Drawn at its natural size to find its opaque rows, such a formula would
// take terabytes, and the failed allocation ends kiri.
#[test]
fn an_inline_formula_with_a_huge_rule_is_shown_in_both_layouts() {
    use crate::typeset::diagrams::request::INLINE_FORMULA;
    use crate::typeset::images::ImageKey;
    let source = "\\rule{100000em}{100000em}\n";
    let file = format!("Before ${}$ after\n", source.trim_end());
    for reading in [true, false] {
        let settings = crate::config::choose(
            &Default::default(),
            &crate::config::Environment::default(),
            &crate::config::Config::default(),
        )
        .with_theme(crate::frontend::sim::fixed_theme());
        let looks = crate::typeset::images::Looks {
            diagram_base: crate::typeset::images::diagram_look_for(
                &settings.theme,
                &Capabilities::kitty(40),
                settings.diagram_background_panel,
            ),
            fonts: Some(std::sync::Arc::new(
                crate::typeset::fonts::Fonts::reading_fixture(),
            )),
            ..Default::default()
        };
        let key =
            ImageKey::rendered(INLINE_FORMULA, source).with_look(looks.diagram_look_loading());
        let mut sim = on_kitty(10);
        if reading {
            sim = sim.reading_by_default();
        }
        let ran = sim
            .file("rule.md", &file)
            .settings(|settings| settings.paging = Paging::Always)
            .loads_key(key, Duration::ZERO, Ok(drawn_formula(source)))
            .keys(1000, "q")
            .kiri(&["rule.md"]);
        ok(&ran);
        // The formula's picture is on the screen, not its source.
        assert!(ran.out.contains('\u{10eeee}'), "reading {reading}");
        assert!(!ran.out.contains("rule{"), "reading {reading}");
    }
}
