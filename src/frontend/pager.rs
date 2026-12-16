//! Showing the files in the pager as one stream. The documents, errors and
//! warnings of the files given are gathered, the images load first or in the
//! background, and the pager's loop runs on the terminal's screen. Where the
//! pager does not open, the files are printed after all.
//!
//! This is the interactive frontend. `Screen` is the trait of the pager's
//! screen, which the platform opens, and `page_files` gathers the files
//! into one stream, loads their images first or in the background and runs
//! the pager's loop on the terminal's screen. The `PlatformFiles` it gives
//! the loop read again a lone file, and open the file a link names, from any
//! document.
//!
//! What does not belong here is the loop itself (`src/pager/`) or what a
//! key does (`src/session/`).

use std::cell::{Cell, RefCell};
use std::io::{self, Write};
use std::time::{Duration, Instant};

use crate::images::{Format, ImageKey, Images, Loads, Part, Placeholder, Stamps};
use crate::load::watch::SourceFiles;
use crate::pager::{SettingsCheck, Terminal};
use crate::present::output::Page;
use crate::present::scene::Scene;
use crate::session::loading::images_wanted;
use crate::session::plan::{self, Load};
use crate::session::settings::{PagerSettings, Paging};
use crate::session::sources::{Session, SettingsFile, SourceFile};
use crate::term::WindowSize;
use crate::typeset::caps::Capabilities;
use crate::typeset::diagnostic::Diagnostic;
use crate::typeset::driver::Content;
use crate::typeset::inputs::Inputs;
use crate::typeset::model::{Block, Document};
use crate::typeset::style::Line;

use super::given::{Given, Shown, image_file};
use super::loads::{
    Guard, PlatformFiles, ROWS_UNLOADED, close_programs, decode_noted, finish_loading, load_parts,
    loading, part, planned_parts, read_image_file, surely_paged, wait_or_skip, waiting,
    without_path,
};
use super::open::image_reader;
use super::print::{Held, print_alone};
use super::resolve::{checked, theme_files};
use super::route::{Context, Resolver, Show, tell_drawn, told, told_line};
use super::{Failure, Platform, shown, tell};

/// What the platform runs once as its screen opens.
pub type Callback<'a> = Box<dyn FnOnce() + 'a>;

/// The pager's screen: a [`crate::pager::Terminal`], with its clock, that
/// is left at the end.
pub trait Screen: crate::pager::Terminal {
    /// Leaves the screen and restores the terminal, runs `after`, and then
    /// ends kiri with a signal that asked it to end, if one came.
    fn close_then(self: Box<Self>, after: Box<dyn FnOnce() + '_>);
}

impl<W: Write> Screen for crate::term::Screen<W> {
    fn close_then(self: Box<Self>, after: Box<dyn FnOnce() + '_>) {
        (*self).close_then(after);
    }
}

/// The pager's loop takes a terminal of a size it knows; the screen the
/// platform opens is behind a box.
impl Terminal for Box<dyn Screen + '_> {
    fn size(&self) -> Option<WindowSize> {
        (**self).size()
    }

    fn read(&mut self, timeout: Duration) -> io::Result<Vec<u8>> {
        (**self).read(timeout)
    }

    fn moved(&mut self) -> bool {
        (**self).moved()
    }

    fn now(&self) -> Instant {
        (**self).now()
    }

    fn drew(&mut self, scene: &Scene<'_>, rows: &dyn Fn(&Line) -> u8) {
        (**self).drew(scene, rows);
    }
}

/// Ends the pager: stops what `loads` still load, leaves `screen` and
/// restores the terminal, and then waits for the programs that drew them to
/// end, with a line on standard error, a terminal, while that takes more
/// than a second. The one place where the loads stop when the pager quits;
/// the loop only stops them before it deletes the images.
pub(super) fn close(platform: &dyn Platform, screen: Box<dyn Screen + '_>, loads: &mut Loads) {
    loads.halt();
    screen.close_then(Box::new(|| close_programs(platform, loads)));
}

