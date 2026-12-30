//! PDFs among several files that have not opened when the pager does: the view
//! opens with a note at the place of each, whose pages, or why there are none,
//! come while the pager shows it. The opens come when the script says
//! (`Sim::opens_at`).

use std::time::{Duration, Instant};

use super::pdf::{SIZES, THREE_PAGES};
use super::pdf_files::{fine, never_answers, none_lives, pictures, refuses, wait_for_a_worker};
use super::{on_kitty, paged, paragraphs};
use crate::frontend::Failure;
use crate::frontend::sim::{Raise, Ran, Sim, drawing, plain};
use crate::images::{ImageError, ImageKey};
use crate::session::settings::{InitialLoad, Paging};
use crate::testing::Scratch;

const NOTE: &str = "opening the PDF…";

/// What a frame shows of the first row of a page, drawn or not yet.
const PAGE: &str = " r0";

/// The pager on `a.md`, `late.pdf` and `c.md`, in a window that shows them
/// all when no page has come.
fn stream(late: &str) -> Sim {
    paged(on_kitty(40), InitialLoad::Wait)
        .file("a.md", "alpha\n")
        .file_of("late.pdf", THREE_PAGES)
        .file("c.md", "gamma\n")
        .worker(late)
        .pages_from_the_worker()
}

const FILES: [&str; 3] = ["a.md", "late.pdf", "c.md"];

/// `sim`, with a worker noted in `dir` that runs as the pager's screen starts
/// to close, and none that does once kiri may end.
fn ends_its_worker(sim: Sim, dir: &Scratch) -> Sim {
    let (starts, over) = (dir.to_path_buf(), dir.to_path_buf());
    sim.closing(
        move || wait_for_a_worker(&starts),
        move || none_lives(&over),
    )
}

/// Why an image does not come.
pub(super) fn gone() -> ImageError {
    ImageError::Missing("gone".into())
}

pub(super) const DIAGRAM: &str = "flowchart TD\n  A --> B\n";

/// The key of [`DIAGRAM`], as the settings of the script have it drawn.
pub(super) fn diagram() -> ImageKey {
    use crate::typeset::caps::Capabilities;
    use crate::typeset::fonts::Fonts;
    use crate::typeset::images::{Looks, diagram_look_for};
    let settings = crate::config::choose(
        &Default::default(),
        &Default::default(),
        &Default::default(),
    )
    .with_theme(crate::frontend::sim::fixed_theme());
    let (theme, panel) = (&settings.theme, settings.diagram_background_panel);
    let looks = Looks {
        diagram_base: diagram_look_for(theme, &Capabilities::kitty(40), panel),
        fonts: Some(std::sync::Arc::new(Fonts::reading_fixture())),
        ..Default::default()
    };
    ImageKey::rendered("mermaid", DIAGRAM).with_look(looks.diagram_look_loading())
}

/// The text of each frame.
fn screens(ran: &Ran) -> Vec<String> {
    ran.shown().iter().map(|seen| seen.text()).collect()
}

/// The first frame that shows `text`, and whether every one before it shows
/// `before`.
#[track_caller]
fn first_with(screens: &[String], text: &str, before: &str) -> usize {
    let at = (screens.iter())
        .position(|screen| screen.contains(text))
        .unwrap_or_else(|| panic!("no frame shows {text}: {screens:#?}"));
    let shows = |screen: &String| screen.contains(before);
    assert!(at > 0 && screens[..at].iter().all(shows), "{screens:#?}");
    at
}

#[test]
fn the_view_opens_while_a_pdf_does_not_and_quitting_ends_its_worker() {
    let dir = Scratch::new("pdf-late");
    let started = Instant::now();
    let ran = ends_its_worker(stream(&never_answers(&dir)), &dir)
        .opens_on_the_clock()
        .keys(50, "/gamma\r")
        .keys(100, "q")
        .kiri(&FILES);
    // The worker's own time is 10 s, and the first wait 100 ms.
    assert!(started.elapsed() < Duration::from_secs(5));
    fine(&ran);
    let screens = screens(&ran);
    assert!(screens[0].contains("alpha"), "{screens:#?}");
    assert!(screens[0].contains(NOTE), "{screens:#?}");
}

