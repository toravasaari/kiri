//! The jobs that load the images of a run's documents, and the bringing of the
//! images up to date for a reload. The jobs use the renderers that the settings
//! choose for their diagrams. Nothing here loads: the jobs run in the queue of
//! `src/load/loads.rs`, which the frontends start and wait for, and which stops
//! them when a signal that the frontend caught asks it to.
//!
//! `jobs` makes the jobs of the images a document wants, with the headings
//! and the pictures in text among them, and starts none.
//! `reload_in_background` brings the images up to date for a reload: it sets
//! aside what it cannot keep and stops the load of an image whose file
//! changed, and starts nothing. Nothing here loads in the foreground or
//! catches signals: the frontend, `src/frontend/loads.rs`, gives the jobs to
//! `Loads::want` in `src/load/loads.rs`, as the pager does, and only the
//! wait before the pager opens (`load_in_background`) starts loads on its
//! own. `planned_keys` tells the keys of the images that would load, which
//! the frontend stands boxes in for to count the document's rows before
//! they do.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

use super::{
    HeadingLook, ImageKey, Images, Job, Loads, Looks, Part, Placeholder, Stamps, Wanted,
    diagram_look,
};
use crate::config::{self, Environment, Settings};
use crate::diagrams::find::{self, Search};
use crate::diagrams::{Command, ExternalSettings, FormulaColors, NoRenderer, Renderer};
use crate::load::Renderers;
use crate::load::jobs::{Context, Fetch, What};
use crate::load::loads::Wanted as Entry;
use crate::load::url::file_path;
use crate::load::worker::handle::Page;
use crate::load::worker::workers::PdfWorkers;
use crate::session::look::Look;
use crate::typeset::fonts::Fonts;
use crate::typeset::images::size::{LARGEST_PAGE, PageRoom, fitted_height};
use crate::typeset::laid::Laid;
use crate::typeset::theme::Paper;

/// What loading the documents' images needs to know, resolved for the
/// run.
#[derive(Clone)]
pub struct Loading<'a> {
    /// The environment, which tells where kiri looks for the programs
    /// that draw diagrams and where they keep their files.
    pub env: &'a Environment,
    /// The settings, which tell how diagrams are drawn.
    pub settings: &'a Settings,
    /// Whether diagrams are drawn: the setting, as the files shown allow.
    pub diagrams: bool,
    /// The largest image file read, in bytes.
    pub max_file_size: u64,
    /// The page diagrams are drawn for, unless they choose their own
    /// colours.
    pub theme: Paper,
    /// The colours formulas are drawn in.
    pub formula: FormulaColors,
    /// The most pixels, wide and high, an image can be shown at.
    pub largest: Option<(u32, u32)>,
    /// How headings are drawn as images; `None` draws none.
    pub headings: Option<HeadingLook>,
    /// Who plays an animated image on the terminal: frames are decoded
    /// only for a terminal that plays them or has them redrawn.
    pub playback: crate::typeset::caps::Playback,
    /// The fonts that text in SVGs and in headings is drawn with.
    pub fonts: Arc<Fonts>,
    /// The PDFs whose pages the documents show, if any: what their pages are
    /// drawn for and by.
    pub pdf: Option<PdfLoading>,
}

/// What the pages of a PDF are drawn for and by.
#[derive(Clone)]
pub struct PdfLoading {
    /// The room the pages are shown in, which their keys follow.
    pub room: PageRoom,
    /// The workers of the documents that are PDFs.
    pub(crate) workers: PdfWorkers,
}

impl<'a> Loading<'a> {
    /// This loading for the pages of a PDF, shown in `room` and drawn by
    /// the workers of `workers`, each document's by its own.
    pub(crate) fn with_pdf(self, room: PageRoom, workers: PdfWorkers) -> Loading<'a> {
        let pdf = Some(PdfLoading { room, workers });
        Loading { pdf, ..self }
    }
}

impl Loading<'_> {
    /// Whether a worker draws the pages of the document numbered
    /// `document`.
    fn draws(&self, document: usize) -> bool {
        (self.pdf.as_ref()).is_some_and(|pdf| pdf.workers.get(document).is_some())
    }

    /// What the keys of the images loaded this way name of how they are
    /// drawn.
    fn looks(&self) -> Looks {
        Looks {
            diagram_base: diagram_look(
                self.theme,
                self.formula,
                self.settings.diagram_background_panel,
            ),
            headings: self.headings,
            page: self
                .pdf
                .as_ref()
                .map_or_else(PageRoom::default, |pdf| pdf.room),
            fonts: Some(Arc::clone(&self.fonts)),
        }
    }
}

