//! The lists that the `--list-` options show: the values a setting or a
//! format takes, from the data kiri itself uses. Each list has a file of its
//! own, with its lines for a pipe and its Markdown document for a terminal.

use std::fmt::Write;

mod code_themes;
mod emoji;
mod formats;
mod languages;

pub use code_themes::{code_theme_document, code_theme_lines};
pub use emoji::{emoji_document, emoji_lines};
pub use formats::{format_document, format_lines};
pub use languages::{language_document, language_lines};

/// The Markdown document of a list with one table: a heading `title`, a
/// `sentence`, and a table with the `header` cells and a row of `rows` for
/// each item. The cells are Markdown already.
fn table_document(title: &str, sentence: &str, header: &[&str], rows: &[Vec<String>]) -> String {
    let mut out = String::new();
    // Writing to a String does not fail.
    let _ = write_table(&mut out, title, sentence, header, rows);
    out
}

fn write_table(
    out: &mut String,
    title: &str,
    sentence: &str,
    header: &[&str],
    rows: &[Vec<String>],
) -> std::fmt::Result {
    writeln!(out, "# {title}\n")?;
    writeln!(out, "{sentence}")?;
    writeln!(out, "\n| {} |", header.join(" | "))?;
    writeln!(out, "| {} |", vec!["---"; header.len()].join(" | "))?;
    for row in rows {
        writeln!(out, "| {} |", row.join(" | "))?;
    }
    Ok(())
}

#[cfg(test)]
mod testing {
    use crate::typeset::model::{Block, Inline};

    /// The rows of one table: each row's cells, each cell's inlines.
    pub type Rows = Vec<Vec<Vec<Inline>>>;

    /// The rows of each table of the Markdown `document`, in order.
    pub fn tables(document: &str) -> Vec<Rows> {
        let blocks = crate::typeset::parse::parse(document).blocks;
        blocks
            .iter()
            .filter_map(|block| match block {
                Block::Table(table) => Some(table.rows(0..table.row_count()).into_owned()),
                _ => None,
            })
            .collect()
    }
}