#[test]
fn a_page_of_a_pdf_that_has_not_opened_is_not_gone_to() {
    let dir = Scratch::new("pdf-late");
    // Text above and below the PDF, so that the view has where to move.
    let sim = paged(on_kitty(20), InitialLoad::Wait)
        .file("a.md", &paragraphs(60))
        .file_of("late.pdf", THREE_PAGES)
        .file("c.md", &paragraphs(60))
        .worker(&never_answers(&dir))
        .pages_from_the_worker();
    let ran = ends_its_worker(sim, &dir)
        .opens_at(1, None)
        .keys(100, ":n")
        .keys(200, ":12\r")
        .keys(500, "q")
        .kiri(&FILES);
    fine(&ran);
    let screens = screens(&ran);
    let told = "the PDF is still opening";
    let at = screens.iter().position(|s| s.contains(told));
    let at = at.unwrap_or_else(|| panic!("{screens:#?}"));
    // All but the status line, which the frame before has the prompt on.
    let view = |screen: &str| {
        let (view, _) = screen.trim_end().rsplit_once('\n').expect("two lines");
        view.to_owned()
    };
    assert!(view(&screens[at]).contains(NOTE), "{screens:#?}");
    assert_eq!(view(&screens[at]), view(&screens[at - 1]), "{screens:#?}");
}

#[test]
fn keys_and_the_pages_of_another_pdf_work_while_one_does_not_open() {
    let dir = Scratch::new("pdf-late");
    let ran = ends_its_worker(paged(on_kitty(20), InitialLoad::Wait), &dir)
        .file("a.md", &paragraphs(60))
        .file_of("late.pdf", THREE_PAGES)
        .file_of("ready.pdf", THREE_PAGES)
        .worker_of("late.pdf", &never_answers(&dir))
        .worker_of("ready.pdf", &drawing(&SIZES, ":"))
        .pages_from_the_worker()
        .opens_at(1, None)
        .keys(100, "/Line 25\r")
        .keys(200, ":n")
        .keys(300, ":n")
        .keys(1000, "q")
        .kiri(&["a.md", "late.pdf", "ready.pdf"]);
    fine(&ran);
    let screens = screens(&ran);
    let note = first_with(&screens, NOTE, "Line");
    assert!(screens[..note].iter().any(|s| s.contains("Line 25")));
    assert!(screens.last().unwrap().contains(PAGE), "{screens:#?}");
    assert!(pictures(&ran.out) >= 1, "the page is drawn");
}

#[test]
fn the_pages_come_to_the_place_of_the_note_and_no_reload_is_shown() {
    let ran = stream(&drawing(&SIZES, ":"))
        .opens_at(1, Some(300))
        .keys(2000, "q")
        .kiri(&FILES);
    fine(&ran);
    let screens = screens(&ran);
    let at = first_with(&screens, PAGE, NOTE);
    assert!(screens[at..].iter().all(|screen| !screen.contains(NOTE)));
    assert!(screens.iter().all(|screen| screen.contains("alpha")));
    assert!(!screens.concat().contains("reload"), "{screens:#?}");
    assert!(pictures(&ran.out) >= 1, "the page is drawn");
}

#[test]
fn pages_that_come_under_a_view_opened_by_a_link_wait_for_the_way_back() {
    let ran = paged(on_kitty(40), InitialLoad::Wait)
        .file("a.md", "alpha [other](other.md)\n")
        .file("other.md", "beta\n")
        .file_of("late.pdf", THREE_PAGES)
        .worker(&drawing(&SIZES, ":"))
        .opens_at(1, Some(500))
        .keys(100, "\t\r")
        .keys(2000, "\x7f")
        .keys(3000, "q")
        .kiri(&["a.md", "late.pdf"]);
    fine(&ran);
    let screens = screens(&ran);
    let view = first_with(&screens, "beta", NOTE);
    let back = view + first_with(&screens[view..], "alpha", "beta");
    assert!(screens[back].contains(NOTE), "{screens:#?}");
    first_with(&screens[back..], PAGE, NOTE);
}

