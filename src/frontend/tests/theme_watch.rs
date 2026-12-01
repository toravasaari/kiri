//! The theme file is watched while the pager is open: when it changes on the
//! simulated disk, the settings are resolved again through the platform and
//! the key `theme` is told, though the configuration file does not change.
//! The theme's path comes from the latest resolving; `theme.toml` of the
//! configuration directory is watched too. A path that is not a regular
//! file, such as a pipe, is never read again.

use std::path::PathBuf;

use super::long;
use crate::config::{Environment, Options, Origin, Setting};
use crate::frontend::sim::Sim;

/// A run whose configuration directory is `/h/.config/kiri` and whose
/// configuration file `/c.toml` names `KIRI_CONFIG`.
fn user() -> Environment {
    Environment {
        home: Some("/h".into()),
        kiri_config: Some("/c.toml".into()),
        ..Environment::default()
    }
}

/// The options of a run that has `--theme` `path`.
fn themed(path: &str) -> Options {
    Options {
        theme: Some(Setting::new(PathBuf::from(path), Origin::Flag("--theme"))),
        ..Options::default()
    }
}

/// The pager on `long.md`, which is longer than the window, with the
/// theme `/t.toml` given on the command line, quitting at 8 s.
fn paged() -> Sim {
    Sim::new(220, 5)
        .file("long.md", &long())
        .file("/c.toml", "toc = \"off\"\n")
        .resolves(themed("/t.toml"), user())
        .keys(8000, "q")
}

/// The warnings the pager showed above its status line, and how many times
/// `path` was opened, by the run and by the pager after.
fn ran(sim: Sim, path: &str) -> (Vec<String>, usize) {
    let ran = sim.kiri(&["long.md"]).quiet();
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    let warnings = ran
        .texts()
        .into_iter()
        .filter(|text| text.contains('\u{26a0}'))
        .collect();
    let opened = ran.opened.iter().filter(|(opened, _)| opened == path);
    (warnings, opened.count())
}

/// The text a change of the theme is told by.
const TOLD: &str = "\u{26a0} settings: theme changed; it takes effect when kiri is started again";

/// Whether a warning of `warnings` has `text` in it.
fn has(warnings: &[String], text: &str) -> bool {
    warnings.iter().any(|warning| warning.contains(text))
}

/// A run with the configuration directory `/h/.config/kiri`, whose
/// configuration file `/c.toml` is `config`, and no theme given.
fn chosen_by_file(config: &str) -> Sim {
    Sim::new(220, 5)
        .file("long.md", &long())
        .file("/c.toml", config)
        .resolves(Options::default(), user())
        .keys(8000, "q")
}

#[test]
fn a_theme_file_that_changes_is_told_as_the_key_theme() {
    let sim = paged()
        .file("/t.toml", "max_width = 60\n")
        .write(500, "/t.toml", "max_width = 70\n");
    let (warnings, opened) = ran(sim, "/t.toml");
    assert!(
        warnings.iter().any(|warning| warning.contains(TOLD)),
        "nothing was told: {warnings:?}"
    );
    // Once at the start, and once for the change.
    assert_eq!(opened, 2);
}

#[test]
fn a_theme_file_that_does_not_change_is_read_once() {
    let sim = paged().file("/t.toml", "max_width = 60\n");
    let (warnings, opened) = ran(sim, "/t.toml");
    assert_eq!((warnings, opened), (Vec::new(), 1));
}

#[test]
fn a_change_that_changes_nothing_of_the_theme_tells_nothing() {
    let sim = paged().file("/t.toml", "max_width = 60\n").write(
        500,
        "/t.toml",
        "# a comment\nmax_width = 60\n",
    );
    let (warnings, opened) = ran(sim, "/t.toml");
    assert_eq!((warnings, opened), (Vec::new(), 2));
}

#[test]
fn theme_toml_of_the_configuration_directory_is_watched() {
    let path = "/h/.config/kiri/theme.toml";
    let sim = chosen_by_file("toc = \"off\"\n")
        .file(path, "max_width = 60\n")
        .write(500, path, "max_width = 70\n");
    let (warnings, opened) = ran(sim, path);
    assert!(has(&warnings, TOLD), "{warnings:?}");
    assert_eq!(opened, 2);
}

#[test]
fn a_theme_toml_that_is_not_there_at_the_start_is_resolved_again_when_it_appears() {
    let path = "/h/.config/kiri/theme.toml";
    let sim = chosen_by_file("toc = \"off\"\n");
    // The start looks for it, and finds nothing.
    assert_eq!(ran(sim, path), (Vec::new(), 0));
    let sim = chosen_by_file("toc = \"off\"\n").write(500, path, "max_width = 70\n");
    let (warnings, opened) = ran(sim, path);
    assert!(has(&warnings, TOLD), "{warnings:?}");
    assert_eq!(opened, 1);
}

