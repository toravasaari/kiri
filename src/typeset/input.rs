//! The table of input formats: what a file given on the command line is, and
//! how it is parsed. The kinds are a Markdown document, a CSV or TSV table, an
//! image or diagram to show on its own, and other text to show as it is.

use std::ffi::OsStr;
use std::path::Path;

use image::ImageFormat;

use crate::typeset::diagnostic::Diagnostic;
use crate::typeset::diagrams::language::{INTERNAL, LANGUAGES, Language, is_named};
use crate::typeset::images::Format;
use crate::typeset::inputs::{FrontMatterStyle, front_matter_error};
use crate::typeset::layout::highlight;
use crate::typeset::model::Document;
use crate::typeset::parse::csv::Separator;
use crate::typeset::parse::{self, ParseOptions};
use crate::typeset::position::Pos;

/// How many bytes from the start of a file `detect` looks at.
pub const HEAD: usize = 64;

/// The header that starts every PDF file, at offset 0.
const PDF_HEADER: &[u8] = b"%PDF-";

/// What kiri shows a file as: a format with its own renderer, or `Text`,
/// which is a way of showing a file as it is, not a format. Any text file can
/// take it with `--format text`, where a format is what its extension or
/// content says it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Input {
    Markdown,
    /// CSV or TSV, shown as a table.
    Table(Separator),
    Image(Format),
    /// A PDF file. It is not text and is not given to the parser: it is
    /// opened only as far as its head, and shown on its own.
    Pdf,
    /// The source of a diagram in this language, such as `mermaid`, drawn
    /// on its own.
    Diagram(&'static str),
    /// Text that is not Markdown, shown as it is: highlighted when kiri
    /// knows its language, as `language` tells.
    Text,
}

impl Input {
    /// The document that `source`, from the file at `path`, is as this
    /// input: a table, a diagram's source, text with its highlighting, or
    /// Markdown read with `options`, whose front matter is shown in `style`,
    /// `None` when it is not recognised. An image or a PDF is not text and is
    /// read as Markdown, but is never given. Only a table can fail, with a
    /// message that names `path`. A warning about the front matter, and one about
    /// each kind of Markdown element that is left out, goes to `warn`.
    ///
    /// This is the pure step: a format that a program draws first (none
    /// yet) would run through the work runner before this. Whether plain
    /// output gets the source as it is, not a document, is for the caller
    /// to ask.
    pub fn parse(
        self,
        source: &str,
        path: &Path,
        options: &ParseOptions,
        style: Option<FrontMatterStyle>,
        mut warn: impl FnMut(Diagnostic),
    ) -> Result<Document, String> {
        Ok(match self {
            Input::Table(separator) => parse::csv::parse(source, separator)
                .map_err(|error| format!("{}: {error}", path.display()))?,
            Input::Diagram(language) => parse::code(source, Some(language)),
            Input::Text => parse::file(source, language(path, source).as_deref()),
            Input::Markdown | Input::Image(_) | Input::Pdf => {
                let (document, left_out) = parse::parse_with_warnings(source, options);
                let error = style.and_then(|style| front_matter_error(&document, style));
                if let Some(error) = error {
                    // The front matter is the first block of the document,
                    // which is file 0 until the pager tells it among several.
                    warn(Diagnostic::from(error).at(Pos::block(0, &[0])..Pos::end(0, &[0])));
                }
                left_out.into_iter().for_each(warn);
                document
            }
        })
    }

    /// The document of a table that only grew: when this is a table, and
    /// `source` goes on from the rows of `shown`, `shown`'s rows are kept
    /// and the parse goes on after them, as `parse` would give it. `None`
    /// when the whole of `source` is to be parsed.
    pub fn parse_grown(
        self,
        shown: &Document,
        source: &str,
        path: &Path,
    ) -> Option<Result<Document, String>> {
        let Input::Table(separator) = self else {
            return None;
        };
        parse::csv::parse_grown(shown, source, separator)
            .map(|grown| grown.map_err(|error| format!("{}: {error}", path.display())))
    }
}

impl Input {
    /// Whether a file of this input is shown on its own, as an image is: an
    /// image or a diagram, which nobody reads again.
    pub fn shown_alone(self) -> bool {
        matches!(self, Input::Image(_) | Input::Diagram(_) | Input::Pdf)
    }

    /// Whether a file of this input can be read again when it changes: a
    /// document, a table, text or a PDF, but not an image or a diagram. The
    /// answer is separate from `shown_alone` because a PDF is shown alone and
    /// yet read again, so the two answers differ.
    pub fn reloads(self) -> bool {
        !matches!(self, Input::Image(_) | Input::Diagram(_))
    }

    /// Whether a document of this input loads its images: all but text,
    /// which is shown as it is. Only a document is asked; an image or a
    /// diagram is not shown as one, so its answer is not read today.
    pub fn loads_images(self) -> bool {
        self != Input::Text
    }

