//! `kiri --list-languages`: the languages of code blocks, with the names a
//! fence can give each and the file extensions of each.

use std::fmt::Write;

use crate::typeset::layout::highlight::{self, CodeLanguage};

/// The languages in the list's order: by name without regard to case.
fn languages() -> Vec<CodeLanguage> {
    let mut languages = highlight::code_languages();
    languages.sort_by_key(|language| (language.name.to_lowercase(), language.name));
    languages
}

/// One line per language for a file or a pipe: the grammar's name, the
/// names a fence can give it, and its file extensions, separated by tabs,
/// the last two as lists separated by spaces.
pub fn language_lines() -> String {
    let mut out = String::new();
    for language in languages() {
        // Writing to a String does not fail.
        let _ = writeln!(
            out,
            "{}\t{}\t{}",
            language.name,
            language.names.join(" "),
            language.extensions.join(" ")
        );
    }
    out
}

/// The list as a Markdown document: a table of the languages.
pub fn language_document() -> String {
    let mut out = String::new();
    // Writing to a String does not fail.
    let _ = write_document(&mut out);
    out
}

fn write_document(out: &mut String) -> std::fmt::Result {
    writeln!(out, "# Languages\n")?;
    writeln!(
        out,
        "A code block names one of these languages after its opening fence, \
         in any case, such as `rust`. The extensions are the file extensions \
         and file names that kiri knows the language by. A file that kiri \
         shows as a document, a table or an image is not shown as code."
    )?;
    writeln!(out, "\n| Language | Names | Extensions |")?;
    writeln!(out, "| --- | --- | --- |")?;
    for language in languages() {
        let code = |tokens: &[String]| {
            tokens
                .iter()
                .map(|token| format!("`{token}`"))
                .collect::<Vec<_>>()
                .join(" ")
        };
        writeln!(
            out,
            "| {} | {} | {} |",
            language.name,
            code(&language.names),
            code(&language.extensions)
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A row is listed only when a fence or a file can name its language, so
    /// no line is empty in both its names and its extensions.
    #[test]
    fn no_row_is_empty_in_both_fields() {
        for line in language_lines().lines() {
            let fields: Vec<&str> = line.split('\t').collect();
            assert_eq!(fields.len(), 3, "{line:?}");
            assert!(
                !(fields[1].is_empty() && fields[2].is_empty()),
                "{line:?} names nothing"
            );
        }
    }

    /// The document parses into one table with a row for each line: the
    /// language in the first cell, and its names and extensions as code spans
    /// in the next two.
    #[test]
    fn the_document_has_a_row_per_line() {
        use crate::typeset::model::{Block, Inline};

        fn text(cell: &[Inline]) -> String {
            cell.iter()
                .map(|inline| match inline {
                    Inline::Text(text) | Inline::Code(text) => text.as_str(),
                    _ => "",
                })
                .collect()
        }
        fn codes(cell: &[Inline]) -> Vec<&str> {
            cell.iter()
                .filter_map(|inline| match inline {
                    Inline::Code(code) => Some(code.as_str()),
                    _ => None,
                })
                .collect()
        }

        let blocks = crate::typeset::parse::parse(&language_document()).blocks;
        let tables: Vec<_> = blocks
            .iter()
            .filter_map(|block| match block {
                Block::Table(table) => Some(table),
                _ => None,
            })
            .collect();
        assert_eq!(tables.len(), 1);
        let rows = tables[0].rows(0..tables[0].row_count()).into_owned();
        let lines = language_lines();
        assert_eq!(rows.len(), lines.lines().count());
        for (row, line) in rows.iter().zip(lines.lines()) {
            let fields: Vec<&str> = line.split('\t').collect();
            assert_eq!(text(&row[0]), fields[0], "{line:?}");
            let names: Vec<&str> = fields[1]
                .split(' ')
                .filter(|name| !name.is_empty())
                .collect();
            let extensions: Vec<&str> =
                fields[2].split(' ').filter(|ext| !ext.is_empty()).collect();
            assert_eq!(codes(&row[1]), names, "{line:?}");
            assert_eq!(codes(&row[2]), extensions, "{line:?}");
        }
    }
}
