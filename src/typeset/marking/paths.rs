//! The ways a document's text comes to be drawn, a document of each, for the
//! tests that hidden characters are marked on all of them in both layouts.

use crate::typeset::diagrams::request::INLINE_FORMULA;
use crate::typeset::images::ImageKey;
use crate::typeset::inputs::Inputs;
use crate::typeset::reading::testing::raster;

/// Text with a stretch that turns and a hidden character, as each document
/// has it.
pub(in crate::typeset) const TEXT: &str = "x\u{202E}ab\u{202C}y \u{E0041}z";

/// Documents whose variation selectors stand where one inline, token or row
/// ends and the next starts, with the number of marks that each is drawn with
/// in both layouts. A selector there belongs to the character before it, and
/// only one at the start of a line of the text follows nothing.
pub(in crate::typeset) const SELECTORS: [(&str, usize); 36] = [
    // The base is in the inline before.
    ("**1**\u{FE0F}\u{20E3} b\n", 0),
    ("<mark>❤</mark>\u{FE0F} b\n", 0),
    ("[❤](http://b.example)\u{FE0F} b\n", 0),
    ("*❤*\u{FE0F} b\n", 0),
    ("<mark>*~~❤~~*</mark>**\u{FE0F}** b\n", 0),
    ("❤<mark>\u{FE0F}</mark> b\n", 0),
    ("# **❤**\u{FE0F} b\n", 0),
    ("- **❤**\u{FE0F} b\n", 0),
    ("> [!NOTE] ❤\u{FE0F} b\n> c\n", 0),
    (
        "<details><summary><b>❤</b>\u{FE0F} b</summary>\n\nc\n\n</details>\n",
        0,
    ),
    (
        "| **❤**\u{FE0F} | <mark>1</mark>\u{FE0F}\u{20E3} |\n|---|---|\n| **❤**\u{FE0F} | b |\n",
        0,
    ),
    ("---\n❤\u{FE0F}: 1\u{FE0F}\u{20E3}\n---\n", 0),
    // The character before is there, and takes no selector.
    ("**a**\u{FE0F} b\n", 1),
    ("[a](http://b.example)\u{FE0F} b\n", 1),
    ("a<mark>\u{FE0F}</mark> b\n", 1),
    ("| **a**\u{FE0F} |\n|---|\n| <mark>a</mark>\u{FE0F} |\n", 2),
    // A row of selectors goes on over the end of an inline.
    ("**❤\u{FE0F}**\u{FE0F} b\n", 1),
    ("❤\u{FE0F}<mark>\u{200D}</mark>\u{FE0F} b\n", 1),
    // The start of a line of the text.
    ("\u{FE0F}a\n", 1),
    ("**\u{FE0F}a**\n", 1),
    ("❤\n\u{FE0F}a\n", 1),
    ("❤  \n\u{FE0F}a\n", 1),
    ("❤\n\n\u{FE0F}a\n", 1),
    ("- \u{FE0F}a\n", 1),
    ("# \u{FE0F}a\n", 1),
    ("| \u{FE0F}a | ❤ |\n|---|---|\n| ❤ | \u{FE0F}b |\n", 2),
    ("---\nkey: \u{FE0F}a\n---\n", 1),
    ("<h2 title=\"open>❤\u{FE0F}\n\u{FE0F}</h2>\n", 1),
    // The tokens of code, and its lines.
    (
        "```rust\nlet a = \"❤\u{FE0F}\"; // 1\u{FE0F}\u{20E3}\n```\n",
        0,
    ),
    (
        "```rust\nlet a = b❤\u{FE0F};\nlet c = 1\u{FE0F};\nx!(#\u{FE0F}, *\u{FE0F}c);\n```\n",
        0,
    ),
    (
        "```rust\nlet\u{FE0F} a =\u{FE0F} \"b\"\u{FE0F};\u{FE0F}\n```\n",
        4,
    ),
    ("```rust\nlet a = \"❤\n\u{FE0F}\";\n```\n", 1),
    ("```\n❤\u{FE0F}\n\u{FE0F}a\n\t\u{FE0F}\n```\n", 2),
    // A control character is drawn as U+FFFD, and takes none either.
    ("```\na\u{1}\u{FE0F}\n```\n", 1),
    ("a\u{1}\u{FE0F} b\n", 1),
    ("**2**\u{E0100} **漢**\u{E0100} b\n", 1),
];

