//! How the frontends resolve the settings: through the platform, which
//! reads the configuration file and the theme, at the start and again when
//! the file changes. `show_files` takes the options of the command line and
//! does it before the files are opened, so that a configuration file that is
//! standard input is read first; `reader` is what the platform gives the
//! resolving to read the disk with, and `checked` compares a new resolving
//! with the settings in effect.
//!
//! What does not belong here is the route, which is in `route.rs`, nor
//! what the settings are and how they are chosen, which is in
//! `src/config/`.

use std::io::Read;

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
    let resolver = Resolver {
        resolve: &resolve,
        file,
    };
    show_resolved(platform, asked, route, resolve(), Some(resolver))
}

/// The configuration file as the pager watches it, with how it looks now:
/// only a path that is a regular file or is not there. Standard input, a
/// pipe or a device named by `KIRI_CONFIG` is not read twice.
fn settings_file(platform: &dyn Platform) -> Option<SettingsFile> {
    let path = crate::config::file(platform.environment())?.path;
    let look = platform.look(&path).ok();
    (platform.is_file(&path) || look.is_none()).then_some(SettingsFile { path, look })
}

/// Resolves the settings again with `resolve`, and compares them with
/// `in_effect`, the settings the run works by: by key, the settings that
/// differ. A configuration that cannot be resolved is as broken as it was
/// at the start, and the settings in effect stay.
pub(super) fn checked(resolve: &dyn Fn() -> Resolved, in_effect: &Settings) -> Checked {
    match resolve().settings {
        Ok(settings) => Checked::Changes(in_effect.differences(&settings)),
        Err((error, _)) => Checked::Broken(error),
    }
}
