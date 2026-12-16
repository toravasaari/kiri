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
//! - `diagrams`: the planner of the loads, `loading`, here, with a value
//!   that differs from the setting. A reload and turning on reading mode
//!   for a file shown as text draw none, here too; but the pager's own
//!   plan already leaves a text file's diagram out (`images: false` in
//!   `given.rs`), so those two do not tell the adjustment from the
//!   setting.
//! - `reading`: whether reading mode is shown and told, the csv, text and
//!   report tests of `reading.rs`.

#[cfg(feature = "mermaid")]
use super::paged;
use super::{on_kitty, paragraphs, pictured, red};
use crate::frontend::sim::{Sim, plain};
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

#[cfg(feature = "mermaid")]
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
    // The pager's plan leaves a text file's diagram out by itself, so this
    // pins what the user sees, not the adjusted value.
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

#[cfg(feature = "mermaid")]
#[test]
fn the_loads_plan_diagrams_by_the_adjusted_value_not_the_setting() {
    use crate::frontend::adjusted::Adjusted;
    use crate::frontend::loads::{loading, parts_of_view};
    use crate::typeset::driver::Content;

    let text = "```mermaid\nflowchart TD\n  A --> B\n```\n";
    let planned = |setting: bool, adjusted: bool| {
        let mut planned = 0;
        on_kitty(10)
            .file("flow.md", text)
            .settings(move |settings| settings.diagrams = setting)
            .with_files(|files, caps| {
                let adjusted = Adjusted {
                    diagrams: adjusted,
                    ..files.adjusted
                };
                let (_, reloaded) = crate::load::watch::SourceFiles::open(
                    files,
                    std::path::Path::new("flow.md"),
                    Input::Markdown,
                    1,
                    &mut crate::images::Images::new(),
                    &mut crate::images::Loads::new(),
                    caps,
                );
                let crate::load::watch::Reloaded::Document(document) = reloaded else {
                    panic!("the file was not read");
                };
                let parts = parts_of_view(Content::Document(&document), 1, vec![None]);
                let loading = loading(files.context, files.settings, adjusted, caps);
                planned = crate::images::jobs(&parts, &loading).len();
            });
        planned
    };
    assert_eq!(planned(true, true), 1, "diagrams on: one job");
    assert_eq!(planned(true, false), 0, "the setting says on, adjusted off");
    assert_eq!(planned(false, true), 1, "the setting says off, adjusted on");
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
    assert!(!texts.is_empty(), "not paged: {:?}", ran.out);
    // Once it is measured, it renders.
    let rendering = texts.iter().any(|text| text.contains("[rendering: 0/1]"));
    assert!(rendering, "{texts:?}");
    assert!(texts[0].contains(" follow "), "{texts:?}");

    let ran = background(on_kitty(12)).kiri(&["doc.md"]).quiet();
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    assert!(ran.frames().is_empty(), "printed: {:?}", ran.out);
    assert_eq!(ran.out.matches("\x1b_Ga=T,").count(), 1, "{:?}", ran.out);
}

#[test]
fn a_report_is_paged_as_its_paging_says() {
    // `show_document` pages a report with the paging it is given. What
    // `--doctor` and `--list-emojis` give is pinned end to end:
    // `the_doctor_report_is_paged_only_when_paging_is_always` and
    // `the_list_is_paged_when_paging_is_auto`.
    let ran = on_kitty(8)
        .settings(|settings| settings.paging = Paging::Auto)
        .keys(10, "q")
        .report(&paragraphs(30));
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    assert!(!ran.frames().is_empty(), "paged: {:?}", ran.out);
    let ran = on_kitty(8)
        .settings(|settings| settings.paging = Paging::Auto)
        .report(&paragraphs(3));
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    assert!(ran.frames().is_empty(), "printed: {:?}", ran.out);
    assert!(plain(&ran.out).contains("Line 3"), "{:?}", ran.out);
}