#[test]
fn a_pdf_that_fails_after_the_pager_opened_has_why_at_its_place_and_at_the_end() {
    let ran = stream(&refuses("the PDF is damaged"))
        .opens_at(1, Some(300))
        .keys(2000, "q")
        .kiri(&FILES);
    let screens = screens(&ran);
    first_with(&screens, "✗ the PDF is damaged", NOTE);
    assert_eq!(ran.told_before_the_pager_left(), "");
    let told = ran.told_after_the_pager_left();
    assert_eq!(told, "kiri: late.pdf: the PDF is damaged\n");
    let result = &ran.result;
    assert!(matches!(result, Some(Err(Failure::Told))), "{result:?}");
}

#[test]
fn hidden_characters_of_a_late_pdf_are_marked_in_its_header_and_replaced_elsewhere() {
    let name = "l\u{e0041}ate.pdf";
    let ran = paged(on_kitty(40), InitialLoad::Wait)
        .file("a.md", "alpha\n")
        .file_of(name, THREE_PAGES)
        .worker(&refuses("dam\u{202e}aged"))
        .opens_at(1, Some(300))
        .keys(2000, "q")
        .kiri(&["a.md", name]);
    let screens = screens(&ran);
    let failed = first_with(&screens, "✗ dam\u{fffd}aged", NOTE);
    let opening = screens.iter().find(|screen| screen.contains(NOTE));
    for screen in [opening.unwrap(), &screens[failed]] {
        assert!(screen.contains("l▯ate.pdf"), "{screen}");
    }
    let raw = |c: char| c == '\u{e0041}' || c == '\u{202e}';
    assert!(!screens.concat().contains(raw), "{screens:#?}");
    let told = ran.told_after_the_pager_left();
    assert_eq!(told, "kiri: l\u{fffd}ate.pdf: dam\u{fffd}aged\n");
}

#[test]
fn a_pdf_that_would_fail_after_the_reader_quits_is_not_told() {
    let ran = stream(&refuses("the PDF is damaged"))
        .opens_at(1, Some(5000))
        .keys(1000, "q")
        .kiri(&FILES);
    fine(&ran);
    assert!(screens(&ran).iter().all(|screen| screen.contains(NOTE)));
}

#[test]
fn without_keys_to_read_the_opens_are_waited_for_and_no_note_is_printed() {
    let printed = |sim: Sim| {
        sim.file_of("bad.pdf", THREE_PAGES)
            .worker_of("bad.pdf", &refuses("the PDF is damaged"))
            .opens_at(1, None)
            .opens_at(3, None)
            .no_keys()
            .kiri(&["a.md", "late.pdf", "c.md", "bad.pdf"])
    };
    let auto = |settings: &mut crate::config::Settings| settings.paging = Paging::Auto;
    let worker = drawing(&SIZES, ":");
    for ran in [
        printed(stream(&worker)),
        printed(stream(&worker).settings(auto)),
    ] {
        let text = plain(&ran.out);
        assert!(!text.contains(NOTE), "{text}");
        assert!(text.contains("alpha") && text.contains("gamma"), "{text}");
        assert_eq!(pictures(&ran.out), 3, "every page is printed");
        let told = "kiri: bad.pdf: the PDF is damaged\n";
        assert!(ran.err.ends_with(told), "{}", ran.err);
        let result = &ran.result;
        assert!(matches!(result, Some(Err(Failure::Told))), "{result:?}");
    }
}

