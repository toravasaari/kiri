//! The route: how the files that kiri is given are shown. One file, the
//! README of a directory, standard input or several files are opened, read
//! far enough to tell what they are, and shown in the pager as one stream,
//! or printed, each under a header that names it. A single file is the
//! special case of several, with no header, with reloading, following and
//! the warnings that name no file.
//!
//! `show_resolved` is the route, given the settings as `resolve.rs`
//! resolved them, `Resolved`, with whether reading mode was named, on or
//! off, which decides whether it is told when it cannot be shown, and the
//! resolver that resolves them again; `show_given` chooses between the
//! pager and print, and `Context`, `Run` and `Show` carry what they need.
//! `Asked` is what the command line asks for. What the files make of
//! `paging`, `diagrams` and `reading` is `Adjusted`, which `Run` and `Show`
//! carry beside the settings.
//! `show_document` shows a report that kiri writes itself, through the same
//! route as a file. The file a lone document was read from goes to the
//! session with how it looked, and with the stamps of its images, taken
//! before they load so that a file changed meanwhile counts.
//!
//! What does not belong here is a decision that needs no I/O, such as
//! whether a run pages, which is in `src/session/plan.rs`, nor the opening
//! of one file (`open.rs`), the printing (`print.rs`) or the pager's loop
//! (`pager.rs`).

use std::cell::{Cell, RefCell};
use std::io;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use crate::config::{Resolved, Settings};
use crate::images::Stamps;
use crate::present::adapter::Sending;
use crate::session::plan::{self, Route};
use crate::session::settings::{Follow, Paging};
use crate::session::sources::{SettingsFile, SourceFile};
use crate::typeset::caps::Capabilities;
use crate::typeset::diagnostic::Diagnostic;
use crate::typeset::input::Input;
use crate::typeset::inputs::Inputs;
use crate::typeset::model::Document;
use crate::typeset::reading::engine::Reading;
use crate::typeset::reading::page::Wide;

use super::adjusted::Adjusted;
use super::given::{Drawn, Given, Shown, drawn, given_from, load_given, measured, read_whole};
use super::loads::{Guard, part};
use super::open::{Content, STDIN, open};
use super::pager::{Opening, page_files};
use super::print::print_files;
use super::{Failure, Platform, tell};

/// What the command line asks the frontend for.
pub struct Asked<'a> {
    /// The files given; `-` is standard input.
    pub files: &'a [PathBuf],
    /// The input format `--format` names.
    pub format: Option<Input>,
    /// How the command line asks to follow, `Off` when it does not.
    pub follow: Follow,
}

/// What resolves the settings again, as the run resolved them at its start,
/// and the configuration file that is watched for a change.
pub(super) struct Resolver<'a> {
    pub(super) resolve: &'a dyn Fn() -> Resolved,
    /// The configuration file, when it may be read again: how it looked
    /// before it was read.
    pub(super) file: Option<SettingsFile>,
    /// The files of the theme that the first resolving gave, which are
    /// watched too.
    pub(super) themes: Vec<SettingsFile>,
}

impl<'a> Resolver<'a> {
    /// A resolver with no file of the settings to watch, for the simulated
    /// frontend.
    #[cfg(test)]
    pub(super) fn unwatched(resolve: &'a dyn Fn() -> Resolved) -> Self {
        Resolver {
            resolve,
            file: None,
            themes: Vec::new(),
        }
    }
}

