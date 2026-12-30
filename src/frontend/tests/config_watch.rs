//! The configuration file is watched while the pager is open: when it
//! changes on the simulated disk, the settings are resolved again through
//! the platform, as the run resolved them at its start. A path that is not a
//! regular file, such as standard input, is never read again.

use super::{last_frame, long};
use crate::config::{Environment, Options};
use crate::frontend::sim::Sim;

/// A run whose configuration file `/c.toml` names `KIRI_CONFIG`.
fn named() -> Environment {
    Environment {
        home: Some("/h".into()),
        kiri_config: Some("/c.toml".into()),
        ..Environment::default()
    }
}

/// A run with the configuration file kiri looks for when none is named.
fn unnamed() -> Environment {
    Environment {
        home: Some("/h".into()),
        ..Environment::default()
    }
}

/// The pager on `long.md`, which is longer than the window, in a run of
/// `env`, quitting at 8 s.
fn paged(env: Environment) -> Sim {
    Sim::new(220, 5)
        .file("long.md", &long())
        .resolves(Options::default(), env)
        .keys(8000, "q")
}

/// How many times `path` was opened, by the run and by the pager after.
fn opened(sim: Sim, path: &str) -> usize {
    let ran = sim.kiri(&["long.md"]).quiet();
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    ran.opened
        .iter()
        .filter(|(opened, _)| opened == path)
        .count()
}

#[test]
fn a_configuration_file_that_changes_is_resolved_again() {
    let sim =
        paged(named())
            .file("/c.toml", "toc = \"off\"\n")
            .write(500, "/c.toml", "toc = \"on\"\n");
    // Once at the start, and once for the change.
    assert_eq!(opened(sim, "/c.toml"), 2);
}

#[test]
fn a_configuration_file_that_does_not_change_is_read_once() {
    let sim = paged(named()).file("/c.toml", "toc = \"off\"\n");
    assert_eq!(opened(sim, "/c.toml"), 1);
}

#[test]
fn a_change_is_resolved_once_however_long_the_file_stays_as_it_is() {
    let sim =
        paged(named())
            .file("/c.toml", "toc = \"off\"\n")
            .write(500, "/c.toml", "toc = \"on\"\n");
    assert_eq!(opened(sim, "/c.toml"), 2);
    let sim = paged(named())
        .file("/c.toml", "toc = \"off\"\n")
        .write(500, "/c.toml", "toc = \"on\"\n")
        .write(2500, "/c.toml", "toc = \"auto\"\n");
    assert_eq!(opened(sim, "/c.toml"), 3);
}

#[test]
fn a_file_that_is_not_there_at_the_start_is_resolved_again_when_it_appears() {
    let path = "/h/.config/kiri/config.toml";
    let sim = paged(unnamed());
    // The start looks for it, and finds nothing.
    assert_eq!(opened(sim, path), 1);
    let sim = paged(unnamed()).write(500, path, "toc = \"on\"\n");
    assert_eq!(opened(sim, path), 2);
}

#[test]
fn standard_input_and_a_pipe_are_never_read_again() {
    let sim = paged(Environment {
        kiri_config: Some("/dev/stdin".into()),
        ..named()
    })
    .device("/dev/stdin", "toc = \"off\"\n")
    .write(500, "/dev/stdin", "toc = \"on\"\n");
    assert_eq!(opened(sim, "/dev/stdin"), 1);
}

/// What the warning line of the pager says once the file changed: the text
/// of the last frame that has a warning line.
fn warned(sim: Sim) -> Vec<String> {
    let ran = sim.kiri(&["long.md"]).quiet();
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    let warnings = ran
        .texts()
        .into_iter()
        .filter(|text| text.contains('\u{26a0}'));
    warnings.collect()
}

/// The text a change of `keys` is told by.
fn told(keys: &str, takes: &str) -> String {
    format!("\u{26a0} settings: {keys} changed; {takes} effect when kiri is started again")
}

#[test]
fn a_changed_key_is_told_above_the_status_line() {
    let sim =
        paged(named())
            .file("/c.toml", "toc = \"off\"\n")
            .write(500, "/c.toml", "toc = \"on\"\n");
    let warnings = warned(sim);
    assert!(!warnings.is_empty(), "nothing was told");
    let text = told("toc", "it takes");
    assert!(
        warnings.iter().any(|warning| warning.contains(&text)),
        "{warnings:?}"
    );
}

