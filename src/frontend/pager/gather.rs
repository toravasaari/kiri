//! Gathering the files given into the stream of the pager and of printing
//! after all (`print_files` does not use it): their documents, messages and
//! pictures. Each file's documents, its errors and warnings (`Messages`) and
//! the images that load for it (`Pictures`) are kept here. The route has read
//! or measured the image files already; `gather` puts those results into
//! `inputs`. `gather` makes `Gathered`; `PagerOnly` holds what only the pager
//! needs.

use std::cell::Cell;
use std::path::PathBuf;

use crate::images::{ImageKey, Images, Part};
use crate::session::sources::FileKind;
use crate::typeset::diagnostic::Diagnostic;
use crate::typeset::driver::Content;
use crate::typeset::inputs::Inputs;
use crate::typeset::model::{Block, Document, File};

use crate::frontend::given::{Drawn, Given, Shown, image_file};
use crate::frontend::loads::{part, without_path};
use crate::frontend::pdf::late::Pdfs;
use crate::frontend::route::{Show, told, told_line};
use crate::frontend::{Platform, tell};

/// What both the pager and printing after all need of the files given.
pub(super) struct Gathered {
    /// The files by their numbers; `Content::Files` borrows them.
    pub(super) files: Vec<File>,
    /// What is told of each file, by its number among `files`.
    pub(super) messages: Vec<Messages>,
    pub(super) pictures: Pictures,
    /// The workers of the PDFs among the files, and the opens that wait.
    pub(super) pdfs: Pdfs,
    /// The key of the image file shown on its own, if there is one.
    pub(super) alone: Option<ImageKey>,
}

impl Gathered {
    /// Whether there is one file. This is not `show.lone`: a broken
    /// configuration can leave one file of several.
    pub(super) fn one(&self) -> bool {
        self.files.len() == 1
    }
}

/// What the pager lays out: the document of a lone file, else
/// the files one after another.
pub(super) fn content_of(files: &[File]) -> Content<'_> {
    match files {
        [file] => Content::Document(&file.document),
        _ => Content::Files(files),
    }
}

/// What printing never needs.
pub(super) struct PagerOnly {
    /// The path each file was read from and what it is for `E`, by number.
    pub(super) origins: Vec<(Option<PathBuf>, FileKind)>,
    /// What the pager tells of a file alone, as it was read.
    pub(super) warned_of: Vec<Diagnostic>,
}

/// What is told of a file: before it is shown, and after.
pub(super) struct Messages {
    pub(super) warnings: Vec<Diagnostic>,
    pub(super) error: Option<String>,
    pub(super) drawn: Option<Drawn>,
}

impl Messages {
    /// Tells the warnings of a file and then its error, before it is shown.
    pub(super) fn tell_before(&self, platform: &dyn Platform, failed: &Cell<bool>) {
        for warning in &self.warnings {
            tell(platform, warning);
        }
        if let Some(error) = &self.error {
            told(platform, failed, error.clone());
        }
    }
}

/// The files whose pictures the pager's loads bring.
pub(super) struct Pictures {
    /// The documents whose images load later, by number, and the files they
    /// were read from.
    pub(super) documents: Vec<(usize, Option<PathBuf>)>,
    /// The image files among several, by number, and the paths they are read
    /// from; their jobs run as for a document's pictures.
    pub(super) image_files: Vec<(usize, PathBuf)>,
}

/// Gathers `given` into the files of one stream: the documents, errors and
/// warnings of each, and the image files, whose pictures or sizes, as the
/// route read or measured them, are put into `inputs`. The documents whose
/// images load later are those of the PDFs and the documents when `later` is
/// set and the images are shown.
pub(super) fn gather(
    show: &Show,
    given: Vec<Given>,
    later: bool,
    inputs: &mut Inputs,
) -> (Gathered, PagerOnly) {
    let Show { settings, lone, .. } = *show;
    // The workers that draw the pages of the PDFs, by the files' numbers, and
    // the opens that still wait.
    let pdfs = Pdfs::new(
        (given.iter().enumerate())
            .filter_map(|(number, given)| Some((number, given.pdf.clone()?)))
            .collect(),
    );
    let mut files = Vec::new();
    // What is told about each file, before and after it is shown.
    let mut messages = Vec::new();
    // What the pager tells of a file alone, as it was read.
    let mut warned_of = Vec::new();
    // The documents whose images load later, by number, and their files.
    let mut documents = Vec::new();
    // The numbers of the image files among several, whose jobs the pager's
    // loads run, as for a document's pictures.
    let mut image_files: Vec<(usize, PathBuf)> = Vec::new();
    // The key of the image file that is shown on its own, if it is.
    let mut alone = None;
    // The path each file was read from, which a link between them follows,
    // and what each file is for `E`, by the same numbers.
    let mut origins = Vec::new();
    for (number, given) in given.into_iter().enumerate() {
        origins.push((given.file.clone(), given.kind));
        if let Shown::Document { images: true, .. } | Shown::Pdf(_) = given.shown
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
                Document::new(vec![Block::Error(reason)]).into()
            }
            Shown::Read(image) => {
                let key = ImageKey::from(name.as_str()).in_document(number);
                alone = lone.then(|| key.clone());
                inputs.images.insert(key, Ok(image));
                image_file(name.clone()).document
            }
            Shown::Sized { measured } => {
                let key = ImageKey::from(name.as_str()).in_document(number);
                inputs.images.sized(key, measured);
                let path = (given.file.clone()).unwrap_or_else(|| given.path.clone());
                image_files.push((number, path));
                image_file(name.clone()).document
            }
            Shown::Document { document, .. } => {
                let stderr = settings.render_errors.stderr();
                for warning in inputs.images.warnings_in(number, stderr) {
                    warned.push(told_line(lone, &name, warning));
                }
                document.into()
            }
            Shown::Diagram { document, .. } => document.into(),
            // Plain output, the only one to get text as it is, has no
            // pager, nor do images read as they are shown.
            Shown::AsIs(text) => crate::typeset::parse::code(&text, None).into(),
            Shown::Image { .. } => unreachable!("an image file in the pager is read or measured"),
            Shown::Pdf(opening) => pdfs.note(number, &name, opening).into(),
        };
        messages.push(Messages {
            warnings: warned,
            error,
            drawn: given.drawn,
        });
        files.push(File { name, document });
    }
    let gathered = Gathered {
        files,
        messages,
        pictures: Pictures {
            documents,
            image_files,
        },
        pdfs,
        alone,
    };
    (gathered, PagerOnly { origins, warned_of })
}

/// The documents of `files` whose images load once the pager has opened, given
/// by `documents`, their numbers and the files they were read from, as parts.
pub(super) fn document_parts<'a>(
    documents: &'a [(usize, Option<PathBuf>)],
    files: &'a [File],
) -> Vec<Part<'a>> {
    (documents.iter())
        .map(|(number, file)| part(&files[*number].document, file.as_deref(), *number))
        .collect()
}

/// The image file `number` among `files` as a part: its base is the path it
/// is read from.
pub(super) fn image_part<'a>(
    files: &'a [File],
    number: usize,
    path: &'a std::path::Path,
) -> Part<'a> {
    Part {
        document: &files[number].document,
        number,
        base: path,
        by_line: false,
        inline_images: false,
    }
}

/// The warnings about `images` of `parts`, documents among `files`, under
/// each file's name, by the file's number among `files`.
pub(super) fn told_files(
    images: &Images,
    parts: &[Part],
    files: &[File],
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
