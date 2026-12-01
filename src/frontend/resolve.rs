//! How the frontends resolve the settings: through the platform, which
//! reads the configuration file and the theme. `show_files` takes the
//! options of the command line and does it before the files are opened, so
//! that a configuration file that is standard input is read first; `reader`
//! is what the platform gives the resolving to read the disk with.
//!
//! What does not belong here is the route, which is in `route.rs`, nor
//! what the settings are and how they are chosen, which is in
//! `src/config/`.

use std::io::Read;

use crate::config::{Options, resolve_for_run};
use crate::session::plan::Route;

use super::route::show_resolved;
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
    show_resolved(platform, asked, route, resolve(), Some(&resolve))
}
