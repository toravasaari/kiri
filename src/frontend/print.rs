//! Printing the files, for output that is not a terminal's pager. Each file is
//! printed under its header as it comes, an image file is read only then, and
//! kitty is checked to hold the images that were sent.
//!
//! `print_files` prints the files, `print_pdf` a PDF under its header, and
//! `print_pdf_pages` its pages, one at a time. `print_pdf` and `Held`, whose
//! `check` makes sure that kitty holds the images that were sent, are used by
//! the pager's print fallback too.
//!
//! What does not belong here is the choice to print instead of paging
//! (`src/session/plan.rs`) nor the rendering itself (`src/present/render.rs`).

use std::cell::Cell;
use std::io::{self, Read, Write};
use std::path::Path;

use crate::images::{Format, ImageKey, Images, Source};
use crate::load::worker::share::Share;
use crate::load::worker::workers::PdfWorkers;
use crate::present::adapter::Sending;
use crate::present::encoder::Encoder;
use crate::present::output::Page;
use crate::session::plan;
use crate::typeset::caps::Capabilities;
use crate::typeset::driver::joined;
use crate::typeset::inputs::Inputs;
use crate::typeset::model::Document;

use super::given::{Drawn, Given, Shown, image_file, opened_pdf};
use super::loads::{Guard, load_parts_of, part, read_image_file};
use super::open::image_reader;
use super::pdf;
use super::route::{self, Context, Show, tell_drawn, told, told_line};
use super::{Failure, Platform, tell};

/// Sets `inputs` up for printing, and returns the output that the files are
/// printed to: their animations show their first frame, and the output
/// wraps kitty's graphics for tmux when the capabilities say so.
pub(super) fn begin<'a>(platform: &'a dyn Platform, inputs: &mut Inputs) -> impl Write + use<'a> {
    plan::printing(inputs.reading.as_mut());
    inputs.caps = plan::printing_still(inputs.caps.clone());
    crate::term::wrapped(platform.stdout(), &inputs.caps)
}

/// Prints `given`, each file under its header, as it comes: an image file
/// is read only then, so that no more than one is held at once. A file
/// alone has no header. A warning about a file is told before it, and why
/// the diagram of a diagram file was not drawn after it; a file that cannot
/// be shown is told about at its place and noted in `failed`. A PDF is
/// opened when its turn comes and prints under its header, a page at a time
/// ([`print_pdf`]), and a signal that `guard`
/// catches meanwhile stops it and is the failure. Writing stops at a closed
/// pipe, which is no failure.
pub(super) fn print_files(
    show: &Show,
    given: Vec<Given>,
    inputs: &mut Inputs,
    guard: &mut Guard,
) -> Result<(), Failure> {
    let Show {
        context,
        sending,
        settings,
        lone,
        failed,
        ..
    } = *show;
    let platform = context.platform;
    let mut out = begin(platform, inputs);
    let mut apart = false;
    let held = Held::new(platform, *sending);
    // The number last used for a piece that print mode places: one for
    // all the files, or two that show one image would place it under the
    // same numbers.
    let mut next = sending.print_start;
    for (number, given) in given.into_iter().enumerate() {
        let name = given.name;
        let drawn = given.drawn;
        for warning in given.warnings.iter().filter(|_| !lone) {
            tell(platform, warning.clone().in_file(&name));
        }
        let mut image = |image: Source, name: String, inputs: &mut Inputs, out: &mut _| match lone {
            true => print_alone(image, Page::default(), inputs, &held, out),
            false => print_image(image, name, number, apart, inputs, (&held, &mut next), out),
        };
        let (shown, pdf) = at_turn(platform, (given.shown, given.pdf), &name, guard)?;
        let shown = match shown {
            Shown::Failed(error) => {
                told(platform, failed, error);
                continue;
            }
            Shown::Image { format, head, rest } => {
                let file = (given.file.as_deref(), given.path.as_path(), name.as_str());
                match read_now(context, &inputs.caps, file, (format, head, rest)) {
                    Ok(read) => image(read, name, inputs, &mut out),
                    Err(error) => {
                        told(platform, failed, error);
                        continue;
                    }
                }
            }
            Shown::Read(read) => image(read, name, inputs, &mut out),
            Shown::Sized { .. } | Shown::Pdf(_) => unreachable!("neither is left to print"),
            // A PDF, its pages drawn by its worker.
            Shown::Document { ref document, .. } if let Some(worker) = &pdf => {
                let workers = PdfWorkers::one(number, worker.clone());
                let pages = (document, number, name.as_str(), &workers);
                let counter = (&held, &mut next);
                print_pdf(show, pages, apart, inputs, counter, guard, &mut out)?
            }
            // The diagram that was drawn, on the page of the theme.
            Shown::Document { .. } if lone && matches!(drawn, Some(Drawn::Done)) => {
                print_drawn(&name, number, inputs, &held, &mut out)
            }
            Shown::Document { document, .. } => {
                let stderr = settings.render_errors.stderr();
                for warning in inputs.images.warnings_in(number, stderr) {
                    tell(platform, told_line(lone, &name, warning));
                }
                let file = crate::typeset::model::File::new(name, document);
                let printed = print_file(
                    &file,
                    (number, apart, lone),
                    inputs,
                    (&held, &mut next),
                    &mut out,
                );
                // What the layout left on its first frame is known by now.
                for (_, note) in (inputs.images.notes().into_iter()).filter(|(at, _)| *at == number)
                {
                    tell(platform, told_line(lone, &file.name, note));
                }
                printed
            }
            // What could not be drawn is told after it.
            Shown::Diagram { document, .. } => {
                let file = crate::typeset::model::File::new(name, document);
                print_file(
                    &file,
                    (number, apart, lone),
                    inputs,
                    (&held, &mut next),
                    &mut out,
                )
            }
            Shown::AsIs(text) => print_as_is(
                name,
                &text,
                (number, apart, lone),
                inputs,
                (&held, &mut next),
                &mut out,
            ),
        };
        apart = true;
        if let Err(error) = shown.and_then(|()| out.flush()) {
            return route::shown(Err(error));
        }
        if let Some(drawn) = &drawn {
            tell_drawn(platform, drawn, failed);
        }
    }
    Ok(())
}

