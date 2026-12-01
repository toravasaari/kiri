//! The configuration file is watched while the pager is open: when it
//! changes on the simulated disk, the settings are resolved again through
//! the platform, as the run resolved them at its start. A path that is not a
//! regular file, such as standard input, is never read again.

use super::long;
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
    Sim::new(100, 5)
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
