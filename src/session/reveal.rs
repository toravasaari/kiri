//! Bringing a range of the document into view: the lines that show it,
//! the band it is in, and why it is not shown when it is not.
//!
//! One function does it for everyone who has a range to show: a search that
//! jumps to a match, Tab that goes to a link, a picture the pill tells of and
//! the follow that goes to a change. How the range is brought in is `Show`,
//! because a match, a link and a change are shown differently (the view's
//! own rules for lines). `reveal` shows the lines that show a range as `Show`
//! says and scrolls its band, or says why the range is not shown.

use std::ops::Range;

use crate::session::bands::Bands;
use crate::session::document::DocumentState;
use crate::session::edition::Edition;
use crate::session::frame::Layout;
use crate::session::view::{Need, View};
use crate::typeset::locate::{Hidden, Map, Part};
use crate::typeset::position::Pos;
use crate::typeset::style::Line;

/// How a range is brought into view: by the rules of the view for what it
/// shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Show {
    /// Its first line at the top, unless it is in view already: a search
    /// match (`View::reveal`).
    Line,
    /// All its lines in view when they fit, as a link or a picture Tab goes
    /// to (`View::show_whole`).
    Whole,
    /// The whole box of the block of code at the range in view when it fits,
    /// its top row and the rows under its code too, as a block Tab goes to
    /// (`View::show_whole`). A band the block is in stays where it is
    /// scrolled, as a part of the box shows at any offset.
    Box,
    /// Its first line at the top, also when it is in view already, and on
    /// the last page as high as it goes: as a browser goes to an anchor
    /// (`View::go_to`).
    Top,
    /// A change a few lines below the top, unless its start is shown: the
    /// follow (`View::show_change`). The bands stay as they are.
    Change,
}

/// What the lines of a layout say about where a range is: the map of them
/// and the lines.
#[derive(Clone, Copy)]
pub(crate) struct Seen<'a> {
    pub(crate) map: &'a Map,
    pub(crate) lines: &'a [Line],
}

impl Seen<'_> {
    /// The parts of the lines that show `range`, and the lines from the
    /// first to the last: for a range that has none, such as a block that is
    /// gone, the place between the lines where it would be, as an empty
    /// range, which at the end of the document is after the last line. Why
    /// not, when the range is not shown.
    pub(crate) fn shown(&self, range: &Range<Pos>) -> Result<(Vec<Part>, Range<usize>), Hidden> {
        self.map.drawn_rows(self.lines, range)
    }

    /// Whether `range` is shown by the lines, or is in a part the layout has
    /// not laid out, so that no line is known not to show it.
    pub(crate) fn shows(&self, range: &Range<Pos>) -> bool {
        match self.shown(range) {
            Ok((_, lines)) => !lines.is_empty(),
            Err(why) => why == Hidden::NotLaidOut,
        }
    }
}

/// Brings the lines `lines` of a layout of `count` lines into `view` as
/// `show` says.
pub(crate) fn bring(view: &mut View, show: Show, lines: Range<usize>, count: usize) {
    let first = lines.start.min(count.saturating_sub(1));
    match show {
        Show::Line => view.reveal(first),
        Show::Top => view.show_at_top(first),
        Show::Whole | Show::Box => view.show_whole(lines),
        Show::Change => view.show_change(lines),
    }
}

/// Brings a box of code into `view`, `rows` being the rows of its box and
/// `reach` those it covers any of, its frame's top and bottom too
/// (`Map::code_box_and_reach`). A block taller than the window keeps the view
/// the reader scrolled into it, but not one on its first whole row, which
/// would leave the top of the frame and the icon off the screen.
fn bring_box(view: &mut View, rows: Range<usize>, reach: Range<usize>, count: usize) {
    if view.top() == rows.start && reach.start < rows.start {
        view.go_to(reach.start);
    }
    bring(view, Show::Box, reach, count);
}

/// Ends the wait of a jump for what `need` names, in the lines `at` tells of.
///
/// The rule this holds: a jump that waits for a place ends where it would on
/// a whole layout, whether or not the next layout is whole. So a layout that
/// shows what was waited for, one that went on or a new one, brings the view
/// there by this function. A line that a motion waited for is of the layout
/// it was asked in, and nothing is done for it. Whether the view was brought
/// there: `false` when no line shows what was waited for.
pub(crate) fn land(view: &mut View, need: &Need, at: Seen) -> bool {
    if matches!(need, Need::End | Need::KeptEnd) {
        view.go_to(usize::MAX);
        view.settled();
        return true;
    }
    let Some((pos, lines)) = need.place() else {
        return false;
    };
    let Some(line) = at.map.line_of(pos) else {
        return false;
    };
    let line = line.saturating_add_signed(lines);
    let shown = match need {
        Need::Reveal(range, Show::Box) => {
            let boxed = at.map.code_box_and_reach(at.lines, &range.start);
            if let Some((rows, reach)) = &boxed {
                bring_box(view, rows.clone(), reach.clone(), at.lines.len());
            }
            boxed.map(drop)
        }
        Need::Reveal(range, show) => {
            let lines = at.shown(range).ok().map(|(_, lines)| lines);
            lines.map(|lines| bring(view, *show, lines, at.lines.len()))
        }
        _ => None,
    };
    if shown.is_none() {
        view.go_to(line);
    }
    view.settled();
    true
}

