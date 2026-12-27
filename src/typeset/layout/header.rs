//! The header of a file among several: its rows, and the one row of it that
//! stays at the top of the pager when the rows are scrolled past.

use crate::typeset::block::Header;
use crate::typeset::layout::Layout;
use crate::typeset::style::{Line, Spaces, Span, Style, push};
use crate::typeset::wrap::{self, wrap};

impl Layout<'_> {
    /// The header of the file `name`: a band of its own colour across
    /// `window`, the whole document area and not only the text's `width`,
    /// an empty row, the name and another empty row, with a bar
    /// down its left edge and the name `margin` cells in, at least two:
    /// the directory muted and the file's own name in bold. Nothing in
    /// Markdown draws such a band. Plain text gets the name between
    /// arrows instead, as `head` writes it.
    pub(crate) fn file_header(
        &self,
        name: &str,
        width: usize,
        window: usize,
        margin: usize,
    ) -> Vec<Line> {
        if !self.caps.styling {
            let spans = [Span::new(&format!("==> {name} <=="), Style::default())];
            return wrap(&spans, width).into_iter().map(Line::new).collect();
        }
        let (directory, file) = self.name_spans(name);
        let mut spans = directory;
        spans.extend(file);
        // A cell of the band is left after the longest row.
        let rows = wrap(&spans, window.saturating_sub(margin.max(2) + 1));
        let mut lines = vec![self.name_row(Vec::new(), window, margin)];
        lines.extend(
            rows.into_iter()
                .map(|row| self.name_row(row, window, margin)),
        );
        lines.push(self.name_row(Vec::new(), window, margin));
        lines
    }

    /// What the layout records of the header of the file `name`, which it
    /// has laid out as `rows` lines: how many they are, where the name
    /// starts in them, and the name on one row, as it looks on its row
    /// in the header, cut from the left with `…` when it is longer than
    /// the room there is, so that the file's own name stays as far as it
    /// fits.
    pub(crate) fn record_header(&self, name: &str, rows: usize, window: usize, margin: usize) {
        let sticky = match self.caps.styling {
            // Plain text wraps the header at the text's width, and a name
            // that does not fit it on one line is cut at the window's: the
            // plain header has no band to keep within, and the sticky row
            // is the only place that has to fit the whole window.
            false => {
                let room = window.max(1);
                let text = wrap::tail(&format!("==> {name} <=="), room);
                Line::new(vec![Span::new(&text, Style::default())])
            }
            true => {
                let room = window.saturating_sub(margin.max(2) + 1);
                self.name_row(self.name_that_fits(name, room), window, margin)
            }
        };
        let name = usize::from(self.caps.styling);
        let header = Header { rows, name, sticky };
        self.marks
            .borrow_mut()
            .table
            .set_header(self.document, header);
    }

    /// The styles of a name row: the band's with the spaces kept, and the
    /// bar's.
    fn name_styles(&self) -> (Style, Style) {
        let base = Style {
            bg: self.look.band,
            // A name keeps its spaces as they are.
            spaces: Spaces::Keep,
            ..Style::default()
        };
        let bar = Style {
            fg: self.look.file_header.bar,
            ..base.clone()
        };
        (base, bar)
    }

    /// The directory of `name`, muted, and the file's own name, in bold,
    /// with the characters that turn or hide text marked as in running text.
    fn name_spans(&self, name: &str) -> (Vec<Span>, Vec<Span>) {
        let (base, _) = self.name_styles();
        // The spaces are kept only once the marks are made: a span that keeps
        // them is taken for inline code, where blanks of no width are marked
        // too, and a name is running text.
        let running = Style {
            spaces: Spaces::Collapse,
            ..base
        };
        let (directory, file) = name.split_at(name.rfind('/').map_or(0, |at| at + 1));
        let mut spans = Vec::new();
        push(&mut spans, directory, &self.muted(running.clone()));
        let bold = Style {
            bold: true,
            ..running
        };
        push(&mut spans, file, &bold);
        let mut spans = self.marked_text(spans);
        for span in &mut spans {
            span.style.spaces = Spaces::Keep;
        }
        // The marks cross from the directory to the name as they turn, so
        // they are made of the whole and then cut apart at the last `/`,
        // which no mark takes the place of.
        let at = joined(&spans).rfind('/').map_or(0, |at| at + 1);
        split_at(spans, at)
    }

    /// The name `name` in at most `room` cells: whole, or with `…` for
    /// the start of its directory, or, when not even the file's own name
    /// fits, the end of it after `…`.
    fn name_that_fits(&self, name: &str, room: usize) -> Vec<Span> {
        let (directory, file) = self.name_spans(name);
        let width = |spans: &[Span]| wrap::width(spans);
        if width(&directory) + width(&file) <= room {
            return directory.into_iter().chain(file).collect();
        }
        let (base, _) = self.name_styles();
        if width(&file) < room {
            let muted = self.muted(base);
            let mut spans = tail_spans(directory, room - width(&file), &muted);
            if spans.is_empty() {
                push(&mut spans, "…", &muted);
            }
            spans.extend(file);
            return spans;
        }
        let bold = Style { bold: true, ..base };
        tail_spans(file, room.max(1), &bold)
    }

    /// One row of the header: the bar, the indent, `content` and the band
    /// to the window's edge. The empty rows and the name's rows are made
    /// by this, and so is the sticky row, so that they look alike.
    fn name_row(&self, content: Vec<Span>, window: usize, margin: usize) -> Line {
        let band = self.look.band;
        let (base, bar) = self.name_styles();
        let indent = margin.max(2);
        let mut spans = vec![Span::new("▌", bar)];
        // Without a band, an empty row ends at the bar.
        if band.is_some() || !content.is_empty() {
            push(&mut spans, &" ".repeat(indent - 1), &base);
        }
        spans.extend(content);
        if band.is_some() {
            let used = wrap::width(&spans);
            push(&mut spans, &" ".repeat(window.saturating_sub(used)), &base);
        }
        Line::new(spans)
    }
}

/// The text of `spans` put together.
fn joined(spans: &[Span]) -> String {
    spans.iter().map(|span| span.text.as_str()).collect()
}

/// `spans` cut apart before the byte `at` of their text.
fn split_at(spans: Vec<Span>, at: usize) -> (Vec<Span>, Vec<Span>) {
    let (mut before, mut after) = (Vec::new(), Vec::new());
    let mut start = 0;
    for span in spans {
        let end = start + span.text.len();
        if end <= at {
            before.push(span);
        } else if start >= at {
            after.push(span);
        } else {
            before.push(span.part(0..at - start));
            after.push(span.part(at - start..span.text.len()));
        }
        start = end;
    }
    (before, after)
}

/// The end of `spans` in at most `cells` cells, after `…` in the style `dots`
/// when their start is left out, as [`wrap::tail`] has it for a text.
fn tail_spans(spans: Vec<Span>, cells: usize, dots: &Style) -> Vec<Span> {
    let text = joined(&spans);
    let kept = wrap::tail(&text, cells);
    if kept == text {
        return spans;
    }
    let mut tail = Vec::new();
    let Some(end) = kept.strip_prefix('…') else {
        return tail;
    };
    push(&mut tail, "…", dots);
    tail.extend(split_at(spans, text.len() - end.len()).1);
    tail
}
