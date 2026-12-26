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

/// The tokens that fit a list separated by spaces: those without a space,
/// which such a list could not tell apart. The grammar's own name is in the
/// first field of its line in any case.
fn spaceless(tokens: &[String]) -> Vec<&str> {
    tokens
        .iter()
        .map(String::as_str)
        .filter(|token| !token.contains(char::is_whitespace))
        .collect()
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
            spaceless(&language.names).join(" "),
            spaceless(&language.extensions).join(" ")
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
         in any case, such as `rust`. A file with one of the extensions is \
         shown in its language."
    )?;
    writeln!(out, "\n| Language | Names | Extensions |")?;
    writeln!(out, "| --- | --- | --- |")?;
    for language in languages() {
        let code = |tokens: &[String]| {
            spaceless(tokens)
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
