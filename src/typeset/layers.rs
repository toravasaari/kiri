//! Highlights over the lines of a layout: what the state engine wants shown
//! on a range of the document, and how both layouts paint it.
//!
//! A [`Highlight`] is a range of the document, what it means (a [`Paint`])
//! and a `z`. The meaning is the same in both layouts, and each layout picks
//! the means: the text layout (`layout/layers.rs`) lays colours and reverse
//! video over the bytes of its lines, and reading mode
//! (`reading/layers.rs`) puts boxes and a frame over a page. A range is
//! turned into lines, bytes and glyphs by the layout's [`Map`], so the same
//! range is painted wherever either layout shows it.
//!
//! A tint is a background mixed into the lines of its range, whole, and the
//! same for both layouts, so it is painted here. The selected block of code
//! is painted by its box and not by its range. Where two highlights paint
//! the same text with the same ink, the higher `z` wins; a background is
//! mixed whatever its `z`.
//!
//! The types are `Highlight`, `Paint` (`Tint`, `Match`, `Selected` and
//! `SelectedCode`) and `Look`. `paint` paints the lines of a layout with a list of highlights,
//! found from the layout's `Map`: first the tint, which is the same for both
//! layouts, and then each layout's own. The state engine makes the list in
//! `src/session/layers.rs`, with `stack`, from the tint, the search and the
//! selected link or block.

use std::ops::Range;

use crate::typeset::color::{Color, Rgb};
use crate::typeset::layout::layers::{self as text, Marks};
use crate::typeset::locate::Map;
use crate::typeset::position::Pos;
use crate::typeset::reading::layers as pages;
use crate::typeset::style::{Line, Span, Style};
use crate::typeset::wrap;

/// A range of the document and what is painted on it.
#[derive(Debug, Clone, PartialEq)]
pub struct Highlight {
    pub range: Range<Pos>,
    pub paint: Paint,
    /// Higher wins where two highlights paint the same text.
    pub z: u8,
}

/// What a highlight means; each layout paints it in its own way.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Paint {
    /// A background mixed `amount` of the way toward the text colour, across
    /// the text area, on the lines of the range from its first to its last,
    /// and on a page of reading mode from the row where its letters start.
    Tint { amount: f32 },
    /// A search match. `current` is the one jumped to, and `fade` how far
    /// its fade in is, from 0 to 1; `None` when it is done.
    Match { current: bool, fade: Option<f32> },
    /// The selected link or picture.
    Selected,
    /// The selected block of code, which the range is the code of. Its copy
    /// icon is a check mark when the block was `copied` just now.
    SelectedCode { copied: bool },
}

/// What a layout needs to paint: how a match looks in text, the colours that
/// are mixed as RGB and how far a tint reaches.
pub struct Look<'a> {
    pub marks: &'a Marks,
    pub rgb: Option<&'a Rgb>,
    pub reach: Reach,
}

/// How far a tint reaches on its lines.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Reach {
    /// The cells of the text area, which a tint spans.
    pub columns: usize,
    /// Whether the background of a picture's cells shows where the picture
    /// is transparent, and changes without the picture being sent again.
    pub behind_images: bool,
}

