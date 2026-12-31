//! The route's loads of images in the simulated frontend, as they run in
//! the background while the pager shows, and what the files of a run get of
//! them. A load is scripted here where a real program would draw a
//! diagram. The program's own error text, told after the pager, is tested
//! on the pty, in `the_diagram_program_is_wired_in_for_real`
//! (`tests/it/cli_pager.rs`). The pty copies of tests that need a diagram
//! program stay too: a failed diagram that draws on a reload (the sim keys loads by
//! URL, and a failed picture is not retried on reload), and the diagram
//! cases of the two twins that stand for a picture below. The wait that the reader can skip is in `wait.rs`.

use super::{ended_showing, long, missing, on_kitty, paged, paragraphs, pictured, red};
use crate::frontend::sim::{Ran, Sim};
use crate::images::ImageError;
use crate::session::settings::{Follow, FollowJump, InitialLoad, Paging};
use crate::typeset::caps::Capabilities;

/// Whether the frame `frame` has the picture sent, and not only the band
/// that stands for it.
fn sent(frame: &str) -> bool {
    frame.contains("\x1b_Ga=T,")
}

/// Asserts that `ran` ended well, showed the text and the band of the
/// loading first and the picture after, with `loading` in the band.
#[track_caller]
fn text_first(ran: &Ran, loading: &str) {
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    let (frames, texts) = (ran.frames(), ran.texts());
    assert!(texts[0].contains("Above"), "{texts:?}");
    // The band that stands for the picture is sent, and not the picture.
    assert!(frames[0].contains("\x1b_Ga=t,"), "{frames:?}");
    assert!(!sent(frames[0]), "{frames:?}");
    let at = frames.iter().position(|frame| sent(frame));
    let at = at.expect("the picture is sent");
    // Once it is measured, it renders.
    assert!(rendering(&texts[..at], loading), "{texts:?}");
    let drawn = &texts[at];
    assert!(!drawn.contains("[rendering"), "{texts:?}");
    assert!(drawn.contains(" doc.md "), "{texts:?}");
}

/// Whether one of `texts` has `loading` in its status line: the count of
/// the pictures that render shows once they are measured, which a frame
/// or two after the first is.
fn rendering(texts: &[String], loading: &str) -> bool {
    texts.iter().any(|text| text.contains(loading))
}

#[test]
fn an_initial_load_in_the_background_shows_the_text_before_the_image() {
    // `-p` and `-f` with `--initial-load background`; `KIRI_INITIAL_LOAD`
    // is the same setting.
    let paging = |sim: Sim| paged(sim, InitialLoad::Background);
    let following = |sim: Sim| {
        (sim.follow(Follow::On, FollowJump::First))
            .settings(|settings| settings.initial_load = InitialLoad::Background)
    };
    for (name, how) in [("-p", &paging as &dyn Fn(Sim) -> Sim), ("-f", &following)] {
        let sim = red(
            on_kitty(12).file("doc.md", &pictured("a.png")),
            "a.png",
            300,
        );
        let ran = how(sim).keys(2000, "q").kiri(&["doc.md"]).quiet();
        text_first(&ran, "[rendering: 0/1]");
        assert!(ran.err.is_empty(), "{name}");
    }
}

#[test]
fn an_initial_load_from_standard_input_goes_in_the_background_with_p() {
    let sim = paged(on_kitty(12), InitialLoad::Background).stdin(&pictured("a.png"));
    let ran = red(sim, "a.png", 300).keys(2000, "q").kiri(&["-"]).quiet();
    let frames = ran.frames();
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    assert!(ran.texts()[0].contains("Above"), "{frames:?}");
    assert!(rendering(&ran.texts(), "[rendering: 0/1]"), "{frames:?}");
    assert!(!sent(frames[0]), "{frames:?}");
    let drawn = frames.iter().find(|frame| sent(frame));
    assert!(!crate::frontend::sim::plain(drawn.unwrap()).contains("[rendering"));
}