    /// Whether this input is shown as plain text: a table, or text as it is,
    /// rather than a document.
    pub fn is_plain(self) -> bool {
        matches!(self, Input::Text | Input::Table(_))
    }
}

/// Extensions of Markdown files, which are Markdown whatever they hold.
const MARKDOWN: &[&str] = &["md", "markdown", "mdown", "mkd", "mkdn", "mdwn"];

/// A format that a name or an extension makes certain: what `--format`
/// calls it and which files it is. Raster image formats are not rows; they
/// come from `image`, after the content checks.
#[derive(Clone, Copy)]
struct Row {
    /// The `--format` name, which the help shows first.
    name: &'static str,
    /// Other `--format` names.
    aliases: &'static [&'static str],
    /// The extensions of its files, in lower case.
    extensions: &'static [&'static str],
    /// Whether its extensions are `--format` names too, as `mmd` is for
    /// Mermaid, which `--format` has always taken. `mdown` is only an
    /// extension, and `--format` never took it.
    extensions_are_names: bool,
    input: Input,
    help: Help,
}

/// Whether and how help and errors list a row.
#[derive(Clone, Copy)]
enum Help {
    /// Not listed: a format the prose of the help covers, or one no code
    /// block is meant to name.
    Hidden,
    /// Listed by its name.
    Name,
    /// Listed by its name, with this phrase after it in brackets.
    Phrase(&'static str),
}

/// The phrase of a diagram language in the help.
const DIAGRAM: &str = "a diagram shown on its own";

/// The phrase of a formula in the help: a language whose noun is `formula`.
const FORMULA: &str = "a formula shown on its own";

/// The help phrase of a diagram language, as its noun tells it.
fn phrase(language: &Language) -> &'static str {
    match language.noun {
        Some("formula") => FORMULA,
        _ => DIAGRAM,
    }
}

/// The formats named in kiri's own table. The diagram languages are rows
/// too, from `rows`.
static INPUT_NAMES: &[Row] = &[
    Row {
        name: "markdown",
        aliases: &["md"],
        extensions: MARKDOWN,
        extensions_are_names: false,
        input: Input::Markdown,
        help: Help::Name,
    },
    Row {
        name: "csv",
        aliases: &[],
        extensions: &["csv"],
        extensions_are_names: false,
        input: Input::Table(Separator::Comma),
        help: Help::Name,
    },
    Row {
        name: "tsv",
        aliases: &["tab"],
        extensions: &["tsv", "tab"],
        extensions_are_names: false,
        input: Input::Table(Separator::Tab),
        help: Help::Name,
    },
    Row {
        name: "text",
        aliases: &["txt"],
        extensions: &[],
        extensions_are_names: false,
        input: Input::Text,
        help: Help::Phrase("the file as it is, without rendering it"),
    },
    Row {
        name: "image",
        aliases: &[],
        extensions: &[],
        extensions_are_names: false,
        input: Input::Image(Format::Detect),
        help: Help::Name,
    },
    Row {
        name: "svg",
        aliases: &["svgz"],
        extensions: &["svg", "svgz"],
        extensions_are_names: false,
        input: Input::Image(Format::Svg),
        help: Help::Hidden,
    },
    Row {
        name: "pdf",
        aliases: &[],
        extensions: &["pdf"],
        extensions_are_names: false,
        input: Input::Pdf,
        help: Help::Name,
    },
];

/// A diagram language as a row: the same names and extensions, and the
/// `Diagram` input.
fn diagram(language: &'static Language, help: Help) -> Row {
    Row {
        name: language.name,
        aliases: language.aliases,
        extensions: language.file_extensions,
        extensions_are_names: true,
        input: Input::Diagram(language.name),
        help,
    }
}

/// Every row: the named formats, then the diagram languages, then the
/// internal ones, which `--format` takes but no code block is meant to name.
fn rows() -> impl Iterator<Item = Row> {
    let languages = LANGUAGES
        .iter()
        .map(|language| diagram(language, Help::Phrase(phrase(language))));
    let internal = INTERNAL
        .iter()
        .map(|language| diagram(language, Help::Hidden));
    INPUT_NAMES.iter().copied().chain(languages).chain(internal)
}

/// The `--format` names that help and errors list, in the table's order,
/// each with its phrase where it has one.
pub fn listed() -> impl Iterator<Item = (&'static str, Option<&'static str>)> {
    rows().filter_map(|row| match row.help {
        Help::Hidden => None,
        Help::Name => Some((row.name, None)),
        Help::Phrase(phrase) => Some((row.name, Some(phrase))),
    })
}