/// The lines `window` of `lines`, the lines of a layout that `map` is of,
/// painted with `highlights`. A highlight that is not on the window is not
/// looked at.
pub fn paint(
    lines: &[Line],
    window: Range<usize>,
    map: &Map,
    highlights: &[Highlight],
    look: &Look,
) -> Vec<Line> {
    let window = window.start.min(lines.len())..window.end.min(lines.len());
    let mut painted = lines[window.clone()].to_vec();
    for highlight in highlights {
        let (Paint::Tint { amount }, Some(rgb)) = (highlight.paint, look.rgb) else {
            continue;
        };
        let Ok((_, rows)) = map.drawn_rows(lines, &highlight.range) else {
            continue;
        };
        let first = map.letters_from(&highlight.range, rows.start);
        for row in first.max(window.start)..rows.end.min(window.end) {
            let line = &mut painted[row - window.start];
            *line = tint(line, rgb, amount, look.reach);
        }
    }
    // Matches and the selection are on the window when their range overlaps
    // the places the window shows.
    let shown = map.span_of(window.clone());
    let near: Vec<&Highlight> = (highlights.iter())
        .filter(|highlight| match highlight.paint {
            Paint::Tint { .. } => false,
            // The top and the bottom row of its box show no place of the
            // range, and may be all of it that the window has.
            Paint::SelectedCode { .. } => true,
            Paint::Match { .. } | Paint::Selected => {
                (shown.as_ref()).is_some_and(|shown| Map::near(shown, &highlight.range))
            }
        })
        .collect();
    if near.is_empty() {
        return painted;
    }
    text::paint(&mut painted, window.start, (map, lines), &near, look);
    text::share_marks(&lines[window], &mut painted);
    pages::paint(&mut painted, map, &near);
    painted
}

/// `line` with its background mixed `amount` of the way toward the text
/// colour, across the `width` cells of the text area. The background a span
/// has of its own, such as a code block's, is the one mixed; a span in
/// reverse video is left as it is. The cells of an image get it too where
/// they show behind the image, unless the image is of an opaque page, which
/// would hide it. `line` as it is where the colours are not known as RGB.
pub fn tint(line: &Line, rgb: &Rgb, amount: f32, reach: Reach) -> Line {
    let Some(page) = rgb.tinted(None, amount) else {
        return line.clone();
    };
    let mut line = mixed(line, rgb, amount);
    fill_to_edge(&mut line, page, rgb, amount, reach);
    line
}

/// `line` with the background of each of its spans mixed `amount` of the way
/// toward the text colour.
fn mixed(line: &Line, rgb: &Rgb, amount: f32) -> Line {
    let spans = |spans: &[Span]| -> Vec<Span> {
        spans
            .iter()
            .map(|span| Span {
                style: tinted(&span.style, rgb, amount),
                ..span.clone()
            })
            .collect()
    };
    Line {
        lead: spans(&line.lead),
        spans: spans(&line.spans),
        trail: spans(&line.trail),
        ..line.clone()
    }
}

/// Gives the cells of `line` that are not spans of its own, its image and
/// the rest of the row up to the edge of the text area, the tint: `page` is
/// the page's background mixed as the spans are.
fn fill_to_edge(line: &mut Line, page: Color, rgb: &Rgb, amount: f32, reach: Reach) {
    let width = reach.columns;
    // The cells the line fills: what is repeated on every row, the text,
    // as scaled, an image row and the trail. A part of a page may be
    // narrower than the page, whose cells it stands for: the gap up to the
    // page's edge looks as the part's own cells do, tinted or plain, and the
    // margin beyond it is tinted.
    let mut image = 0;
    if let Some(row) = &mut line.image {
        image = row.columns.len();
        let hides = row.page.as_ref().is_some_and(|parts| parts.is_opaque());
        if reach.behind_images && !hides {
            row.background = rgb.tinted(row.background, amount).or(row.background);
        }
        if let Some(parts) = &row.page {
            let gap = usize::from(parts.cells().0.0).saturating_sub(image);
            if gap > 0 {
                let plain = Style {
                    bg: row.background,
                    ..Style::default()
                };
                line.trail.insert(0, Span::new(&" ".repeat(gap), plain));
            }
        }
    }
    let used =
        wrap::width(&line.lead) + wrap::width(&line.spans) + image + wrap::width(&line.trail);
    if used < width {
        let rest = Style {
            bg: Some(page),
            ..Style::default()
        };
        line.trail.push(Span::new(&" ".repeat(width - used), rest));
    }
}

