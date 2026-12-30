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

use std::cell::Cell;
use std::ffi::{OsStr, OsString};
use std::io::{self, Write};
use std::sync::Arc;
use std::time::{Duration, Instant};

mod gather;

use crate::config::Environment;
use crate::images::{ImageKey, Loads, Placeholder, Stamps};
use crate::load::editor;
use crate::load::watch::SourceFiles;
use crate::pager::{SettingsCheck, Terminal};
use crate::present::output::Page;
use crate::present::scene::Scene;
use crate::session::loading::images_wanted;
use crate::session::plan::{self, Load};
use crate::session::settings::{PagerSettings, Paging};
use crate::session::sources::{Session, SettingsFile, SourceFile};
use crate::session::step::{Done, Work};
use crate::term::WindowSize;
use crate::typeset::diagnostic::Diagnostic;
use crate::typeset::driver::Content;
use crate::typeset::inputs::Inputs;
use crate::typeset::style::Line;

use super::given::Given;
use super::loads::{
    Guard, PlatformFiles, ROWS_UNLOADED, close_programs, decode_noted, file_error, finish_loading,
    load_parts, loading, part, planned_parts, surely_paged, wait_or_skip, waiting,
};
use super::pdf;
use super::pdf::late::Pdfs;
use super::print::{Held, print_alone, print_pdf};
use super::resolve::{checked, theme_files};
use super::route::{Resolver, Show, tell_drawn, told};
use super::{Failure, Platform, shown, tell};
use gather::{Gathered, PagerOnly, Pictures, document_parts, gather, image_part, told_files};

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

    fn lend(&mut self, work: &Work) -> io::Result<Done> {
        (**self).lend(work)
    }
}