/// Shows the files that `route` names with the settings `resolved`: one
/// file, the README of a directory, standard input, or several files, one
/// after another, each under a header that names it. A file that cannot be
/// shown is told about at its place among the others, which are still
/// shown; kiri then fails. One file has no header, and the pager reads it
/// again when it changes. `resolver` resolves the settings again, `None`
/// when they are not to be watched.
#[expect(clippy::too_many_lines)]
pub(super) fn show_resolved(
    platform: &dyn Platform,
    asked: &Asked,
    route: Route,
    resolved: Resolved,
    resolver: Option<Resolver>,
) -> Result<(), Failure> {
    let lone = route.is_alone();
    let paths: Vec<Option<&Path>> = match route {
        Route::Stdin => vec![None],
        _ => (asked.files.iter())
            .map(|path| Some(path.as_path()).filter(|path| *path != Path::new("-")))
            .collect(),
    };
    let mut opened = Vec::new();
    for path in paths {
        opened.push(match open(platform, asked.format, path) {
            // Nothing else is shown, so nothing is told before it.
            Err(error) if lone => return Err(error.into()),
            Ok(mut file) => {
                // Many image files may be given, more than kiri can keep
                // open, so a regular file is closed until it is shown.
                if let Content::Image { rest, .. } = &mut file.content
                    && !lone
                    && (file.file.as_deref()).is_some_and(|file| platform.is_file(file))
                {
                    *rest = None;
                }
                Ok(file)
            }
            Err(error) => Err((
                path.map_or_else(|| PathBuf::from(STDIN), Path::to_owned),
                error,
            )),
        });
    }
    let shown = || opened.iter().flatten();
    let files = plan::Files {
        route,
        images_only: shown().all(|file| matches!(file.content, Content::Image { .. })),
        reloadable: shown().any(|file| file.reloadable(platform)),
        text: shown().any(|file| file.input == Input::Text),
        plain: shown().all(|file| file.input.is_plain()),
    };
    let Resolved {
        warnings,
        settings,
        reading_named,
        theme_path: _,
    } = resolved;
    // A broken configuration file does not stop images; the documents are
    // not shown without it.
    let (documents, settings, broken) = match settings {
        Ok(settings) => (true, settings, None),
        Err((error, without)) => (false, without, Some(error)),
    };
    let adjusted = Adjusted::for_files(&settings, &files, reading_named);
    let context = Context::new(platform, asked.follow, reading_named, &settings, adjusted);
    let (caps, sending) = platform.capabilities(
        context.mode,
        context.width,
        settings.passthrough,
        settings.colors,
    );
    let caps = plan::on_page(caps, settings.paper);
    // The capabilities exist only now: sixel placed through tmux needs the
    // pager, so `auto` pages here, before `opens` is computed.
    let paging_asked = adjusted.paging;
    let adjusted = Adjusted {
        paging: plan::for_placed_sixel(
            paging_asked,
            files.route,
            &caps,
            settings.images,
            platform.reads_keys(),
        ),
        ..adjusted
    };
    // A reader who asked for the pager is told it does not open, as the
    // pager's own line says, though the alt text is printed for the sake of
    // the pictures.
    if paging_asked == Paging::Always
        && adjusted.paging == Paging::Never
        && platform.stdout_is_terminal()
        && caps.styling
    {
        tell(
            platform,
            "no terminal to read keys from, so the document is printed",
        );
    }
    let opens = plan::opens_surely(adjusted.paging, platform.stdout_is_terminal(), &caps);
    if plan::tells_warnings(&files, opens) {
        for warning in &warnings {
            tell(platform, warning);
        }
    }
    let failed = Cell::new(false);
    if let Some(error) = broken.filter(|_| !files.images_only) {
        told(platform, &failed, error);
    }
    let run = Run {
        context: &context,
        settings,
        adjusted,
        caps,
        sending,
        documents,
        lone,
        reading: true,
        failed: &failed,
        resolver,
        guard: RefCell::default(),
    };
    let mut given = Vec::new();
    for opened in opened {
        match opened {
            Ok(opened) => given.extend(given_from(&run, opened)?),
            Err((path, error)) => given.push(Given::failed(path, error)),
        }
    }
    show_given(run, given)
}