#[test]
fn the_keys_of_every_class_are_told_in_the_order_of_the_registry() {
    // `paging` is read once and `width` lays the document out again: both
    // wait for the next start for now.
    let sim = paged(named()).file("/c.toml", "toc = \"off\"\n").write(
        500,
        "/c.toml",
        "paging = \"always\"\nwidth = 70\ntoc = \"off\"\n",
    );
    let warnings = warned(sim);
    let text = told("width, paging", "they take");
    assert!(
        warnings.iter().any(|warning| warning.contains(&text)),
        "{warnings:?}"
    );
}

#[test]
fn a_change_that_changes_no_key_shows_nothing() {
    let sim = paged(named()).file("/c.toml", "toc = \"off\"\n").write(
        500,
        "/c.toml",
        "# a comment\ntoc = \"off\"\n",
    );
    assert_eq!(warned(sim), Vec::<String>::new());
}

#[test]
fn a_second_change_tells_every_key_that_differs_from_what_is_in_effect() {
    let sim = paged(named())
        .file("/c.toml", "toc = \"off\"\n")
        .write(500, "/c.toml", "toc = \"on\"\n")
        .write(3500, "/c.toml", "toc = \"on\"\nmouse = false\n");
    let warnings = warned(sim);
    // The first change is told, and then the second tells the key of the
    // first again, with its own.
    let first = told("toc", "it takes");
    let second = told("toc, mouse", "they take");
    assert!(
        warnings.iter().any(|warning| warning.contains(&first)),
        "{warnings:?}"
    );
    let last = warnings.last().unwrap();
    assert!(last.contains(&second) && !last.contains(&first), "{last}");
}

/// Whether a warning of `warnings` has `text` in it.
fn has(warnings: &[String], text: &str) -> bool {
    warnings.iter().any(|warning| warning.contains(text))
}

#[test]
fn a_file_that_does_not_read_is_told_as_at_the_start_and_the_settings_in_effect_stay() {
    let sim = paged(named()).file("/c.toml", "toc = \"off\"\n").write(
        500,
        "/c.toml",
        "toc = \"sometimes\"\n",
    );
    let warnings = warned(sim);
    let error = "\u{26a0} settings: left as they are; /c.toml: TOML parse error at line 1, column 7: \
                 unknown variant `sometimes`, expected one of `auto`, `on`, `off`";
    assert!(has(&warnings, error), "{warnings:?}");
    // It was told once, the one line of the error.
    assert!(!has(&warnings, "changed;"), "{warnings:?}");
}

#[test]
fn a_file_mended_to_what_it_was_at_the_start_tells_no_key() {
    let sim = paged(named())
        .file("/c.toml", "toc = \"off\"\n")
        .write(500, "/c.toml", "toc = \"sometimes\"\n")
        .write(3500, "/c.toml", "# mended\ntoc = \"off\"\n");
    let warnings = warned(sim);
    assert!(has(&warnings, "left as they are"), "{warnings:?}");
    // The settings in effect stayed the ones of the start, so mending the
    // file changes no key of them.
    assert!(!has(&warnings, "changed;"), "{warnings:?}");
}

#[test]
fn a_file_that_is_removed_for_good_is_a_change_to_the_defaults() {
    let path = "/h/.config/kiri/config.toml";
    let sim = paged(unnamed())
        .file(path, "toc = \"off\"\n")
        .remove(500, path);
    let warnings = warned(sim);
    assert!(has(&warnings, &told("toc", "it takes")), "{warnings:?}");
}

#[test]
fn a_named_file_that_is_removed_is_told_as_at_the_start() {
    let sim = paged(named())
        .file("/c.toml", "toc = \"off\"\n")
        .remove(500, "/c.toml");
    let warnings = warned(sim);
    let error = "settings: left as they are; /c.toml: No such file or directory";
    assert!(has(&warnings, error), "{warnings:?}");
}