/// Brings `range` into `view` as `show` says, and scrolls the band that
/// shows it, when it is in one, to it. Whether a band was scrolled or
/// selected, or why `range` is not shown, and then the view stays.
pub(crate) fn reveal(
    range: &Range<Pos>,
    show: Show,
    at: Seen,
    view: &mut View,
    (bands, edition): (&mut Bands, &Edition),
) -> Result<bool, Hidden> {
    if show == Show::Box {
        return reveal_box(range, at, view, (bands, edition));
    }
    let (parts, lines) = match at.shown(range) {
        Ok(shown) => shown,
        // A view that is not whole waits for the layout to reach the place,
        // and the band that shows it is scrolled to it then.
        Err(Hidden::NotLaidOut) => {
            view.wait_for(range.clone(), show);
            if show != Show::Change {
                bands.wait_to_show(range);
            }
            return Err(Hidden::NotLaidOut);
        }
        Err(why) => return Err(why),
    };
    if show == Show::Change {
        view.show_change(lines);
        return Ok(false);
    }
    bring(view, show, lines.clone(), at.lines.len());
    // With less than a window of lines laid after it, the view may have
    // stopped short of where it goes on a whole layout: it waits for the
    // place, as for a range that is not laid.
    if lines.start + view.rows() > at.lines.len() {
        view.wait_for(range.clone(), show);
    }
    // A range in a band scrolls the band to it, and selects it.
    let band = parts.iter().find_map(|part| part.band.as_ref());
    // A page that is let go knows no band's pixels: the band is scrolled to
    // the range when the page is laid out.
    let stands_in = (at.lines.get(lines.start)).is_some_and(|line| line.measured.is_some());
    if band.is_none() && stands_in && show != Show::Change {
        bands.wait_to_show(range);
    }
    let scrolled =
        band.and_then(|across| bands.reveal(edition, at.map, lines.start, across.pixels.clone()));
    Ok(scrolled == Some(true))
}

/// [`reveal`] for [`Show::Box`]: brings the box of the block of code at
/// `range` into `view`, and selects the band it is in, which is not scrolled.
/// The code is not walked, only the first and the last row of it.
fn reveal_box(
    range: &Range<Pos>,
    at: Seen,
    view: &mut View,
    (bands, edition): (&mut Bands, &Edition),
) -> Result<bool, Hidden> {
    let boxed = at.map.code_box_and_reach(at.lines, &range.start);
    let Some((rows, lines)) = boxed else {
        // Without a box the block is not laid out yet, or a picture stands in
        // the place of its code.
        if !at.map.not_laid_out(range) {
            return Err(Hidden::Picture);
        }
        view.wait_for(range.clone(), Show::Box);
        bands.wait_to_select(range);
        return Err(Hidden::NotLaidOut);
    };
    bring_box(view, rows, lines.clone(), at.lines.len());
    // As in `reveal`, the view may have stopped short of where it goes.
    if lines.start + view.rows() > at.lines.len() {
        view.wait_for(range.clone(), Show::Box);
    }
    let line = at.map.line_of(&range.start);
    let selected = line.and_then(|line| bands.select_at(edition, at.map, line));
    Ok(selected == Some(true))
}