/// The image file in `format`, read from `file`, called `path` in errors and
/// `name` among the files, now that it is printed.
fn read_now(
    context: &Context,
    caps: &Capabilities,
    (file, path, name): (Option<&Path>, &Path, &str),
    (format, head, rest): (Format, Vec<u8>, Option<Box<dyn Read>>),
) -> Result<Source, String> {
    let reader = image_reader(context.platform, file, head, rest)
        .map_err(|error| format!("{name}: {error}"))?;
    read_image_file(context, caps, path, format, reader)
}

/// The file called `name` that is `shown`, with its worker, now that its turn
/// has come: a PDF not opened yet is opened, and comes to its pages as a
/// document with the worker that draws them, or to a file that failed.
fn at_turn(
    platform: &dyn Platform,
    (shown, worker): (Shown, Option<Share>),
    name: &str,
    guard: &mut Guard,
) -> Result<(Shown, Option<Share>), Failure> {
    let Shown::Pdf(opening) = shown else {
        return Ok((shown, worker));
    };
    Ok(opened_pdf(opening.wait(platform, guard)?, name))
}

/// Prints a PDF, `pages` as [`print_pdf_pages`] takes them: among several
/// files under its header, after the blank line that comes between two files
/// when `apart`, and then its pages.
pub(super) fn print_pdf(
    show: &Show,
    pages: (&Document, usize, &str, &PdfWorkers),
    apart: bool,
    inputs: &mut Inputs,
    (held, next): (&Held, &mut u32),
    guard: &mut Guard,
    out: &mut impl Write,
) -> Result<io::Result<()>, Failure> {
    let (_, number, name, _) = pages;
    if !show.lone {
        let header = crate::typeset::model::File::new(name.to_owned(), Document::default());
        let sending = (held.sending(), &mut *next);
        let printed =
            crate::present::render::render_file(&header, number, apart, inputs, sending, out);
        if let Err(error) = printed {
            return Ok(Err(error));
        }
    }
    print_pdf_pages(show, pages, inputs, (held, next), guard, out)
}