/// `style` with its background, or the page's where it has none, mixed
/// toward the text colour.
pub(crate) fn tinted(style: &Style, rgb: &Rgb, amount: f32) -> Style {
    if style.reverse {
        return style.clone();
    }
    match rgb.tinted(style.bg, amount) {
        Some(bg) => Style {
            bg: Some(bg),
            ..style.clone()
        },
        None => style.clone(),
    }
}

#[cfg(test)]
mod tests {
    use std::rc::Rc;

    use unicode_width::UnicodeWidthChar;

    use super::*;
    use crate::typeset::caps::Capabilities;
    use crate::typeset::driver::{Content, Stream, content};
    use crate::typeset::inputs::Inputs;
    use crate::typeset::layout::page_boxes::BoxColors;
    use crate::typeset::parse::parse;
    use crate::typeset::reading::Fonts;
    use crate::typeset::reading::engine::{self, Reading};
    use crate::typeset::reading::page::{Selected, Wide};
    use crate::typeset::targets::targets;
    use crate::typeset::text::DocumentText;
    use crate::typeset::theme::Theme;

    /// The cell layout at `columns`, or reading mode.
    fn inputs(reading: bool, columns: u16) -> Inputs {
        let mut caps = Capabilities {
            cell_pixels: Some((10, 20)),
            ..Capabilities::kitty(columns)
        };
        caps.foreground = Some(Color::Rgb(200, 200, 200));
        caps.background = Some(Color::Rgb(0, 0, 0));
        let reading = reading.then(|| Reading {
            pictures: Default::default(),
            glyphs: Default::default(),
            fonts: Rc::new(Fonts::fixture()),
            wide: Wide::Wrap,
            snap: false,
        });
        Inputs {
            reading,
            ..Inputs::new(caps)
        }
    }

    fn marks() -> Marks {
        let style = |color| Style {
            bg: Some(Color::Palette(color)),
            ..Style::default()
        };
        Marks {
            found: style(1),
            current: style(3),
            boxes: BoxColors::new(&Theme::default().search, &Capabilities::kitty(80)),
        }
    }

    fn rgb() -> Rgb {
        let mut caps = Capabilities::kitty(80);
        caps.foreground = Some(Color::Rgb(200, 200, 200));
        caps.background = Some(Color::Rgb(0, 0, 0));
        Rgb::new(&Theme::default(), &caps).unwrap()
    }

    /// `source` laid out, with its map and text.
    fn laid(source: &str, reading: bool, columns: u16) -> (Stream, Map, DocumentText) {
        let document = parse(source);
        let stream = content(Content::Document(&document), &inputs(reading, columns));
        let map = Map::new(&stream.lines, &stream.blocks);
        (stream, map, DocumentText::new([&document]))
    }

    fn matched(range: Range<Pos>, current: bool, z: u8) -> Highlight {
        Highlight {
            range,
            paint: Paint::Match {
                current,
                fade: None,
            },
            z,
        }
    }

    fn painted(stream: &Stream, map: &Map, window: Range<usize>, set: &[Highlight]) -> Vec<Line> {
        let (marks, rgb) = (marks(), rgb());
        let look = Look {
            marks: &marks,
            rgb: Some(&rgb),
            reach: Reach {
                columns: 20,
                behind_images: true,
            },
        };
        paint(&stream.lines, window, map, set, &look)
    }

    /// The text of each span of `line` with its background.
    fn backgrounds(line: &Line) -> Vec<(&str, Option<Color>)> {
        let spans = line.spans.iter();
        spans
            .map(|span| (span.text.as_str(), span.style.bg))
            .collect()
    }