/// What shows the files, as `show_files` decides it.
pub(super) struct Run<'a> {
    pub(super) context: &'a Context<'a>,
    /// The settings as they were resolved. Whatever reads `paging`,
    /// `diagrams` or `reading` reads `adjusted`, not these.
    pub(super) settings: Settings,
    /// What the settings come to for these files.
    pub(super) adjusted: Adjusted,
    /// For the terminal, with the paper that was asked for.
    pub(super) caps: Capabilities,
    /// What the encoder sends by, with `caps` the terminal's profile.
    pub(super) sending: Sending,
    /// Whether documents are shown: the configuration file could be read.
    pub(super) documents: bool,
    /// Whether it is one file, shown on its own.
    pub(super) lone: bool,
    /// Whether to tell that reading mode is not shown.
    pub(super) reading: bool,
    /// A file that cannot be shown is noted here, and kiri then fails.
    pub(super) failed: &'a Cell<bool>,
    /// Resolves the settings again; `None` for a report, which does not
    /// watch them.
    pub(super) resolver: Option<Resolver<'a>>,
    /// Who catches the signals that would end kiri, from the first wait of
    /// the run: the one guard of it, which the opening of a PDF may take
    /// first.
    pub(super) guard: RefCell<Guard>,
}

/// How the files are shown, once their paging is set.
#[derive(Clone, Copy)]
pub(super) struct Show<'a> {
    pub(super) context: &'a Context<'a>,
    /// What the encoder sends by.
    pub(super) sending: &'a Sending,
    pub(super) settings: &'a Settings,
    pub(super) adjusted: Adjusted,
    pub(super) lone: bool,
    pub(super) failed: &'a Cell<bool>,
}

/// Tells why each file failed when every one did: an empty pager would only
/// wait. That the run has failed is the error.
fn told_all_failed(context: &Context, given: &[Given], failed: &Cell<bool>) -> Result<(), Failure> {
    if given.iter().all(Given::is_failed) {
        for given in given {
            if let Shown::Failed(error) = &given.shown {
                told(context.platform, failed, error.clone());
            }
        }
        if failed.get() {
            return Err(Failure::Told);
        }
    }
    Ok(())
}

/// Shows `given` as `run` says: in the pager as one stream when the paging
/// asks for it, and otherwise printed.
pub(super) fn show_given(run: Run, mut given: Vec<Given>) -> Result<(), Failure> {
    let Run {
        context,
        settings,
        adjusted,
        caps,
        sending,
        lone,
        reading,
        failed,
        ..
    } = run;
    let terminal = context.platform.stdout_is_terminal() && caps.styling;
    let paged = terminal && adjusted.paging != Paging::Never;
    // Printed for sure, sixel placed through tmux is not drawn: before
    // reading mode, the images and the warnings read the capabilities.
    let caps = plan::for_output(paged, caps);
    let opens = plan::opens_surely(adjusted.paging, terminal, &caps);
    // In the pager the files are one stream, which needs their images. They
    // are read now where the pager surely opens, and for a file on its own,
    // which has no length to decide by and is printed as it is read, an
    // animation as its first frame. Among several files only the sizes of
    // the image files are read, which is enough to decide whether the pager
    // opens, and the images are read near the view once it does.
    if paged {
        let still = plan::printing_still(caps.clone());
        given = (given.into_iter())
            .map(|given| match (opens, lone) {
                (true, true) => read_whole(context, &caps, given),
                (false, true) => read_whole(context, &still, given),
                (_, false) => measured(context, &caps, given),
            })
            .collect();
    }
    told_all_failed(context, &given, failed)?;
    // Before the images are read, so that a file changed meanwhile counts
    // as changed.
    let stamped = crate::session::loading::images_wanted(settings.images, &caps);
    let file = (given.first().filter(|_| lone))
        .and_then(|given| source_file(given, context.platform, stamped));
    // The documents' images load once the pager has opened.
    let later = paged && plan::may_load_later(adjusted.paging, settings.images, terminal, &caps);
    // Who catches the signals until the pager's screen does: the one guard
    // of the run, which lives on to the end when the files are printed.
    let mut guard = run.guard.into_inner();
    // Printed, an animation shows its first frame.
    let load_caps = match paged {
        true => caps.clone(),
        false => plan::printing_still(caps.clone()),
    };
    let mut images = load_given(
        context, &given, &settings, adjusted, &load_caps, !later, &mut guard,
    )?;
    for (number, file) in given.iter_mut().enumerate() {
        let fonts = &context.fonts;
        file.drawn = self::drawn(number, file, &mut images, &settings, adjusted, &caps, fonts);
    }
    // Only the shape of what is shown decides this, so it stays a mapping.
    // An image file is bare unread, as when it is printed, and read whole,
    // as for the pager; one that cannot be read has ended the run by now.
    // Only a file alone is asked about, so an image file that is only
    // measured, which is among several, needs no mention. A diagram drawn
    // is a document by now, and not bare.
    let bare = given.first().is_some_and(|given| {
        matches!(
            given.shown,
            Shown::AsIs(_) | Shown::Image { .. } | Shown::Read(_) | Shown::Diagram { .. }
        )
    });
    let asked = plan::tells_reading(
        context.reading && context.reading_named && reading,
        lone,
        bare,
        opens,
    );
    let reading_warning = plan::reading_warning(asked, &caps);
    if let Some(warning) = &reading_warning {
        tell(context.platform, warning);
    }
    let mut inputs = Inputs {
        images,
        theme: settings.theme.clone(),
        front_matter: settings.front_matter.style().unwrap_or_default(),
        headings: settings.headings.with_images(settings.images.shown()),
        table_rows: settings.table_rows,
        render_errors: settings.render_errors,
        hidden_characters: settings.hidden_characters,
        bidi: settings.bidi,
        diagram_panel: settings.diagram_background_panel,
        link_marks: settings.pdf_links,
        reading: plan::reading(context.reading, &caps).then(|| context.reading_mode()),
        zoom: context.zoom,
        fonts: Some(std::sync::Arc::clone(&context.fonts)),
        ..Inputs::new(caps)
    };
    let show = Show {
        context,
        sending: &sending,
        settings: &settings,
        adjusted,
        lone,
        failed,
    };
    if paged {
        let opening = Opening {
            later,
            reading_warning,
            file,
            guard,
            resolver: run.resolver,
        };
        page_files(&show, given, &mut inputs, opening)?;
    } else {
        print_files(&show, given, &mut inputs, &mut guard)?;
    }
    match failed.get() {
        true => Err(Failure::Told),
        false => Ok(()),
    }
}

