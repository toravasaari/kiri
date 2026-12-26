//! The lists that the `--list-` options show: the values a setting or a
//! format takes, from the data kiri itself uses. Each list has a file of its
//! own, with its lines for a pipe and its Markdown document for a terminal.

mod code_themes;
mod emoji;
mod formats;
mod languages;

pub use code_themes::{code_theme_document, code_theme_lines};
pub use emoji::{emoji_document, emoji_lines};
pub use formats::{format_document, format_lines};
pub use languages::{language_document, language_lines};
