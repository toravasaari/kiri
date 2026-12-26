//! The ways a document's text comes to be drawn, a document of each, for the
//! tests that hidden characters are marked on all of them in both layouts.

/// Text with a stretch that turns and a hidden character, as each document
/// has it.
pub(in crate::typeset) const TEXT: &str = "x\u{202E}ab\u{202C}y \u{E0041}z";

/// Makes a test of each way, which gives `$check` the document.
macro_rules! each_path {
    ($check:path) => {
        $crate::typeset::marking::paths::each_path! { $check;
            a_paragraph: "{}\n",
            a_heading: "# {}\n",
            a_heading_of_the_last_level: "###### {}\n",
            an_underlined_heading: "{}\n===\n",
            a_tight_list: "- {}\n- b\n",
            a_loose_list: "- {}\n\n- b\n",
            a_numbered_list: "1. {}\n",
            a_list_in_a_list: "- b\n  - {}\n",
            a_task: "- [ ] {}\n",
            a_quote: "> {}\n",
            a_heading_in_a_quote: "> # {}\n",
            an_alert: "> [!WARNING]\n> {}\n",
            the_title_of_an_alert: "> [!NOTE] {}\n> b\n",
            a_footnote: "b[^1]\n\n[^1]: {}\n",
            a_term: "{}\n: b\n",
            a_definition: "b\n: {}\n",
            the_summary_of_details: "<details><summary>{}</summary>\n\nb\n\n</details>\n",
            the_blocks_of_details: "<details><summary>b</summary>\n\n{}\n\n</details>\n",
            a_centred_paragraph: "<p align=\"center\">{}</p>\n",
            a_centred_heading: "<h1 align=\"center\">{}</h1>\n",
            emphasis: "w *{}*\n",
            inline_code: "w `{}`\n",
            a_key: "w <kbd>{}</kbd>\n",
            marked_text: "w <mark>{}</mark>\n",
            a_superscript: "w<sup>{}</sup>\n",
            a_subscript: "w<sub>{}</sub>\n",
            the_text_of_a_link: "w [{}](http://b.example)\n",
            an_image_that_is_not_drawn: "![{}](missing.png)\n",
            an_image_in_text_that_is_not_drawn: "w ![{}](missing.png)\n",
            an_inline_tag_shown_as_source: "w <foo title=\"{}\">b\n",
            an_html_block_shown_as_source: "<h2 title=\"open>{}</h2>\n",
            a_formula_that_is_not_drawn: "w $`\\text{{{}}}`$\n",
            a_table_cell: "| b |\n|---|\n| c |\n| {} |\n",
            a_table_header: "| {} |\n|---|\n| b |\n",
            inline_code_in_a_table: "| b |\n|---|\n| w `{}` |\n",
            an_image_in_a_table_that_is_not_drawn: "| b |\n|---|\n| ![{}](missing.png) |\n",
            an_html_table_cell: "<table><tr><th>b</th></tr><tr><td>{}</td></tr></table>\n",
            an_html_table_header: "<table><tr><th>{}</th></tr><tr><td>b</td></tr></table>\n",
            an_html_table_without_a_header: "<table><tr><td>{}</td><td>b</td></tr></table>\n",
            a_list_in_a_table: "<table><tr><td><ul><li>b</li><li>{}</li></ul></td></tr></table>\n",
            a_heading_in_a_table: "<table><tr><td><h2>{}</h2><p>b</p></td></tr></table>\n",
            a_value_of_front_matter: "---\nkey: {}\n---\n",
            a_key_of_front_matter: "---\n{}: b\n---\n",
            a_deep_value_of_front_matter: "---\na:\n  b:\n    c:\n      d: {}\n---\n",
            front_matter_that_has_no_keys: "---\n- {}\n---\n",
        }
    };
    ($check:path; $($name:ident: $document:literal,)*) => {
        $(
            #[test]
            fn $name() {
                $check(&format!($document, $crate::typeset::marking::paths::TEXT));
            }
        )*
    };
}

pub(in crate::typeset) use each_path;