    #[test]
    fn a_range_is_painted_where_either_layout_shows_it() {
        let source = "one kiri two\n";
        let (stream, map, text) = laid(source, false, 40);
        let range = text.find("kiri", false).remove(0);
        let set = [matched(range.clone(), false, 2)];
        let lines = painted(&stream, &map, 0..stream.lines.len(), &set);
        assert_eq!(
            backgrounds(&lines[0]),
            [
                ("one ", None),
                ("kiri", Some(Color::Palette(1))),
                (" two", None)
            ]
        );
        // Reading mode: an overlay with the same bytes over the page.
        let (stream, map, text) = laid(source, true, 40);
        let range = text.find("kiri", false).remove(0);
        let set = [matched(range, true, 3)];
        let lines = painted(&stream, &map, 0..stream.lines.len(), &set);
        let overlays: Vec<_> = (lines.iter())
            .filter_map(|line| line.image.as_ref()?.overlay.clone())
            .collect();
        assert!(!overlays.is_empty());
        assert_eq!(overlays[0].marks.len(), 1);
        assert!(overlays[0].marks[0].2, "the current match");
    }

    #[test]
    fn a_match_that_a_line_break_splits_is_painted_on_both_lines() {
        let (stream, map, text) = laid("aaaaa bbbbb ccccc\n", false, 12);
        let range = text.find("bbbbb ccccc", false).remove(0);
        let lines = painted(
            &stream,
            &map,
            0..stream.lines.len(),
            &[matched(range, false, 2)],
        );
        let found = Some(Color::Palette(1));
        let marked: Vec<(usize, &str)> = (lines.iter().enumerate())
            .flat_map(|(at, line)| {
                let spans = line.spans.iter().filter(|span| span.style.bg == found);
                spans.map(move |span| (at, span.text.as_str()))
            })
            .collect();
        // The space the break takes is no part of either line's mark.
        assert_eq!(marked.len(), 2, "{marked:?}");
        assert_eq!(marked[0].1.trim_end(), marked[0].1);
        assert_ne!(marked[0].0, marked[1].0);
        let words: Vec<&str> = marked.iter().map(|(_, text)| *text).collect();
        assert_eq!(words, ["bbbbb", "ccccc"]);
    }

    #[test]
    fn where_a_match_and_the_selection_cover_the_same_text_the_higher_z_wins() {
        let source = "see [kiri link](https://example.com) here\n";
        let (stream, map, text) = laid(source, false, 40);
        let link = targets([&parse(source)]).links.remove(0).range;
        let found = text.find("kiri", false).remove(0);
        let selected = Highlight {
            range: link,
            paint: Paint::Selected,
            z: 1,
        };
        for set in [
            [selected.clone(), matched(found.clone(), false, 2)],
            [matched(found.clone(), false, 2), selected.clone()],
        ] {
            let lines = painted(&stream, &map, 0..stream.lines.len(), &set);
            let spans: Vec<(&str, bool, Option<Color>)> = (lines[0].spans.iter())
                .map(|span| (span.text.as_str(), span.style.reverse, span.style.bg))
                .collect();
            // The match keeps its bytes and the rest of the link is reversed.
            assert_eq!(
                spans,
                [
                    ("see ", false, None),
                    ("kiri", false, Some(Color::Palette(1))),
                    (" link", true, None),
                    (" here", false, None),
                ]
            );
        }
    }

    #[test]
    fn a_highlight_off_the_window_changes_nothing_and_only_the_window_comes_back() {
        let body: String = (0..20).map(|n| format!("word{n} kiri\n\n")).collect();
        let (stream, map, text) = laid(&body, false, 40);
        let first = text.find("kiri", false).remove(0);
        let set = [matched(first, false, 2)];
        let window = 10..14;
        let lines = painted(&stream, &map, window.clone(), &set);
        assert_eq!(lines, stream.lines[window]);
        let all = painted(&stream, &map, 0..stream.lines.len(), &set);
        assert_ne!(all[0], stream.lines[0]);
    }

