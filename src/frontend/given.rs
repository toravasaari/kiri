//! A file among several, ready to show: what it is shown as (`Shown`), the
//! messages after it (`Drawn`), and the loading of the images of the
//! documents among them.
//!
//! `Given` is the file ready to show; `Shown` and `Drawn` are what it comes
//! to.
//!
//! What does not belong here is the opening of a file (`open.rs`), nor how
//! the files are shown together, in the pager or printed (`pager.rs` and
//! `print.rs`).

use std::io::{self, Read};
use std::path::{Path, PathBuf};

use crate::config::Settings;
use crate::images::{Format, ImageError, ImageKey, Images, Part, Source};
use crate::load::worker::share::Share;
use crate::session::look::Look;
use crate::session::settings::Paging;
use crate::session::sources::FileKind;
use crate::typeset::caps::Capabilities;
use crate::typeset::diagnostic::{Code, Diagnostic};
use crate::typeset::images::Measured;
use crate::typeset::input::Input;
use crate::typeset::model::{Block, Document, Place, SourceMap};
use crate::typeset::source_lines;

use super::adjusted::Adjusted;
use super::loads::{Guard, load_parts, measure_image_file, part, read_image_file};
use super::open::{Content, Opened, image_reader, parse_options};
use super::pdf::late::first_wait;
use super::pdf::opens::{self, Opening, Taken};
use super::pdf::{self, Pdf};
use super::route::{Context, Run};
use super::{Failure, tell};

/// A file as `open` gave it, or what it is called and why it cannot be.
type Opens = Result<Opened, (PathBuf, String)>;

/// The files `opened`, ready to show, in their order. The PDFs among them
/// come first, so that their opens are asked side by side before any other
/// file is parsed, and they are waited for after ([`take_opens`]). Those that
/// are opened at their turn ([`opens_at_turn`]) are left unopened. A signal that comes
/// meanwhile is the failure.
pub(super) fn given_all(run: &Run, opened: Vec<Opens>) -> Result<Vec<Given>, Failure> {
    let mut opened: Vec<(usize, Opens)> = opened.into_iter().enumerate().collect();
    opened.sort_by_key(
        |(_, opened)| !matches!(opened, Ok(file) if matches!(file.content, Content::Pdf(_))),
    );
    let mut given = Vec::new();
    for (number, opened) in opened {
        let file = match opened {
            Ok(opened) => given_from(run, opened, number),
            Err((path, error)) => Some(Given::failed(path, error)),
        };
        given.extend(file.map(|file| (number, file)));
    }
    given.sort_by_key(|(number, _)| *number);
    let mut given: Vec<Given> = given.into_iter().map(|(_, file)| file).collect();
    if !opens_at_turn(run) {
        take_opens(run, &mut given)?;
    }
    Ok(given)
}

/// Whether each PDF of `run` is opened only when its turn to print comes:
/// printed, with `paging = never`, among several files. A PDF alone has its
/// turn at once, and one that cannot be shown is told before anything else.
fn opens_at_turn(run: &Run) -> bool {
    run.adjusted.paging == Paging::Never && !run.lone
}

/// Waits for the opens of the PDFs of `given`, and makes each the document of
/// its pages, or a file that failed. A PDF alone is waited for until it opens;
/// among several files, those that have not opened in a moment are left as
/// opens that wait ([`first_wait`]).
fn take_opens(run: &Run, given: &mut [Given]) -> Result<(), Failure> {
    let (mut at, mut openings) = (Vec::new(), Vec::new());
    for (number, file) in given.iter_mut().enumerate() {
        if matches!(file.shown, Shown::Pdf(_)) {
            let shown = std::mem::replace(&mut file.shown, Shown::AsIs(String::new()));
            let Shown::Pdf(opening) = shown else {
                unreachable!("it is a PDF");
            };
            at.push(number);
            openings.push(opening);
        }
    }
    let (platform, mut guard) = (run.context.platform, run.guard.borrow_mut());
    let opened: Vec<Taken> = if run.lone {
        let opened = opens::wait_for(platform, openings, &mut guard)?;
        opened.into_iter().map(Ok).collect()
    } else {
        first_wait(platform, openings, &mut guard)?
    };
    for (at, opened) in at.into_iter().zip(opened) {
        let file = &mut given[at];
        match opened {
            Err(opening) => file.shown = Shown::Pdf(opening),
            Ok(opened) => (file.shown, file.pdf) = opened_pdf(opened, &file.name),
        }
    }
    Ok(())
}