#[test]
fn an_initial_load_in_the_background_with_nothing_to_load_shows_as_waiting() {
    // Images off, a terminal that shows none, and a document without any.
    type Case = (fn() -> Sim, fn(Sim) -> Sim);
    let cases: [Case; 3] = [
        (
            || on_kitty(12),
            |sim| sim.settings(|s| s.images = crate::session::settings::ImageMode::Off),
        ),
        (|| Sim::new(40, 12).caps(Capabilities::ansi(40)), |sim| sim),
        (|| on_kitty(12), |sim| sim),
    ];
    for (at, (start, change)) in cases.into_iter().enumerate() {
        let shown = |initial_load| {
            let document = match at {
                2 => "Above\n\nBelow\n".to_owned(),
                _ => pictured("a.png"),
            };
            let sim = change(paged(start().file("doc.md", &document), initial_load));
            // No load is scripted: one that started would never come.
            sim.keys(10, "q").kiri(&["doc.md"]).quiet()
        };
        let background = shown(InitialLoad::Background);
        assert!(!background.texts()[0].contains("[rendering"), "{at}");
        let waiting = shown(InitialLoad::Wait);
        assert_eq!(background.frames()[0], waiting.frames()[0], "{at}");
    }
}

// Twin of the part a_failed_diagram_is_told_after_the_pager of
// the_diagram_program_is_wired_in_for_real in tests/it/cli_pager.rs
#[test]
fn an_initial_load_in_the_background_tells_a_failed_image_after_the_pager() {
    let sim = paged(on_kitty(12), InitialLoad::Background);
    let ran = missing(sim.file("doc.md", &pictured("a.png")), "a.png", 300)
        .keys(2000, "q")
        .kiri(&["doc.md"]);
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    let texts = ran.texts();
    // The picture fails to be measured: it never renders.
    assert!(!rendering(&texts, "[rendering"), "{texts:?}");
    // Where the pager's screen would hide it, it is told once the screen
    // is left.
    assert_eq!(ran.told_before_the_pager_left(), "");
    assert_eq!(
        ran.told_after_the_pager_left(),
        "kiri: a.png: file not found\n"
    );
    // Waiting, it is told before the pager opens.
    let sim = paged(on_kitty(12), InitialLoad::Wait);
    let ran = missing(sim.file("doc.md", &pictured("a.png")), "a.png", 300)
        .keys(2000, "q")
        .kiri(&["doc.md"]);
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    assert!(!ran.texts()[0].contains("[rendering"), "{:?}", ran.texts());
    assert_eq!(
        ran.told_before_the_pager_left(),
        "kiri: a.png: file not found\n"
    );
    assert_eq!(ran.told_after_the_pager_left(), "");
}

/// `a.md` with the picture `a.png` and `missing.md` with `missing.png`,
/// which is not there.
fn two_files(sim: Sim) -> Sim {
    let sim = sim.file("a.md", &pictured("a.png"));
    sim.file("missing.md", "![gone](missing.png)\n")
}

#[test]
fn several_files_load_their_images_in_the_background_too() {
    let told = "kiri: missing.md: missing.png: file not found\n";
    let sim = missing(
        red(
            two_files(paged(on_kitty(12), InitialLoad::Background)),
            "a.png",
            300,
        ),
        "missing.png",
        100,
    );
    let ran = sim.keys(2000, "q").kiri(&["a.md", "missing.md"]);
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    let (frames, texts) = (ran.frames(), ran.texts());
    assert!(texts[0].contains("Above"), "{texts:?}");
    assert!(rendering(&texts, "[rendering: 0/1]"), "{texts:?}");
    assert!(!sent(frames[0]), "{frames:?}");
    assert!(frames.iter().any(|frame| sent(frame)), "{frames:?}");
    // Under the file's name, as waiting tells it before the pager opens.
    assert_eq!(ran.told_after_the_pager_left(), told);
    let sim = missing(
        red(
            two_files(paged(on_kitty(12), InitialLoad::Wait)),
            "a.png",
            300,
        ),
        "missing.png",
        100,
    );
    let waiting = sim.keys(2000, "q").kiri(&["a.md", "missing.md"]);
    assert_eq!(waiting.told_before_the_pager_left(), told);
    assert_eq!(waiting.err, ran.err);
}

