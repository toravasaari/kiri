//! What the route adjusts for its files, seen through each place that
//! reads it, in the simulated frontend: `paging`, `diagrams` and
//! `reading` of the settings are not what the files are shown with. A
//! followed file is paged though short, a file shown as text keeps its
//! diagrams as source and a file of tables or text keeps the text layout.
//!
//! Where each is read, and the test that shows it:
//!
//! - `paging`: whether the files are paged and the pager opens (the
//!   route), `following_pages_a_short_file` and
//!   `standard_input_is_printed_with_paging_on_auto`; whether the images
//!   load before or after the pager opens, here; the decision to page in
//!   the pager's own loop, with the first two.
//! - `diagrams`: what a reload draws and what turning on reading mode
//!   plans, both here.
//! - `reading`: whether reading mode is shown and told, the csv, text and
//!   report tests of `reading.rs`.

use super::{on_kitty, paged, pictured, red};
use crate::frontend::sim::Sim;
use crate::session::settings::{Follow, FollowJump, InitialLoad, Paging};
use crate::typeset::input::Input;

/// A diagram file, shown as text: a file alone, whose diagram stays source.
fn flow(sim: Sim) -> Sim {
    sim.file("flow.mmd", "flowchart TD\n  A --> B\n")
        .format(Input::Text)
        .settings(|settings| settings.paging = Paging::Always)
}

#[test]
fn a_reload_of_a_file_shown_as_text_draws_no_diagram() {
    let ran = flow(on_kitty(10))
        .write(50, "flow.mmd", "flowchart TD\n  A --> C\n")
        .keys(100, "r")
        .keys(400, "q")
        .kiri(&["flow.mmd"])
        .quiet();
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    let texts = ran.texts();
    let last = texts.last().expect("a frame");
    assert!(last.contains("reloaded"), "{texts:?}");
    assert!(last.contains("A --> C"), "{texts:?}");
    assert!(texts.iter().all(|text| !text.contains("[rendering")));
}

#[test]
fn a_reload_of_a_document_draws_its_diagrams() {
    let ran = paged(on_kitty(10), InitialLoad::Background)
        .file("flow.md", "```mermaid\nflowchart TD\n  A --> B\n```\n")
        .write(50, "flow.md", "```mermaid\nflowchart TD\n  A --> C\n```\n")
        .keys(100, "r")
        .keys(400, "q")
        .kiri(&["flow.md"])
        .quiet();
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    let texts = ran.texts();
    let last = texts.last().expect("a frame");
    assert!(last.contains("reloaded"), "{texts:?}");
    assert!(last.contains("A --> C"), "{texts:?}");
    // The diagram of the new document is being drawn.
    assert!(last.contains("[rendering: 0/1]"), "{texts:?}");
}

#[test]
fn reading_mode_turned_on_for_a_file_shown_as_text_plans_no_diagram() {
    // A diagram planned here would be waited for, and the script brings
    // none: the simulated terminal stops the test.
    let ran = flow(on_kitty(10))
        .keys(100, "M")
        .keys(400, "q")
        .kiri(&["flow.mmd"]);
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    let texts = ran.texts();
    let last = texts.last().expect("a frame");
    assert!(last.contains("M reading"), "{texts:?}");
    assert!(texts.iter().all(|text| !text.contains("[rendering")));
}

#[test]
fn a_followed_short_file_loads_its_images_after_the_pager_opens() {
    // Following pages a short file, so its images may load in the
    // background, as those of a long one do; not followed, it is printed,
    // and its images load first.
    let background = |sim: Sim| {
        let sim = sim.settings(|settings| settings.initial_load = InitialLoad::Background);
        red(sim.file("doc.md", &pictured("a.png")), "a.png", 300).keys(2000, "q")
    };
    let ran = background(on_kitty(12))
        .follow(Follow::On, FollowJump::First)
        .kiri(&["doc.md"])
        .quiet();
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    let texts = ran.texts();
    assert!(texts[0].contains("[rendering: 0/1]"), "{texts:?}");
    assert!(texts[0].contains(" follow "), "{texts:?}");

    let ran = background(on_kitty(12)).kiri(&["doc.md"]).quiet();
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    assert!(ran.frames().is_empty(), "printed: {:?}", ran.out);
    assert_eq!(ran.out.matches("\x1b_Ga=T,").count(), 1, "{:?}", ran.out);
}