/// What the file that holds `content` is for `E`, as [`FileKind`] says:
/// `file` is its path, if it has one, and `is_file` tells whether that is a
/// regular file.
pub(super) fn edit_kind(
    content: &Content,
    file: Option<&Path>,
    is_file: impl Fn(&Path) -> bool,
) -> FileKind {
    match content {
        Content::Pdf(_) => FileKind::Pdf,
        Content::Image { .. } => FileKind::Image,
        Content::Text(_) if file.is_some_and(|file| !is_file(file)) => FileKind::NotRegular,
        Content::Text(_) => FileKind::Regular,
    }
}

/// The file `opened`, numbered `number` among the files, ready to show;
/// `None` for text that is not shown, as the configuration file could not be
/// read. The open of a PDF that is shown is asked for here, unless it is
/// opened at its turn, and waited for by [`take_opens`].
fn given_from(run: &Run, opened: Opened, number: usize) -> Option<Given> {
    let (settings, caps, lone) = (&run.settings, &run.caps, run.lone);
    let reload =
        (lone && opened.reloadable(run.context.platform)).then_some((opened.input, opened.look));
    // A pipe given by its path is read to its end already, so the images
    // of a document alone from one are relative to the current directory.
    let alone = opened.input.shown_alone();
    let platform = run.context.platform;
    let file = (opened.file).filter(|file| alone || !lone || platform.is_file(file));
    let kind = edit_kind(&opened.content, file.as_deref(), |path| {
        platform.is_file(path)
    });
    let name = opened.path.display().to_string();
    let mut warnings = Vec::new();
    let warn = |warning: Diagnostic| {
        // On standard error at once for a file alone, and in the pager too.
        if lone {
            tell(platform, &warning);
        }
        warnings.push(warning);
    };
    let shown = match opened.content {
        Content::Image { format, head, rest } => Shown::Image { format, head, rest },
        // The configuration file's error tells why.
        Content::Pdf(_) if !run.documents => return None,
        // The worker's handle starts only for a PDF that is shown.
        Content::Pdf(held) => {
            let opening = match pdf::unshown(run) {
                Some(why) => Err(why.to_owned()),
                None => Opening::new(run, file.as_deref(), held, number),
            };
            match opening {
                Ok(mut opening) => {
                    if !opens_at_turn(run) {
                        opening.ask();
                    }
                    Shown::Pdf(opening)
                }
                Err(why) => Shown::Failed(format!("{name}: {why}")),
            }
        }
        // The configuration file's error tells why.
        Content::Text(_) if !run.documents => return None,
        Content::Text(source) => match opened.input {
            // Plain output gets the source as it is, as from cat.
            Input::Diagram(_) | Input::Text if !caps.styling => Shown::AsIs(source),
            input => {
                let (options, style) = parse_options(settings);
                match input.parse(&source, &opened.path, &options, style, warn) {
                    Ok(document) => match input {
                        Input::Diagram(language) => Shown::Diagram {
                            document,
                            language,
                            source,
                        },
                        _ => Shown::Document {
                            document,
                            images: input.loads_images(),
                        },
                    },
                    Err(error) => Shown::Failed(error),
                }
            }
        },
    };
    Some(Given {
        name,
        path: opened.path,
        file,
        shown,
        warnings,
        drawn: None,
        reload,
        pdf: None,
        kind,
    })
}

/// `given`, an image file read whole into `Shown::Read`, or failed with why
/// it cannot be read; any other file as it is. It is for a file shown on its
/// own, and for files among which the pager surely opens; among several that
/// may be printed, [`measured`] reads only their sizes.
pub(super) fn read_whole(context: &Context, caps: &Capabilities, mut given: Given) -> Given {
    given.shown = match std::mem::replace(&mut given.shown, Shown::AsIs(String::new())) {
        Shown::Image { format, head, rest } => {
            let image = image_reader(context.platform, given.file.as_deref(), head, rest)
                .map_err(|error| format!("{}: {error}", given.path.display()))
                .and_then(|reader| read_image_file(context, caps, &given.path, format, reader));
            match image {
                Ok(image) => Shown::Read(image),
                Err(error) => Shown::Failed(error),
            }
        }
        shown => shown,
    };
    given
}

