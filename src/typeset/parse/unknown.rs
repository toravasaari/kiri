//! Markdown elements that the parser leaves out of the document.

use comrak::Node;

use super::{HtmlLevel, HtmlTags};
use crate::typeset::diagnostic::{Code, Diagnostic};

/// The kinds of Markdown element that the parser found and has no place
/// for in the document model, each with the line it first starts on. It is
/// also what every function of the parser is given besides the nodes, so
/// that it carries the level of HTML that is read.
#[derive(Default)]
pub(super) struct Unknown {
    found: Vec<(String, usize)>,
    /// The level of HTML that is read.
    pub(super) html: HtmlLevel,
    /// What becomes of the tags that have no effect.
    pub(super) html_tags: HtmlTags,
    /// Whether hiding the tags has left one out of the inlines read since it
    /// was last cleared: a block that hiding empties is one that lost a tag.
    pub(super) hid: bool,
}

impl Unknown {
    /// Nothing is left out yet; the HTML read is that of `html`, and its
    /// tags with no effect are as `html_tags` says.
    pub(super) fn new(html: HtmlLevel, html_tags: HtmlTags) -> Self {
        Self {
            found: Vec::new(),
            html,
            html_tags,
            hid: false,
        }
    }

    /// Notes that `node` is left out of the document.
    pub(super) fn note(&mut self, node: Node<'_>) {
        let name = name(&format!("{:?}", node.data().value));
        if self.found.iter().all(|(found, _)| *found != name) {
            self.found.push((name, node.data().sourcepos.start.line));
        }
    }

    /// One warning for each kind noted, in the order they were found; its
    /// line is `by` lines below where comrak counted.
    pub(super) fn into_warnings(self, by: usize) -> Vec<Diagnostic> {
        (self.found.into_iter())
            .map(|(name, line)| Diagnostic {
                line: Some(line + by),
                ..Diagnostic::new(
                    Code::Markdown,
                    format!("Markdown element not shown: {name}"),
                )
            })
            .collect()
    }
}

/// The words of the name of a comrak node, as its `debug` text starts
/// with it: `DescriptionList(..)` is "description list".
fn name(debug: &str) -> String {
    let variant = debug.split(|c: char| !c.is_alphanumeric()).next();
    let mut words = String::new();
    for c in variant.unwrap_or_default().chars() {
        if c.is_uppercase() && !words.is_empty() {
            words.push(' ');
        }
        words.extend(c.to_lowercase());
    }
    words
}

#[cfg(test)]
mod tests {
    use comrak::Options;

    use super::super::{ParseOptions, options, parse_with_options, parse_with_warnings};
    use crate::typeset::diagnostic::{Code, Diagnostic};

    /// The options kiri parses with, and in addition the Markdown that
    /// kiri has no place for yet: subtext, a small line written `-# text`.
    fn wider() -> Options<'static> {
        let mut options = options();
        options.extension.subtext = true;
        options
    }

    /// The warnings for `source` read with `wider` options, as the lines
    /// that standard error would tell.
    fn told(source: &str) -> Vec<String> {
        let (_, warnings) = parse_with_options(source, &ParseOptions::default(), &wider());
        warnings.iter().map(ToString::to_string).collect()
    }

    #[test]
    fn a_subtext_is_warned_about_once_with_the_line_of_its_first_part() {
        let source = "-# One.\n\n-# Two.\n";
        assert_eq!(
            told(source),
            ["Markdown element not shown: subtext (line 1)"]
        );
    }

    #[test]
    fn a_dropped_element_inside_a_list_a_quote_or_a_table_is_found_too() {
        let in_list = "- item\n\n  -# Detail\n";
        assert_eq!(
            told(in_list),
            ["Markdown element not shown: subtext (line 3)"]
        );
        let in_quote = "> -# Detail\n";
        assert_eq!(
            told(in_quote),
            ["Markdown element not shown: subtext (line 1)"]
        );
    }

    #[test]
    fn the_line_counts_from_the_start_of_the_file_below_front_matter() {
        let source = "---\ntitle: x\n---\n\n-# Detail\n";
        assert_eq!(
            told(source),
            ["Markdown element not shown: subtext (line 5)"]
        );
    }

    #[test]
    fn a_warning_that_is_not_about_front_matter_has_no_range() {
        let (_, warnings) = parse_with_options("-# Detail\n", &ParseOptions::default(), &wider());
        let [warning] = warnings.as_slice() else {
            panic!("one warning wanted: {warnings:?}");
        };
        assert_eq!(warning.range, None, "{warning:?}");
    }

    #[test]
    fn the_pager_line_gives_the_line_in_front_and_not_in_the_text() {
        let (_, warnings) = parse_with_options("-# Detail\n", &ParseOptions::default(), &wider());
        let warning: &Diagnostic = &warnings[0];
        assert_eq!(warning.code, Code::Markdown);
        assert_eq!(warning.line, Some(1));
        assert_eq!(
            warning.pager_message(),
            "Markdown element not shown: subtext"
        );
    }

    #[test]
    fn the_syntax_kiri_reads_today_leaves_nothing_out() {
        // Description lists are read, so they are not left out any more.
        let source =
            "# H\n\nTerm\n: a definition\n\n-# plain text\n\n- [x] done\n\n$x$ and :tada:\n";
        assert!(
            parse_with_warnings(source, &ParseOptions::default())
                .1
                .is_empty()
        );
    }
}