/// The file `given` is read from, when it is a document alone read from a
/// regular file, with how the file looked when it was read, which the
/// session has to read it again; with its images' stamps, taken now when
/// `stamped`, which is when the run shows images: with none shown there is
/// nothing to load again, and no stamp to move.
pub(super) fn source_file(
    given: &Given,
    platform: &dyn Platform,
    stamped: bool,
) -> Option<(SourceFile, Stamps)> {
    let (input, look) = given.reload?;
    let (Shown::Document { document, .. }, Some(path)) = (&given.shown, given.file.clone()) else {
        return None;
    };
    let stamps = match stamped {
        true => Stamps::of(&[part(document, Some(&path), 0)], &|path| {
            platform.look(path)
        }),
        false => Stamps::default(),
    };
    Some((SourceFile { path, input, look }, stamps))
}

/// `warning` about the file `name`, as told: named among several files.
pub(super) fn told_line(lone: bool, name: &str, warning: Diagnostic) -> Diagnostic {
    match lone {
        true => warning,
        false => warning.in_file(name),
    }
}

/// What writing the output came to: a closed pipe (kiri *.md | head) takes
/// no more, which is no failure.
pub fn shown(result: io::Result<()>) -> Result<(), Failure> {
    match result {
        Err(error) if error.kind() == io::ErrorKind::BrokenPipe => Ok(()),
        Err(error) => Err(Failure::Error(error.to_string())),
        Ok(()) => Ok(()),
    }
}

/// Tells `error`, with which kiri is to fail, as `failed` then holds.
pub(super) fn told(platform: &dyn Platform, failed: &Cell<bool>, error: String) {
    tell(platform, error);
    failed.set(true);
}

/// Tells `drawn`, after its diagram file is shown, and notes in `failed`
/// whether kiri is to fail for it.
pub(super) fn tell_drawn(platform: &dyn Platform, drawn: &Drawn, failed: &Cell<bool>) {
    match drawn {
        Drawn::Failed(error) => told(platform, failed, error.to_string()),
        Drawn::Told => failed.set(true),
        Drawn::Hint(hint) => tell(platform, hint),
        Drawn::Done => {}
    }
}

