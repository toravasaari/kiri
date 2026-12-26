//! `kiri --list-formats`: the values of `--format`. They come from the input
//! table and from the raster image formats this build decodes, each with its
//! phrase where it has one.

use std::fmt::Write;

use image::ImageFormat;

use crate::typeset::input;

/// The usual name of a raster format: its own name in lower case, when that
/// is one of its extensions and no longer than the first, such as `pnm` for
/// PNM; otherwise the first extension, such as `jpg` for JPEG.
fn usual_name(format: ImageFormat) -> Option<&'static str> {
    let extensions = format.extensions_str();
    let first = *extensions.first()?;
    let own = format!("{format:?}").to_lowercase();
    match extensions.iter().find(|extension| **extension == own) {
        Some(extension) if extension.len() <= first.len() => Some(extension),
        _ => Some(first),
    }
}

/// The names `--format` takes, with the phrase of each: the table's
/// formats in its order, then the image rows the help leaves out, then the
/// raster image formats this build decodes, by their usual extension. A
/// format that kiri takes but cannot decode is left out.
fn entries() -> Vec<(&'static str, Option<&'static str>)> {
    let images = ImageFormat::all()
        .filter(ImageFormat::reading_enabled)
        .filter_map(usual_name)
        .map(|name| (name, None));
    let hidden = input::hidden_image_names().map(|name| (name, None));
    input::listed().chain(hidden).chain(images).collect()
}

/// One line per format for a file or a pipe: the name, a tab, and the
/// phrase, empty when there is none.
pub fn format_lines() -> String {
    let mut out = String::new();
    for (name, phrase) in entries() {
        // Writing to a String does not fail.
        let _ = writeln!(out, "{name}\t{}", phrase.unwrap_or(""));
    }
    out
}

/// The list as a Markdown document: a table of the formats, with a
/// sentence on the image formats.
pub fn format_document() -> String {
    let mut out = String::new();
    // Writing to a String does not fail.
    let _ = write_document(&mut out);
    out
}

fn write_document(out: &mut String) -> std::fmt::Result {
    writeln!(out, "# Formats\n")?;
    writeln!(
        out,
        "`--format` takes one of these names to show a file as that format. \
         Raster images also take their usual extension, such as `jpg`, and \
         only the ones this build decodes are listed."
    )?;
    writeln!(out, "\n| Format | What it is |")?;
    writeln!(out, "| --- | --- |")?;
    for (name, phrase) in entries() {
        writeln!(out, "| `{name}` | {} |", phrase.unwrap_or(""))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every row that takes a picture or a PDF is listed by name, whatever
    /// the help shows, so a picture the list leaves out cannot pass.
    #[test]
    fn every_picture_row_is_listed() {
        let names: Vec<&str> = entries().into_iter().map(|(name, _)| name).collect();
        for name in input::picture_names() {
            assert!(names.contains(&name), "{name} is not listed: {names:?}");
        }
    }

    /// The whole list of names, with each raster image named by its usual
    /// extension: `jpg` for JPEG, `tiff` for TIFF and `pnm` for PNM. A change
    /// in what the crate calls a format shows here.
    /// The raster formats of the feature `full` are in the list only with it.
    #[cfg(feature = "full")]
    #[test]
    fn the_names_are_the_usual_ones() {
        let names: Vec<&str> = entries().into_iter().map(|(name, _)| name).collect();
        assert_eq!(
            names,
            [
                "markdown", "csv", "tsv", "text", "image", "pdf", "mermaid", "math", "svg", "gif",
                "ico", "jpg", "png", "bmp", "tiff", "tga", "pnm", "webp", "qoi",
            ]
        );
    }

    /// svg is a picture that `--format` takes and kiri draws, though the help
    /// leaves it out, so the list has it too.
    #[test]
    fn svg_is_listed() {
        let names: Vec<&str> = entries().into_iter().map(|(name, _)| name).collect();
        assert!(names.contains(&"svg"), "{names:?}");
    }

    /// Every listed name is one that `--format` takes.
    #[test]
    fn every_listed_format_is_one_that_format_takes() {
        for (name, _) in entries() {
            assert!(input::format(name).is_some(), "{name}");
        }
    }

    /// Every raster image format that `format` takes and the build decodes
    /// is listed, by an extension of its own.
    #[test]
    fn every_decodable_image_format_is_listed_once() {
        let names: Vec<&str> = entries().into_iter().map(|(name, _)| name).collect();
        for format in ImageFormat::all().filter(ImageFormat::reading_enabled) {
            let usual = usual_name(format).unwrap();
            assert_eq!(
                names.iter().filter(|name| **name == usual).count(),
                1,
                "{usual}"
            );
        }
    }

    /// The document parses into one table with a row for each line: the name
    /// in the first cell as a code span, and the phrase in the second.
    #[test]
    fn the_document_has_a_row_per_line() {
        use crate::typeset::model::{Block, Inline};

        let blocks = crate::typeset::parse::parse(&format_document()).blocks;
        let tables: Vec<_> = blocks
            .iter()
            .filter_map(|block| match block {
                Block::Table(table) => Some(table),
                _ => None,
            })
            .collect();
        assert_eq!(tables.len(), 1);
        let rows = tables[0].rows(0..tables[0].row_count()).into_owned();
        let lines = format_lines();
        assert_eq!(rows.len(), lines.lines().count());
        for (row, line) in rows.iter().zip(lines.lines()) {
            let mut fields = line.split('\t');
            let name = fields.next().unwrap();
            let phrase = fields.next().unwrap();
            let first = &row[0];
            assert!(
                matches!(first.as_slice(), [Inline::Code(code)] if code == name),
                "{first:?} for {name}"
            );
            let shown: String = row[1]
                .iter()
                .map(|inline| match inline {
                    Inline::Text(text) | Inline::Code(text) => text.as_str(),
                    _ => "",
                })
                .collect();
            assert_eq!(shown, phrase, "the phrase of {name}");
        }
    }
}