#[test]
fn theme_toml_is_watched_though_another_theme_is_chosen() {
    // `--theme` wins over it, so the file changes no key, but it would
    // change the theme were the choice to change.
    let path = "/h/.config/kiri/theme.toml";
    let sim = paged()
        .file("/t.toml", "max_width = 60\n")
        .write(500, path, "max_width = 70\n");
    let (warnings, opened) = ran(sim, "/t.toml");
    assert_eq!((warnings, opened), (Vec::new(), 2));
}

#[test]
fn a_theme_by_name_is_watched_by_the_file_it_resolves_to() {
    let path = "/h/.config/kiri/themes/mine.toml";
    let sim = chosen_by_file("theme = \"mine\"\n")
        .file(path, "max_width = 60\n")
        .write(500, path, "max_width = 70\n");
    let (warnings, opened) = ran(sim, path);
    assert!(has(&warnings, TOLD), "{warnings:?}");
    assert_eq!(opened, 2);
}

/// The run of `chosen_by_file` whose configuration file names `/b.toml`
/// instead of `/a.toml` at 500 ms, with `write` made at 3.5 s; how many times
/// `path` was opened.
fn switched(path: &'static str, write: &str) -> usize {
    let sim = chosen_by_file("theme = \"/a.toml\"\n")
        .file("/a.toml", "max_width = 60\n")
        .file("/b.toml", "max_width = 70\n")
        .write(500, "/c.toml", "theme = \"/b.toml\"\n")
        .write(3500, write, "max_width = 80\n");
    let ran = sim.kiri(&["long.md"]).quiet();
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    ran.opened
        .iter()
        .filter(|(opened, _)| opened == path)
        .count()
}

#[test]
fn the_new_theme_is_watched_when_the_file_names_it() {
    // Not at the start (it is `/a.toml` then); for the change of the key,
    // and for the file.
    assert_eq!(switched("/b.toml", "/b.toml"), 2);
}

#[test]
fn the_old_theme_is_not_watched_when_the_file_names_another() {
    // The configuration file is read at the start and for the change of the
    // key; the write to `/a.toml` calls for nothing.
    assert_eq!(switched("/c.toml", "/a.toml"), 2);
}

#[test]
fn a_theme_that_is_removed_is_told_as_at_the_start() {
    let sim = paged()
        .file("/t.toml", "max_width = 60\n")
        .remove(500, "/t.toml");
    let ran = sim.kiri(&["long.md"]).quiet();
    let texts = ran.texts();
    assert!(
        has(
            &texts,
            "settings: left as they are; /t.toml: No such file or directory"
        ),
        "{texts:?}"
    );
}

#[test]
fn an_editor_that_saves_in_two_parts_is_read_once_for_the_new_theme() {
    let sim = paged()
        .file("/t.toml", "max_width = 60\n")
        .remove(1500, "/t.toml")
        .write(2500, "/t.toml", "max_width = 70\n");
    let ran = sim.kiri(&["long.md"]).quiet();
    let opened = ran.opened.iter().filter(|(opened, _)| opened == "/t.toml");
    // At the start, and once for the new file.
    assert_eq!(opened.count(), 2, "{:?}", ran.opened);
    let texts = ran.texts();
    assert!(has(&texts, TOLD), "{texts:?}");
    assert!(!has(&texts, "left as they are"), "{texts:?}");
}

/// The screen the last frame drawn showed, and whether any screen had a
/// warning.
fn last_frame(sim: Sim) -> (String, bool) {
    let ran = sim.kiri(&["long.md"]).quiet();
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    let texts: Vec<String> = ran.shown().iter().map(|seen| seen.text()).collect();
    let ever = texts.iter().any(|text| text.contains('\u{26a0}'));
    (texts.last().cloned().unwrap_or_default(), ever)
}

#[test]
fn a_theme_changed_back_takes_the_warning_back() {
    let sim = paged()
        .file("/t.toml", "max_width = 60\n")
        .write(500, "/t.toml", "max_width = 70\n")
        .write(3500, "/t.toml", "# back\nmax_width = 60\n");
    let (last, ever) = last_frame(sim);
    assert!(ever, "the change was never told");
    assert!(!last.contains('\u{26a0}'), "the warning stayed: {last}");
}