/// Prints the pages of `document`, a PDF's numbered `number` among the files
/// and called `name`, whose worker among `workers` draws them, as `show`
/// says, one at a time and a blank line apart, with no header: each page is
/// asked of the worker and waited for, printed with `next` numbering its
/// pieces, checked as [`Held::check`] does, and let go before the next is
/// asked, so that no more than one page's picture is held. A page the worker
/// could not draw prints why in its place and on stderr, and the next page
/// prints. After the pages, stderr tells each region whose text is left out
/// of them for want of a font. `guard` catches Ctrl-C, SIGTERM, SIGHUP and
/// Ctrl-\ from the first page on, so that none ends kiri in the middle of a
/// terminal's sequence: one that comes stops the print in a page's wait or
/// after the page being written, and is the failure. What writing came to is
/// the inner result.
pub(super) fn print_pdf_pages(
    show: &Show,
    (document, number, name, workers): (&Document, usize, &str, &PdfWorkers),
    inputs: &mut Inputs,
    (held, next): (&Held, &mut u32),
    guard: &mut Guard,
    out: &mut impl Write,
) -> Result<io::Result<()>, Failure> {
    let (context, settings, adjusted) = (show.context, show.settings, show.adjusted);
    guard.catch(context.platform.interrupt());
    let room = inputs.page_room();
    // Among files the first page is a blank line under the header.
    let (mut apart, mut written) = (!show.lone, Ok(()));
    // Whether the page before was drawn: a drawn page after it has no blank
    // line between them, as in the layout.
    let mut before_drawn = false;
    for block in &document.blocks {
        // Each page alone, in its document, as the layout keys it.
        let page = Document::new(vec![block.clone()]);
        let parts = [part(&page, None, number)];
        let choices = (settings, adjusted, &inputs.caps);
        let drawn = load_parts_of(
            context,
            &parts,
            choices,
            Some((room, workers.clone().among_files(!show.lone))),
            guard,
            |_| true,
        )?;
        let keys: Vec<ImageKey> = drawn.iter().map(|(key, _)| key.clone()).collect();
        inputs.images.extend(drawn);
        // A page that could not be drawn is told here as well as in its place.
        let stderr = settings.render_errors.stderr();
        for warning in inputs.images.warnings_in(number, stderr) {
            tell(context.platform, told_line(show.lone, name, warning));
        }
        let drawn_now = keys
            .iter()
            .any(|key| matches!(inputs.images.get(key), Some(Ok(_))));
        let apart_now = apart && !joined(before_drawn, drawn_now);
        written = print_page((&page, number), apart_now, inputs, (held, next), out);
        for key in &keys {
            inputs.images.remove(key);
            inputs.images.set_page_links(key, Vec::new());
        }
        if written.is_err() {
            break;
        }
        // After every page, the last included, so that a signal that came as
        // it was written stops the print.
        if let Some(signal) = guard.signal() {
            return Err(guard.stopped(signal));
        }
        apart = true;
        before_drawn = drawn_now;
    }
    // Once for the document, after its pages.
    let file = (!show.lone).then_some(name);
    for region in (workers.get(number).into_iter()).flat_map(|worker| worker.missing_fonts()) {
        tell(context.platform, pdf::missing_font(region, file));
    }
    // Catches a signal that came after the last check.
    match guard.release() {
        Some(signal) => Err(Failure::Signal(signal)),
        None => Ok(written),
    }
}

/// Prints `page`, a document of one page of the PDF numbered `number`, after
/// a blank line when `apart`, with `next` numbering its pieces, and checks
/// its picture as [`Held::check`] does.
fn print_page(
    (page, number): (&Document, usize),
    apart: bool,
    inputs: &Inputs,
    (held, next): (&Held, &mut u32),
    out: &mut impl Write,
) -> io::Result<()> {
    let sending = (held.sending(), next);
    let sent =
        crate::present::render::render_numbered((page, number), apart, inputs, sending, out)?;
    held.check(sent, &inputs.images, &inputs.caps, out)
}

/// Prints the diagram of the file `name`, numbered `number`, that was drawn
/// and is the only file, alone and on the page of the theme.
fn print_drawn(
    name: &str,
    number: usize,
    inputs: &mut Inputs,
    held: &Held,
    out: &mut impl Write,
) -> io::Result<()> {
    let key = ImageKey::from(name).in_document(number);
    let page = Page::of(&inputs.theme);
    match inputs.images.remove(&key) {
        Some(Ok(image)) => print_alone(image, page, inputs, held, out),
        _ => Ok(()),
    }
}