/// Ends the pager: stops what `loads` still load, leaves `screen` and restores
/// the terminal, ends the opens of `pdfs` that still wait, and waits for the
/// programs that drew the loads to end, with a line on standard error, a
/// terminal, while that takes more than a second. The one place where the loads
/// stop when the pager quits; the loop only stops them before it deletes the
/// images.
pub(super) fn close(
    platform: &dyn Platform,
    screen: Box<dyn Screen + '_>,
    loads: &mut Loads,
    pdfs: &Pdfs,
) {
    loads.halt();
    // Here and not once this returns, as a signal may end kiri before.
    screen.close_then(Box::new(|| {
        pdfs.end();
        close_programs(platform, loads);
    }));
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

/// What is still to load as the pager opens, after `before_pager`.
pub(super) enum Unloaded {
    /// Nothing is left to load.
    Nothing,
    /// The loads the reader skipped, which the pager takes over.
    Skipped(Box<Loads>),
    /// The images of the documents load once the pager has opened, or before
    /// the files are printed.
    Later,
}

/// The editor that `E` starts, from the environment: `VISUAL`, else `EDITOR`,
/// with blank values left out.
pub(super) fn editor_of(env: &Environment) -> Option<OsString> {
    editor::command(env.visual.as_deref(), env.editor.as_deref()).map(OsStr::to_os_string)
}

/// Reads the outline of a lone PDF into its document. It is read only where the
/// pager surely opens. It runs before the images load: its `surely_paged` may
/// take out the image placeholders, which must not be the ones the loads set.
fn read_first_outline(
    show: &Show,
    gathered: &mut Gathered,
    pager_only: &PagerOnly,
    inputs: &mut Inputs,
) {
    let Show {
        context,
        settings,
        adjusted,
        ..
    } = *show;
    let one = gathered.one();
    let Gathered { files, pdfs, .. } = gathered;
    // Printed pages have no contents bar, so the outline is read only where
    // the pager surely opens; before the pages, which take the worker longer.
    if let Some(worker) = pdfs.workers().get(0).filter(|_| one) {
        let document = &files[0].document;
        let parts = [part(document, pager_only.origins[0].0.as_deref(), 0)];
        let content = Content::Document(document);
        if surely_paged(
            context,
            content,
            (&parts, false),
            settings,
            adjusted,
            inputs,
        ) {
            // Nothing else holds the document yet, so nothing is copied.
            Arc::make_mut(&mut files[0].document).outline = Some(pdf::first_outline(worker, 0));
        }
    }
}

/// Reads the outline of a lone PDF, then loads the images the pager needs before
/// it opens: with paging on `auto`, they load first unless the files are longer
/// than the window without them. Returns what is still to load, which the pager
/// or the printing after all takes over.
fn before_pager(
    show: &Show,
    gathered: &mut Gathered,
    pager_only: &PagerOnly,
    inputs: &mut Inputs,
    guard: &mut Guard,
) -> Result<Unloaded, Failure> {
    read_first_outline(show, gathered, pager_only, inputs);
    let Show {
        context,
        settings,
        adjusted,
        ..
    } = *show;
    let one = gathered.one();
    let Gathered {
        files,
        messages,
        pictures,
        pdfs,
        ..
    } = gathered;
    let files = &*files;
    let content = match one {
        true => Content::Document(&files[0].document),
        false => Content::Files(files),
    };
    let mut parts = document_parts(&pictures.documents, files);
    // Waiting, the reader can open the pager before they have all come, and
    // the rest then load in the background.
    let load = (!parts.is_empty()).then(|| {
        plan::load(
            surely_paged(
                context,
                content,
                (&parts, pdfs.waits()),
                settings,
                adjusted,
                inputs,
            ),
            settings.initial_load,
        )
    });
    let waited = match (load == Some(Load::Wait))
        .then(|| wait_or_skip(context, &parts, settings, adjusted, inputs, guard))
    {
        Some(Some(waited)) => Some(waited?),
        _ => None,
    };
    let mut still = None;
    if let Some(loads) = waited {
        let told = told_files(&inputs.images, &parts, files, show);
        for (message, told) in messages.iter_mut().zip(told) {
            message.warnings.extend(told);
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
        let images = load_parts(context, &parts, settings, adjusted, &inputs.caps, guard)?;
        let told = told_files(&images, &parts, files, show);
        for (message, told) in messages.iter_mut().zip(told) {
            message.warnings.extend(told);
        }
        inputs.images.extend(images);
        parts.clear();
    }
    Ok(match (parts.is_empty(), still) {
        (false, _) => Unloaded::Later,
        (true, Some(loads)) => Unloaded::Skipped(Box::new(loads)),
        (true, None) => Unloaded::Nothing,
    })
}

/// Shows `given` in the pager as one stream, and prints them as `print_files`
/// does should it not open, with the images `inputs` holds. The image files
/// among them are read whole or, among several files, only measured, which
/// decides whether the pager opens: they are read near the view, or as each
/// is printed. One file alone is shown as a document on its own is, without
/// a header, and the status line names it without its place among files.
/// A file that failed is in the pager's stream under its header, with why.
/// Why a file failed, and a warning about a file, are told before the
/// pager opens, except that an image file read near the view fails after
/// the pager closes, and why the diagram of a diagram file was not drawn after
/// it closes; all of them are noted in `failed`. The guard of `opening`
/// goes once the pager's screen catches the signals. With `opening.later`,
/// the images of the documents load in the background once the pager has
/// opened; should it not open, they load before the files are printed.
/// A PDF that has not opened yet is a note until it does, in the pager; the
/// files are printed only once it has.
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
        failed,
        ..
    } = *show;
    let platform = context.platform;
    let Opening {
        later,
        reading_warning,
        file,
        mut guard,
        resolver,
    } = opening;
    let (mut gathered, pager_only) = gather(show, given, later, inputs);
    let one = gathered.one();
    // Kept whole, not taken apart, so that `unloaded` below drops before the
    // PDFs in `gathered` do: the loads go first.
    let mut unloaded = before_pager(show, &mut gathered, &pager_only, inputs, &mut guard)?;
    let Gathered {
        files,
        messages,
        pictures,
        pdfs,
        alone,
    } = &gathered;
    let PagerOnly { origins, warned_of } = pager_only;
    let Pictures {
        documents,
        image_files,
    } = pictures;
    // What a warning about a PDF among several calls it.
    let names: Vec<String> = files.iter().map(|file| file.name.clone()).collect();
    let name_of = move |number: usize| (!one).then(|| names[number].clone());
    // The pager's status line names a lone file, and each of several, after
    // its source in the session.
    let mut session = Session::new(files.iter().map(|file| file.name.as_str()));
    for (number, (path, kind)) in origins.into_iter().enumerate() {
        session.came_from(session.sources()[number].id(), path, kind);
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
        pdfs,
        opening: Default::default(),
        opened: Default::default(),
        outline: Default::default(),
        texts: Default::default(),
    });
    let content = match one {
        true => Content::Document(&files[0].document),
        false => Content::Files(files),
    };
    let told_before = Cell::new(false);
    let opening = || {
        (0..files.len()).for_each(|number| messages[number].tell_before(platform, failed));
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
        // `E` starts the editor the variables name, `VISUAL` first.
        editor: editor_of(platform.environment()),
        files: source_files
            .as_mut()
            .map(|files| files as &mut dyn SourceFiles),
        reading: Some(context.reading_mode()),
        // The images the documents want: those that load when the pager
        // opens, when `M` turns reading mode on, and for the document as
        // the last reload read it.
        planner: Some(Box::new(|planned, caps, _reading, room| {
            // The base view's files are known better here than to the
            // session: an image file or standard input has no source file.
            // Their documents are those shown now, as a PDF may have come.
            let mut parts = planned_parts(planned, |content| match content {
                Content::Document(document) => (documents.first().iter())
                    .map(|(_, file)| part(document, file.as_deref(), 0))
                    .collect(),
                Content::Files(files) => {
                    let mut parts = document_parts(documents, files);
                    let images =
                        (image_files.iter()).map(|(number, path)| image_part(files, *number, path));
                    parts.extend(images);
                    parts
                }
            });
            // `images = off` and a terminal that draws no pictures are about
            // the pictures of documents: an image file named on the command
            // line is still read, as it is when it is printed. A PDF is not
            // shown then, so it has no pages.
            if !images_wanted(settings.images, caps) {
                parts.retain(|part| part.document.is_image_file());
            }
            let loading = loading(context, settings, adjusted, caps);
            let workers = pdfs.workers().among_files(!one);
            let loading = match workers.is_empty() {
                true => loading,
                false => loading.with_pdf(room, workers),
            };
            crate::images::jobs(&parts, &loading)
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
        missing_fonts: (pdfs.waits() || !pdfs.workers().is_empty()).then(|| {
            Box::new(move || pdf::missing_fonts(&pdfs.workers(), &name_of))
                as crate::pager::MissingFonts
        }),
        ..crate::pager::Options::new(settings.search_case)
    };
    // The loads the reader skipped carry on in the pager; its loop loads
    // the rest of what the documents want.
    let start = |loads: &mut Loads| {
        if let Unloaded::Skipped(still) = std::mem::replace(&mut unloaded, Unloaded::Nothing) {
            *loads = *still;
        }
    };
    let opening = (opening, start);
    if let Some(result) = page(show, content, session, inputs, options, (opening, pdfs)) {
        // What the pager would have hidden.
        (messages.iter().filter_map(|message| message.drawn.as_ref()))
            .for_each(|drawn| tell_drawn(platform, drawn, failed));
        return shown(result);
    }
    // Printed after all, so the PDFs that have not opened yet are waited for:
    // their notes are never printed.
    let mut files = files.clone();
    // Why those that came to nothing did, which is told in any case: the
    // screen may have told the errors of the other files and then not opened.
    let mut late_errors = vec![None; files.len()];
    for (number, opened) in pdfs.wait(platform, &mut guard)? {
        match opened {
            Ok(document) => files[number].document = document.into(),
            Err(why) => late_errors[number] = Some(why),
        }
    }
    let workers = pdfs.workers();
    // The images load first, and what they tell is told at each document's
    // place; the guard lives on to the end, as it does when they loaded before.
    let images_told = match unloaded {
        // The documents as gathered, a late PDF's note among them, as the
        // loads have always read them; the clone of `files` below holds the
        // PDF's document once it has come.
        Unloaded::Later => {
            let parts = document_parts(documents, &gathered.files);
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
        Unloaded::Skipped(still) => {
            let came = finish_loading(
                &mut *waiting(platform),
                *still,
                &mut inputs.images,
                &mut guard,
            )?;
            told_files(&came, &document_parts(documents, &files), &files, show)
        }
        Unloaded::Nothing => vec![Vec::new(); files.len()],
    };
    // After a wait, the pictures that may be let go of came as their sizes,
    // which the pager would have decoded: printed, they are decoded now.
    let mut images_told = images_told;
    if inputs.images.has_evicted() {
        let parts = document_parts(documents, &files);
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
            messages[number].tell_before(platform, failed);
        }
        if let Some(error) = &late_errors[number] {
            told(platform, failed, error.clone());
        }
        for warning in &images_told[number] {
            tell(platform, warning);
        }
        if messages[number].error.is_some() || late_errors[number].is_some() {
            continue;
        }
        // An image file is read as it is printed, and let go after, so that
        // no more than one is held: the pager did not open, so the files
        // were only measured.
        let key = ImageKey::from(file.name.as_str()).in_document(number);
        let image_file = image_files.iter().find(|(at, _)| *at == number);
        if let Some((_, path)) = image_file {
            let part = image_part(&files, number, path);
            let choices = (settings, adjusted, &inputs.caps);
            let read = decode_noted(context, &[part], choices, &mut guard, &inputs.images)?;
            inputs.images.extend(read);
            if let Some(Err(error)) = inputs.images.get(&key) {
                told(
                    platform,
                    failed,
                    file_error(std::path::Path::new(&file.name), error),
                );
                inputs.images.remove(&key);
                continue;
            }
        }
        // An image alone is printed as it is without paging, not on the
        // page of the theme.
        let image = alone.as_ref().and_then(|key| inputs.images.remove(key));
        let printed = match (one, image) {
            // A PDF, its pages drawn by its worker.
            _ if workers.get(number).is_some() => {
                let pages = (&*file.document, number, file.name.as_str(), &workers);
                let counter = (&held, &mut next);
                print_pdf(show, pages, apart, inputs, counter, &mut guard, &mut out)?
            }
            (true, Some(Ok(image))) => print_alone(image, Page::default(), inputs, &held, &mut out),
            (true, _) => crate::present::render::render(
                &file.document,
                inputs,
                (held.sending(), &mut next),
                &mut out,
            )
            .and_then(|sent| held.check(sent, &inputs.images, &inputs.caps, &mut out)),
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
        if image_file.is_some() {
            inputs.images.remove(&key);
        }
        shown(printed)?;
        apart = true;
        if let Some(drawn) = &messages[number].drawn {
            tell_drawn(platform, drawn, failed);
        }
    }
    Ok(())
}

/// The layout of `content` that decides the paging. Both engines lay out only
/// what the decision needs: with `Auto` a window of `height` rows and one
/// line more, as every line takes a row, and with `Always` the first piece.
/// The pager goes on from this layout in reading mode; the cell layout is
/// taken only when it is whole, and laid out again otherwise (`page`). With
/// `Auto` a layout that is not whole is longer than the window, so its height
/// decides the paging as the whole layout's would; with `Always` the height
/// does not decide.
pub(super) fn first_layout(
    content: crate::typeset::driver::Content,
    inputs: &Inputs,
    (paging, height): (Paging, Option<u16>),
) -> crate::typeset::laid::Laid {
    let until = match (paging, height) {
        (Paging::Auto, Some(height)) => plan::deciding_lines(height),
        _ => 1,
    };
    let mut laid = crate::typeset::laid::Laid::begin_measured(content, 0, inputs);
    laid.extend(content, inputs, until);
    laid
}

/// Shows `content`, whose files are the sources of `session`, in the pager
/// when the paging of `show` asks for it and the output is a terminal
/// that takes escape sequences, with the mouse taken if they say so; `None`
/// when it is to be printed instead. The image files among them are only
/// measured: the pager's loads read each one when the view is near it.
/// `options` tell the pager how a search treats case and where `r` gets
/// the document again from, if anywhere. The pager catches Ctrl-C itself;
/// of `opening`, `caught` runs once its screen catches the signals, and
/// then `start`, which hands the pager the loads the reader skipped, if
/// any; the pager's loop starts the rest after its first layout. A PDF of
/// `pdfs` that has not opened counts as longer than the window.
fn page(
    show: &Show,
    content: crate::typeset::driver::Content,
    session: Session,
    inputs: &mut Inputs,
    options: crate::pager::Options,
    ((caught, start), pdfs): ((impl FnOnce(), impl FnOnce(&mut Loads)), &Pdfs),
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
    // stretches, so this one, which decides the paging and which the pager
    // takes when it is whole, does too; printed, a large table is capped, as
    // `tables` left unset has it.
    let mut tables = Default::default();
    crate::typeset::driver::scanned(content, inputs, &mut tables);
    inputs.tables = Some(tables);
    // With the mouse on, a click copies a code block, and the icon shows it.
    inputs.copy_icon = settings.mouse;
    let laid = first_layout(content, inputs, (paging, height));
    // Kept for the pager, whose first round takes them as they are. Neither
    // is for a document that is printed after all.
    let tables = inputs.tables.take();
    inputs.copy_icon = false;
    let rows = match pdfs.waits() {
        true => usize::MAX,
        false => laid.height(&inputs.caps),
    };
    if !plan::pages(paging, terminal, rows, height) {
        return None;
    }
    let wraps_graphics = inputs.caps.carrier.wraps_graphics;
    let hooks = inputs.caps.sixel_through_carrier();
    let screen = platform.screen(Box::new(caught), wraps_graphics, (settings.mouse, hooks));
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
    // The images that still load when the pager quits, which it stops;
    // their programs may take a moment to end.
    let mut loads = platform.loads();
    start(&mut loads);
    // The layout before knew nothing of the images that load. A cell layout
    // that is not whole is laid out again by the pager, with its columns.
    let kept = laid.is_whole() || crate::typeset::driver::lays_on_later(inputs);
    let laid_out = (!inputs.images.loading() && kept).then_some(laid);
    inputs.tables = tables;
    inputs.copy_icon = settings.mouse;
    let result = crate::pager::run(
        content,
        laid_out,
        session,
        inputs,
        crate::pager::Options {
            width: context.width,
            wraps_copy: platform.ready_copy(context.mode, settings.passthrough),
            ..options
        },
        &mut loads,
        &mut screen,
    )
    .map(drop);
    close(platform, screen, &mut loads, pdfs);
    let stderr = inputs.render_errors.stderr();
    // What the pager showed failed, told in the order of the files: a PDF that
    // did not open and an image file that failed to load are told as files that
    // failed, which ends kiri with a failure, and a document's picture as a
    // warning.
    let failed = pdfs.take_failed().into_iter();
    let mut told_late: Vec<(usize, Result<Diagnostic, String>)> =
        failed.map(|(number, why)| (number, Err(why))).collect();
    if let Content::Files(files) = content {
        // Its failure is told here, not as a warning of the images. A page of
        // a PDF that failed is a warning of the document's images.
        let named = |key: &ImageKey| {
            (files.get(key.document())).is_some_and(|file| file.document.is_image_file())
        };
        inputs.images.shown.retain(|key| !named(key));
        for (number, file) in files.iter().enumerate() {
            let key = ImageKey::from(file.name.as_str()).in_document(number);
            if file.document.is_image_file()
                && let Some(Err(error)) = inputs.images.get(&key)
            {
                let path = std::path::Path::new(&file.name);
                told_late.push((number, Err(file_error(path, error))));
            }
        }
    }
    for (number, warning) in inputs.images.late_warnings(stderr) {
        let warning = match content {
            Content::Files(files) => warning.in_file(&files[number].name).of_file(number),
            Content::Document(_) => warning,
        };
        told_late.push((number, Ok(warning)));
    }
    // The failures come first within a file, as they are what the file shows.
    told_late.sort_by_key(|(number, told)| (*number, told.is_ok()));
    for (_, told_late) in told_late {
        match told_late {
            Ok(warning) => tell(platform, warning),
            Err(error) => told(platform, show.failed, error),
        }
    }
    Some(result)
}