/// `given`, an image file among several that are read from regular files,
/// measured and not read: `Shown::Sized`, so that the files are not all held
/// decoded while it is decided whether the pager opens. A file that is not
/// of that kind, or whose size cannot be read, is read whole instead, as
/// [`read_whole`] reads it, and fails with why it cannot be read.
pub(super) fn measured(context: &Context, caps: &Capabilities, mut given: Given) -> Given {
    if let Shown::Image {
        format, rest: None, ..
    } = given.shown
        && caps.draws_images()
        && !needs_its_format(format, &given.path)
        && let Ok(reader) = open_again(context, &given)
        && let Ok(measured) = measure_image_file(context, &given.path, format, reader)
    {
        given.shown = Shown::Sized { measured };
        return given;
    }
    read_whole(context, caps, given)
}

/// Whether an image file at `path` read as `format` can be decoded only
/// with that format: a TGA has no signature, so the loads, which tell the
/// format by the bytes and the name, cannot read one a name does not say.
fn needs_its_format(format: Format, path: &std::path::Path) -> bool {
    use image::ImageFormat::Tga;
    format == Format::Raster(Tga) && image::ImageFormat::from_path(path).ok() != Some(Tga)
}

/// The image file `given` is, opened again from its start.
pub(super) fn open_again(context: &Context, given: &Given) -> io::Result<Box<dyn Read>> {
    image_reader(context.platform, given.file.as_deref(), Vec::new(), None)
}

/// A file among several, ready to show.
pub(super) struct Given {
    /// What its header calls it.
    pub(super) name: String,
    /// What errors and warnings call it.
    pub(super) path: PathBuf,
    /// The file, or `None` for standard input.
    pub(super) file: Option<PathBuf>,
    pub(super) shown: Shown,
    /// What is told about it before it is shown, besides its images. A
    /// file alone has told them already, and the pager tells them too.
    pub(super) warnings: Vec<Diagnostic>,
    /// What is told after it is shown: why its diagram was not drawn, for
    /// a diagram file.
    pub(super) drawn: Option<Drawn>,
    /// For a document alone read from a regular file: how it was read, so
    /// that the pager can read it again.
    pub(super) reload: Option<(Input, Option<Look>)>,
    /// The worker that draws the pages of the PDF it is, if it is one.
    pub(super) pdf: Option<Share>,
    /// What the file is for `E`, as the session's source records it.
    pub(super) kind: FileKind,
}

/// What a file among several is shown as.
pub(super) enum Shown {
    /// An image in `format`, read when it is shown, as `image_reader`
    /// reads it.
    Image {
        format: Format,
        head: Vec<u8>,
        rest: Option<Box<dyn Read>>,
    },
    /// An image file read whole.
    Read(Source),
    /// An image file that is not read yet, of which only the natural size is
    /// known, which is all that tells how many rows it takes: the pager reads
    /// it near the view.
    Sized { measured: Measured },
    /// A document, with its images unless it is text.
    Document { document: Document, images: bool },
    /// A diagram file in `language`: `source`, and the document of its
    /// code, shown where it is not drawn.
    Diagram {
        language: &'static str,
        source: String,
        document: Document,
    },
    /// Text written as it is.
    AsIs(String),
    /// Nothing, as the file cannot be shown: why, told as an error.
    Failed(String),
    /// A PDF whose open has not been taken: it is opened at its turn to print,
    /// or had not come when the first wait was over.
    Pdf(Opening),
}

/// What the file called `name` is once its PDF has `opened`: the document of
/// its pages and the worker that draws them, or a file that failed.
pub(super) fn opened_pdf(opened: Result<Pdf, String>, name: &str) -> (Shown, Option<Share>) {
    match opened {
        Ok(pdf) => {
            let shown = Shown::Document {
                document: pdf.document,
                images: true,
            };
            (shown, Some(pdf.worker))
        }
        Err(why) => (Shown::Failed(format!("{name}: {why}")), None),
    }
}

impl Given {
    /// The file called `name` that is `shown`, with nothing told about it.
    pub(super) fn new(name: String, path: PathBuf, shown: Shown) -> Self {
        Given {
            name,
            path,
            file: None,
            shown,
            warnings: Vec::new(),
            drawn: None,
            reload: None,
            pdf: None,
            kind: FileKind::default(),
        }
    }

    /// The file at `path`, which could not be opened for `error`.
    pub(super) fn failed(path: PathBuf, error: String) -> Self {
        Given {
            kind: FileKind::NotOpened,
            ..Self::new(path.display().to_string(), path, Shown::Failed(error))
        }
    }