#[test]
fn several_files_without_a_terminal_for_keys_print_as_when_waiting() {
    let shown = |initial_load| {
        let sim = missing(
            red(two_files(paged(on_kitty(12), initial_load)), "a.png", 300),
            "missing.png",
            100,
        );
        let ran = sim.no_keys().kiri(&["a.md", "missing.md"]);
        assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
        ran
    };
    let background = shown(InitialLoad::Background);
    assert!(background.frames().is_empty(), "{:?}", background.out);
    assert_eq!(
        background.out.matches("\x1b_Ga=T,").count(),
        1,
        "{:?}",
        background.out
    );
    assert!(
        background
            .err
            .contains("kiri: missing.md: missing.png: file not found\n"),
        "{}",
        background.err
    );
    let waiting = shown(InitialLoad::Wait);
    assert_eq!((background.out, background.err), (waiting.out, waiting.err));
}

/// A document of `top` lines in one paragraph, a picture and three
/// paragraphs of a line each: with the picture counted at three rows, it
/// takes `top` + 10 rows.
pub(super) fn counted(top: usize, url: &str) -> String {
    let top: Vec<String> = (1..=top).map(|n| format!("Top {n}")).collect();
    let rest = "Line 1\n\nLine 2\n\nLine 3\n";
    format!("{}\n\n![a]({url})\n\n{rest}", top.join("  \n"))
}

#[test]
fn a_document_waited_for_and_then_printed_has_its_pictures_decoded() {
    // 13 rows in a window of 12 with the picture counted at three: the pager
    // surely opens, so the wait only measures the picture, which the pager
    // would decode. It is of one row, so the document is printed after all,
    // and the picture is decoded for it.
    let sim = on_kitty(12).file("counted.md", &counted(3, "a.png"));
    let ran = red(sim.stderr_terminal(), "a.png", 300).kiri(&["counted.md"]);
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    assert!(ran.frames().is_empty(), "paged: {:?}", ran.out);
    assert_eq!(ran.out.matches("\x1b_Ga=T,").count(), 1, "{:?}", ran.out);
    assert!(
        !ran.out.contains("\x1b_Ga=t,"),
        "a loading band: {:?}",
        ran.out
    );
}

#[test]
fn a_picture_that_measures_well_and_fails_to_decode_is_told_once_when_printed_after_a_wait() {
    // As above, but the body is broken: the wait measures the picture, and
    // printing decodes it for its place, where the failure is told once.
    // Front matter that does not parse, so the document has a warning of its
    // own before the picture's failure.
    let text = format!("---\ntags: [x\n---\n{}", counted(3, "bad.png"));
    let sim = on_kitty(26)
        .file("counted.md", &text)
        .file("o.md", "Other\n");
    let error = ImageError::Corrupt("the body is broken".to_owned());
    let sim = red(sim.stderr_terminal(), "bad.png", 300).fails_to_decode("bad.png", error);
    let ran = sim.kiri(&["counted.md", "o.md"]);
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    assert!(ran.frames().is_empty(), "paged: {:?}", ran.out);
    assert_eq!(ran.out.matches("\x1b_Ga=T,").count(), 0, "{:?}", ran.out);
    assert_eq!(
        ran.err.matches("the body is broken").count(),
        1,
        "{:?}",
        ran.err
    );
    // The file's own warning comes before the picture's failure.
    let warning = ran.err.find("front matter");
    let broken = ran.err.find("the body is broken");
    assert!(warning.is_some() && warning < broken, "{:?}", ran.err);
}

#[test]
fn a_document_printed_after_a_wait_loads_a_picture_in_its_text_only_once() {
    // As above, with a picture inside a line of text too: it may not go, so
    // the wait decodes it, and printing afterwards must not load it again.
    let text = counted(3, "a.png").replace("Line 3", "Line 3 with ![b](b.png)");
    let sim = on_kitty(12).file("counted.md", &text);
    let ran = red(red(sim.stderr_terminal(), "a.png", 300), "b.png", 4).kiri(&["counted.md"]);
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    assert!(ran.frames().is_empty(), "paged: {:?}", ran.out);
    let fetched = |name: &str| ran.fetched.iter().filter(|(url, _)| url == name).count();
    assert_eq!(fetched("b.png"), 1, "{:?}", ran.fetched);
    // The picture on its own line is measured, and decoded for printing.
    assert_eq!(fetched("a.png"), 2, "{:?}", ran.fetched);
}