#[test]
fn an_editor_that_saves_in_two_parts_is_read_once_for_the_new_file() {
    let path = "/h/.config/kiri/config.toml";
    // The file is removed, and a second later the new one is there: the
    // look that finds it missing is not a change to read, as a look that
    // finds half a file is not.
    let sim = paged(unnamed())
        .file(path, "toc = \"off\"\n")
        .remove(1500, path)
        .write(2500, path, "toc = \"on\"\n");
    let ran = sim.kiri(&["long.md"]).quiet();
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    let opened = ran.opened.iter().filter(|(opened, _)| opened == path);
    // At the start, and once for the new file.
    assert_eq!(opened.count(), 2, "{:?}", ran.opened);
    let warnings: Vec<String> = ran.texts();
    assert!(has(&warnings, &told("toc", "it takes")), "{warnings:?}");
    assert!(!has(&warnings, "left as they are"), "{warnings:?}");
}

#[test]
fn a_file_that_comes_back_as_it_was_before_it_is_read_is_no_change() {
    let path = "/h/.config/kiri/config.toml";
    let sim = paged(unnamed())
        .file(path, "toc = \"off\"\n")
        .remove(1500, path)
        .write(2500, path, "toc = \"off\"\n");
    // The same text, written at another time: it counts as a change, which
    // is read, and compares equal: nothing is told.
    assert_eq!(warned(sim), Vec::<String>::new());
}

#[test]
fn a_change_told_is_taken_back_when_a_new_file_changes_no_key() {
    let sim = paged(named())
        .file("/c.toml", "toc = \"off\"\n")
        .write(500, "/c.toml", "toc = \"on\"\n")
        .write(3500, "/c.toml", "# back\ntoc = \"off\"\n");
    let (last, ever) = last_frame(sim, "long.md");
    assert!(ever, "the change was never told");
    assert!(!last.contains('\u{26a0}'), "the warning stayed: {last}");
}

#[test]
fn a_file_that_did_not_read_is_taken_back_when_it_is_mended() {
    let sim = paged(named())
        .file("/c.toml", "toc = \"off\"\n")
        .write(500, "/c.toml", "toc = \"sometimes\"\n")
        .write(3500, "/c.toml", "# mended\ntoc = \"off\"\n");
    let (last, ever) = last_frame(sim, "long.md");
    assert!(ever, "the error was never told");
    assert!(!last.contains('\u{26a0}'), "the warning stayed: {last}");
}

#[test]
fn a_file_put_back_exactly_as_at_the_start_takes_the_warning_back() {
    // The same look as at the start (the time and the length): a change
    // told, and then the file as it was.
    let sim = paged(named())
        .file("/c.toml", "toc = \"off\"\n")
        .write_keeping_time(500, "/c.toml", "toc = \"on\"\n")
        .write_keeping_time(3500, "/c.toml", "toc = \"off\"\n");
    let (last, ever) = last_frame(sim, "long.md");
    assert!(ever, "the change was never told");
    assert!(!last.contains('\u{26a0}'), "the warning stayed: {last}");
}

#[test]
fn pressing_f_does_not_resolve_the_settings_again() {
    // The change at 500 ms is resolved; `F` at 3 s changes the way of
    // following and nothing about the file.
    let write = |sim: Sim| sim.file("/c.toml", "toc = \"off\"\n");
    let sim = write(paged(named())).write(500, "/c.toml", "toc = \"on\"\n");
    assert_eq!(opened(sim.keys(3000, "F"), "/c.toml"), 2);
    let sim = write(paged(named())).write(500, "/c.toml", "toc = \"on\"\n");
    assert_eq!(opened(sim.keys(3000, "F").keys(4000, "F"), "/c.toml"), 2);
}

#[test]
fn a_pipe_that_takes_the_place_of_the_configuration_file_is_not_read() {
    // To open a pipe that nobody writes to would wait for ever.
    let sim = paged(named())
        .file("/c.toml", "toc = \"off\"\n")
        .device("/pipe", "toc = \"on\"\n")
        .rename(500, "/pipe", "/c.toml");
    let ran = sim.kiri(&["long.md"]).quiet();
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    let opened = ran.opened.iter().filter(|(path, _)| path == "/c.toml");
    assert_eq!(opened.count(), 1);
    let texts = ran.texts();
    assert!(
        texts.iter().any(|text| text.contains("not a regular file")),
        "{texts:?}"
    );
}