/// The names of the image rows that the help leaves out, such as `svg`:
/// `--format` takes them and kiri draws them. The internal diagram rows are
/// not images and stay out.
pub fn hidden_image_names() -> impl Iterator<Item = &'static str> {
    rows()
        .filter(|row| matches!(row.help, Help::Hidden) && matches!(row.input, Input::Image(_)))
        .map(|row| row.name)
}

impl Row {
    /// Whether `name` is one of the `--format` names of this row, in any
    /// case.
    fn takes(self, name: &str) -> bool {
        is_named(name, self.name, self.aliases)
            || (self.extensions_are_names
                && self.extensions.iter().any(|e| name.eq_ignore_ascii_case(e)))
    }

    /// Whether `extension` is one of the extensions of this row, in any
    /// case.
    fn has_extension(self, extension: &str) -> bool {
        self.extensions
            .iter()
            .any(|e| extension.eq_ignore_ascii_case(e))
    }
}

/// Whether `path` has a Markdown extension: what makes a file Markdown
/// whatever it holds.
pub fn is_markdown(path: &Path) -> bool {
    let extension = path.extension().and_then(OsStr::to_str);
    extension
        .and_then(by_extension)
        .is_some_and(|row| row.input == Input::Markdown)
}

/// What the file at `path`, which starts with `head`, is. Only a Markdown
/// extension makes it Markdown, a CSV or TSV extension a table, a diagram
/// extension such as `mmd` a diagram and an SVG extension an SVG.
/// Otherwise the content tells a raster image, unless it is text: a
/// Markdown file may well start with `BM`, which also starts a BMP image.
/// Then an image extension tells formats whose content does not, such as
/// TGA. A file that starts with the PDF header is a PDF, even when it is
/// ASCII text. Any other file that looks like text is text, shown as it is.
/// What is left, a file that is not text, is Markdown, for the caller to find
/// that it cannot be read.
///
/// The path is the file's name, which standard input does not have: the
/// caller treats it, and a directory's `README`, as Markdown when this says
/// text.
pub fn detect(path: &Path, head: &[u8]) -> Input {
    let extension = path.extension().and_then(OsStr::to_str);
    // Each extension leads to one format, so the order of rows does not
    // matter; `each_name_and_extension_leads_to_one_format` checks that.
    if let Some(row) = extension.and_then(by_extension) {
        row.input
    } else if !looks_like_text(head) && image::guess_format(head).is_ok() {
        Input::Image(Format::Detect)
    } else if let Some(format) = extension.and_then(ImageFormat::from_extension) {
        Input::Image(Format::Raster(format))
    } else if head.starts_with(PDF_HEADER) {
        // Only at the start: a text file may quote the header further in.
        Input::Pdf
    } else if is_text_file(head) {
        Input::Text
    } else {
        Input::Markdown
    }
}

/// The input `name` asks for, as `--format` takes it: a name of a row of
/// the table, such as `markdown`, `csv`, `mermaid` or `image`, in any case,
/// or an image format by its usual extension, such as `svg` or `png`.
pub fn format(name: &str) -> Option<Input> {
    if let Some(row) = rows().find(|row| row.takes(name)) {
        Some(row.input)
    } else {
        ImageFormat::from_extension(name).map(|format| Input::Image(Format::Raster(format)))
    }
}

/// The language of the file at `path`, whose content is `source`, shown as
/// text, for highlighting. A diagram file's extension names the diagram's
/// language, `mmd` Mermaid. Otherwise it is what the highlighter knows the
/// file's name or extension as, such as `Makefile`, `.gitignore` or `rs`,
/// and failing that what the content tells (`sniff`). For a name without
/// an extension the content comes first. `None` shows the file without
/// highlighting.
pub fn language(path: &Path, source: &str) -> Option<String> {
    let extension = path.extension().and_then(OsStr::to_str);
    if let Some(language) = extension.and_then(diagram_file) {
        return Some(language.to_owned());
    }
    let name = path.file_name().and_then(OsStr::to_str);
    let by_name = || name.and_then(highlight::file_language);
    let by_content = || sniff(source).map(str::to_owned);
    // A name without an extension may also be a language's short name, as
    // a script `go` is, so the content comes first: `#!/bin/sh` says more.
    if extension.is_none() {
        by_content().or_else(by_name)
    } else {
        by_name().or_else(by_content)
    }
}

/// The language that the content `source` of a file tells, when it is
/// one that Markdown could not be mistaken for; `None` otherwise. For
/// standard input, which has no name, and for a file whose name tells
/// nothing, such as `LICENSE` or a script `deploy`. Not guessed are YAML
/// and TOML: `---` starts front matter and a thematic break, and `key:
/// value` or `[section]` lines are ordinary Markdown text. A new format
/// is a new case here.
pub fn sniff(source: &str) -> Option<&'static str> {
    let source = source.strip_prefix('\u{feff}').unwrap_or(source);
    let trimmed = source.trim_start();
    if is_json(trimmed) || is_json_lines(trimmed) {
        return Some("json");
    }
    if is_diff(source) {
        return Some("diff");
    }
    let first = trimmed.lines().next()?;
    let lower = first.to_ascii_lowercase();
    if lower.starts_with("<!doctype html") || lower.starts_with("<html") {
        // The highlighter's first line patterns may take it for Svelte.
        Some("html")
    } else if source.starts_with("#!") || first.starts_with("<?") {
        highlight::first_line_language(first)
    } else {
        None
    }
}