    #[test]
    fn a_tint_is_on_the_lines_of_its_range_blank_ones_between_them_too() {
        let (stream, map, _) = laid("Alpha\n\nBeta\n\nGamma\n", false, 20);
        let text = DocumentText::new([&parse("Alpha\n\nBeta\n\nGamma\n")]);
        let (alpha, beta) = (
            text.find("Alpha", false).remove(0),
            text.find("Beta", false).remove(0),
        );
        let tint = Highlight {
            range: alpha.start..beta.end,
            paint: Paint::Tint { amount: 0.15 },
            z: 0,
        };
        let lines = painted(&stream, &map, 0..stream.lines.len(), &[tint]);
        let grey = Some(Color::Rgb(30, 30, 30));
        let tinted = |line: &Line| line.trail.last().map(|span| span.style.bg) == Some(grey);
        // Alpha, the blank line, Beta; not the blank line after it, nor Gamma.
        assert_eq!(
            lines.iter().map(tinted).collect::<Vec<_>>(),
            [true, true, true, false, false]
        );
    }

    #[test]
    fn a_tint_on_a_page_starts_above_the_letters_and_close_to_them() {
        let words = ["Halb", "- Kahl", "## Huld", "Bild", "Ähky"];
        for height in 14..=32 {
            let source = words.map(|word| format!("{word}\n\n")).concat();
            let document = parse(&source);
            let mut inputs = inputs(true, 40);
            inputs.caps.cell_pixels = Some((height / 2, height));
            let stream = content(Content::Document(&document), &inputs);
            let map = Map::new(&stream.lines, &stream.blocks);
            let text = DocumentText::new([&document]);
            let page = engine::pages(&stream.lines).remove(0);
            // Each word is a run of pixel rows with something drawn on them,
            // with no more between them than there is below the dots of `Ä`.
            let drawn = page.parts.draw(0, None);
            let mut tops = Vec::new();
            let mut last = None;
            for y in 0..drawn.height() {
                let inked = (0..drawn.width()).any(|x| drawn.get_pixel(x, y).0[3] > 60);
                // The rule under the heading is one pixel tall.
                let tall = (0..drawn.width())
                    .any(|x| y + 4 < drawn.height() && drawn.get_pixel(x, y + 4).0[3] > 60);
                if inked && tall && last.is_none_or(|last| y > last + 4) {
                    tops.push(y);
                }
                last = if inked { Some(y) } else { last };
            }
            assert_eq!(tops.len(), words.len(), "{tops:?} at {height}");
            for (word, top) in words.iter().zip(tops) {
                let word = word.trim_start_matches(['-', '#', ' ']);
                let tint = Highlight {
                    range: text.find(word, false).remove(0),
                    paint: Paint::Tint { amount: 0.15 },
                    z: 0,
                };
                let lines = painted(&stream, &map, 0..stream.lines.len(), &[tint]);
                let row = (lines.iter())
                    .position(|line| {
                        (line.image.as_ref()).is_some_and(|row| row.background.is_some())
                    })
                    .expect("a tinted row");
                // No letter is above the tint, and it takes no row more than
                // a mark over a capital needs.
                let (row, height) = ((row - page.lines.start) as u32, u32::from(height));
                let letters = row * height..(row + 1) * height + 8;
                assert!(
                    letters.contains(&top),
                    "{word} starts at pixel {top} and the tint at {}, in cells {height} pixels \
                     tall",
                    row * height
                );
            }
        }
    }

    #[test]
    fn a_tint_on_a_page_starts_at_the_text_of_a_band_that_scrolls() {
        let source = format!(
            "{}```\nneedle {}\n```\n",
            "Text.\n\n".repeat(6),
            "word ".repeat(60)
        );
        let document = parse(&source);
        let mut inputs = inputs(true, 40);
        inputs.reading.as_mut().expect("reading mode").wide = Wide::Scroll;
        let stream = content(Content::Document(&document), &inputs);
        assert!(!engine::bands(&stream.lines).is_empty(), "a band");
        let map = Map::new(&stream.lines, &stream.blocks);
        let range = (DocumentText::new([&document]).find("needle", false)).remove(0);
        let (_, rows) = map.drawn_rows(&stream.lines, &range).expect("laid out");
        let first = map.letters_from(&range, rows.start);
        assert!(
            first <= rows.start && rows.start <= first + 1,
            "{first} {rows:?}"
        );
    }