/// What is left to decide when the pager opens.
pub(super) struct Opening<'a> {
    /// Whether the documents' images load once the pager has opened.
    pub(super) later: bool,
    pub(super) reading_warning: Option<Diagnostic>,
    /// The file the document is read from, with the stamps of its images,
    /// when the pager can read it again.
    pub(super) file: Option<(SourceFile, Stamps)>,
    /// Who catches the signals until the pager's screen does.
    pub(super) guard: Guard,
    /// What resolves the settings again, when the pager watches them.
    pub(super) resolver: Option<Resolver<'a>>,
}

/// An image file in the stream that is not read yet: only its size is known
/// to the layout, which is all that tells whether the pager opens.
struct Deferred {
    /// Its number among the files.
    number: usize,
    name: String,
    path: std::path::PathBuf,
    file: Option<std::path::PathBuf>,
    format: Format,
}

impl Deferred {
    /// Reads the file, for a terminal with `caps`, and puts the image in
    /// `inputs` in place of the size noted for it. Gives whether the image
    /// is of the size noted, the one the layout was made with. When the file
    /// cannot be read it gives why, beginning with the file's path, and the
    /// file has no image.
    fn read(
        &self,
        context: &Context,
        caps: &Capabilities,
        inputs: &mut Inputs,
    ) -> Result<bool, String> {
        let key = ImageKey::from(self.name.as_str()).in_document(self.number);
        let reader = image_reader(context.platform, self.file.as_deref(), Vec::new(), None)
            .map_err(|error| format!("{}: {error}", self.path.display()))?;
        match read_image_file(context, caps, &self.path, self.format, reader) {
            Ok(image) => {
                let as_noted = inputs.images.is_of_extent(&key, &image);
                inputs.images.insert(key, Ok(image));
                Ok(as_noted)
            }
            Err(error) => {
                inputs.images.clear_extent(&key);
                Err(error)
            }
        }
    }
}

/// Whether `document` is an image file named on the command line.
fn is_image_file(document: &Document) -> bool {
    matches!(document.blocks.as_slice(), [Block::ImageFile(_)])
}

/// The warnings about `images` of `parts`, documents among `files`, under
/// each file's name, by the file's number among `files`.
fn told_files(
    images: &Images,
    parts: &[Part],
    files: &[crate::typeset::model::File],
    show: &Show,
) -> Vec<Vec<Diagnostic>> {
    let stderr = show.settings.render_errors.stderr();
    let mut told = vec![Vec::new(); files.len()];
    for part in parts {
        let name = &files[part.number].name;
        told[part.number] = (images.warnings_in(part.number, stderr).into_iter())
            .map(|warning| told_line(show.lone, name, warning))
            .collect();
    }
    told
}