/// What a run of kiri takes from its command line and its environment
/// below `show_files`, resolved.
pub(super) struct Context<'a> {
    /// The files, streams, environment and terminal it works with.
    pub(super) platform: &'a dyn Platform,
    pub(super) mode: crate::term::Mode,
    /// The width in cells that `--width` asks for.
    pub(super) width: Option<u16>,
    /// The largest image file to read, in bytes.
    pub(super) max_file_size: u64,
    /// How the command line asks to follow the file, so that the pager
    /// says when there is nothing to follow.
    pub(super) follow: Follow,
    /// Whether reading mode is on.
    pub(super) reading: bool,
    /// Whether reading mode was asked for by name, on or off, so that it is
    /// told when it is on and cannot be shown.
    pub(super) reading_named: bool,
    /// What becomes of code blocks and tables wider than reading mode's
    /// area in the pager, as `--wide` says.
    pub(super) wide: Wide,
    /// Whether reading mode starts headings on whole rows, as
    /// `snap_to_rows` says.
    pub(super) snap: bool,
    /// The zoom the run starts with, in whole percent, as `--zoom` says.
    pub(super) zoom: u16,
    /// Whether animated image files are read with all their frames.
    pub(super) animated: bool,
    /// The fonts of the text in SVG image files and in reading mode: the
    /// platform's, which load once for the run, when the first text needs
    /// them. An SVG file is measured and then read.
    pub(super) fonts: std::sync::Arc<crate::typeset::fonts::Fonts>,
}

impl<'a> Context<'a> {
    pub(super) fn new(
        platform: &'a dyn Platform,
        follow: Follow,
        reading_named: bool,
        settings: &Settings,
        adjusted: Adjusted,
    ) -> Self {
        Context {
            platform,
            mode: settings.mode,
            width: settings.width,
            max_file_size: settings.max_image_size.0 * crate::images::MB,
            follow,
            reading: adjusted.reading,
            reading_named,
            wide: settings.wide,
            snap: settings.snap_to_rows,
            zoom: settings.zoom.0,
            animated: true,
            fonts: platform.fonts(),
        }
    }

    /// Reading mode in the run's fonts, which load when text is first laid
    /// out in them, as `M` in the pager turns it on.
    pub(super) fn reading_mode(&self) -> Reading {
        Reading {
            pictures: Default::default(),
            glyphs: Default::default(),
            fonts: Rc::new(crate::typeset::reading::Fonts::new(std::sync::Arc::clone(
                &self.fonts,
            ))),
            wide: self.wide,
            snap: self.snap,
        }
    }
}

/// Shows `document`, called `name`, as a report that kiri writes itself
/// is shown, not a file: on its own, with nothing to read again. It starts
/// in reading mode only when `reading_named` and the setting is on.
#[expect(clippy::too_many_arguments)]
pub fn show_document(
    platform: &dyn Platform,
    follow: Follow,
    reading_named: bool,
    name: &str,
    document: Document,
    settings: Settings,
    paging: Paging,
    (caps, sending): (Capabilities, Sending),
) -> Result<(), Failure> {
    // A report is text to copy from: reading mode only when it was asked
    // for by name; `M` in the pager still turns it on.
    let adjusted = Adjusted::for_report(&settings, paging, reading_named);
    let shown = Shown::Document {
        document,
        images: true,
    };
    let given = Given::new(name.to_owned(), PathBuf::from(name), shown);
    let context = Context::new(platform, follow, reading_named, &settings, adjusted);
    let failed = Cell::new(false);
    let run = Run {
        context: &context,
        caps: plan::on_page(caps, settings.paper),
        sending,
        settings,
        adjusted,
        documents: true,
        lone: true,
        reading: false,
        failed: &failed,
        resolver: None,
        guard: RefCell::default(),
    };
    show_given(run, vec![given])
}
