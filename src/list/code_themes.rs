//! `kiri --list-code-themes`: the code block themes that the theme file may
//! name. They come from the themes the highlighter bundles, each with whether
//! its background is dark or light.

use std::fmt::Write;

use super::table_document;
use crate::typeset::color::Color;
use crate::typeset::layout::highlight;
use crate::typeset::theme::CODE_THEMES;

/// Whether a theme's background is `dark` or `light`: dark when text on it
/// reads better in white than in black. A theme whose background is not an
/// RGB colour is called dark.
fn appearance(theme: &str) -> &'static str {
    let background = highlight::background(theme).flatten();
    let on_white = background.and_then(|bg| Color::Rgb(255, 255, 255).contrast(bg));
    let on_black = background.and_then(|bg| Color::Rgb(0, 0, 0).contrast(bg));
    match (on_white, on_black) {
        (Some(white), Some(black)) if white <= black => "light",
        _ => "dark",
    }
}

/// One line per code theme for a file or a pipe: the theme's name as the
/// theme file takes it, then `dark` or `light`, separated by a tab.
pub fn code_theme_lines() -> String {
    let mut out = String::new();
    for theme in CODE_THEMES {
        // Writing to a String does not fail.
        let _ = writeln!(out, "{theme}\t{}", appearance(theme));
    }
    out
}

/// The list as a Markdown document: a table of the themes, with a sentence
/// on the two keys of the theme file that take them.
pub fn code_theme_document() -> String {
    let rows: Vec<Vec<String>> = CODE_THEMES
        .iter()
        .map(|theme| vec![format!("`{theme}`"), appearance(theme).to_string()])
        .collect();
    table_document(
        "Code themes",
        "A code block takes its colours from one of these themes. The theme \
         file names one for a dark terminal background in `code_theme_dark` \
         and one for a light background in `code_theme_light`.",
        &["Theme", "Background"],
        &rows,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every line names a theme that `background` knows, and every theme
    /// that is bundled is listed.
    #[test]
    fn every_bundled_theme_is_listed_once_with_a_background() {
        let lines = code_theme_lines();
        let names: Vec<&str> = lines
            .lines()
            .map(|line| line.split('\t').next().unwrap())
            .collect();
        assert_eq!(
            names,
            crate::typeset::theme::CODE_THEMES,
            "the listed themes differ from the theme file's"
        );
        for name in names {
            assert!(highlight::background(name).is_some(), "{name}");
        }
    }

    /// The document parses into one table with a row for each line: the name
    /// in the first cell and `dark` or `light` in the second.
    #[test]
    fn the_document_has_a_row_per_line() {
        use crate::typeset::text::plain;

        let tables = crate::list::testing::tables(&code_theme_document());
        assert_eq!(tables.len(), 1);
        let rows: Vec<String> = (tables[0].iter())
            .map(|row| format!("{}\t{}", plain(&row[0]), plain(&row[1])))
            .collect();
        assert_eq!(rows, code_theme_lines().lines().collect::<Vec<_>>());
    }
}
