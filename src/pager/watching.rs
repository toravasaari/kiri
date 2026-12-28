//! The pager's side of what the session watches: the loop looks at the
//! watched files and passes the step what it found.
//!
//! The session says what is watched (`Session::watches`, in
//! `src/session/sources.rs`), the `Watcher` in `Origin` decides which
//! watches are due, and the platform's files look at them. The image files
//! of a followed document are listed here and not by the session, which
//! may not use `src/images/`: the files know them, as the stamps of a
//! reload (`SourceFiles::images`), and their watches follow the list
//! after the session's. What a look found is decided in the step
//! (`src/session/step.rs`). The watches that left the list are also
//! forgotten in the step's debounce, as the `Watcher` forgets them,
//! because the step does not see the list.
//!
//! The configuration file is a watch of the session's (`Watched::Settings`),
//! always, once a second. The theme's files are listed here, as the image
//! files are, beside the session's watches (`Watched::Theme`), once a
//! second: the path the latest resolving of the settings gave the theme, and
//! `theme.toml` of the configuration directory. When the step finds that one
//! of them changed, it asks for `Effect::CheckSettings`, and `check_settings`
//! has the frontend's `SettingsCheck` resolve the settings again and
//! compare them with those in effect, and takes the theme's files from it.

use std::time::Duration;

use super::Origin;
use crate::load::watch::SourceFiles;
use crate::session::settings::Checked;
use crate::session::sources::{SETTINGS_EVERY, Session, SettingsFile, Watch, Watched};
use crate::session::state::POLL;
use crate::session::step::{Msg, Pager};

/// Looks at the watches of the session that are due, and gives what the
/// looks found, as the message the step takes them in. A pager with no
/// files behind its sources finds nothing: it has no watches either.
pub(super) fn poll(pager: &mut Pager, source: &mut Origin, session: &Session) -> Msg {
    let view = pager.state.document().view;
    let following = pager.state.follow.on();
    let mut watches = session.watches(view, following);
    if let (true, Some(files)) = (following, source.files.as_deref()) {
        let document = session.reread(view).map(|job| job.document);
        watches.extend(document.into_iter().flat_map(|at| images(files, at, POLL)));
    }
    let themes = source.settings.iter().flat_map(|settings| &settings.themes);
    watches.extend(themes.map(theme));
    pager.state.polls.keep(&watches);
    // A PDF that is half written cannot be opened, and trying ends the
    // worker that draws the pages shown.
    let pdfs = session.sources_of(view).into_iter();
    let pdfs = pdfs.filter(|source| source.is_pdf());
    let pdfs = pdfs.map(|source| Watched::Source(source.id()));
    pager.state.polls.read_only_whole(pdfs.collect());
    let mut files = source.files.as_deref_mut();
    let looks = (source.watcher).due(&watches, pager.now(), |path| match files.as_mut() {
        Some(files) => files.look(path),
        None => Err("no file to look at".to_owned()),
    });
    Msg::Changed(looks)
}

/// Resolves the settings again, given the theme's files watched now: what it
/// found, and the files of the theme to watch.
type Check<'a> = Box<dyn FnMut(&[SettingsFile]) -> (Checked, Vec<SettingsFile>) + 'a>;

/// What the pager resolves the settings again with, and the theme's files
/// it watches.
pub struct SettingsCheck<'a> {
    /// Resolves the settings again, as what is given to the pager does, and
    /// compares them with those in effect: it gives `Checked`, which is what
    /// [`Effect::CheckSettings`](crate::session::step::Effect) asks for, and
    /// the files of the theme that the new resolving gives. It is given the
    /// files watched now, `themes`, which keep their look.
    pub check: Check<'a>,
    /// The files of the theme that are watched: those of the resolving the
    /// run started with, and then those of the latest.
    pub themes: Vec<SettingsFile>,
}

/// What resolving the settings again found: nothing, where there is nothing
/// to resolve them with. The theme's files watched are those of the latest
/// resolving.
pub(super) fn check_settings(source: &mut Origin) -> Msg {
    let Some(settings) = source.settings.as_mut() else {
        return Msg::Settings(Checked::Changes(Vec::new()));
    };
    let (checked, themes) = (settings.check)(&settings.themes);
    settings.themes = themes;
    Msg::Settings(checked)
}

/// The watch of a file of the theme.
fn theme(file: &SettingsFile) -> Watch {
    Watch {
        what: Watched::Theme(file.path.clone()),
        path: file.path.clone(),
        every: SETTINGS_EVERY,
        since: file.look,
    }
}

/// The watches of the image files of the document numbered `document`, one
/// for each file, looked at every `every` since it was loaded.
fn images(files: &dyn SourceFiles, document: usize, every: Duration) -> Vec<Watch> {
    let watch = |(path, since): (std::path::PathBuf, _)| Watch {
        what: Watched::Image(path.clone()),
        path,
        every,
        since,
    };
    files.images(document).into_iter().map(watch).collect()
}