/// Prints `text` as it is: a file alone without a header, else under the
/// header of the file `name`, numbered `number`, `apart` or not, as
/// [`print_file`] does.
fn print_as_is(
    name: String,
    text: &str,
    (number, apart, lone): (usize, bool, bool),
    inputs: &Inputs,
    (held, next): (&Held, &mut u32),
    out: &mut impl Write,
) -> io::Result<()> {
    if lone {
        return held.platform.stdout().write_all(text.as_bytes());
    }
    let file = crate::typeset::model::File::new(name, Document::default());
    crate::present::render::render_file(&file, number, apart, inputs, (held.sending(), next), out)
        .and_then(|_| out.write_all(text.as_bytes()))
}

/// Prints `file`, numbered `number` among the files shown, under its
/// header, or without one when it is `lone`, after the blank line that
/// comes between two files when `apart`, and checks its images as
/// [`Held::check`] does. `next` numbers the pieces it places, for all the
/// files of the run, `lone` or not.
pub(super) fn print_file(
    file: &crate::typeset::model::File,
    (number, apart, lone): (usize, bool, bool),
    inputs: &Inputs,
    (held, next): (&Held, &mut u32),
    out: &mut impl Write,
) -> io::Result<()> {
    let sent = match lone {
        true => crate::present::render::render(&file.document, inputs, (held.sending(), next), out),
        false => crate::present::render::render_file(
            file,
            number,
            apart,
            inputs,
            (held.sending(), next),
            out,
        ),
    }?;
    held.check(sent, &inputs.images, &inputs.caps, out)
}

/// Prints `image`, a file alone, as large as fits the window and without a
/// header, on `page`, and checks it as [`Held::check`] does.
pub(super) fn print_alone(
    image: Source,
    page: Page,
    inputs: &Inputs,
    held: &Held,
    out: &mut impl Write,
) -> io::Result<()> {
    crate::present::render::render_image_on(image, &inputs.caps, held.sending(), page, out)
        .and_then(|(sent, images)| held.check(sent, &images, &inputs.caps, out))
}

/// Prints `image`, the image file `name` numbered `number` among the files
/// shown, under its header, as `render_file` prints a file, with the
/// images `inputs` holds, and checks it as [`Held::check`] does.
fn print_image(
    image: Source,
    name: String,
    number: usize,
    apart: bool,
    inputs: &mut Inputs,
    (held, next): (&Held, &mut u32),
    out: &mut impl Write,
) -> io::Result<()> {
    let key = ImageKey::from(name.as_str()).in_document(number);
    inputs.images.insert(key.clone(), Ok(image));
    let shown = crate::present::render::render_file(
        &image_file(name),
        number,
        apart,
        inputs,
        (held.sending(), next),
        out,
    )
    .and_then(|sent| held.check(sent, &inputs.images, &inputs.caps, out));
    inputs.images.remove(&key);
    shown
}

/// The check that kitty holds the images that were sent, for the files of
/// one run, with what the run's encoder sends by.
pub(super) struct Held<'a> {
    platform: &'a dyn Platform,
    sending: Sending,
    /// Whether kitty did not answer the check of a file's images.
    silent: Cell<bool>,
}

impl<'a> Held<'a> {
    /// What the encoder sends by.
    pub(super) fn sending(&self) -> &Sending {
        &self.sending
    }

    pub(super) fn new(platform: &'a dyn Platform, sending: Sending) -> Self {
        Held {
            platform,
            sending,
            silent: Cell::new(false),
        }
    }

    /// Flushes `out` and makes sure kitty holds the images `encoder` sent
    /// there, from `images`, to a terminal with `caps`. tmux drops output
    /// for a client that cannot keep up, and the images in it with it, so
    /// through tmux kiri asks kitty for them and sends again what it lost,
    /// a few times at most. Without tmux, nothing is asked. Once kitty did
    /// not answer at all, as from a pane tmux does not show, nothing more
    /// is asked, so that each file does not wait for it.
    pub(super) fn check(
        &self,
        mut encoder: Encoder,
        images: &Images,
        caps: &Capabilities,
        out: &mut impl Write,
    ) -> io::Result<()> {
        out.flush()?;
        for _ in 0..crate::present::encoder::AGAIN {
            let sent = encoder.take_sent();
            if sent.is_empty() || self.silent.get() {
                break;
            }
            let Some(lost) = self.platform.lost_images(&sent) else {
                self.silent.set(true);
                break;
            };
            for id in lost {
                encoder.send_again(id, images, caps, out)?;
            }
            out.flush()?;
        }
        Ok(())
    }
}