#[test]
fn paging_on_auto_loads_in_the_background_what_is_longer_than_the_window_with_three_rows_an_image()
{
    let background = |sim: Sim| {
        (sim.settings(|settings| settings.initial_load = InitialLoad::Background)).keys(2000, "q")
    };
    // 13 rows in a window of 12: the pager opens at once.
    let sim = red(
        on_kitty(12).file("counted.md", &counted(3, "a.png")),
        "a.png",
        300,
    );
    let ran = background(sim).kiri(&["counted.md"]).quiet();
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    assert!(
        !ran.frames().is_empty(),
        "printed, not paged: {:?}",
        ran.out
    );
    assert!(
        rendering(&ran.texts(), "[rendering: 0/1]"),
        "{:?}",
        ran.texts()
    );
    assert!(ran.texts()[0].contains("Line 1"), "{:?}", ran.texts());
    // 12 rows: it waits, and then, the picture being shorter, prints.
    let sim = red(
        on_kitty(12).file("counted.md", &counted(2, "a.png")),
        "a.png",
        300,
    );
    let ran = background(sim).kiri(&["counted.md"]).quiet();
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    assert!(ran.frames().is_empty(), "paged: {:?}", ran.out);
    assert_eq!(ran.out.matches("\x1b_Ga=T,").count(), 1, "{:?}", ran.out);
    // Several files, longer than the window as their images come.
    let sim = on_kitty(12).file("a.md", &pictured("a.png"));
    let sim = sim.file("counted.md", &counted(3, "b.png"));
    let sim = red(red(sim, "a.png", 300), "b.png", 300);
    let ran = background(sim).kiri(&["a.md", "counted.md"]).quiet();
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    assert!(
        !ran.frames().is_empty(),
        "printed, not paged: {:?}",
        ran.out
    );
    assert!(
        rendering(&ran.texts(), "[rendering: 0/2]"),
        "{:?}",
        ran.texts()
    );
}

#[test]
fn open_reads_a_markdown_file_with_its_images_numbered() {
    use crate::images::{ImageKey, Images, Loads, Source};
    use crate::load::watch::{Reloaded, SourceFiles};
    use crate::typeset::input::Input;
    use std::path::Path;

    let text = "# Other\n\n![a](a.png)\n";
    let ran = on_kitty(10)
        .file("muu/b.md", text)
        .file("muu/a.png", "not decoded here")
        .with_files(|files, caps| {
            let mut loads = Loads::new();
            let mut images = Images::new();
            let held = |document| ImageKey::from("a.png").in_document(document);
            let picture = || Ok(Source::Raster((image::RgbaImage::new(2, 2)).into()));
            // The images of the document opened, number 3, which it does not
            // show, and of another document, which is not its business.
            images.insert(held(3), picture());
            images.insert(held(7), picture());
            let path = Path::new("muu/b.md");
            let (look, reloaded) =
                files.open(path, Input::Markdown, 3, &mut images, &mut loads, caps);
            let Reloaded::Document(document) = reloaded else {
                panic!("the file was not read");
            };
            assert!(look.is_some());
            let replaced = images.take_replaced();
            assert!(replaced.contains_key(&held(3)), "{:?}", replaced.keys());
            assert!(images.get(&held(3)).is_none());
            assert!(images.get(&held(7)).is_some());
            // The planner of the view, given the file it was opened from,
            // wants `a.png` beside it, in document 3.
            let parts = crate::frontend::loads::parts_of_view(
                crate::typeset::driver::Content::Document(&document),
                3,
                vec![Some(path)],
            );
            let loading = crate::frontend::loads::loading(
                files.context,
                files.settings,
                files.adjusted,
                caps,
            );
            let jobs = crate::images::jobs(&parts, &loading);
            let wanted: Vec<_> = jobs.iter().filter(|job| job.key == held(3)).collect();
            assert_eq!(wanted.len(), 1, "{} jobs", jobs.len());
            let Some(crate::load::jobs::Fetch::Url { url, base }) = &wanted[0].fetch else {
                panic!("a.png is fetched");
            };
            assert_eq!((url.as_str(), base.as_path()), ("a.png", Path::new("muu")));
            assert_eq!(base.join(url), Path::new("muu/a.png"));
            document.blocks.len()
        });
    assert!(ran > 0);
}