/// Whether `text`, which starts with a non-blank character, is one JSON
/// object or array.
fn is_json(text: &str) -> bool {
    text.starts_with(['{', '[']) && serde_json::from_str::<serde::de::IgnoredAny>(text).is_ok()
}

/// Whether `text` is JSON Lines: at least two lines, each an object or an
/// array.
fn is_json_lines(text: &str) -> bool {
    let mut lines = text.lines().filter(|line| !line.trim().is_empty());
    let mut count = 0;
    let all = lines.all(|line| {
        count += 1;
        line.trim_start().starts_with(['{', '['])
            && serde_json::from_str::<serde::de::IgnoredAny>(line).is_ok()
    });
    all && count >= 2
}

/// Whether `source` is a unified diff, as `git diff` or `diff -u` writes
/// it: it starts with `diff --git `, `diff -`, or a `--- ` line followed
/// by a `+++ ` line.
fn is_diff(source: &str) -> bool {
    if source.starts_with("diff --git ") || source.starts_with("diff -") {
        return true;
    }
    let mut lines = source.lines();
    matches!(
        (lines.next(), lines.next()),
        (Some(old), Some(new)) if old.starts_with("--- ") && new.starts_with("+++ ")
    )
}

/// The row whose files have the extension `extension`.
fn by_extension(extension: &str) -> Option<Row> {
    rows().find(|row| row.has_extension(extension))
}

/// The diagram language whose files have the extension `extension`.
fn diagram_file(extension: &str) -> Option<&'static str> {
    by_extension(extension).and_then(|row| match row.input {
        Input::Diagram(language) => Some(language),
        _ => None,
    })
}

/// Whether `head`, the start of a file, is text: UTF-8, perhaps cut inside
/// a character at the end, without control characters other than
/// whitespace.
fn looks_like_text(head: &[u8]) -> bool {
    utf8(head).is_some_and(|text| {
        !text
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\t' | '\n' | '\r' | '\x0c'))
    })
}

/// Whether `head`, the start of a file that is not an image, is a text file
/// to show as it is: UTF-8 without NUL bytes. Other control characters may
/// be in it, such as the colour codes of a build log.
fn is_text_file(head: &[u8]) -> bool {
    utf8(head).is_some_and(|text| !text.contains('\0'))
}