    #[test]
    fn the_selected_link_of_a_page_gets_a_frame_and_a_match_its_box() {
        let source = "a [kiri](https://example.com) and kiri\n";
        let (stream, map, text) = laid(source, true, 40);
        let link = targets([&parse(source)]).links.remove(0).range;
        let current = text.find("kiri", false).remove(1);
        let set = [
            Highlight {
                range: link,
                paint: Paint::Selected,
                z: 1,
            },
            matched(current, true, 3),
        ];
        let lines = painted(&stream, &map, 0..stream.lines.len(), &set);
        let page = engine::pages(&lines).remove(0);
        let overlay = (lines[page.lines].iter())
            .find_map(|line| line.image.as_ref()?.overlay.clone())
            .expect("an overlay");
        assert_eq!(overlay.selected, Some(Selected::Link(0)));
        assert_eq!(overlay.marks.len(), 1);
    }

    /// The cells of `line`, whose characters take one cell or none: the
    /// character and the style of each cell.
    fn cells(line: &Line) -> Vec<(char, Style)> {
        (line.lead.iter().chain(&line.spans).chain(&line.trail))
            .flat_map(|span| span.text.chars().map(|c| (c, span.style.clone())))
            // The mark of a direction control takes no cell.
            .filter(|(c, _)| c.width() != Some(0))
            .collect()
    }

    /// `source`, whose only code block is selected, painted in the text
    /// layout of `inputs` with `rgb`, beside what it is with `more` alone;
    /// the columns and the rows of the block's box.
    struct SelectedBlock {
        before: Vec<Line>,
        after: Vec<Line>,
        rows: Range<usize>,
        columns: Range<usize>,
    }

    fn selected_block(
        source: &str,
        inputs: &Inputs,
        rgb: Option<&Rgb>,
        more: &[Highlight],
    ) -> SelectedBlock {
        let document = parse(source);
        let stream = content(Content::Document(&document), inputs);
        let map = Map::new(&stream.lines, &stream.blocks);
        let code = targets([&document]).codes.remove(0).range;
        let rows = map.code_box(&stream.lines, &code.start).expect("a box");
        // The box, by a row of it that has cells of its own.
        let columns = (rows.clone())
            .find_map(|row| {
                let line = &stream.lines[row];
                let own = line.code_row.filter(|row| row.own > 0)?;
                let left = cells(line).len() - usize::from(own.own);
                Some(left..left + usize::from(own.width.get()))
            })
            .expect("a row with cells");
        let mut set = more.to_vec();
        let marks = marks();
        let look = Look {
            marks: &marks,
            rgb,
            reach: Reach {
                columns: usize::from(inputs.caps.width),
                behind_images: true,
            },
        };
        let before = paint(&stream.lines, 0..stream.lines.len(), &map, &set, &look);
        set.push(Highlight {
            range: code,
            paint: Paint::SelectedCode { copied: false },
            z: 1,
        });
        let after = paint(&stream.lines, 0..stream.lines.len(), &map, &set, &look);
        SelectedBlock {
            before,
            after,
            rows,
            columns,
        }
    }