#[test]
fn forgetting_an_opened_document_takes_the_stamps_of_its_images() {
    use crate::images::{Images, Loads};
    use crate::load::watch::{Reloaded, SourceFiles};
    use crate::typeset::driver::Content;
    use crate::typeset::input::Input;
    use std::path::Path;

    let changed = on_kitty(10)
        .file("muu/b.md", "![a](a.png)\n")
        .file("muu/a.png", "not decoded here")
        .with_files(|files, caps| {
            let (mut images, mut loads) = (Images::new(), Loads::new());
            let path = Path::new("muu/b.md");
            let opened = files.open(path, Input::Markdown, 3, &mut images, &mut loads, caps);
            let Reloaded::Document(document) = opened.1 else {
                panic!("the file was not read");
            };
            let parts = || {
                let content = Content::Document(&document);
                crate::frontend::loads::parts_of_view(content, 3, vec![Some(path)])
            };
            let platform = files.context.platform;
            let look = |path: &Path| platform.look(path);
            let stamped = files.stamps.refresh(&parts(), &mut images, &look).len();
            files.forget(3);
            (
                stamped,
                files.stamps.refresh(&parts(), &mut images, &look).len(),
            )
        });
    assert_eq!(
        changed,
        (0, 1),
        "stamped when opened, and not once forgotten"
    );
}

#[test]
fn the_planner_asks_the_base_by_its_own_parts_and_any_other_view_by_its_files() {
    use crate::frontend::loads::planned_parts;
    use crate::pager::Planned;
    use crate::typeset::driver::Content;
    use std::path::Path;

    let document = crate::typeset::parse::parse("![a](a.png)\n");
    let planned = |first, path| Planned {
        content: Content::Document(&document),
        first,
        paths: vec![Some(Path::new(path))],
    };
    // The base view is the frontend's to say: it is asked, whatever the
    // view's own paths say.
    let base = planned_parts(planned(0, "ignored.md"), |_| Vec::new());
    assert!(base.is_empty(), "the base's own parts are used");
    // A view that was opened is not: its document is numbered by `first`
    // and has the images beside its own file.
    let view = planned_parts(planned(3, "muu/b.md"), |_| panic!("the base's own"));
    assert_eq!(view.len(), 1);
    assert_eq!(view[0].number, 3);
    assert_eq!(view[0].base, Path::new("muu"));
}

#[test]
fn open_tells_why_a_missing_file_cannot_be_read() {
    use crate::images::{Images, Loads};
    use crate::load::watch::{Reloaded, SourceFiles};
    use crate::typeset::input::Input;
    use std::path::Path;

    let why = on_kitty(10).with_files(|files, caps| {
        let (mut images, mut loads) = (Images::new(), Loads::new());
        let path = Path::new("nowhere.md");
        let (_, reloaded) = files.open(path, Input::Markdown, 1, &mut images, &mut loads, caps);
        match reloaded {
            Reloaded::Failed(why) => why,
            _ => panic!("a missing file was read"),
        }
    });
    assert!(!why.is_empty());
    assert!(
        why.contains("No such file") || why.contains("not found"),
        "{why}"
    );
}

#[test]
fn a_platform_that_cannot_open_files_says_so() {
    use crate::images::{Images, Loads};
    use crate::load::watch::{Reloaded, SourceFiles};
    use crate::session::look::Look;
    use crate::typeset::input::Input;
    use std::path::Path;

    /// Files that can be looked at and read again, and nothing else.
    struct Reading;
    impl SourceFiles for Reading {
        fn look(&mut self, _: &Path) -> Result<Look, String> {
            Err("not here".to_owned())
        }
        fn reread(
            &mut self,
            _: &crate::session::sources::Reread,
            _: Option<&crate::typeset::model::Document>,
            _: &mut Images,
            _: &mut Loads,
            _: &Capabilities,
        ) -> (Option<Look>, Reloaded) {
            (None, Reloaded::Failed("no".to_owned()))
        }
    }
    let (mut images, mut loads) = (Images::new(), Loads::new());
    let caps = Capabilities::kitty(40);
    let path = Path::new("a.md");
    let opened = Reading.open(path, Input::Markdown, 1, &mut images, &mut loads, &caps);
    assert!(matches!(opened, (None, Reloaded::Failed(why)) if why == "cannot be opened here"));
}