/// `head` as UTF-8, perhaps cut inside a character at the end; `None` if
/// it is not UTF-8.
fn utf8(head: &[u8]) -> Option<&str> {
    match std::str::from_utf8(head) {
        Ok(text) => Some(text),
        // Cut inside a character at the end.
        Err(error) if error.error_len().is_none() => {
            Some(std::str::from_utf8(&head[..error.valid_up_to()]).expect("valid up to here"))
        }
        Err(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR";

    fn detected(name: &str, head: &[u8]) -> Input {
        detect(Path::new(name), head)
    }

    #[test]
    fn format_names_markdown_or_an_image_format() {
        assert_eq!(format("markdown"), Some(Input::Markdown));
        assert_eq!(format("Markdown"), Some(Input::Markdown));
        assert_eq!(format("md"), Some(Input::Markdown));
        assert_eq!(format("image"), Some(Input::Image(Format::Detect)));
        assert_eq!(format("svg"), Some(Input::Image(Format::Svg)));
        assert_eq!(format("SVGZ"), Some(Input::Image(Format::Svg)));
        assert_eq!(
            format("jpeg"),
            Some(Input::Image(Format::Raster(ImageFormat::Jpeg)))
        );
        assert_eq!(
            format("tga"),
            Some(Input::Image(Format::Raster(ImageFormat::Tga)))
        );
        assert_eq!(format("csv"), Some(Input::Table(Separator::Comma)));
        assert_eq!(format("TSV"), Some(Input::Table(Separator::Tab)));
        assert_eq!(format("tab"), Some(Input::Table(Separator::Tab)));
        assert_eq!(format("mermaid"), Some(Input::Diagram("mermaid")));
        assert_eq!(format("MMD"), Some(Input::Diagram("mermaid")));
        assert_eq!(format("text"), Some(Input::Text));
        assert_eq!(format("TXT"), Some(Input::Text));
        assert_eq!(format("docx"), None);
        assert_eq!(format(""), None);
    }

    #[test]
    fn format_takes_every_name_it_takes_in_any_case() {
        let names = [
            ("markdown", Input::Markdown),
            ("MD", Input::Markdown),
            ("text", Input::Text),
            ("Txt", Input::Text),
            ("csv", Input::Table(Separator::Comma)),
            ("Csv", Input::Table(Separator::Comma)),
            ("tsv", Input::Table(Separator::Tab)),
            ("TAB", Input::Table(Separator::Tab)),
            ("mermaid", Input::Diagram("mermaid")),
            ("MERMAID", Input::Diagram("mermaid")),
            ("mmd", Input::Diagram("mermaid")),
            ("math", Input::Diagram("math")),
            ("MATH", Input::Diagram("math")),
            ("math-inline", Input::Diagram("math-inline")),
            ("image", Input::Image(Format::Detect)),
            ("svg", Input::Image(Format::Svg)),
            ("svgz", Input::Image(Format::Svg)),
            ("png", Input::Image(Format::Raster(ImageFormat::Png))),
            ("jpg", Input::Image(Format::Raster(ImageFormat::Jpeg))),
            ("jpeg", Input::Image(Format::Raster(ImageFormat::Jpeg))),
            ("TGA", Input::Image(Format::Raster(ImageFormat::Tga))),
        ];
        for (name, input) in names {
            assert_eq!(format(name), Some(input), "{name}");
        }
    }

    #[test]
    fn format_refuses_what_it_does_not_take() {
        // `mdown` and `mkd` are Markdown extensions, which `--format` never took.
        for name in [
            "",
            "docx",
            "tex",
            "mdown",
            "mkd",
            "mkdn",
            "mdwn",
            "math inline",
        ] {
            assert_eq!(format(name), None, "{name:?}");
        }
    }

    #[test]
    fn images_and_diagrams_are_shown_on_their_own() {
        for input in [
            Input::Diagram("mermaid"),
            Input::Diagram("math"),
            Input::Image(Format::Svg),
            Input::Image(Format::Detect),
            Input::Image(Format::Raster(ImageFormat::Png)),
        ] {
            assert!(input.shown_alone(), "{input:?}");
            assert!(!input.reloads(), "{input:?}");
        }
        for input in [Input::Markdown, Input::Table(Separator::Comma), Input::Text] {
            assert!(!input.shown_alone(), "{input:?}");
            assert!(input.reloads(), "{input:?}");
        }
        // A PDF is shown on its own, yet read again when it changes.
        assert!(Input::Pdf.shown_alone());
        assert!(Input::Pdf.reloads());
    }

    #[test]
    fn only_text_is_not_given_images_and_only_tables_and_text_are_plain() {
        assert!(Input::Markdown.loads_images());
        assert!(Input::Table(Separator::Tab).loads_images());
        // An image and a diagram are not shown as documents, so their answer
        // is not read today; it is pinned only so that a change shows.
        assert!(Input::Image(Format::Svg).loads_images());
        assert!(Input::Diagram("mermaid").loads_images());
        assert!(!Input::Text.loads_images());
        assert!(Input::Text.is_plain());
        assert!(Input::Table(Separator::Comma).is_plain());
        for input in [
            Input::Markdown,
            Input::Diagram("mermaid"),
            Input::Image(Format::Detect),
        ] {
            assert!(!input.is_plain(), "{input:?}");
        }
    }

    /// Every row that takes a picture or a PDF is listed by `--list-formats`,
    /// or is an image row the help leaves out.
    #[test]
    fn every_picture_row_is_listed_by_name() {
        let listed: Vec<&str> = listed()
            .map(|(name, _)| name)
            .chain(hidden_image_names())
            .collect();
        for row in rows() {
            if matches!(row.input, Input::Image(_) | Input::Pdf) {
                assert!(listed.contains(&row.name), "{} is not listed", row.name);
            }
        }
    }

    #[test]
    fn each_name_and_extension_leads_to_one_format() {
        let rows: Vec<Row> = rows().collect();
        for row in &rows {
            let strings = std::iter::once(row.name)
                .chain(row.aliases.iter().copied())
                .chain(row.extensions.iter().copied());
            for string in strings {
                let inputs: Vec<Input> = (rows.iter())
                    .filter(|other| other.takes(string) || other.has_extension(string))
                    .map(|other| other.input)
                    .collect();
                assert!(
                    inputs.iter().all(|input| *input == row.input),
                    "{string} leads to {inputs:?}"
                );
            }
            for name in std::iter::once(row.name).chain(row.aliases.iter().copied()) {
                assert_eq!(format(name), Some(row.input), "{name}");
            }
            for extension in row.extensions {
                let path = format!("a.{extension}");
                assert_eq!(detect(Path::new(&path), b""), row.input, "{path}");
            }
        }
        // No raster image format takes a name, an alias or an extension of a
        // row: every format `image` knows is checked.
        for row in &rows {
            let strings = std::iter::once(row.name)
                .chain(row.aliases.iter().copied())
                .chain(row.extensions.iter().copied());
            for string in strings {
                assert!(
                    ImageFormat::from_extension(string).is_none(),
                    "{string} is a raster image format"
                );
            }
        }
    }

    /// The warnings that parsing `source` as Markdown gives.
    fn warnings_of(source: &str) -> Vec<Diagnostic> {
        let mut warned = Vec::new();
        let style = Some(FrontMatterStyle::Table);
        Input::Markdown
            .parse(
                source,
                Path::new("a.md"),
                &ParseOptions::default(),
                style,
                |warning| warned.push(warning),
            )
            .unwrap();
        warned
    }

    #[test]
    fn front_matter_that_does_not_parse_is_warned_of_at_its_block() {
        use crate::typeset::diagnostic::Code;
        let warned = warnings_of(include_str!("../../tests/fixtures/front-matter-invalid.md"));
        let [warning] = warned.as_slice() else {
            panic!("one warning wanted: {warned:?}");
        };
        assert_eq!(warning.code, Code::FrontMatter);
        assert_eq!(
            warning.range,
            Some(Pos::block(0, &[0])..Pos::end(0, &[0])),
            "{warning:?}"
        );
    }

    #[test]
    fn parse_reads_each_input_with_its_own_parser() {
        let parse = |input: Input, source: &str| {
            let options = ParseOptions::default();
            input.parse(source, Path::new("a"), &options, None, |_| {})
        };
        let table = parse(Input::Table(Separator::Comma), "a,b\n1,2\n").unwrap();
        assert!(matches!(
            table.blocks.as_slice(),
            [crate::typeset::model::Block::Table(_)]
        ));
        let diagram = parse(Input::Diagram("mermaid"), "flowchart TD\n").unwrap();
        assert_eq!(diagram, parse::code("flowchart TD\n", Some("mermaid")));
        let text = parse(Input::Text, "# Title\n").unwrap();
        assert_eq!(text, parse::file("# Title\n", None));
        let markdown = parse(Input::Markdown, "# Title\n").unwrap();
        assert_eq!(markdown, parse::parse("# Title\n"));
    }

    #[test]
    fn a_table_that_does_not_parse_names_its_path() {
        let options = ParseOptions::default();
        let source = ",".repeat(parse::csv::MAX_CELLS + 1);
        let error = Input::Table(Separator::Comma)
            .parse(&source, Path::new("dir/a.csv"), &options, None, |_| {})
            .expect_err("a row too wide");
        assert!(error.starts_with("dir/a.csv: "), "{error}");
    }

    #[test]
    fn only_a_table_is_parsed_on_from_the_rows_it_had() {
        let separator = Separator::Comma;
        let options = ParseOptions::default();
        let old = Input::Table(separator)
            .parse("a,b\n1,2\n", Path::new("a.csv"), &options, None, |_| {})
            .unwrap();
        let more = "a,b\n1,2\n3,4\n";
        let grown = Input::Table(separator).parse_grown(&old, more, Path::new("a.csv"));
        let whole = Input::Table(separator).parse(more, Path::new("a.csv"), &options, None, |_| {});
        assert_eq!(grown.expect("it grew").unwrap(), whole.unwrap());
        assert!(
            Input::Markdown
                .parse_grown(&old, more, Path::new("a.md"))
                .is_none()
        );
    }

    fn language_of(name: &str, source: &str) -> Option<String> {
        language(Path::new(name), source)
    }

    #[test]
    fn the_extension_names_the_language_of_text() {
        assert_eq!(language_of("a.rs", "").as_deref(), Some("rs"));
        assert_eq!(language_of("a.MD", "").as_deref(), Some("md"));
        assert_eq!(language_of("a.mmd", "").as_deref(), Some("mermaid"));
        assert_eq!(language_of("a.Mermaid", "").as_deref(), Some("mermaid"));
        assert_eq!(language_of("a.yaml", "").as_deref(), Some("yaml"));
        assert_eq!(language_of("a.YML", "").as_deref(), Some("yml"));
        assert_eq!(language_of("a.html", "").as_deref(), Some("html"));
    }

    #[test]
    fn the_name_names_the_language_of_text_without_an_extension() {
        // Whole file names that two-face's grammars list.
        for name in [
            "Makefile",
            "GNUmakefile",
            "Dockerfile",
            ".gitignore",
            ".gitattributes",
            ".bashrc",
            ".zshrc",
            ".editorconfig",
            ".env",
            "Gemfile",
            "Rakefile",
            "Vagrantfile",
            "Jenkinsfile",
            "PKGBUILD",
            "Cargo.lock",
            "CMakeLists.txt",
            ".env.local",
            "dir/Makefile",
        ] {
            assert!(language_of(name, "").is_some(), "{name}");
        }
        assert_eq!(language_of("Makefile", "").as_deref(), Some("makefile"));
        assert_eq!(language_of(".gitignore", "").as_deref(), Some(".gitignore"));
    }

    #[test]
    fn the_content_comes_before_a_name_without_an_extension() {
        // `go` is also Go's short name, but this script says what it is.
        let script = "#!/bin/bash\necho hi\n";
        assert_ne!(language_of("go", script).as_deref(), Some("go"));
        assert!(language_of("go", script).is_some());
        // Without a telling first line, the name still counts.
        assert_eq!(
            language_of("Makefile", "all:\n").as_deref(),
            Some("makefile")
        );
    }

    #[test]
    fn text_without_a_known_language_has_none() {
        for name in ["a.txt", "a.xyz", "LICENSE", "README", "NOTICE", "deploy"] {
            assert_eq!(language_of(name, "just words\n"), None, "{name}");
        }
        assert_eq!(language_of("<stdin>", "# Title\n"), None);
    }

    #[test]
    fn the_content_tells_the_language_a_name_does_not() {
        assert_eq!(
            language_of("deploy", "{\"a\": 1}\n").as_deref(),
            Some("json")
        );
        assert_eq!(language_of("<stdin>", "[1, 2]\n").as_deref(), Some("json"));
        // The name wins.
        assert_eq!(
            language_of("a.yaml", "{\"a\": 1}\n").as_deref(),
            Some("yaml")
        );
    }

    #[test]
    fn a_markdown_extension_is_always_markdown() {
        for name in [
            "a.md",
            "a.MD",
            "a.markdown",
            "a.mdown",
            "a.mkd",
            "a.mkdn",
            "a.mdwn",
        ] {
            assert_eq!(detected(name, PNG), Input::Markdown, "{name}");
        }
    }

    #[test]
    fn a_table_is_told_by_its_extension() {
        for (name, separator) in [
            ("a.csv", Separator::Comma),
            ("a.CSV", Separator::Comma),
            ("a.tsv", Separator::Tab),
            ("a.Tab", Separator::Tab),
        ] {
            assert_eq!(detected(name, b"BM,x\n"), Input::Table(separator), "{name}");
            // Whatever the content looks like.
            assert_eq!(detected(name, PNG), Input::Table(separator), "{name}");
        }
        assert_eq!(detected("a.txt", b"a,b\n1,2\n"), Input::Text);
    }

    #[test]
    fn a_diagram_is_told_by_its_extension() {
        for name in ["a.mmd", "a.MMD", "a.mermaid"] {
            assert_eq!(detected(name, b"flowchart TD\n"), Input::Diagram("mermaid"));
            // Whatever the content looks like.
            assert_eq!(detected(name, PNG), Input::Diagram("mermaid"), "{name}");
        }
        assert_eq!(detected("a.txt", b"flowchart TD\n"), Input::Text);
    }

    #[test]
    fn an_svg_is_told_by_its_extension() {
        assert_eq!(detected("a.svg", b"<svg"), Input::Image(Format::Svg));
        assert_eq!(detected("a.SVGZ", b"\x1f\x8b"), Input::Image(Format::Svg));
        // A text file may start with an SVG drawing too.
        assert_eq!(detected("a.txt", b"<svg>"), Input::Text);
    }

    #[test]
    fn a_binary_image_is_told_by_its_content() {
        for name in ["a", "a.txt", "a.jpg"] {
            assert_eq!(detected(name, PNG), Input::Image(Format::Detect), "{name}");
        }
        let gif = b"GIF89a\x40\0\x40\0\xf7\0\0";
        assert_eq!(detected("a", gif), Input::Image(Format::Detect));
    }

    #[test]
    fn a_pdf_is_told_by_its_header_at_the_start() {
        assert_eq!(detected("a", b"%PDF-1.4\n%\xe2\xe3\n"), Input::Pdf);
        assert_eq!(detected("a.txt", b"%PDF-1.7\n"), Input::Pdf);
        // A text file that quotes the header further in is not a PDF.
        assert_eq!(detected("a", b"Header: %PDF-1.4\n"), Input::Text);
        // A Markdown extension keeps a file Markdown, whatever it holds.
        assert_eq!(detected("a.md", b"%PDF-1.4\n"), Input::Markdown);
        assert_eq!(detected("a.pdf", b"not a PDF"), Input::Pdf);
        // An image extension is the first word: a .png stays an image.
        assert_eq!(
            detected("a.png", b"%PDF-1.4\n"),
            Input::Image(Format::Raster(ImageFormat::Png))
        );
    }

    #[test]
    fn text_that_starts_like_an_image_is_text() {
        for head in ["BMW and Audi\n", "P1 is first\n", "P6\tsix\r\n"] {
            assert_eq!(detected("a", head.as_bytes()), Input::Text, "{head:?}");
        }
    }

    #[test]
    fn an_image_extension_tells_what_the_content_does_not() {
        // TGA has no magic bytes, and PNM may be text.
        assert_eq!(
            detected("a.tga", b"\0\0\x02\0"),
            Input::Image(Format::Raster(ImageFormat::Tga))
        );
        assert_eq!(
            detected("a.PPM", b"P3\n2 2\n255\n"),
            Input::Image(Format::Raster(ImageFormat::Pnm))
        );
        assert_eq!(
            detected("not-an-image.png", b"This is text"),
            Input::Image(Format::Raster(ImageFormat::Png))
        );
    }

    #[test]
    fn only_a_markdown_extension_makes_text_markdown() {
        // However much it looks like Markdown.
        for name in ["a.txt", "a.yaml", "a.yml", "a.json", "a.toml", "a.rs"] {
            assert_eq!(detected(name, b"# Title\n"), Input::Text, "{name}");
        }
        for name in ["a", "LICENSE", "README", "Makefile", ".gitignore", "a.xyz"] {
            assert_eq!(detected(name, b"# Title\n"), Input::Text, "{name}");
        }
        assert_eq!(detected("a", b""), Input::Text);
        assert_eq!(detected("a.md", b"key: value\n"), Input::Markdown);
    }

    #[test]
    fn text_with_colour_codes_is_text() {
        let log = b"\x1b[31merror\x1b[0m in *build*\n";
        for name in ["build.log", "a", "a.txt"] {
            assert_eq!(detected(name, log), Input::Text, "{name}");
        }
    }

    #[test]
    fn a_file_that_is_not_text_is_not_text() {
        // For the caller to find that it cannot be read.
        for name in ["a.bin", "a.ts", "a.rs", "Makefile", "a"] {
            assert_eq!(detected(name, b"\0\x01\x02"), Input::Markdown, "{name}");
            assert_eq!(detected(name, b"\xff\xfe\xfd"), Input::Markdown, "{name}");
        }
    }

    #[test]
    fn text_may_be_cut_inside_a_character() {
        assert_eq!(detected("a", "BMW ä".as_bytes()[..5].as_ref()), Input::Text);
        assert!(looks_like_text("BMW ä".as_bytes()[..5].as_ref()));
        assert!(!looks_like_text(b"BM\xff\xfe"));
        assert!(!looks_like_text(b"BM\0\0"));
    }

    #[test]
    fn sniff_knows_json_json_lines_and_diffs() {
        assert_eq!(sniff("{\"a\": [1, 2]}\n"), Some("json"));
        assert_eq!(sniff("\n  [1, {\"a\": null}]\n"), Some("json"));
        assert_eq!(sniff("{\n  \"a\": 1\n}\n"), Some("json"));
        assert_eq!(sniff("{\"a\": 1}\n{\"a\": 2}\n\n[3]\n"), Some("json"));
        assert_eq!(sniff("diff --git a/x b/x\nindex 1..2\n"), Some("diff"));
        assert_eq!(sniff("diff -u a b\n"), Some("diff"));
        assert_eq!(sniff("--- a/x\n+++ b/x\n@@ -1 +1 @@\n"), Some("diff"));
    }

    #[test]
    fn sniff_knows_scripts_and_markup_by_their_first_line() {
        assert!(sniff("#!/bin/sh\necho hi\n").is_some());
        assert!(sniff("#!/usr/bin/env python3\nprint(1)\n").is_some());
        assert!(sniff("<?xml version=\"1.0\"?>\n<a/>\n").is_some());
        assert!(sniff("<?php echo 1;\n").is_some());
        assert_eq!(sniff("<!DOCTYPE html>\n<p>hi</p>\n"), Some("html"));
        assert_eq!(sniff("<!doctype HTML>\n"), Some("html"));
        assert_eq!(sniff("<html lang=\"en\">\n"), Some("html"));
    }

    #[test]
    fn sniff_leaves_markdown_alone() {
        for source in [
            "",
            "# Title\n\nText.\n",
            "---\ntitle: Notes\n---\n# Title\n",
            "---\n",
            "+++\ntitle = \"x\"\n+++\n",
            "<div align=\"center\">\n  <img src=\"a.png\">\n</div>\n",
            "<p>hi</p>\n",
            "[link]: https://example.com\n",
            "[x] done\n[ ] not yet\n",
            "[a](b) is a link\n",
            "{curly} braces\n",
            "{\"a\": 1} and then text\n",
            "key: value\nother: 2\n",
            "[section]\nkey = 1\n",
            "- item\n",
            "#hashtag, not a shebang\n",
            "From here on\n",
            "[1, 2]\ntext\n",
        ] {
            assert_eq!(sniff(source), None, "{source:?}");
        }
    }
}
