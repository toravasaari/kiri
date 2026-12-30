//! Opening a file at a path, the README of a directory or standard input.
//! What is opened is read far enough to tell what it is.
//!
//! `Opened` is what an open gives: the file read far enough to tell what it
//! is. `parse_options` gives the options Markdown is read with, and
//! `refuse_special` refuses a pipe or a device before it is opened.
//!
//! What does not belong here is what the file is shown as, which `given.rs`
//! decides, nor the guess of its format from its bytes
//! (`src/typeset/input.rs`).

use std::io::{self, Cursor, Read};
use std::path::{Path, PathBuf};

use crate::config::Settings;
use crate::images::Format;
use crate::session::look::Look;
use crate::typeset::images::url::read_at_most;
use crate::typeset::input::Input;
use crate::typeset::inputs::FrontMatterStyle;
use crate::typeset::parse::ParseOptions;

use super::Platform;

/// Why `path` is not to be read: it is there and is not a regular file. A
/// pipe or a device is seen so before it is opened, as to open a pipe waits
/// for a writer.
pub(super) fn refuse_special(platform: &dyn Platform, path: &Path) -> Result<(), &'static str> {
    if platform.look(path).is_ok() && !platform.is_file(path) {
        return Err("not a regular file");
    }
    Ok(())
}

/// What errors and warnings call standard input. Without an extension, so
/// that the content tells what standard input is, as for such a file.
pub(super) const STDIN: &str = "<stdin>";

/// A file opened and read far enough to tell what it is.
pub(super) struct Opened {
    /// What errors and warnings call it: its path, the README's for a
    /// directory, or `<stdin>`.
    pub(super) path: PathBuf,
    /// The file, or `None` for standard input.
    pub(super) file: Option<PathBuf>,
    /// How the file looked before it was read, when it could be looked at.
    pub(super) look: Option<Look>,
    pub(super) input: Input,
    pub(super) content: Content,
}

impl Opened {
    /// Whether it is a document read from a regular file, which can be read
    /// again: not an image or a diagram, nor a pipe given by its path. A PDF
    /// reloads, unlike an image.
    pub(super) fn reloadable(&self, platform: &dyn Platform) -> bool {
        self.input.reloads() && (self.file.as_deref()).is_some_and(|file| platform.is_file(file))
    }
}

/// What a file opened holds.
pub(super) enum Content {
    /// An image in `format`, which starts with `head` and goes on in
    /// `rest`; `None` when the file is closed, to be opened again.
    Image {
        format: Format,
        head: Vec<u8>,
        rest: Option<Box<dyn Read>>,
    },
    /// Text, read whole.
    Text(String),
    /// A PDF. From standard input or a pipe its bytes are held, whole, as
    /// `Some`; a file is `None`, as it is opened again by its path.
    Pdf(Option<Vec<u8>>),
}

/// The most bytes of standard input or a pipe, text or a PDF, that are held
/// in memory: 1 GB of 1 000 000 000 bytes, with no setting. A file read from
/// disk has no limit.
pub(super) const STREAM_LIMIT: u64 = 1_000_000_000;

/// Opens the file at `path`, the README of a directory there, or standard
/// input without one, and tells what it is: an image is read only as far
/// as that takes, a PDF from a file only as far as its head and one from a
/// stream whole, and any other file whole, as text.
pub(super) fn open(
    platform: &dyn Platform,
    format: Option<Input>,
    path: Option<&Path>,
) -> Result<Opened, String> {
    // A directory's README is the name of what is shown, but a README
    // without an extension is Markdown, as it usually is.
    let from_dir = path.is_some_and(|dir| platform.is_dir(dir));
    let file = match path {
        Some(dir) if from_dir => Some(readme(platform, dir)?),
        path => path.map(Path::to_owned),
    };
    let path = file.clone().unwrap_or_else(|| PathBuf::from(STDIN));
    // Before the file is read, so that a change meanwhile counts.
    let look = file.as_deref().and_then(|file| platform.look(file).ok());
    let failed = |error: io::Error| format!("{}: {error}", path.display());
    let mut reader: Box<dyn Read> = match &file {
        Some(file) => platform.open(file).map_err(failed)?,
        None => platform.stdin(),
    };
    let mut head = Vec::new();
    (&mut reader)
        .take(crate::typeset::input::HEAD as u64)
        .read_to_end(&mut head)
        .map_err(failed)?;
    // Standard input, or a pipe given by its path, such as `<(git diff)`:
    // a stream, whose name tells nothing of what it holds.
    let stream = file.as_deref().is_none_or(|file| !platform.is_file(file));
    let nameless = stream || from_dir;
    let input = format.unwrap_or_else(|| match crate::typeset::input::detect(&path, &head) {
        Input::Text if nameless => Input::Markdown,
        input => input,
    });
    if let Input::Image(format) = input {
        let content = Content::Image {
            format,
            head,
            rest: Some(reader),
        };
        return Ok(Opened {
            path,
            file,
            look,
            input,
            content,
        });
    }
    if input == Input::Pdf {
        let held = if stream {
            let named = file.is_some();
            Some(held_stream(head, &mut reader, STREAM_LIMIT, &path, named)?)
        } else {
            None
        };
        return Ok(Opened {
            path,
            file,
            look,
            input,
            content: Content::Pdf(held),
        });
    }
    // Text named by `--format` or by its extension is not an image either.
    let named = format.is_some() || !matches!(input, Input::Markdown);
    let limit = stream.then_some(STREAM_LIMIT);
    let source = read_text(head, &mut reader, limit, &path, file.is_some())?.ok_or_else(|| {
        if named {
            format!("{}: not UTF-8 text", path.display())
        } else {
            format!(
                "{}: neither Markdown nor an image kiri knows",
                path.display()
            )
        }
    })?;
    // A stream has no name to tell what it is, so its content does: the
    // formats Markdown cannot be mistaken for. Any other text is Markdown,
    // as ever.
    let sniffed = format.is_none()
        && stream
        && input == Input::Markdown
        && crate::typeset::input::sniff(&source).is_some();
    let input = if sniffed { Input::Text } else { input };
    Ok(Opened {
        path,
        file,
        look,
        input,
        content: Content::Text(source),
    })
}