/// Stands for the picture case: the sim cannot script a diagram, so the pty
/// test of the same name keeps the diagram case.
#[test]
fn a_failed_diagram_whose_block_is_gone_is_not_told() {
    let sim = paged(
        on_kitty(12).file("doc.md", &pictured("a.png")),
        InitialLoad::Background,
    );
    let ran = missing(sim, "a.png", 300)
        .write(1000, "doc.md", "Gone\n")
        .keys(2000, "r")
        .keys(4000, "q")
        .kiri(&["doc.md"]);
    ended_showing(&ran, "Gone");
    assert_eq!(ran.err, "");
}

#[test]
fn a_picture_that_measures_well_and_fails_to_decode_is_alt_text_and_told_once() {
    // A good header over a broken body: the wait measures it, the pager
    // opens with a box of its rows, and the decode that its being near asks
    // for fails. The box becomes the alt text, the failure is told once
    // after the pager left, and neither a second measure nor a second
    // decode is asked for, however long the pager stays and reloads.
    let sim = paged(
        on_kitty(12).file("doc.md", &format!("![gone](bad.png)\n\n{}", paragraphs(12))),
        InitialLoad::Wait,
    );
    let error = ImageError::Corrupt("the body is broken".to_owned());
    let ran = red(sim, "bad.png", 300)
        .fails_to_decode("bad.png", error)
        .stderr_terminal()
        .keys(1000, "r")
        .keys(2000, "r")
        .keys(3000, "q")
        .kiri(&["doc.md"]);
    ended_showing(&ran, "[image: gone]");
    let fetched = ran.fetched.iter().filter(|(url, _)| url == "bad.png");
    // The measure and the decode of the picture, and no more for the
    // reloads of a document whose file did not change.
    assert_eq!(
        fetched.count(),
        2,
        "{:?} {:?} {:?}",
        ran.fetched,
        ran.texts(),
        ran.err
    );
    assert_eq!(
        ran.err.matches("the body is broken").count(),
        1,
        "{}",
        ran.err
    );
}

#[test]
fn a_missing_image_that_came_in_the_background_is_told_once_after_reloads() {
    let document = "![gone](missing.png)\n";
    let sim = paged(
        on_kitty(12).file("missing.md", document),
        InitialLoad::Background,
    );
    let ran = missing(sim, "missing.png", 300)
        .keys(1000, "r")
        .keys(2000, "r")
        .keys(3000, "q")
        .kiri(&["missing.md"]);
    ended_showing(&ran, "[image: gone]");
    // Waiting for the same image, the pager does not open before it is told.
    let sim = paged(on_kitty(12).file("missing.md", document), InitialLoad::Wait);
    let waiting = missing(sim, "missing.png", 300)
        .keys(1000, "q")
        .kiri(&["missing.md"]);
    assert!(waiting.err.contains("missing.png"), "{:?}", waiting.err);
    assert_eq!(ran.err, waiting.err);
}

/// Stands for the picture case: the sim cannot script a diagram, so the pty
/// test of the same name keeps the diagram case.
#[test]
fn an_initial_load_in_the_background_waits_where_the_pager_does_not_open() {
    let document = format!("![a](a.png)\n\n{}", long());
    // Printed.
    let printed = (on_kitty(5).file("diagram.md", &document)).settings(|settings| {
        settings.paging = Paging::Never;
        settings.initial_load = InitialLoad::Background;
    });
    let printed = red(printed, "a.png", 300).kiri(&["diagram.md"]);
    assert!(
        matches!(printed.result, Some(Ok(()))),
        "{:?}",
        printed.result
    );
    assert!(printed.frames().is_empty(), "paged: {:?}", printed.out);
    assert_eq!(
        printed.out.matches("\x1b_Ga=T,").count(),
        1,
        "{:?}",
        printed.out
    );
    // Printed, as there is no terminal to read keys from.
    let no_keys = (on_kitty(5).file("diagram.md", &document)).no_keys();
    let no_keys = red(paged(no_keys, InitialLoad::Background), "a.png", 300);
    let no_keys = no_keys.kiri(&["diagram.md"]);
    assert!(
        matches!(no_keys.result, Some(Ok(()))),
        "{:?}",
        no_keys.result
    );
    assert!(no_keys.frames().is_empty(), "paged: {:?}", no_keys.out);
    assert_eq!(
        no_keys.out.matches("\x1b_Ga=T,").count(),
        1,
        "{:?}",
        no_keys.out
    );
    assert_eq!(
        no_keys.err,
        "kiri: no terminal to read keys from, so the document is printed\n"
    );
}