/// Shows `given` in the pager as one stream, and prints them as `print_files`
/// does should it not open, with the images `inputs` holds. The image files
/// among them are read whole or, among several files, only measured, which
/// decides whether the pager opens: they are read when it opens, or as each
/// is printed. One file alone is shown as a document on its own is, without
/// a header, and the status line names it without its place among files.
/// A file that failed is in the pager's stream under its header, with why.
/// Why a file failed, and a warning about a file, are told before the
/// pager opens, and why the diagram of a diagram file was not drawn after
/// it closes; all of them are noted in `failed`. The guard of `opening`
/// goes once the pager's screen catches the signals. With `opening.later`,
/// the images of the documents load in the background once the pager has
/// opened; should it not open, they load before the files are printed.
#[expect(clippy::too_many_lines)]
pub(super) fn page_files(
    show: &Show,
    given: Vec<Given>,
    inputs: &mut Inputs,
    opening: Opening,
) -> Result<(), Failure> {
    let Show {
        context,
        sending,
        settings,
        adjusted,
        lone,
        failed,
    } = *show;
    let platform = context.platform;
    let Opening {
        later,
        reading_warning,
        file,
        mut guard,
        resolver,
    } = opening;
    let mut files = Vec::new();
    // What is told about each file before it is shown.
    let mut errors = Vec::new();
    let mut warnings = Vec::new();
    // What the pager tells of a file alone, as it was read.
    let mut warned_of = Vec::new();
    // What is told about each file after it is shown.
    let mut drawn = Vec::new();
    // The documents whose images load later, by number, and their files.
    let mut documents = Vec::new();
    // The image files that are not read until it is known that they are
    // shown.
    let mut deferred = Vec::new();
    // The numbers of the image files among several, whose jobs the pager's
    // loads run, as for a document's pictures.
    let mut image_files = Vec::new();
    // The key of the image file that is shown on its own, if it is.
    let mut alone = None;
    // The path each file was read from, which a link between them follows.
    let mut origins = Vec::new();
    for (number, given) in given.into_iter().enumerate() {
        drawn.push(given.drawn);
        origins.push(given.file.clone());
        if let Shown::Document { images: true, .. } = given.shown
            && later
            && settings.images.shown()
        {
            documents.push((number, given.file.clone()));
        }
        let name = given.name;
        let mut error = None;
        let mut warned = Vec::new();
        for warning in &given.warnings {
            match lone {
                true => warned_of.push(warning.clone()),
                false => warned.push(warning.clone().in_file(&name).of_file(number)),
            }
        }
        let document = match given.shown {
            Shown::Failed(why) => {
                // The header names the file already.
                let reason = without_path(why.clone(), &given.path);
                error = Some(why);
                Document::new(vec![Block::Error(reason)])
            }
            Shown::Read(image) => {
                let key = ImageKey::from(name.as_str()).in_document(number);
                alone = lone.then(|| key.clone());
                inputs.images.insert(key, Ok(image));
                image_file(name.clone()).document
            }
            Shown::Sized { format, measured } => {
                let key = ImageKey::from(name.as_str()).in_document(number);
                inputs.images.sized(key, measured);
                image_files.push(number);
                deferred.push(Deferred {
                    number,
                    name: name.clone(),
                    path: given.path.clone(),
                    file: given.file.clone(),
                    format,
                });
                image_file(name.clone()).document
            }
            Shown::Document { document, .. } => {
                let stderr = settings.render_errors.stderr();
                for warning in inputs.images.warnings_in(number, stderr) {
                    warned.push(told_line(lone, &name, warning));
                }
                document
            }
            Shown::Diagram { document, .. } => document,
            // Plain output, the only one to get text as it is, has no
            // pager, nor do images read as they are shown.
            Shown::AsIs(text) => crate::typeset::parse::code(&text, None),
            Shown::Image { .. } => unreachable!("an image file in the pager is read or measured"),
        };
        errors.push(error);
        warnings.push(warned);
        files.push(crate::typeset::model::File { name, document });
    }
    let one = files.len() == 1;
    // The pager's status line names a lone file, and each of several, after
    // its source in the session.
    let mut session = Session::new(files.iter().map(|file| file.name.as_str()));
    for (number, path) in origins.into_iter().enumerate() {
        if let Some(path) = path {
            session.came_from(session.sources()[number].id(), path);
        }
    }
    // Only a lone file is read again, and it is the first. Any document,
    // standard input and several files too, opens the file a link names.
    let reread = file.is_some();
    // The settings are watched whatever the pager shows, and not followed.
    let resolve = resolver.as_ref().map(|resolver| resolver.resolve);
    let themes = (resolver.as_ref()).map_or_else(Vec::new, |resolver| resolver.themes.clone());
    if let Some(file) = resolver.and_then(|resolver| resolver.file) {
        session.watch_settings(file);
    }
    let stamps = match file {
        Some((file, stamps)) => {
            session.read_from(session.sources()[0].id(), file);
            stamps
        }
        None => Stamps::default(),
    };
    let mut source_files = Some(PlatformFiles {
        context,
        settings,
        adjusted,
        stamps,
    });
    let content = match one {
        true => Content::Document(&files[0].document),
        false => Content::Files(&files),
    };
    // The documents whose images load later, as parts.
    let parts_of = || -> Vec<Part> {
        (documents.iter())
            .map(|(number, file)| part(&files[*number].document, file.as_deref(), *number))
            .collect()
    };
    // The image files, as parts: a file's own name is its path.
    let image_parts = || -> Vec<Part> {
        (image_files.iter())
            .map(|&number| Part {
                document: &files[number].document,
                number,
                base: std::path::Path::new(""),
                by_line: false,
                inline_images: false,
            })
            .collect()
    };
    let mut parts = parts_of();
    // With paging on auto, the images load first unless the files are
    // longer than the window without them.
    // Waiting, the reader can open the pager before they have all come,
    // and the rest then load in the background.
    let mut still = None;
    let load = (!parts.is_empty()).then(|| {
        plan::load(
            surely_paged(context, content, &parts, settings, adjusted, inputs),
            settings.initial_load,
        )
    });
    let waited = match (load == Some(Load::Wait))
        .then(|| wait_or_skip(context, &parts, settings, adjusted, inputs, &mut guard))
    {
        Some(Some(waited)) => Some(waited?),
        _ => None,
    };
    if let Some(loads) = waited {
        let told = told_files(&inputs.images, &parts, &files, show);
        for (warned, told) in warnings.iter_mut().zip(told) {
            warned.extend(told);
        }
        // The pager decides as it was told: with three rows for each
        // image that has not come.
        for key in loads.iter().flat_map(Loads::keys) {
            inputs
                .images
                .wait(key.clone(), Placeholder::Rows(ROWS_UNLOADED));
        }
        still = loads;
        parts.clear();
    } else if matches!(load, Some(Load::Now | Load::Wait)) {
        let images = load_parts(
            context,
            &parts,
            settings,
            adjusted,
            &inputs.caps,
            &mut guard,
        )?;
        let told = told_files(&images, &parts, &files, show);
        for (warned, told) in warnings.iter_mut().zip(told) {
            warned.extend(told);
        }
        inputs.images.extend(images);
        parts.clear();
    }
    // The image files that could not be read when the pager was to open,
    // by number, with why; told by the files' order once the screen opens.
    let failed_to_read: RefCell<Vec<(usize, String)>> = RefCell::new(Vec::new());
    let tell_before = |number: usize| {
        for warning in &warnings[number] {
            tell(platform, warning);
        }
        if let Some(error) = &errors[number] {
            told(platform, failed, error.clone());
        }
        // An image file that could not be read when the pager was to open,
        // told at its place among the files.
        let unread = failed_to_read.borrow();
        if let Some((_, error)) = unread.iter().find(|(unread, _)| *unread == number) {
            told(platform, failed, error.clone());
        }
    };
    let told_before = Cell::new(false);
    let opening = || {
        (0..files.len()).for_each(tell_before);
        told_before.set(true);
        guard.caught();
    };
    // Several files, and an image file, are not read again, and there is
    // nothing to follow, which the pager says only when the command line
    // asked to follow.
    let options = crate::pager::Options {
        pager: PagerSettings {
            follow: if reread {
                settings.follow
            } else {
                context.follow
            },
            ..settings.pager()
        },
        image_memory: settings.image_memory.bytes(),
        image_budget: settings.image_budget.bytes(),
        sending: *sending,
        warnings: (warned_of.into_iter()).chain(reading_warning).collect(),
        files: source_files
            .as_mut()
            .map(|files| files as &mut dyn SourceFiles),
        reading: Some(context.reading_mode()),
        // The images the documents want: those that load when the pager
        // opens, when `M` turns reading mode on, and for the document as
        // the last reload read it.
        planner: Some(Box::new(|planned, caps, _reading| {
            // The base view's files are known better here than to the
            // session: an image file or standard input has no source file.
            let mut parts = planned_parts(planned, |content| match content {
                Content::Document(document) => (documents.first().iter())
                    .map(|(_, file)| part(document, file.as_deref(), 0))
                    .collect(),
                Content::Files(_) => {
                    let mut parts = parts_of();
                    parts.extend(image_parts());
                    parts
                }
            });
            // `images = off` and a terminal that draws no pictures are about
            // the pictures of documents: an image file named on the command
            // line is still read, as it is when it is printed.
            if !images_wanted(settings.images, caps) {
                parts.retain(|part| is_image_file(part.document));
            }
            crate::images::jobs(&parts, &loading(context, settings, adjusted, caps))
        })),
        settings: resolve.map(|resolve| {
            let platform = context.platform;
            let check = Box::new(move |kept: &[SettingsFile]| {
                let (checked, theme) = checked(resolve, settings);
                (checked, theme_files(platform, theme.as_deref(), kept))
            });
            SettingsCheck { check, themes }
        }),
        place: Some(Box::new(|| context.platform.pane_place())),
        ..crate::pager::Options::new(settings.search_case)
    };
    // The loads the reader skipped carry on in the pager; its loop loads
    // the rest of what the documents want.
    let start = |loads: &mut Loads| {
        if let Some(still) = still.take() {
            *loads = still;
        }
    };
    // The image files are read once the pager opens, to show them. Each one
    // that cannot be read is returned by its number, with why, for the pager
    // to show as the error of the file, and is kept to be told with the
    // warnings of the files before it, once the screen catches the signals.
    let settle = |inputs: &mut Inputs| {
        let caps = inputs.caps.clone();
        let mut settled = Settled::default();
        for deferred in &deferred {
            match deferred.read(context, &caps, inputs) {
                // A file that changed since it was measured, or whose
                // header told another size, is laid out by the image.
                Ok(as_noted) => settled.sized &= as_noted,
                Err(error) => {
                    failed_to_read
                        .borrow_mut()
                        .push((deferred.number, error.clone()));
                    let reason = without_path(error, &deferred.path);
                    settled.failures.push((deferred.number, reason));
                }
            }
        }
        settled
    };
    // Without a file to read, there is nothing to settle, and the layout
    // before the pager opens may stop at the window.
    let settle = (!deferred.is_empty()).then_some(settle);
    let opening = (opening, start, settle);
    if let Some(result) = page(show, content, session, inputs, options, opening) {
        // What the pager would have hidden.
        (drawn.iter().flatten()).for_each(|drawn| tell_drawn(platform, drawn, failed));
        return shown(result);
    }
    // Printed after all, so the images load first, and what they tell is
    // told at each document's place; the guard lives on to the end, as it
    // does when they loaded before.
    let images_told = match (parts.is_empty(), still.take()) {
        (false, _) => {
            let images = load_parts(
                context,
                &parts,
                settings,
                adjusted,
                &inputs.caps,
                &mut guard,
            )?;
            let told = told_files(&images, &parts, &files, show);
            inputs.images.extend(images);
            told
        }
        // What the reader skipped comes first.
        (true, Some(still)) => {
            let came = finish_loading(
                &mut *waiting(platform),
                still,
                &mut inputs.images,
                &mut guard,
            )?;
            told_files(&came, &parts_of(), &files, show)
        }
        (true, None) => vec![Vec::new(); files.len()],
    };
    // After a wait, the pictures that may be let go of came as their sizes,
    // which the pager would have decoded: printed, they are decoded now.
    let mut images_told = images_told;
    if inputs.images.has_evicted() {
        let parts = parts_of();
        let choices = (settings, adjusted, &inputs.caps);
        let noted = decode_noted(context, &parts, choices, &mut guard, &inputs.images)?;
        let told = told_files(&noted, &parts, &files, show);
        for (all, more) in images_told.iter_mut().zip(told) {
            all.extend(more);
        }
        inputs.images.extend(noted);
    }
    plan::printing(inputs.reading.as_mut());
    // Printed, an animation shows its first frame, so the image files read
    // as they are printed are decoded as that alone; the output is the same
    // either way, it is the memory of the other frames that is saved.
    inputs.caps = plan::printing_still(inputs.caps.clone());
    let mut out = crate::term::wrapped(platform.stdout(), &inputs.caps);
    let mut apart = false;
    let held = Held::new(platform, *show.sending);
    // The number last used for a placed piece, one for all the files.
    let mut next = show.sending.print_start;
    for (number, file) in files.iter().enumerate() {
        if !told_before.get() {
            tell_before(number);
        }
        for warning in &images_told[number] {
            tell(platform, warning);
        }
        // A file that failed to read when the pager was to open has been
        // told of.
        if errors[number].is_some()
            || failed_to_read
                .borrow()
                .iter()
                .any(|(read, _)| *read == number)
        {
            continue;
        }
        // An image file is read as it is printed, and let go after, so that
        // no more than one is held, unless the pager had read them.
        let unread = deferred.iter().find(|deferred| deferred.number == number);
        let key = ImageKey::from(file.name.as_str()).in_document(number);
        if let Some(unread) = unread {
            let caps = inputs.caps.clone();
            if inputs.images.get(&key).is_none()
                && let Err(error) = unread.read(context, &caps, inputs)
            {
                told(platform, failed, error);
                continue;
            }
        }
        // An image alone is printed as it is without paging, not on the
        // page of the theme.
        let image = alone.as_ref().and_then(|key| inputs.images.remove(key));
        let printed = match (one, image) {
            (true, Some(Ok(image))) => print_alone(image, Page::default(), inputs, &held, &mut out),
            (true, _) => {
                crate::present::render::render(&file.document, inputs, held.sending(), &mut out)
                    .and_then(|sent| held.check(sent, &inputs.images, &inputs.caps, &mut out))
            }
            (false, _) => crate::present::render::render_file(
                file,
                number,
                apart,
                inputs,
                (held.sending(), &mut next),
                &mut out,
            )
            .and_then(|sent| held.check(sent, &inputs.images, &inputs.caps, &mut out)),
        };
        if unread.is_some() {
            inputs.images.remove(&key);
        }
        shown(printed)?;
        apart = true;
        if let Some(drawn) = &drawn[number] {
            tell_drawn(platform, drawn, failed);
        }
    }
    Ok(())
}