#[test]
fn a_theme_put_back_exactly_as_at_the_start_takes_the_warning_back() {
    // The same look as at the start (the time and the length) when it is
    // back; the change has the time of the start, and its own length.
    let sim = paged()
        .file("/t.toml", "max_width = 60\n")
        .write_keeping_time(500, "/t.toml", "max_width = 100\n")
        .write_keeping_time(3500, "/t.toml", "max_width = 60\n");
    let (last, ever) = last_frame(sim);
    assert!(ever, "the change was never told");
    assert!(!last.contains('\u{26a0}'), "the warning stayed: {last}");
}

#[test]
fn a_theme_that_does_not_read_is_taken_back_when_it_is_mended() {
    let sim = paged()
        .file("/t.toml", "max_width = 60\n")
        .write(500, "/t.toml", "max_width = \"wide\"\n")
        .write(3500, "/t.toml", "# mended\nmax_width = 60\n");
    let (last, ever) = last_frame(sim);
    assert!(ever, "the error was never told");
    assert!(!last.contains('\u{26a0}'), "the warning stayed: {last}");
}

#[test]
fn a_theme_by_name_made_later_is_not_watched() {
    // `mine` is no theme when the file names it, which is told; the file
    // that would make it one is not watched, so nothing more is told.
    let sim = chosen_by_file("toc = \"off\"\n")
        .write(500, "/c.toml", "theme = \"mine\"\n")
        .write(3500, "/h/.config/kiri/themes/mine.toml", "max_width = 70\n");
    let ran = sim.kiri(&["long.md"]).quiet();
    let texts = ran.texts();
    assert!(
        has(&texts, "theme `mine` is not one of the themes"),
        "{texts:?}"
    );
    assert!(!has(&texts, TOLD), "{texts:?}");
    let opened = ran.opened.iter();
    let mine = "/h/.config/kiri/themes/mine.toml";
    assert_eq!(opened.filter(|(opened, _)| opened == mine).count(), 0);
}

#[test]
fn standard_input_and_a_pipe_are_never_read_again_as_a_theme() {
    let sim =
        paged()
            .device("/t.toml", "max_width = 60\n")
            .write(500, "/t.toml", "max_width = 70\n");
    let (warnings, opened) = ran(sim, "/t.toml");
    assert_eq!((warnings, opened), (Vec::new(), 1));
}

#[test]
fn a_directory_named_theme_toml_is_never_watched() {
    // `--theme` wins over `theme.toml` of the configuration directory,
    // which here is a directory. Were it watched, the look that finds it
    // gone would resolve the settings again.
    let inside = "/h/.config/kiri/theme.toml/entry";
    let sim = paged()
        .file("/t.toml", "max_width = 60\n")
        .file(inside, "")
        .remove(500, inside);
    let (warnings, opened) = ran(sim, "/t.toml");
    assert_eq!((warnings, opened), (Vec::new(), 1));
}

#[test]
fn a_configuration_file_that_is_a_pipe_is_not_read_again_for_a_theme_file() {
    // The configuration file is not watched, so nothing resolves the settings
    // again, whatever the theme's file does.
    let theme = "/h/.config/kiri/theme.toml";
    let sim = Sim::new(220, 5)
        .file("long.md", &long())
        .device("/dev/stdin", "toc = \"off\"\n")
        .resolves(
            Options::default(),
            Environment {
                kiri_config: Some("/dev/stdin".into()),
                ..user()
            },
        )
        .keys(8000, "q")
        .write(500, theme, "max_width = 70\n");
    let (warnings, opened) = ran(sim, "/dev/stdin");
    assert_eq!((warnings, opened), (Vec::new(), 1));
}

#[test]
fn a_theme_that_is_a_pipe_is_not_read_again_when_the_configuration_file_changes() {
    let options = themed("/dev/stdin");
    let sim = Sim::new(220, 5)
        .file("long.md", &long())
        .file("/c.toml", "toc = \"off\"\n")
        .device("/dev/stdin", "max_width = 60\n")
        .resolves(options, user())
        .keys(8000, "q")
        .write(500, "/c.toml", "toc = \"on\"\n");
    let (warnings, opened) = ran(sim, "/dev/stdin");
    assert_eq!((warnings, opened), (Vec::new(), 1));
}

#[test]
fn pressing_f_does_not_resolve_the_theme_again() {
    let sim = paged()
        .file("/t.toml", "max_width = 60\n")
        .write(500, "/t.toml", "max_width = 70\n")
        .keys(3000, "F");
    let (_, opened) = ran(sim, "/t.toml");
    assert_eq!(opened, 2);
}
