//! How the frontends resolve the settings: through the platform, which
//! reads the configuration file and the theme, at the start and again when
//! the file changes. `show_files` takes the options of the command line and
//! does it before the files are opened, so that a configuration file that is
//! standard input is read first; `reader` is what the platform gives the
//! resolving to read the disk with, `checked` compares a new resolving
//! with the settings in effect, and `theme_files` says which files of the
//! theme the pager watches.
//!
//! What does not belong here is the route, which is in `route.rs`, nor
//! what the settings are and how they are chosen, which is in
//! `src/config/`.

use std::io::Read;
use std::path::{Path, PathBuf};

use crate::config::{Options, Resolved, Settings, resolve_for_run};
use crate::session::plan::Route;
use crate::session::settings::Checked;
use crate::session::sources::SettingsFile;

use super::route::{Resolver, show_resolved};
use super::{Asked, Failure, Platform};

/// What resolving the settings reads from the disk, through `platform`: the
/// text of a file, whether a path is a file or is there at all (`look`), and
/// a directory's entries.
pub fn reader(platform: &dyn Platform) -> crate::config::Reader<'_> {
    crate::config::Reader {
        read: Box::new(|path| {
            let mut text = String::new();
            platform.open(path)?.read_to_string(&mut text)?;
            Ok(text)
        }),
        is_file: Box::new(|path| platform.is_file(path)),
        exists: Box::new(|path| platform.look(path).is_ok()),
        list: Box::new(|path| platform.list_dir(path)),
    }
}

/// [`reader`] for resolving again while the pager runs: a pipe or a device
/// that has taken a file's place is refused before it is opened, as to open a
/// pipe waits for a writer. What the run was given at its start is read as it
/// is, a pipe included.
fn reader_again(platform: &dyn Platform) -> crate::config::Reader<'_> {
    let mut first = reader(platform);
    let read = first.read;
    first.read = Box::new(move |path| {
        if platform.look(path).is_ok() && !platform.is_file(path) {
            return Err(std::io::Error::other("not a regular file"));
        }
        read(path)
    });
    first
}

/// Shows the files that `route` names, with the settings that `options` and
/// the platform's environment and files resolve to, as `show_resolved`
/// shows them.
pub fn show_files(
    platform: &dyn Platform,
    asked: &Asked,
    route: Route,
    options: &Options,
) -> Result<(), Failure> {
    let resolve = || resolve_for_run(options, platform.environment(), &reader(platform));
    // Looked at before it is read, so that a change made meanwhile counts.
    let file = settings_file(platform);
    let resolved = resolve();
    let themes = theme_files(platform, resolved.theme_path.as_deref(), &[]);
    // Resolving again reads the configuration file and the theme's file
    // again. When either is there but is not a regular file, such as
    // standard input or a pipe, nothing is watched, so that it is not read
    // twice.
    let config = crate::config::file(platform.environment());
    let theme = resolved.theme_path.as_deref();
    let readable = (config.is_none() || file.is_some())
        && theme.is_none_or(|theme| themes.iter().any(|file| file.path == theme));
    let (file, themes) = match readable {
        true => (file, themes),
        false => (None, Vec::new()),
    };
    let again = || resolve_for_run(options, platform.environment(), &reader_again(platform));
    let resolver = Resolver {
        resolve: &again,
        file,
        themes,
    };
    show_resolved(platform, asked, route, resolved, Some(resolver))
}

/// The configuration file as the pager watches it, with how it looks now.
fn settings_file(platform: &dyn Platform) -> Option<SettingsFile> {
    let path = crate::config::file(platform.environment())?.path;
    watched(platform, path)
}

/// The files of the theme as the pager watches them: the path the settings
/// resolved the theme to, `theme`, if it has a file, and `theme.toml` of the
/// configuration directory, which a theme chosen later may come to be. A file
/// that is watched already, in `kept`, keeps the look it had; the others are
/// looked at now. A theme by name that is not in the themes directory is not
/// watched, though a file made there would change what the name resolves to.
pub(super) fn theme_files(
    platform: &dyn Platform,
    theme: Option<&Path>,
    kept: &[SettingsFile],
) -> Vec<SettingsFile> {
    let default = crate::config::directory(platform.environment());
    let default = default.map(|directory| directory.value.join("theme.toml"));
    let mut paths: Vec<PathBuf> = theme.map(Path::to_owned).into_iter().collect();
    paths.extend(default.filter(|default| Some(default.as_path()) != theme));
    let watch = |path: PathBuf| match kept.iter().find(|file| file.path == path) {
        Some(file) => Some(file.clone()),
        None => watched(platform, path),
    };
    paths.into_iter().filter_map(watch).collect()
}

/// `path` as the pager watches a file of the settings, with how it looks
/// now: only a path that is a regular file or is not there. Standard input,
/// a pipe, a device or a directory is not read twice.
fn watched(platform: &dyn Platform, path: PathBuf) -> Option<SettingsFile> {
    let look = platform.look(&path).ok();
    (platform.is_file(&path) || look.is_none()).then_some(SettingsFile { path, look })
}

/// Resolves the settings again with `resolve`, and compares them with
/// `in_effect`, the settings the run works by: by key, the settings that
/// differ. A configuration that cannot be resolved is as broken as it was
/// at the start, and the settings in effect stay. The theme's file, if it
/// has one, comes with it.
pub(super) fn checked(
    resolve: &dyn Fn() -> Resolved,
    in_effect: &Settings,
) -> (Checked, Option<PathBuf>) {
    let resolved = resolve();
    let checked = match resolved.settings {
        Ok(settings) => Checked::Changes(in_effect.differences(&settings)),
        Err((error, _)) => Checked::Broken(error),
    };
    (checked, resolved.theme_path)
}