/// What reading the image files that were only measured came to.
struct Settled {
    /// The files that could not be read, by number, with why.
    failures: Vec<(usize, String)>,
    /// Whether every image read is of the size noted for it.
    sized: bool,
}

impl Default for Settled {
    fn default() -> Self {
        Self {
            failures: Vec::new(),
            sized: true,
        }
    }
}

/// The files of `content` with the documents of the image files that
/// could not be read, by number with why, in place of the image; `None`
/// when there are none.
fn repaired(
    content: Content,
    failures: Vec<(usize, String)>,
) -> Option<Vec<crate::typeset::model::File>> {
    let (Content::Files(files), false) = (content, failures.is_empty()) else {
        return None;
    };
    let mut files = files.to_vec();
    for (number, reason) in failures {
        files[number].document = Document::new(vec![Block::Error(reason)]);
    }
    Some(files)
}

/// The layout of `content` that decides the paging, and that the pager goes
/// on from. When `whole`, which is when image files are to be read before
/// the screen opens, it is the whole layout. Otherwise reading mode lays out
/// only what the decision needs: with `Auto` a window of `height` rows and
/// one line more, as every line takes a row, and with `Always` the first
/// piece. The cell layout is whole as it is begun. A layout that is not
/// whole is longer than the window, so its height decides the paging as the
/// whole layout's would.
pub(super) fn first_layout(
    content: crate::typeset::driver::Content,
    inputs: &Inputs,
    (paging, height): (Paging, Option<u16>),
    whole: bool,
) -> crate::typeset::laid::Laid {
    use crate::typeset::driver;
    if whole {
        return driver::laid_measured(content, 0, inputs);
    }
    let until = match (paging, height) {
        (Paging::Auto, Some(height)) => plan::deciding_lines(height),
        _ => 1,
    };
    let mut laid = driver::begun_measured(content, 0, inputs);
    laid.extend(content, inputs, until);
    laid
}