/// Brings `images`, which holds what was loaded before, up to date for
/// documents that may have changed: it keeps what it can take from there
/// and sets the rest aside, but starts no load. What it cannot take is an
/// image it does not hold, a diagram that failed, and an image from a
/// local file whose look, its modification time and length, is not the one
/// `stamps` hold; the caller loads those, as [`jobs`] and [`Loads::want`]
/// have it; `look` tells how a file looks now. A load of an image whose
/// file changed again stops here, so that it starts anew there; the other
/// loads under way are left to the caller to keep or stop. What `images`
/// held that the documents no longer show, or that loads anew, is set aside
/// in it for [`Images::take_replaced`]. The pictures of `parts` that hold
/// no pixels, let go of or only measured, keep their notes of size and bytes
/// when their files did not change, so that a reload lays them out as it
/// did and measures only the changed ones, and the print of the pixels let
/// go of, which names the copies reading mode scaled of them; a changed
/// file keeps neither. Of the documents with numbers
/// other than those of `parts`, the outcomes and
/// their order, the late marks, the extents, the alt texts and the shown
/// keys are kept, as [`Images::take_besides`] has it; what stands in for
/// their images that are still loading is not, so the loop plans those
/// again when it comes back to them.
pub fn reload_in_background(
    parts: &[Part<'_>],
    loading: &Loading,
    images: &mut Images,
    stamps: &mut Stamps,
    look: &dyn Fn(&Path) -> Result<Look, String>,
    loads: &mut Loads,
) {
    let changed = stamps.refresh(parts, images, look);
    // The images of the documents that are not these stay as they are:
    // they are of other views.
    let numbers: Vec<usize> = parts.iter().map(|part| part.number).collect();
    let others = images.take_besides(&numbers);
    let renderers = background_renderers(loading);
    let renderer: &dyn Renderer = match &renderers {
        Some(renderers) => renderers,
        None => &NoRenderer,
    };
    // Whether a failure came in the background stays with what is kept.
    let late = std::mem::take(&mut images.late);
    let looks = loading.looks();
    // The notes of the pictures with no pixels, taken before `needs` clears
    // them: `refresh` has taken those of the files that changed, so what is
    // left is of unchanged files, which keep their rows and their prints and
    // are not measured again.
    let mut notes = images.size_notes(&numbers);
    let (wanted, have) = Laid::needs(parts, renderer, &looks, Some(images));
    let mut kept = Images::new();
    for ((index, image), have) in wanted.into_iter().zip(have) {
        let key = image.key_in(&looks, parts[index].number);
        let Some(have) = have else {
            if let Some(measured) = notes.remove(&key) {
                kept.sized(key, measured);
            }
            continue;
        };
        match late.contains(&key) {
            true => kept.came(key, have),
            false => kept.insert(key, have),
        }
    }
    // What the documents no longer show, and what changed under them.
    let gone = std::mem::take(images).by_key.into_iter();
    let changed_keys: Vec<ImageKey> = changed.iter().map(|(key, _)| key.clone()).collect();
    let changed = (changed.into_iter()).filter_map(|(key, image)| Some((key, image?)));
    kept.replaced = (gone.chain(changed))
        .filter_map(|(key, image)| Some((key, image.ok()?)))
        .collect();
    let under_way = loads.keys().filter(|key| !changed_keys.contains(key));
    loads.reconcile(under_way.cloned().map(Entry::Kept).collect());
    kept.restore(others);
    *images = kept;
}

/// The job that runs `ask`, work whose result is no image, under `key`
/// ([`ImageKey::Answer`]), for `loading`'s run: [`Loads::ask`] starts it.
pub(crate) fn asking(key: ImageKey, ask: crate::load::jobs::Ask, loading: &Loading) -> Job {
    Job::asking(key, ask, false, Arc::new(context(loading, None)))
}

/// Stops the loads of the pages of the PDF numbered `number` that are under
/// way, as its worker was ended and they draw the version before; what the
/// other documents of the session load goes on.
pub(crate) fn stop_pages(number: usize, loads: &mut Loads) {
    let of_others = loads.keys().filter(|key| key.document() != number);
    loads.reconcile(of_others.cloned().map(Entry::Kept).collect());
}

/// Brings `images` up to date for the PDF numbered `number`, which was read
/// again, whatever its pages were: each picture it holds is set aside, for
/// [`Images::take_replaced`]; nothing reads them for a page, so a page of the
/// new version has no stand-in while its own is drawn. The loads of its pages
/// under way stop, as they draw the version before. What the other
/// documents of the session hold, and their loads, are kept as they are.
pub(crate) fn reload_pages(number: usize, images: &mut Images, loads: &mut Loads) {
    let others = images.take_besides(&[number]);
    let mut kept = Images::new();
    let gone = std::mem::take(images).by_key.into_iter();
    kept.replaced = (gone.filter_map(|(key, image)| Some((key, image.ok()?)))).collect();
    stop_pages(number, loads);
    kept.restore(others);
    *images = kept;
}

/// The jobs that load the images of `parts`, as a load in the background
/// does them, in the order of the documents: their images, diagrams and
/// headings, and those in the middle of text for a part that reads them.
/// Nothing starts: the caller says which of them load, as
/// [`Loads::want`] does.
pub fn jobs(parts: &[Part<'_>], loading: &Loading) -> Vec<Job> {
    let renderers = background_renderers(loading);
    let renderer: &dyn Renderer = match &renderers {
        Some(renderers) => renderers,
        None => &NoRenderer,
    };
    let looks = loading.looks();
    let (mut wanted, _) = Laid::needs(parts, renderer, &looks, None);
    // A page is drawn by the worker of its PDF, which only the pager's
    // loading names.
    wanted.retain(|&(index, ref image)| {
        !matches!(image, Wanted::Page(_)) || loading.draws(parts[index].number)
    });
    let programs = programs(&wanted, renderers.as_ref());
    let in_text = crate::typeset::images::plan::inline_keys(parts, renderer, &looks);
    let context = Arc::new(context(loading, renderers));
    let jobs = wanted
        .into_iter()
        .zip(programs)
        .map(|((index, image), program)| {
            let part = &parts[index];
            let key = image.key_in(&looks, part.number);
            let in_text = in_text.contains(&key);
            job(part, (key, in_text), image, program, &context, loading)
        });
    jobs.collect()
}

/// Starts loading every image of `parts` in the background in `loads`,
/// as a reload loads a new one, for the documents shown first: each has
/// nothing that tells its size standing in for it in `images` until it
/// comes. A picture that the pager may let go of is only measured
/// ([`Job::measuring`]): it comes as its size, and the pager decodes it
/// when the view comes near it; diagrams, headings and pictures in text
/// load whole. What else `images` holds, such as the images of the files
/// shown with `parts`, stays.
///
/// The signals are not caught, as for [`reload_in_background`].
pub fn load_in_background(
    parts: &[Part<'_>],
    loading: &Loading,
    images: &mut Images,
    loads: &mut Loads,
) {
    let jobs = jobs(parts, loading);
    for job in &jobs {
        images.wait(job.key.clone(), Placeholder::Unsized);
        images.shown.push(job.key.clone());
    }
    let jobs = jobs.into_iter().map(|job| job.measuring().unwrap_or(job));
    loads.reconcile(loads.adding(jobs.map(Entry::Again).collect()));
}

/// The keys of the images of `parts` that [`load_in_background`] would
/// load, in the order of the documents, to tell how tall the documents are
/// before their images load, such as whether they are longer than the
/// window: the caller stands a box in for each.
pub fn planned_keys(parts: &[Part<'_>], loading: &Loading) -> Vec<ImageKey> {
    let renderers = background_renderers(loading);
    let renderer: &dyn Renderer = match &renderers {
        Some(renderers) => renderers,
        None => &NoRenderer,
    };
    let mut keys = Laid::needs_keys(parts, renderer, &loading.looks());
    // The pages of a PDF are for the pager's loading, with its worker.
    keys.retain(|key| !matches!(key, ImageKey::Page { .. }) || loading.draws(key.document()));
    keys
}

/// The renderers the settings choose for drawing diagrams in the
/// background, without a flag to stop them; `None` with diagrams off.
fn background_renderers(loading: &Loading) -> Option<Renderers> {
    (loading.diagrams).then(|| {
        let (commands, external) = chosen(loading);
        Renderers::new(commands, external)
    })
}

/// Whether a program outside kiri draws each of the images `wanted`, with
/// `renderers`; asked before they move into the context of the jobs.
fn programs(wanted: &[(usize, Wanted<'_>)], renderers: Option<&Renderers>) -> Vec<bool> {
    let program = |image: &Wanted<'_>| match image {
        Wanted::Diagram { language, .. } => {
            renderers.is_some_and(|renderers| renderers.runs_programs_for([*language]))
        }
        Wanted::Heading { .. } | Wanted::Url(_) | Wanted::File(_) | Wanted::Page(_) => false,
    };
    wanted.iter().map(|(_, image)| program(image)).collect()
}

/// The job that loads `image` of `part`, keyed `key`, in the background,
/// as `context` says, with a heading drawn as `loading` says. `program`
/// tells whether a program outside kiri draws it, and `in_text` whether
/// the image is shown in the middle of text.
fn job(
    part: &Part<'_>,
    (key, in_text): (ImageKey, bool),
    image: Wanted<'_>,
    program: bool,
    context: &Arc<Context>,
    loading: &Loading,
) -> Job {
    let (fetch, compute) = match image {
        Wanted::Heading { level, words, .. } => {
            let look = loading
                .headings
                .expect("headings are wanted only with a look");
            let what = What::Heading {
                words,
                look: *look.level(level),
                cell: look.cell,
            };
            (None, what)
        }
        Wanted::Url(url) => {
            let fetch = Fetch::Url {
                url: url.to_owned(),
                base: part.base.to_path_buf(),
            };
            (Some(fetch), What::Decode)
        }
        Wanted::File(name) => {
            // The part's base is the path the file was opened by, which a
            // name that is not UTF-8 does not survive.
            let fetch = Fetch::Path {
                path: file_path(name, part.base),
            };
            (Some(fetch), What::Decode)
        }
        Wanted::Page(page) => {
            let ImageKey::Page { width, .. } = key else {
                unreachable!("a page's key is a page's");
            };
            let page = Page {
                number: page.number,
                width,
                // As its box is made: a worker that a hostile file has taken
                // over hands no larger picture to the pager.
                tallest: fitted_height(page.points(), width).min(LARGEST_PAGE),
            };
            (None, What::Page(page))
        }
        Wanted::Diagram {
            language,
            source,
            line,
        } => {
            let what = What::Diagram {
                language: language.to_owned(),
                source: source.into_owned(),
                line,
                by_line: part.by_line,
            };
            (None, what)
        }
    };
    let context = Arc::clone(context);
    Job {
        key,
        fetch,
        compute,
        program,
        in_text,
        context,
    }
}

/// What the jobs of a load in the background need, as `loading` says,
/// with `renderers` for diagrams.
fn context(loading: &Loading, renderers: Option<Renderers>) -> Context {
    let renderer: Box<dyn Renderer + Send + Sync> = match renderers {
        Some(renderers) => Box::new(renderers),
        None => Box::new(NoRenderer),
    };
    Context {
        renderer,
        theme: loading.theme,
        formula: loading.formula,
        panel: loading.settings.diagram_background_panel,
        largest: loading.largest,
        max_file_size: loading.max_file_size,
        animated: loading.playback != crate::typeset::caps::Playback::None,
        fonts: Arc::clone(&loading.fonts),
        workers: (loading.pdf.as_ref()).map_or_else(PdfWorkers::default, |pdf| pdf.workers.clone()),
    }
}

/// The commands the settings choose for diagrams, and how they run,
/// without a flag to stop them.
fn chosen(loading: &Loading) -> (BTreeMap<String, Command>, ExternalSettings) {
    let (env, settings) = (loading.env, loading.settings);
    let search = Search::new(env);
    let commands = find::commands(
        &settings.diagram_commands,
        &settings.diagram_no_search,
        &search,
    );
    let external = ExternalSettings {
        time_limit: settings.diagram_timeout,
        work_dir: config::cache_directory(env).map(|cache| cache.join("diagrams")),
        ..ExternalSettings::new(config::temp_directory(env))
    };
    (commands, external)
}

#[cfg(test)]
mod tests;