/// Documents whose selector follows a place where a layout writes something
/// else than the document has, with the number of marks, which is the same in
/// both layouts and however the place is drawn.
pub(in crate::typeset) const REWRITTEN: [(&str, usize); 27] = [
    // Raised and lowered letters, which have characters of their own.
    ("<sup>a</sup>\u{FE0F}<sup>b</sup>\u{FE0F}\n", 2),
    ("<sub>a</sub>\u{FE0F}<sub>x</sub>\u{FE0F}\n", 2),
    ("x<sup>1</sup>\u{FE0F} y<sub>2</sub>\u{FE0F}\n", 0),
    ("<sup>1</sup>\u{E0100}\n", 1),
    ("<sup>❤</sup>\u{FE0F} ❤<sup>\u{FE0F}a</sup>\n", 0),
    ("❤\u{FE0F}<sup>a</sup>\u{200D}**\u{FE0F}**\n", 1),
    ("# <sup>a</sup>\u{FE0F}\n", 1),
    (
        "| <sup>a</sup>\u{FE0F} |\n|---|\n| <sub>a</sub>\u{FE0F} |\n",
        2,
    ),
    // The number of a footnote, where the document has its label.
    ("a[^1]\u{FE0F}\n\n[^1]: b\n", 1),
    ("a[^b]\u{FE0F}\n\n[^b]: b\n", 1),
    // The padding of inline code and keys.
    ("`❤`\u{FE0F} b\n", 0),
    ("❤`\u{FE0F}a` b\n", 0),
    ("<kbd>❤</kbd>\u{FE0F} b\n", 0),
    ("<kbd>1</kbd>\u{FE0F}\u{20E3} b\n", 0),
    ("`a`\u{FE0F} b\n", 1),
    ("❤\n\n`\u{FE0F}a`\n", 1),
    ("| ❤ | `\u{FE0F}a` |\n|---|---|\n| ❤ | `❤`\u{FE0F} |\n", 1),
    // The address written after a link.
    ("[❤](http://b.example)\u{FE0F} b\n", 0),
    // Pictures and formulas, which the tests draw and do not draw.
    ("a ![](a.png)\u{FE0F} b\n", 1),
    ("❤![](a.png)\u{FE0F} b\n", 1),
    ("a ![❤](a.png)\u{FE0F} b\n", 1),
    ("a ![❤](a.png)<mark>\u{200D}\u{FE0F}</mark> b\n", 1),
    ("a $x$\u{FE0F} b\n", 1),
    ("a $\\to$\u{FE0F} b\n", 1),
    (
        "| a ![❤](a.png)\u{FE0F} | b |\n|---|---|\n| $1$\u{FE0F} | ❤\u{FE0F} |\n",
        2,
    ),
    // The sign that a shortcode or an entity stands for is in the document.
    (":rocket:\u{FE0F} &hearts;\u{FE0F} &copy;\u{FE0F}\n", 0),
    // No quote, dash or dots are made of the plain ones.
    ("\"a\"\u{FE0F} b--\u{FE0F} c...\u{FE0F}\n", 3),
];

/// `inputs` with the pictures and the formulas of [`REWRITTEN`] drawn.
pub(in crate::typeset) fn with_pictures(mut inputs: Inputs) -> Inputs {
    let picture = || Ok(raster(20, 20, [255, 0, 0]));
    inputs.images.insert("a.png", picture());
    for source in ["x\n", "\\to\n", "1\n"] {
        let key = inputs.drawn(ImageKey::rendered(INLINE_FORMULA, source));
        inputs.images.insert(key, picture());
    }
    inputs
}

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