/// Shows `content`, whose files are the sources of `session`, in the pager
/// when the paging of `show` asks for it and the output is a terminal
/// that takes escape sequences, with the mouse taken if they say so; `None`
/// when it is to be printed instead. When it opens, `settle`, which is there
/// when there are image files that were only measured, reads them once the
/// screen is known to open and before it catches the signals; it does not
/// run when the files are printed.
/// `options` tell the pager how a search treats case and where `r` gets
/// the document again from, if anywhere. The pager catches Ctrl-C itself;
/// of `opening`, `caught` runs once its screen catches the signals, and
/// then `start`, which hands the pager the loads the reader skipped, if
/// any; the pager's loop starts the rest after its first layout.
fn page(
    show: &Show,
    content: crate::typeset::driver::Content,
    session: Session,
    inputs: &mut Inputs,
    options: crate::pager::Options,
    (caught, start, settle): (
        impl FnOnce(),
        impl FnOnce(&mut Loads),
        Option<impl FnOnce(&mut Inputs) -> Settled>,
    ),
) -> Option<io::Result<()>> {
    let Show {
        context,
        settings,
        adjusted,
        ..
    } = *show;
    let paging = adjusted.paging;
    let platform = context.platform;
    let terminal = platform.stdout_is_terminal() && inputs.caps.styling;
    if !terminal || paging == Paging::Never {
        return None;
    }
    let height = platform.window().and_then(|window| window.height_in_rows());
    // With `Auto` a window of unknown height pages nothing, whatever the
    // rows, so there is no need to lay anything out.
    if paging == Paging::Auto && height.is_none() {
        return None;
    }
    // The pager's cell layout shows every row of a long table, in
    // stretches, and its first layout is this one, which decides the paging;
    // printed, a large table is capped, as `tables` left unset has it.
    let mut tables = Default::default();
    crate::typeset::driver::scanned(content, inputs, &mut tables);
    inputs.tables = Some(tables);
    let laid = first_layout(content, inputs, (paging, height), settle.is_some());
    // Kept for the pager, whose first round takes them as they are.
    let tables = inputs.tables.take();
    let rows = laid.height(&inputs.caps);
    if !plan::pages(paging, terminal, rows, height) {
        return None;
    }
    // The image files that were only measured are read when the screen is
    // known to open, before it catches the signals, so that Ctrl-C ends kiri
    // at once while they are read. Without a terminal to read keys from, as
    // in the background, they are not read here: they are read one at a time
    // as they are printed. A file that cannot be read is shown as an error
    // in the pager, like one that was known to be broken earlier. A file
    // whose image is not of the size noted for it is laid out again by the
    // image. Either makes the first layout out of date. The screen catches
    // the signals before the terminal is raw, and the guard, which would
    // otherwise end kiri with the terminal raw, goes then.
    let mut settled = None;
    let wraps_graphics = inputs.caps.carrier.wraps_graphics;
    let hooks = inputs.caps.sixel_through_carrier();
    let screen = platform.screen(
        (
            Box::new(|| {
                settled = Some(settle.map_or_else(Settled::default, |settle| settle(inputs)))
            }),
            Box::new(caught),
        ),
        wraps_graphics,
        (settings.mouse, hooks),
    );
    let Some(mut screen) = screen else {
        // The document is printed, and the signals still end kiri; only a
        // reader who asked for the pager is told.
        if paging == Paging::Always {
            tell(
                platform,
                "no terminal to read keys from, so the document is printed",
            );
        }
        return None;
    };
    debug_assert!(settled.is_some(), "a screen opens only after `settle` ran");
    let settled = settled.unwrap_or_default();
    let intact = settled.failures.is_empty() && settled.sized;
    let repaired = repaired(content, settled.failures);
    let content = repaired.as_deref().map_or(content, Content::Files);
    // The images that still load when the pager quits, which it stops;
    // their programs may take a moment to end.
    let mut loads = platform.loads();
    start(&mut loads);
    // The layout before knew nothing of the images that load.
    let laid_out = (intact && !inputs.images.loading()).then_some(laid);
    inputs.tables = tables;
    let result = crate::pager::run(
        content,
        laid_out,
        session,
        inputs,
        crate::pager::Options {
            width: context.width,
            ..options
        },
        &mut loads,
        &mut screen,
    )
    .map(drop);
    close(platform, screen, &mut loads);
    // What the pager showed failed, as told before it opens when the
    // images load first: under each file's name among several.
    let stderr = inputs.render_errors.stderr();
    for (number, warning) in inputs.images.late_warnings(stderr) {
        let warning = match content {
            Content::Files(files) => warning.in_file(&files[number].name).of_file(number),
            Content::Document(_) => warning,
        };
        tell(platform, warning);
    }
    Some(result)
}