    impl SelectedBlock {
        /// Checks that each cell of the box has the background it had, or the
        /// box's own where it had none, mixed toward the text colour, with its
        /// character and text colour as they were, and that nothing else
        /// changed.
        fn assert_lighter(&self, rgb: &Rgb) {
            let background = (self.before[self.rows.clone()].iter()).find_map(|line| {
                line.code_row
                    .and_then(|_| cells(line)[self.columns.start].1.bg)
            });
            for (row, (before, after)) in self.before.iter().zip(&self.after).enumerate() {
                if !self.rows.contains(&row) {
                    assert_eq!(after, before, "row {row}, beside the box");
                    continue;
                }
                let (before, after) = (cells(before), cells(after));
                assert_eq!(
                    after.len(),
                    before.len().max(self.columns.end),
                    "row {row}: {after:?}"
                );
                for (column, (c, style)) in after.iter().enumerate() {
                    let was = before.get(column).cloned();
                    let was = was.unwrap_or((' ', Style::default()));
                    if !self.columns.contains(&column) {
                        assert_eq!((*c, style), (was.0, &was.1), "row {row} column {column}");
                        continue;
                    }
                    assert_eq!(
                        (*c, style.fg),
                        (was.0, was.1.fg),
                        "row {row} column {column}"
                    );
                    let lighter = rgb.tinted(was.1.bg.or(background), 0.15);
                    assert_eq!(style.bg, lighter, "row {row} column {column}");
                    assert!(!style.reverse, "row {row} column {column}");
                }
            }
        }
    }

    /// The lines of `source`, whose first code block is selected, with its
    /// copy icon and `copied` or not, as text.
    fn with_selected(source: &str, inputs: &Inputs, rgb: Option<&Rgb>, copied: bool) -> Vec<Line> {
        let document = parse(source);
        let stream = content(Content::Document(&document), inputs);
        let map = Map::new(&stream.lines, &stream.blocks);
        let range = targets([&document]).codes.remove(0).range;
        let set = [Highlight {
            range,
            paint: Paint::SelectedCode { copied },
            z: 1,
        }];
        let look = Look {
            marks: &marks(),
            rgb,
            reach: Reach {
                columns: usize::from(inputs.caps.width),
                behind_images: true,
            },
        };
        paint(&stream.lines, 0..stream.lines.len(), &map, &set, &look)
    }

    /// The icon's place is what the layout marks and not the character, as a
    /// language may be named `⧉`. With colours off the frame's end after the
    /// icon has the same style as the icon, which stays a span of its own.
    #[test]
    fn a_copied_block_has_a_check_mark_in_the_place_of_its_icon() {
        let text = |lines: &[Line]| -> Vec<String> {
            (lines.iter())
                .map(|line| cells(line).into_iter().map(|(c, _)| c).collect())
                .collect()
        };
        let rgb = rgb();
        let source = "- item\n\n  > ```⧉\n  > let x = 1;\n  > ```\n";
        for (mut inputs, rgb) in [
            (inputs(false, 30), Some(&rgb)),
            (Inputs::new(Capabilities::plain(30)), None),
        ] {
            inputs.copy_icon = true;
            let selected = text(&with_selected(source, &inputs, rgb, false));
            let copied = text(&with_selected(source, &inputs, rgb, true));
            let top = (selected.iter())
                .position(|row| row.contains("⧉  ⧉"))
                .unwrap_or_else(|| panic!("a name and an icon: {selected:#?}"));
            let mut expected = selected.clone();
            expected[top] = selected[top].replacen("⧉  ⧉", "⧉  ✓", 1);
            assert_eq!(copied, expected);
        }
    }

    /// A list item whose code has a hidden character, so that a notice is
    /// below its box, and a paragraph after it.
    const CODE: &str = "- item\n\n  ```rust\n  let x = 1;\n\n  // \u{202e}\n  ```\n\nafter\n";

    #[test]
    fn a_selected_code_block_has_a_lighter_box_and_nothing_beside_it() {
        let rgb = rgb();
        let block = selected_block(CODE, &inputs(false, 30), Some(&rgb), &[]);
        assert!(block.columns.start > 0, "in a list: {:?}", block.columns);
        assert!(block.rows.end < block.before.len(), "a notice below");
        let colours: Vec<_> = (block.before[block.rows.clone()].iter())
            .flat_map(|line| line.spans.iter().filter_map(|span| span.style.fg))
            .collect();
        assert!(colours.windows(2).any(|pair| pair[0] != pair[1]), "syntax");
        block.assert_lighter(&rgb);
    }