impl DocumentState {
    /// Shows the stop at `range` in the way `show`, which `Kind::show`
    /// gives for it, and scrolls the band it is in to it, though not for a
    /// block of code. A link of a far page of a PDF is on a blank line that
    /// stands in for many rows: the place is then kept on the link's row.
    pub(crate) fn show_stop(&mut self, range: &Range<Pos>, show: Show, layout: &mut Layout) {
        let Some(edition) = &self.edition else {
            return;
        };
        let seen = Seen {
            map: layout.map,
            lines: layout.lines,
        };
        let bands = (&mut self.bands, edition);
        let shown = reveal(range, show, seen, layout.view, bands);
        self.bands_moved |= shown == Ok(true);
        self.place_on_far_link(range, layout);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::sources::Session;
    use crate::typeset::caps::Capabilities;
    use crate::typeset::driver::{Content, Stream, content};
    use crate::typeset::inputs::{FrontMatterStyle, Inputs};
    use crate::typeset::parse::parse;
    use crate::typeset::text::DocumentText;

    /// 30 paragraphs, "Line 1" to "Line 30", laid out in 40 columns.
    fn laid(style: FrontMatterStyle) -> (Stream, Map, DocumentText, Edition) {
        let body: String = (1..=30).map(|n| format!("Line {n}\n\n")).collect();
        let document = parse(&format!("---\ntitle: Secret\n---\n\n{body}"));
        let inputs = Inputs {
            front_matter: style,
            ..Inputs::new(Capabilities::kitty(40))
        };
        let stream = content(Content::Document(&document), &inputs);
        let map = Map::new(&stream.lines, &stream.blocks);
        let text = DocumentText::new([&document]);
        let session = Session::new(["a.md"]);
        let edition = Edition::new(
            Content::Document(&document),
            &session,
            session.base().id(),
            None,
        );
        (stream, map, text, edition)
    }

    fn view(stream: &Stream) -> View {
        View::new(vec![1; stream.lines.len()], 5)
    }

    #[test]
    fn a_range_that_is_not_shown_says_why_and_the_view_stays() {
        let (stream, map, text, edition) = laid(FrontMatterStyle::Hide);
        let seen = Seen {
            map: &map,
            lines: &stream.lines,
        };
        let mut shown = view(&stream);
        shown.go_to(10);
        let secret = &text.find("Secret", false)[0];
        let result = reveal(
            secret,
            Show::Line,
            seen,
            &mut shown,
            (&mut Bands::default(), &edition),
        );
        assert_eq!(result, Err(Hidden::FrontMatter));
        assert_eq!(shown.top(), 10);
    }

    #[test]
    fn a_range_is_shown_as_the_view_shows_its_first_line() {
        let (stream, map, text, edition) = laid(FrontMatterStyle::Table);
        let seen = Seen {
            map: &map,
            lines: &stream.lines,
        };
        for term in ["Line 5", "Line 17", "Line 30"] {
            let range = &text.find(term, false)[0];
            let parts = map.drawn(&stream.lines, range).unwrap();
            let line = map.start(&parts[0].piece).unwrap() + parts[0].rows.start;
            let mut revealed = view(&stream);
            let result = reveal(
                range,
                Show::Line,
                seen,
                &mut revealed,
                (&mut Bands::default(), &edition),
            );
            assert_eq!(result, Ok(false), "{term}");
            let mut direct = view(&stream);
            direct.reveal(line);
            assert_eq!(revealed.top(), direct.top(), "{term}");
            // In view already, the view stays.
            let result = reveal(
                range,
                Show::Line,
                seen,
                &mut revealed,
                (&mut Bands::default(), &edition),
            );
            assert_eq!(result, Ok(false));
            assert_eq!(revealed.top(), direct.top(), "{term}");
        }
    }

    #[test]
    fn an_empty_range_at_the_end_of_the_document_shows_the_last_page() {
        let (stream, map, text, edition) = laid(FrontMatterStyle::Table);
        let seen = Seen {
            map: &map,
            lines: &stream.lines,
        };
        let end = text.positions().last().unwrap();
        let mut shown = view(&stream);
        let result = reveal(
            &(end.clone()..end),
            Show::Line,
            seen,
            &mut shown,
            (&mut Bands::default(), &edition),
        );
        assert_eq!(result, Ok(false));
        let mut last = view(&stream);
        last.scroll(crate::session::view::Motion::End);
        assert_eq!(shown.top(), last.top());
    }

    #[test]
    fn show_top_puts_the_first_line_at_the_top_and_on_the_last_page_as_high_as_it_goes() {
        let (stream, map, text, edition) = laid(FrontMatterStyle::Table);
        let seen = Seen {
            map: &map,
            lines: &stream.lines,
        };
        let top_of = |term: &str, from: usize| {
            let range = &text.find(term, false)[0];
            let parts = map.drawn(&stream.lines, range).unwrap();
            let line = map.start(&parts[0].piece).unwrap() + parts[0].rows.start;
            let mut shown = view(&stream);
            shown.go_to(from);
            let result = reveal(
                range,
                Show::Top,
                seen,
                &mut shown,
                (&mut Bands::default(), &edition),
            );
            assert_eq!(result, Ok(false), "{term}");
            (shown.top(), line)
        };
        // Out of view, below and above.
        let (top, line) = top_of("Line 17", 0);
        assert_eq!(top, line);
        let (top, line) = top_of("Line 5", 40);
        assert_eq!(top, line);
        // In view already, it still goes to the top.
        let (top, line) = top_of("Line 17", line_of("Line 17", &text, &map, &stream) - 1);
        assert_eq!(top, line);
        // Near the end, as high as the last page goes.
        let (top, line) = top_of("Line 30", 0);
        assert!(top <= line && top > 0, "{top} {line}");
        let mut last = view(&stream);
        last.scroll(crate::session::view::Motion::End);
        assert_eq!(top, last.top());
    }

    fn line_of(term: &str, text: &DocumentText, map: &Map, stream: &Stream) -> usize {
        let range = &text.find(term, false)[0];
        let parts = map.drawn(&stream.lines, range).unwrap();
        map.start(&parts[0].piece).unwrap() + parts[0].rows.start
    }
}
