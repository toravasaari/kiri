//! `kiri --list-formats`: the values of `--format`. They come from the input
//! table and from the raster image formats this build decodes, each with its
//! phrase where it has one.

use std::fmt::Write;

use image::ImageFormat;

use crate::typeset::input;

/// The names `--format` takes, with the phrase of each: the table's
/// formats in its order, then the image rows the help leaves out, then the
/// raster image formats this build decodes, by their usual extension. A
/// format that kiri takes but cannot decode is left out.
fn entries() -> Vec<(&'static str, Option<&'static str>)> {
    let images = ImageFormat::all()
        .filter(ImageFormat::reading_enabled)
        .filter_map(|format| format.extensions_str().first().copied())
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
            let first = format.extensions_str()[0];
            assert_eq!(
                names.iter().filter(|name| **name == first).count(),
                1,
                "{first}"
            );
        }
    }
}