#[test]
fn with_paging_on_auto_a_pdf_that_has_not_opened_is_longer_than_the_window() {
    let paging = |settings: &mut crate::config::Settings| settings.paging = Paging::Auto;
    let one = drawing(&SIZES[1..2], ":");
    let short = || stream(&one).settings(paging).keys(100, "q");
    // Opened in the first wait, its one page fits in the window.
    let ran = short().kiri(&FILES);
    assert_eq!(ran.shown().len(), 0, "printed: {}", ran.out);
    let ran = short().opens_at(1, None).kiri(&FILES);
    fine(&ran);
    assert!(screens(&ran)[0].contains(NOTE));
}

#[test]
fn with_paging_on_auto_the_pager_does_not_wait_for_images_while_a_pdf_opens() {
    let ran = stream(&drawing(&SIZES, ":"))
        .settings(|settings| {
            settings.paging = Paging::Auto;
            settings.initial_load = InitialLoad::Background;
        })
        .file("a.md", "![a](a.png)\n")
        .loads("a.png", Duration::from_millis(1000), Err(gone()))
        .opens_at(1, None)
        .keys(3000, "q")
        .kiri(&FILES);
    let first = ran.out.find("\x1b[?2026h").expect("a frame");
    assert!(ran.time_of(first) < Duration::from_millis(1000));
    assert!(screens(&ran)[0].contains(NOTE));
}

#[test]
fn a_pdf_that_fails_after_the_screen_did_not_open_is_told() {
    let ran = stream(&refuses("the PDF is damaged"))
        .opens_at(1, Some(5000))
        .screen_fails()
        .kiri(&FILES);
    let text = plain(&ran.out);
    assert!(text.contains("alpha") && text.contains("gamma"), "{text}");
    let told = "kiri: late.pdf: the PDF is damaged\n";
    assert_eq!(ran.err.matches(told).count(), 1, "{}", ran.err);
    let result = &ran.result;
    assert!(matches!(result, Some(Err(Failure::Told))), "{result:?}");
}

/// SIGTERM, caught for real, arriving at the moment `when` says, with a PDF
/// that does not open and a diagram that a program draws before the pager.
fn sigterm(when: Raise) {
    let dir = Scratch::new("pdf-late");
    let ran = ends_its_worker(stream(&never_answers(&dir)), &dir)
        .settings(|settings| {
            let command = ["draw", "{input}", "{output}"].map(str::to_owned);
            (settings.diagram_commands).insert("mermaid".to_owned(), command.to_vec());
        })
        .file("a.md", &format!("```mermaid\n{DIAGRAM}```\n"))
        .loads_key(diagram(), Duration::from_millis(100), Err(gone()))
        .opens_on_the_clock()
        .raising(signal_hook::consts::SIGTERM, when)
        .keys(50, "j")
        .kiri(&FILES);
    let result = &ran.result;
    assert!(matches!(result, Some(Err(_))), "{result:?}");
    assert!(ran.shown().len() <= 1, "the screen ends at the signal");
    none_lives(&dir);
}

/// Run on its own by [`a_signal_while_a_pdf_opens_ends_its_worker`]: SIGTERM
/// arrives after the first wait, before the pager's screen catches the signals.
#[test]
#[ignore = "run in a process of its own"]
fn sigterm_before_the_screen__child() {
    sigterm(Raise::Screen);
}

/// Run on its own by [`a_signal_while_a_pdf_opens_ends_its_worker`]: SIGTERM
/// arrives as the diagram has been drawn, which alone would let it end kiri.
#[test]
#[ignore = "run in a process of its own"]
fn sigterm_after_the_diagram__child() {
    sigterm(Raise::Waited);
}

#[test]
fn a_signal_while_a_pdf_opens_ends_its_worker() {
    for test in [
        "sigterm_before_the_screen__child",
        "sigterm_after_the_diagram__child",
    ] {
        super::wait::passes_alone_in("pdf_late", test);
    }
}