/// The bytes that start with `head` and go on in `reader`, whole, held in
/// memory. It is an error when it is more than `limit` bytes, which says so
/// as standard input, or as `path` when `named`, a pipe given by its path.
pub(super) fn held_stream(
    head: Vec<u8>,
    reader: &mut dyn Read,
    limit: u64,
    path: &Path,
    named: bool,
) -> Result<Vec<u8>, String> {
    let whole = read_at_most(Cursor::new(head).chain(reader), limit)
        .map_err(|error| format!("{}: {error}", path.display()))?;
    whole.ok_or_else(|| match named {
        true => format!("{}: larger than 1 GB", path.display()),
        false => "standard input is larger than 1 GB".to_owned(),
    })
}

/// The text of a stream, or of a file when `limit` is `None`: as
/// [`finish_text`], but a stream of more than `limit` bytes is an error
/// worded as [`held_stream`]'s. `None` inside is text that is not UTF-8.
pub(super) fn read_text(
    head: Vec<u8>,
    reader: &mut dyn Read,
    limit: Option<u64>,
    path: &Path,
    named: bool,
) -> Result<Option<String>, String> {
    match limit {
        Some(limit) => {
            let bytes = held_stream(head, reader, limit, path, named)?;
            Ok(String::from_utf8(bytes).ok())
        }
        None => finish_text(head, reader).map_err(|error| format!("{}: {error}", path.display())),
    }
}

/// The text that starts with `head` and goes on in `reader`, read to its
/// end, or `None` when it is not UTF-8. The open and the reload both
/// finish a text read this way; each keeps its own words for the failure.
pub(super) fn finish_text(mut head: Vec<u8>, reader: &mut dyn Read) -> io::Result<Option<String>> {
    reader.read_to_end(&mut head)?;
    Ok(String::from_utf8(head).ok())
}

/// The image that starts with `head` and goes on in `rest`, or, once
/// `rest` is closed, in `file` opened again from its start.
pub(super) fn image_reader(
    platform: &dyn Platform,
    file: Option<&Path>,
    head: Vec<u8>,
    rest: Option<Box<dyn Read>>,
) -> io::Result<Box<dyn Read>> {
    Ok(match (rest, file) {
        (Some(rest), _) => Box::new(Cursor::new(head).chain(rest)),
        (None, Some(file)) => platform.open(file)?,
        (None, None) => unreachable!("standard input is never closed"),
    })
}

/// The options for reading Markdown that `settings` give, and the style in
/// which its front matter is shown, `None` when it is not recognised. Open
/// and reload both read with these.
pub(super) fn parse_options(settings: &Settings) -> (ParseOptions, Option<FrontMatterStyle>) {
    let style = settings.front_matter.style();
    let options = ParseOptions {
        front_matter: style.is_some(),
        html: settings.markdown_html,
        html_tags: settings.markdown_html_tags,
    };
    (options, style)
}

/// The README the directory `dir` shows: `README.md`, or else `README`.
pub(super) fn readme(platform: &dyn Platform, dir: &Path) -> Result<PathBuf, String> {
    ["README.md", "README"]
        .iter()
        .map(|name| dir.join(name))
        .find(|path| platform.is_file(path))
        .ok_or_else(|| format!("{}: no README.md or README", dir.display()))
}