    /// Whether the file cannot be shown.
    pub(super) fn is_failed(&self) -> bool {
        matches!(self.shown, Shown::Failed(_))
    }
}

/// What is told after a diagram file is shown.
pub(super) enum Drawn {
    /// It was drawn: the file is its image, and there is nothing to tell.
    Done,
    /// It could not be drawn: why, told as an error.
    Failed(Diagnostic),
    /// It could not be drawn, and the document tells why.
    Told,
    /// Nothing could draw it.
    Hint(Diagnostic),
}

/// The images of the documents among `given`, loaded and drawn as
/// `load_parts` loads them, keyed by the number of each among them. The
/// diagram of a diagram file is drawn also with images off, as it is on
/// its own, and text has none.
pub(super) fn load_given(
    context: &Context,
    given: &[Given],
    settings: &Settings,
    adjusted: Adjusted,
    caps: &Capabilities,
    documents: bool,
    guard: &mut Guard,
) -> Result<Images, Failure> {
    if !caps.draws_images() {
        return Ok(Images::new());
    }
    let parts: Vec<Part> = (given.iter().enumerate())
        .filter_map(|(number, given)| {
            let document = match &given.shown {
                Shown::Document { document, images }
                    if *images && settings.images.shown() && documents =>
                {
                    document
                }
                Shown::Diagram { document, .. } => document,
                _ => return None,
            };
            let file = given.file.as_deref();
            Some(part(document, file, number))
        })
        .collect();
    load_parts(context, &parts, settings, adjusted, caps, guard)
}

/// The diagram file `given`, numbered `number` among the files shown,
/// made an image file where its diagram in `images` was drawn: the image
/// is then keyed by the file's name. Otherwise what is told after it is
/// shown, as for a diagram file on its own.
pub(super) fn drawn(
    number: usize,
    given: &mut Given,
    images: &mut crate::images::Images,
    settings: &Settings,
    adjusted: Adjusted,
    caps: &Capabilities,
    fonts: &std::sync::Arc<crate::typeset::fonts::Fonts>,
) -> Option<Drawn> {
    let Shown::Diagram {
        language, source, ..
    } = &given.shown
    else {
        return None;
    };
    let language = *language;
    let looks = crate::typeset::images::Looks {
        diagram_base: crate::typeset::images::diagram_look_for(
            &settings.theme,
            caps,
            settings.diagram_background_panel,
        ),
        fonts: Some(std::sync::Arc::clone(fonts)),
        ..Default::default()
    };
    let key = ImageKey::rendered(language, source)
        .with_look(looks.diagram_look())
        .in_document(number);
    let path = given.path.display();
    match images.remove(&key) {
        Some(Ok(image)) => {
            let name = given.name.clone();
            images.insert(ImageKey::from(name.as_str()).in_document(number), Ok(image));
            // The file's lines are still there to go to, at the diagram's top.
            let mut document = Document::new(vec![Block::ImageFile(name)]);
            document.places = SourceMap::of(source_lines::count(source));
            document.places.insert(vec![0], Place::file(source.len()));
            given.shown = Shown::Document {
                document,
                // The image is in the store; the file named is not an image.
                images: false,
            };
            Some(Drawn::Done)
        }
        Some(Err(error)) => {
            let (code, reason) = match &error {
                ImageError::Diagram { reason, .. } => (Code::Diagram, reason.to_string()),
                error => (Code::Image, error.to_string()),
            };
            // Back in, so that the document tells it below the source.
            images.insert(key, Err(error));
            Some(match settings.render_errors.stderr() {
                true => Drawn::Failed(Diagnostic::new(code, reason).in_file(path.to_string())),
                false => Drawn::Told,
            })
        }
        // Not drawn, though it could have been shown: no renderer for it.
        None if adjusted.diagrams && caps.draws_fine_images() => {
            let hint = format!(
                "no program to draw {} diagrams; see --doctor",
                crate::diagrams::display_name(language)
            );
            Some(Drawn::Hint(
                Diagnostic::new(Code::NoDiagramProgram, hint).in_file(path.to_string()),
            ))
        }
        None => None,
    }
}

/// The image file `name` among several, as a file to render.
pub(super) fn image_file(name: String) -> crate::typeset::model::File {
    let document = Document::new(vec![Block::ImageFile(name.clone())]);
    crate::typeset::model::File::new(name, document)
}