    #[test]
    fn a_window_with_only_the_top_row_of_the_selected_box_is_lighter() {
        let inputs = inputs(false, 30);
        let document = parse(CODE);
        let stream = content(Content::Document(&document), &inputs);
        let map = Map::new(&stream.lines, &stream.blocks);
        let range = targets([&document]).codes.remove(0).range;
        let top = map
            .code_box(&stream.lines, &range.start)
            .expect("a box")
            .start;
        let set = [Highlight {
            range,
            paint: Paint::SelectedCode { copied: false },
            z: 1,
        }];
        let lines = painted(&stream, &map, top..top + 1, &set);
        assert_ne!(lines[0], stream.lines[top]);
    }

    /// The cell layout without code padding, and as `-M` sets it, without
    /// margins too.
    fn unpadded() -> [(Inputs, Range<usize>); 2] {
        let mut padding = inputs(false, 30);
        padding.theme.code_padding = false;
        let mut margins = inputs(false, 30);
        margins.theme = margins.theme.without_margins();
        // The margins and the list's indent are beside the box.
        [(padding, 4..28), (margins, 2..30)]
    }

    #[test]
    fn a_selected_block_without_padding_is_lighter_as_wide_as_the_text() {
        let rgb = rgb();
        for (inputs, columns) in unpadded() {
            let block = selected_block(CODE, &inputs, Some(&rgb), &[]);
            assert_eq!(block.columns, columns);
            block.assert_lighter(&rgb);
        }
    }

    /// It pins a known unevenness too: with `-M` the cells after the code's
    /// text mix the page's colour and not the block's, so the box has two
    /// tones while the change is tinted.
    #[test]
    fn a_selected_block_in_a_changed_range_is_mixed_twice() {
        let rgb = rgb();
        let tint = [Highlight {
            range: targets([&parse(CODE)]).codes.remove(0).range,
            paint: Paint::Tint { amount: 0.15 },
            z: 0,
        }];
        let [_, (without_margins, _)] = unpadded();
        for inputs in [inputs(false, 30), without_margins] {
            let plain = selected_block(CODE, &inputs, Some(&rgb), &[]);
            let changed = selected_block(CODE, &inputs, Some(&rgb), &tint);
            assert_ne!(changed.before, plain.before, "tinted");
            changed.assert_lighter(&rgb);
        }
    }

    #[test]
    fn a_match_in_a_selected_code_block_stays_a_match() {
        let rgb = rgb();
        let found = DocumentText::new([&parse(CODE)])
            .find("let", false)
            .remove(0);
        let inputs = inputs(false, 30);
        let block = selected_block(CODE, &inputs, Some(&rgb), &[matched(found, false, 2)]);
        let marked: String = (block.after.iter())
            .flat_map(cells)
            .filter(|(_, style)| style.bg == Some(Color::Palette(1)))
            .map(|(c, _)| c)
            .collect();
        assert_eq!(marked, "let");
    }

    #[test]
    fn a_selected_block_without_a_background_or_colours_has_its_code_reversed() {
        let mut plain = inputs(false, 30);
        plain.caps.color = false;
        let coloured = inputs(false, 30);
        // Without colours, and with colours that are not known as RGB.
        for (inputs, rgb) in [(&plain, None), (&coloured, None)] {
            let block = selected_block(CODE, inputs, rgb, &[]);
            // The mark of the hidden character is in reverse video as it is.
            let reversed: Vec<String> = (block.before.iter().zip(&block.after))
                .map(|(before, after)| {
                    (cells(before).into_iter().zip(cells(after)))
                        .filter(|((_, before), (_, after))| after.reverse && !before.reverse)
                        .map(|(_, (c, _))| c)
                        .collect()
                })
                .filter(|text: &String| !text.is_empty())
                .collect();
            assert_eq!(reversed.len(), 2, "{reversed:?}");
            assert_eq!(reversed[0], "let x = 1;", "{reversed:?}");
            assert!(reversed[1].starts_with("// "), "{reversed:?}");
        }
    }
}
