//! What the screen shows of one layout of the document: its lines, the
//! view of them, the status line and the panels, as a frame to draw.
//!
//! The pieces are `Layout`, `Status` and the `Frame` they make, with the frame
//! of the help panel round the lines the loop laid out for it.

use std::ops::Range;
use std::rc::Rc;
use std::time::Instant;

use unicode_width::UnicodeWidthStr;

use crate::present::scene::{Area, Scene, Surface};
use crate::session::animation;
use crate::session::areas::{Areas, Docks, Role};
use crate::session::deck::StatusLine;
use crate::session::fade::{Fade, WARNING_STAY};
use crate::session::far_pages::page_on;
use crate::session::files::Files;
use crate::session::links::{self, Kind, Stop};
use crate::session::pages::{PageAt, has_drawn_pages, page_in_view, page_of, page_start};
use crate::session::panels::{self, Panel, Placed, Shape};
use crate::session::reveal::Seen;
use crate::session::search::Search;
use crate::session::sidebar;
use crate::session::state::State;
use crate::session::status::path::Named;
use crate::session::view::{Position, View};
use crate::session::{status, warnings};
use crate::typeset::color::{Color, Rgb};
use crate::typeset::driver::Content;
use crate::typeset::images::page_links::MOST_PIECES;
use crate::typeset::images::size::{LinkPlace, PageRoom, Placement, Shows};
use crate::typeset::inputs::Inputs;
use crate::typeset::layers::Reach;
use crate::typeset::layout::layers::Marks;
use crate::typeset::layout::page_boxes::{ShownPage, bands};
use crate::typeset::locate::Map;
use crate::typeset::model::PdfPage;
use crate::typeset::position::{Pos, Within};
use crate::typeset::style::{self, DrawnLink, Line, Span, Style};
use crate::typeset::wrap;

/// The look of the chrome: the status line, the contents bar and the
/// panels, made once from the inputs of a round and shared by the frames
/// of its turns.
pub(crate) struct Chrome {
    /// The help panel's style.
    pub(crate) panel: Style,
    /// The style of the panel's notes.
    pub(crate) muted: Style,
    /// The look of the status line's parts.
    pub(crate) styles: status::Styles,
    /// The look of the contents bar's rows.
    pub(crate) rows: sidebar::Looks,
    /// The bar of a panel that scrolls: the track as its background, the
    /// bar as its foreground, for the cells of whole and half blocks.
    pub(crate) scrollbar: Style,
    /// The style of the warning line: the theme's error colour on the
    /// page.
    pub(crate) red: Style,
}

impl Chrome {
    /// The look of the chrome for `inputs`.
    pub(crate) fn new(inputs: &Inputs) -> Self {
        let panel = Style {
            fg: inputs.theme.foreground,
            bg: inputs.theme.background,
            ..Style::default()
        };
        let styles = status::Styles::new(&inputs.theme, &inputs.caps);
        let muted = style::muted(&inputs.theme, panel.clone());
        Chrome {
            rows: sidebar::Looks::new(&inputs.theme, &inputs.caps, &panel, &muted, &styles.badge),
            muted,
            styles,
            scrollbar: panels::scrollbar::style(&inputs.theme, &inputs.caps),
            red: Style {
                fg: inputs.theme.error,
                ..panel.clone()
            },
            panel,
        }
    }
}

/// What the status line and the help panel show and how, apart from the
/// position.
pub(crate) struct Status<'a> {
    /// What a lone document is called.
    pub(crate) name: &'a str,
    /// What stands in place of the name while images load: how many have
    /// come of how many.
    pub(crate) loading: Option<String>,
    /// The files shown, each named after itself.
    pub(crate) files: Files<'a>,
    /// The names of the views on the deck, the base first and the view
    /// shown last; empty while the deck holds one view.
    pub(crate) path: Vec<&'a str>,
    /// The columns of the contents bar at the window's left; none when it
    /// is not shown.
    pub(crate) contents: u16,
    /// The window's columns.
    pub(crate) width: u16,
    /// Whether the window has a row for the status line besides the
    /// document's.
    pub(crate) bar: bool,
    /// The looks of the chrome.
    pub(crate) chrome: &'a Chrome,
    /// Whether the document is shown in reading mode.
    pub(crate) reading: bool,
}

impl<'a> Status<'a> {
    /// The status line and the panels' look from `chrome`, in a window of
    /// `width` columns that has a row for the status line when `bar`, and
    /// a contents bar of `contents` columns, calling a lone document
    /// `name`; `loading` stands in place of the name while images load.
    /// `reading` says whether the document is shown in reading mode.
    pub(crate) fn new(
        name: &'a str,
        loading: Option<String>,
        (files, path): (Files<'a>, Vec<&'a str>),
        chrome: &'a Chrome,
        reading: bool,
        (width, bar, contents): (u16, bool, u16),
    ) -> Self {
        Status {
            name,
            loading,
            files,
            path,
            contents,
            width,
            bar,
            chrome,
            reading,
        }
    }
}

impl Status<'_> {
    /// What is docked in the window: the bar's columns and the status row.
    pub(crate) fn docks(&self) -> Docks {
        Docks {
            contents: self.contents,
            status: self.bar,
        }
    }

    /// The status line for `view` in `state`, with the match number faded
    /// by `fade` after the search went around an end and a message faded
    /// out by `out`: the prompt while it is open.
    ///
    /// The mark for the document's warnings has its number flashing
    /// while `counted` is a fade.
    pub(crate) fn spans(
        &self,
        (view, position): (&View, Position),
        state: &State,
        (fade, out, counted): (Option<Fade>, Option<Fade>, Option<Fade>),
        (selected, frame): (Option<&Stop>, Color),
        now: Instant,
    ) -> (Vec<Span>, Vec<Named>) {
        if !self.bar {
            return (Vec::new(), Vec::new());
        }
        let width = usize::from(self.width);
        match state.deck.status_line() {
            StatusLine::Prompt(term) => (
                status::prompt('/', term, width, &self.chrome.styles),
                Vec::new(),
            ),
            StatusLine::Colon(term) => (
                status::prompt(':', term, width, &self.chrome.styles),
                Vec::new(),
            ),
            // While the contents bar, when the window shows one, has the focus,
            // the line names its keys.
            StatusLine::Document if self.contents > 0 && state.selected_entry().is_some() => {
                let found = state.found(None, None);
                let spans = status::contents(position, found, width, &self.chrome.styles);
                (spans, Vec::new())
            }
            StatusLine::Document => {
                let flash = fade
                    .filter(|_| state.document().jumped.is_some_and(|jump| jump.around))
                    .map(|fade| self.chrome.styles.number(fade));
                let fading = out.and_then(|out| self.chrome.styles.fading(out));
                let found = state.found(flash, fading);
                let count = state.document().warnings.len() + state.document().notes.len();
                let file = state.document().file(&self.files, view.top());
                let name = file.map_or(self.name, |file| self.files.name(file));
                let name = self.loading.as_deref().unwrap_or(name);
                let place = (file.filter(|_| self.files.several()))
                    .map(|file| (file + 1, self.files.count()));
                // The path of the views; while images load, that is told in
                // the name's place.
                let (name, trail) = match self.path.split_last() {
                    Some((last, below)) if self.loading.is_none() => {
                        (*last, below.iter().map(|name| (*name).to_owned()).collect())
                    }
                    _ => (name, Vec::new()),
                };
                let tags = status::Tags {
                    trail,
                    follow: state.follow.mode,
                    reading: self.reading,
                    warnings: (count > 0).then(|| status::Warned {
                        count,
                        flash: counted.map(|fade| self.chrome.styles.number(fade)),
                    }),
                    pill: state.document().animation.pill_drawn(now),
                    // The picture Tab selected, also when it is the one the
                    // pill tells of: the text goes with the frame.
                    selected: match selected.map(|stop| &stop.kind) {
                        // The animation Tab selected, in the colour of its
                        // frame.
                        Some(Kind::Picture { name, .. }) => Some(status::Selected {
                            name: name.clone(),
                            style: Style {
                                fg: Some(frame),
                                ..self.chrome.styles.bar.clone()
                            },
                            url: false,
                        }),
                        // The link that is selected, where it goes, in the
                        // colour of the links.
                        // Its title when it has one, which the writer meant
                        // to say what it is; else its address.
                        Some(Kind::Link { url, title, .. }) => Some(status::Selected {
                            name: title.as_ref().unwrap_or(url).clone(),
                            style: self.chrome.styles.link.clone(),
                            url: title.is_none(),
                        }),
                        // The block of code that is selected, by its first
                        // line, in the colour of the links.
                        Some(Kind::Code) => {
                            selected.map(|stop| self.code_piece(state, &stop.range.start))
                        }
                        None => None,
                    },
                };
                status::spans_named(
                    name,
                    place,
                    position,
                    tags,
                    found,
                    width,
                    &self.chrome.styles,
                )
            }
        }
    }

    /// The piece that names the selected block of code at `at`: its first line
    /// that is not blank.
    fn code_piece(&self, state: &State, at: &Pos) -> status::Selected {
        let line = state.document().edition.as_ref().and_then(|edition| {
            let codes = &edition.targets.codes;
            let found = codes.binary_search_by(|code| code.range.start.cmp(at));
            let code = &codes[found.ok()?];
            let text = edition.text.texts(at.file, &at.path).get(0)?;
            text.text.get(code.first_line.clone()).map(str::to_owned)
        });
        status::Selected {
            name: first_line(line.as_deref().unwrap_or_default()),
            style: self.chrome.styles.link.clone(),
            url: false,
        }
    }

    /// The warning line over the last row of `view` at `now`, where the
    /// document's warnings in `state` are told; it fades out into the
    /// page with `rgb`'s colours after [`WARNING_STAY`].
    pub(crate) fn notice(
        &self,
        view: &View,
        state: &State,
        now: Instant,
        rgb: Option<&Rgb>,
    ) -> Vec<Placed> {
        let Some(at) = state.document().noticed else {
            return Vec::new();
        };
        if !self.bar {
            return Vec::new();
        }
        // The rest of the text, mixed towards the page; the muted style
        // where the colours are not known.
        let mixed = rgb.and_then(|rgb| {
            let (text, page) = rgb.colors(&self.chrome.panel)?;
            text.mix(page, 0.4)
        });
        let dim = match mixed {
            Some(color) => Style {
                fg: Some(color),
                ..self.chrome.panel.clone()
            },
            None => self.chrome.muted.clone(),
        };
        let (mut red, mut dim) = (self.chrome.red.clone(), dim);
        if let Some(faded) = now.saturating_duration_since(at).checked_sub(WARNING_STAY) {
            let fade = Fade {
                elapsed: faded,
                rgb,
            };
            for style in [&mut red, &mut dim] {
                let gone = rgb
                    .and_then(|rgb| rgb.colors(style))
                    .map(|(_, page)| Style {
                        fg: Some(page),
                        bg: Some(page),
                        italic: true,
                        ..style.clone()
                    });
                if let Some(faded) = gone.and_then(|gone| fade.mix(style, &gone)) {
                    *style = faded;
                }
            }
        }
        let columns = usize::from(self.width);
        let spans = warnings::spans(&state.document().all_warnings(), columns, &red, &dim);
        if spans.is_empty() {
            return Vec::new();
        }
        let column = columns.saturating_sub(wrap::width(&spans));
        vec![Placed {
            row: view.rows(),
            column: column.max(1),
            spans,
        }]
    }
}

/// The places that are in both `a` and `b`, when there are any.
fn overlap(a: &Range<Pos>, b: &Range<Pos>) -> Option<Range<Pos>> {
    let start = (&a.start).max(&b.start);
    let end = (&a.end).min(&b.end);
    (start < end).then(|| start.clone()..end.clone())
}

/// How many characters of a line of code the status line is given.
const FIRST_LINE: usize = 200;

/// `line`, the first line of a code block that has something on it, without
/// its indentation and cut at [`FIRST_LINE`] characters, with its tabs as
/// spaces. Only as much of the line is read as the status line shows.
fn first_line(line: &str) -> String {
    let line = line.trim_start();
    let line = line.chars().take(FIRST_LINE);
    let line: String = line.map(|c| if c == '\t' { ' ' } else { c }).collect();
    line.trim_end().to_owned()
}

/// What a layout shows, as a search looks into it: the document or files
/// laid out.
#[derive(Clone, Copy)]
pub(crate) struct Shown<'a> {
    pub(crate) content: Content<'a>,
    /// Whether the lines have links to select: the pages of reading mode do,
    /// and text does where the terminal shows hyperlinks. Where it does not,
    /// the text shows the address after the link, and there is nothing to
    /// select.
    pub(crate) links: bool,
    /// The room the pages of a PDF are shown in, when there are pages among
    /// the lines that are drawn as pictures: those of a PDF alone, or of the
    /// PDFs of a stream. [`Shown::lone_pdf`] asks for a PDF alone.
    pub(crate) pages: Option<PageRoom>,
    /// Whether the window's height is known, which `v` needs to fill the
    /// window with a page.
    pub(crate) fits: bool,
}

impl<'a> Shown<'a> {
    /// `content` laid out, with links to select or not, and no pages of a
    /// PDF.
    pub(crate) fn new(content: Content<'a>, links: bool) -> Self {
        Self {
            content,
            links,
            pages: None,
            fits: false,
        }
    }

    /// [`Shown::pages`] when what is shown is a PDF alone, which page turns,
    /// `v` and `G` act on as a PDF: a stream with pages among its lines is
    /// none.
    pub(crate) fn lone_pdf(&self) -> Option<PageRoom> {
        self.pages
            .filter(|_| matches!(self.content, Content::Document(_)))
    }

    /// As `self`, with the room that `inputs` give the pages, when there are
    /// pages of a PDF that they draw.
    pub(crate) fn with_pages(self, inputs: &Inputs) -> Self {
        let pages = has_drawn_pages(self.content, inputs).then(|| inputs.page_room());
        let fits = inputs.caps.height.is_some();
        Self {
            pages,
            fits,
            ..self
        }
    }
}

/// One layout of the document: its lines, how search matches in them are
/// marked, the view of them and the status line below it.
pub(crate) struct Layout<'a> {
    pub(crate) lines: &'a [Line],
    /// What the lines show.
    pub(crate) shown: Shown<'a>,
    pub(crate) marks: &'a Marks,
    /// The colours a fade mixes, where they are known.
    pub(crate) rgb: Option<&'a Rgb>,
    /// How far a tint reaches on the lines.
    pub(crate) reach: Reach,
    pub(crate) status: &'a Status<'a>,
    pub(crate) view: &'a mut View,
    /// Where the places of the lines are.
    pub(crate) map: &'a Map,
    /// The lines of the help, laid out, while the deck lists them.
    pub(crate) panel: Option<&'a Panel>,
}

impl<'a> Layout<'a> {
    /// The layout of `lines`, of which `map` is the map and `shown` says
    /// what they show; `marks`, the colours a fade mixes and how far a tint
    /// reaches are `looks`; `status` below it and `view` of it.
    pub(crate) fn new(
        (lines, map): (&'a [Line], &'a Map),
        shown: Shown<'a>,
        (marks, rgb, reach): (&'a Marks, Option<&'a Rgb>, Reach),
        status: &'a Status<'a>,
        view: &'a mut View,
    ) -> Self {
        Self {
            lines,
            shown,
            marks,
            rgb,
            reach,
            status,
            view,
            map,
            panel: None,
        }
    }

    /// The page of a PDF at the top of the view, and the room it is shown
    /// in: the first page that a line from the top on is of, in a stream one
    /// on the screen only, as text may be all there is. `None` when no pages
    /// of a PDF are shown.
    pub(crate) fn top_page(&self) -> Option<(&'a PdfPage, PageRoom)> {
        let room = self.shown.pages?;
        let end = match self.shown.lone_pdf() {
            Some(_) => self.lines.len(),
            None => self.view.visible().end,
        };
        let page = (self.view.top()..end)
            .filter_map(|line| page_on(self.shown.content, self.map, line))
            .find_map(|at| page_of(self.shown.content, &page_start(at)))?;
        Some((page, room))
    }

    /// Whether a zoom is seen now: in reading mode, and on the pages of a PDF.
    pub(crate) fn shows_zoom(&self) -> bool {
        self.status.reading || self.shown.pages.is_some()
    }

    /// What the lines say of where a range is: the map and the lines.
    pub(crate) fn seen(&self) -> Seen<'_> {
        Seen {
            map: self.map,
            lines: self.lines,
        }
    }
}

/// The cells of a laid-out line, as one run of spans.
fn spans_of(line: &Line) -> Vec<Span> {
    let mut spans = line.lead.clone();
    spans.extend(line.spans.iter().cloned());
    spans.extend(line.trail.iter().cloned());
    spans
}

/// `lines` from line `scroll`, in a frame of `style` titled `title`, as
/// `shape` says, with nothing on its bottom edge, and a bar of
/// `scrollbar`'s colours in a column of its own when the lines do not all
/// show. A window too short for the frame shows its top rows.
fn framed(
    lines: &[Line],
    scroll: usize,
    title: &str,
    (style, scrollbar): (&Style, &Style),
    shape: &Shape,
) -> Vec<Placed> {
    let span = |text: &str, style: &Style| Span::new(text, style.clone());
    let bold = Style {
        bold: true,
        ..style.clone()
    };
    let (columns, rows) = shape.window;
    let (inner, width) = (shape.text, shape.width);
    let rule = |count: usize| "─".repeat(count);
    // The title leaves room for the corners and a rule.
    let title = {
        let cut = wrap::cut(
            vec![span(&format!(" {title} "), style)],
            width.saturating_sub(4),
        );
        crate::typeset::style::text(&cut)
    };
    let thumb = shape.thumb(scroll);
    let side = |at: usize, spans: Vec<Span>| {
        let spans = wrap::cut(spans, inner);
        let used = wrap::width(&spans);
        let mut row = vec![span("│ ", style)];
        row.extend(spans);
        row.push(span(&" ".repeat(inner - used), style));
        match thumb {
            Some(thumb) => {
                row.push(span(" ", style));
                row.push(span(panels::scrollbar::bar_cell(at, thumb), scrollbar));
                row.push(span("│", style));
            }
            None => row.push(span(" │", style)),
        }
        row
    };
    let mut rows_of = vec![vec![
        span("╭─", style),
        span(&title, &bold),
        span(&rule((width - 3).saturating_sub(title.width())), style),
        span("╮", style),
    ]];
    let shown = lines.iter().skip(scroll).take(shape.shown);
    let empty = Line::new(Vec::new());
    let shown = shown.chain(std::iter::repeat(&empty));
    let shown = shown.take(shape.shown).enumerate();
    rows_of.extend(shown.map(|(at, line)| side(at, spans_of(line))));
    rows_of.push(vec![
        span("╰", style),
        span(&rule(width - 2), style),
        span("╯", style),
    ]);

    rows_of
        .into_iter()
        .take(rows)
        .enumerate()
        .map(|(i, spans)| Placed {
            row: shape.top + i,
            column: shape.left,
            spans: wrap::cut(spans, columns),
        })
        .collect()
}

/// The cells of the top `rows` rows of a window `columns` wide that the
/// panel `placed` leaves open round its frame: the rows above it and
/// below it across the window, and the cells left and right of it. None
/// without a panel.
fn shade_round(placed: &[Placed], rows: usize, columns: usize) -> Vec<Area> {
    let Some(first) = placed.first() else {
        return Vec::new();
    };
    let (left, top) = (first.column, first.row);
    let width = wrap::width(&first.spans);
    let bottom = (top + placed.len()).min(rows + 1);
    let right = (left + width).min(columns + 1);
    let areas = [
        (1, 1, columns, top.saturating_sub(1)),
        (1, bottom, columns, (rows + 1).saturating_sub(bottom)),
        (1, top, left.saturating_sub(1), bottom - top),
        (
            right,
            top,
            (columns + 1).saturating_sub(right),
            bottom - top,
        ),
    ];
    let area = |(column, row, columns, rows)| Area {
        column,
        row,
        columns,
        rows,
    };
    (areas.into_iter())
        .filter(|(_, _, columns, rows)| *columns > 0 && *rows > 0)
        .map(area)
        .collect()
}

/// The colour of the frame round the animation selected: the colour of the
/// current search match, or yellow.
fn selected_frame(marks: &Marks) -> Color {
    let color = marks.current.bg.or(marks.current.fg);
    color.unwrap_or(Color::Palette(3))
}

/// What the screen shows: the lines in view, the status line and the help
/// panel.
#[derive(PartialEq)]
pub(crate) struct Frame {
    pub(crate) lines: Vec<Line>,
    pub(crate) status: Vec<Span>,
    /// Where the names of the path of views are on the status line.
    pub(crate) path: Vec<Named>,
    pub(crate) panel: Vec<Placed>,
    /// The warning line, drawn over the lines and under the panel.
    pub(crate) notice: Vec<Placed>,
    /// The cells round the panel's frame, where pictures darken.
    pub(crate) shade: Vec<Area>,
    /// The window's areas, which the lines are drawn in.
    pub(crate) areas: Areas,
    /// The rows of the contents bar, one for each row of its area; none
    /// when the window has no bar.
    pub(crate) bar: Vec<Line>,
}

impl Frame {
    /// The frame as a scene in `window`: its lines from the top, dimmed
    /// behind the panel; the status line on the row below the view's
    /// `rows` when it is not empty; the warning line; the panel's rows.
    pub(crate) fn scene(&self, rows: usize, window: (u16, u16)) -> Scene<'_> {
        let mut surfaces = Vec::new();
        if let Some(area) = self.areas.painted(Role::Document) {
            surfaces.push(Surface::Lines {
                area,
                lines: &self.lines,
                dim: !self.panel.is_empty(),
            });
        }
        if let Some(area) = self.areas.painted(Role::Contents) {
            surfaces.push(Surface::Lines {
                area,
                lines: &self.bar,
                dim: !self.panel.is_empty(),
            });
        }
        if !self.status.is_empty() {
            surfaces.push(Surface::Bar {
                row: rows + 1,
                column: 1,
                spans: &self.status,
            });
        }
        if !self.shade.is_empty() {
            surfaces.push(Surface::Shade { areas: &self.shade });
        }
        for placed in self.notice.iter().chain(&self.panel) {
            surfaces.push(Surface::Bar {
                row: placed.row,
                column: placed.column,
                spans: &placed.spans,
            });
        }
        Scene { window, surfaces }
    }
}

/// The lines to paint for `visible`: the rows of a split that the lines in
/// view are some of go on above and below them, as far as its image's
/// canvas has rows.
fn painted_range(lines: &[Line], visible: std::ops::Range<usize>) -> std::ops::Range<usize> {
    let rows = (lines[visible.clone()].iter())
        .flat_map(|line| &line.spans)
        .filter_map(|span| span.embed.as_ref())
        .map(|embed| usize::from(embed.placement.size.rows))
        .max()
        .unwrap_or(0);
    visible.start.saturating_sub(rows)..(visible.end + rows).min(lines.len())
}

/// The page whose picture shows the selected stop `at`, when that is a link of a
/// PDF's page in the layout `lines`, and where on it the link is. `None` for a
/// page whose picture is not there.
fn place_of_link<'a>(
    lines: &'a [Line],
    at: &links::Placed,
) -> Option<(&'a Rc<Placement>, LinkPlace)> {
    let Within::Link { number, .. } = at.stop.range.start.within else {
        return None;
    };
    let shown = lines.get(at.lines.clone()?)?;
    let page = shown.iter().find_map(|line| line.image.as_ref())?;
    // The links that are one stop carry one number, and each has its claims on
    // several rows: a link is taken once.
    let mut links: Vec<&Rc<DrawnLink>> = Vec::new();
    for claim in shown.iter().flat_map(|line| line.page_links()) {
        let taken = |link: &&Rc<DrawnLink>| Rc::ptr_eq(link, &claim.link);
        if claim.number == number && links.len() < MOST_PIECES && !links.iter().any(taken) {
            links.push(&claim.link);
        }
    }
    let (first, rest) = links.split_first()?;
    let mut place = first.place.clone();
    for link in rest {
        place.join(&link.place);
    }
    Some((&page.placement, place))
}

impl Layout<'_> {
    /// Puts the boxes of the matches of `search` and of the selected link `at`
    /// on the rows of the pages of PDFs among `painted`, the lines of the
    /// layout from line `first` on. A page whose picture is not there has
    /// none.
    fn box_pages(
        &self,
        painted: &mut [Line],
        first: usize,
        search: Option<&Search>,
        at: Option<&links::Placed>,
    ) {
        let Some(room) = self.shown.pages else {
            return;
        };
        let link = at.and_then(|at| place_of_link(self.lines, at));
        if search.is_none() && link.is_none() {
            return;
        }
        let placement = |line: &Line| line.image.as_ref().map(|image| Rc::clone(&image.placement));
        let mut line = first;
        for rows in painted.chunk_by_mut(|a, b| placement(a) == placement(b)) {
            let start = line;
            line += rows.len();
            let Some(shown) = placement(&rows[0]).filter(|shown| shown.shows == Shows::Image)
            else {
                continue;
            };
            let Some(at) = page_on(self.shown.content, self.map, start) else {
                continue;
            };
            let Some(page) = page_of(self.shown.content, &page_start(at)) else {
                continue;
            };
            let page = ShownPage {
                points: page.points(),
                size: shown.size,
                cell: room.cell,
            };
            let marks = search.into_iter().flat_map(|search| search.page_marks(at));
            let link = (link.as_ref())
                .filter(|(placement, _)| **placement == shown)
                .map(|(_, place)| place);
            // The rows of a page are one under the other.
            let row_of = |line: Option<&Line>| line?.image.as_ref().map(|image| image.row);
            let on_screen = (row_of(rows.first()).zip(row_of(rows.last())))
                .map_or(0..0, |(first, last)| first..last + 1);
            for band in bands(marks, link, page, on_screen, &self.marks.boxes) {
                let band = Rc::new(band);
                for image in rows.iter_mut().filter_map(|line| line.image.as_mut()) {
                    if band.rows.contains(&image.row) {
                        image.boxes = Some(Rc::clone(&band));
                    }
                }
            }
        }
    }

    /// The window in cells: the status line's width, and the view's rows
    /// with the status line's.
    pub(crate) fn window(&self) -> (u16, u16) {
        let rows = self.view.rows() + usize::from(self.status.bar);
        (self.status.width, u16::try_from(rows).unwrap_or(u16::MAX))
    }

    /// The page that the status line numbers, and the number of pages of its
    /// PDF: the page the view shows most of, while it is of the file `named`,
    /// the one the status line names. A PDF alone is file 0.
    pub(crate) fn numbered_page(&self, named: usize) -> Option<(PageAt, usize)> {
        page_in_view(self).filter(|(at, _)| at.file == named)
    }

    /// How far down the document the view is: by the rows laid, as long as
    /// that is the document, and by the bytes of its source while the layout
    /// is only laid so far. While the page the view shows most of is one of
    /// the file `named`, the one the status line names, that page's number and
    /// the number of pages of its PDF are in its place.
    fn position(&self, named: usize) -> Position {
        let at = self.view.bottom();
        let share = (at..self.lines.len().min(at + self.view.rows()))
            .find_map(|line| self.map.first_on(line))
            .and_then(|pos| self.shown.content.share_at(pos));
        let page = (self.numbered_page(named)).map(|(at, count)| (at.page + 1, count));
        Position {
            page,
            ..self.view.position_by(share)
        }
    }

    /// What the screen shows in `state` at `now`.
    pub(crate) fn frame(&self, state: &State, now: Instant) -> Frame {
        let visible = self.view.visible();
        let fade = state.document().fade(now, self.rgb);
        let out = state.fade_out(now, self.rgb);
        let link = state.document().stop_on_screen(self);
        let named = state
            .document()
            .file_or_first(&self.status.files, self.view.top());
        let (status, path) = self.status.spans(
            (self.view, self.position(named)),
            state,
            (fade, out, state.document().count_fade(now, self.rgb)),
            // A selected picture is told by its name, not as a link.
            (link.as_ref().map(|at| &at.stop), selected_frame(self.marks)),
            now,
        );
        let panel = self.panel_rows(state);
        Frame {
            lines: {
                // The rows of a split above and below the screen are painted
                // too, so that a mark on the image's text row shows on its
                // rows in view.
                let wide = painted_range(self.lines, visible.clone());
                // A link is highlighted, and the code of a block; the frame
                // of an animation selected is drawn below.
                let selected = link.as_ref().and_then(|at| match at.stop.kind {
                    Kind::Link { .. } => Some(at.stop.range.clone()),
                    // Only what of the code is by the window, as the painters
                    // walk all of the range.
                    Kind::Code => (self.map.span_of(wide.clone()))
                        .and_then(|shown| overlap(&at.stop.range, &shown)),
                    Kind::Picture { .. } => None,
                });
                let mut painted =
                    state
                        .document()
                        .marked(self, wide.clone(), (now, fade), selected);
                // On the pages of PDFs they have boxes, which the encoder draws.
                let search = state.document().shown_search();
                self.box_pages(&mut painted, wide.start, search, link.as_ref());
                // A selected animation has a frame round it.
                if let Some(Kind::Picture { key, .. }) = link.as_ref().map(|at| &at.stop.kind) {
                    let color = selected_frame(self.marks);
                    let shown = state.document().animation.shown_as(key);
                    animation::frame_selected(&mut painted, key, &shown, color);
                }
                painted.truncate(visible.end - wide.start);
                painted.drain(..visible.start - wide.start);
                // A line with text of a larger scale than the rows left
                // below the others is drawn smaller to fit them, not left
                // out. The view never starts inside a line, so there is no
                // such line at the top.
                let fitted = self.view.left_over().and_then(|(line, left)| {
                    let line = line..line + 1;
                    let [next] = &mut state.document().marked(self, line, (now, fade), None)[..]
                    else {
                        return None;
                    };
                    next.fitted(u8::try_from(left).unwrap_or(u8::MAX))
                });
                painted.extend(fitted);
                // Scrolled past a file's name, its sticky row is the top
                // row. A top line of more rows is drawn smaller in the rows
                // below it, as the last line is at the bottom, where the
                // line cannot be (an image) the rows stay blank.
                let covered = self.view.covered();
                if let Some(sticky) = (self.status.files)
                    .sticky(visible.start)
                    .filter(|_| covered > 0 && !painted.is_empty())
                {
                    let top = std::mem::replace(&mut painted[0], sticky.clone());
                    let below = covered - 1;
                    let fitted = u8::try_from(below).ok().and_then(|rows| top.fitted(rows));
                    let used = fitted.as_ref().map_or(0, |line| usize::from(line.rows()));
                    let rest = fitted
                        .into_iter()
                        .chain((used..below).map(|_| Line::blank()));
                    painted.splice(1..1, rest);
                }
                painted
            },
            status,
            path,
            shade: shade_round(&panel, self.view.rows(), usize::from(self.status.width)),
            panel,
            notice: self.status.notice(self.view, state, now, self.rgb),
            areas: Areas::of(self.window(), self.status.docks()),
            bar: self.bar_rows(state),
        }
    }

    /// The rows of the contents bar for `state`: the headings of the
    /// document on top, with the one the view is in marked.
    fn bar_rows(&self, state: &State) -> Vec<Line> {
        let columns = usize::from(self.status.contents);
        let edition = state.document().edition.as_ref();
        let Some(edition) = edition.filter(|_| columns > 0) else {
            return Vec::new();
        };
        let contents = &edition.contents;
        let current = state.current_entry(contents, self);
        let size = (columns, self.view.rows());
        // While the border is dragged it is drawn in the focus's colour.
        let dragged = state
            .sidebar
            .dragging
            .then(|| self.status.chrome.rows.dragged());
        sidebar::rows(
            contents,
            (&state.sidebar.folds, &edition.names),
            (current, state.selected_entry()),
            size,
            (
                dragged.as_ref().unwrap_or(&self.status.chrome.rows),
                state.document().bar.first,
            ),
        )
    }

    /// Where the frame of the panel laid out is in the window: the one
    /// place that drawing it and answering the mouse over it both ask.
    pub(crate) fn panel_shape(&self) -> Option<Shape> {
        let panel = self.panel?;
        let window = (usize::from(self.status.width), self.view.rows());
        Some(Shape::new(window, panel.width, panel.len()))
    }

    /// The panel over the view, in its frame, when it is open and laid out.
    fn panel_rows(&self, state: &State) -> Vec<Placed> {
        let (Some(open), Some(panel), Some(shape)) =
            (state.deck.panel(), self.panel, self.panel_shape())
        else {
            return Vec::new();
        };
        let status = self.status;
        let styles = (&status.chrome.panel, &status.chrome.scrollbar);
        framed(&panel.lines, open.scroll.top(), open.title, styles, &shape)
    }

    /// Whether something on the screen fades in `state` at `now`, so
    /// that the pager draws it a step at a time.
    pub(crate) fn fades(&self, state: &State, now: Instant) -> bool {
        state.document().jumped.is_some()
            || state.document().counted.is_some() && self.status.bar
            || self.status.bar
                && self.rgb.is_some()
                && (state.document().noticed)
                    .is_some_and(|at| now.saturating_duration_since(at) >= WARNING_STAY)
            || state.document().changed.is_some() && self.rgb.is_some()
            || self.status.bar
                && (state.fade_out(now, self.rgb))
                    .and_then(|out| self.status.chrome.styles.fading(out))
                    .is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The chrome of a theme whose background is `background`.
    fn chrome_on(background: Option<Color>) -> Chrome {
        let mut inputs = Inputs::new(crate::typeset::caps::Capabilities::kitty(60));
        inputs.theme.foreground = Some(Color::Rgb(220, 220, 220));
        inputs.theme.background = background;
        Chrome::new(&inputs)
    }

    #[test]
    fn a_new_background_changes_the_panel_the_scrollbar_and_the_bar_rows() {
        let dark = chrome_on(Some(Color::Rgb(30, 30, 46)));
        let light = chrome_on(Some(Color::Rgb(250, 250, 240)));
        assert_ne!(dark.panel.bg, light.panel.bg);
        assert_ne!(dark.scrollbar, light.scrollbar);
        assert_ne!(dark.rows, light.rows);
    }

    fn placed(row: usize, column: usize, text: &str) -> Placed {
        Placed {
            row,
            column,
            spans: vec![Span::new(text, Style::default())],
        }
    }

    fn frame(window: (u16, u16), status: &str, notice: Vec<Placed>, panel: Vec<Placed>) -> Frame {
        Frame {
            lines: vec![Line::new(vec![Span::new("text", Style::default())])],
            status: if status.is_empty() {
                Vec::new()
            } else {
                vec![Span::new(status, Style::default())]
            },
            path: Vec::new(),
            panel,
            notice,
            shade: Vec::new(),
            areas: Areas::of(
                window,
                Docks {
                    contents: 0,
                    status: !status.is_empty(),
                },
            ),
            bar: Vec::new(),
        }
    }

    #[test]
    fn a_frame_is_its_lines_under_the_status_line_the_warning_line_and_the_panel() {
        let frame = frame(
            (20, 4),
            "s",
            vec![placed(3, 9, "n")],
            vec![placed(1, 2, "p1"), placed(2, 2, "p2")],
        );
        let scene = frame.scene(3, (20, 4));
        assert_eq!(scene.window, (20, 4));
        let Surface::Lines { lines, dim, .. } = &scene.surfaces[0] else {
            panic!("the lines come first");
        };
        assert_eq!((lines.len(), *dim), (1, true));
        let bars: Vec<_> = scene.surfaces[1..]
            .iter()
            .map(|surface| match surface {
                Surface::Bar { row, column, spans } => (*row, *column, spans[0].text.as_str()),
                Surface::Lines { .. } | Surface::Shade { .. } => panic!("one set of lines"),
            })
            .collect();
        assert_eq!(bars, [(4, 1, "s"), (3, 9, "n"), (1, 2, "p1"), (2, 2, "p2")]);
    }

    #[test]
    fn without_a_panel_nothing_is_dimmed_and_an_empty_status_line_is_no_bar() {
        let frame = frame((20, 4), "", Vec::new(), Vec::new());
        let scene = frame.scene(3, (20, 4));
        assert_eq!(scene.surfaces.len(), 1);
        assert!(matches!(
            scene.surfaces[0],
            Surface::Lines { dim: false, .. }
        ));
    }

    fn area(column: usize, row: usize, columns: usize, rows: usize) -> Area {
        Area {
            column,
            row,
            columns,
            rows,
        }
    }

    /// The frame of 24 × 4 cells at column 19 and row 4, as it is for
    /// two lines of text 20 wide in a window of 60 × 10.
    fn a_frame() -> Vec<Placed> {
        framed_with(&plain(2), 0, (60, 10), 20)
    }

    #[test]
    fn the_shade_is_the_cells_round_the_frame_in_the_rows_of_the_view() {
        let areas = shade_round(&a_frame(), 10, 60);
        assert_eq!(
            areas,
            [
                area(1, 1, 60, 3),
                area(1, 8, 60, 3),
                area(1, 4, 18, 4),
                area(43, 4, 18, 4),
            ]
        );
    }

    #[test]
    fn a_frame_as_tall_or_as_wide_as_the_window_leaves_no_shade_above_or_beside() {
        let tall = framed_with(&plain(30), 0, (60, 10), 20);
        let areas = shade_round(&tall, 10, 60);
        assert_eq!(areas, [area(1, 1, 17, 10), area(43, 1, 18, 10)]);
        // 16 columns: the frame is 15 wide, and a cell is left on the right.
        let narrow = framed_with(&plain(2), 0, (16, 10), 11);
        let areas = shade_round(&narrow, 10, 16);
        assert!(areas.iter().all(|a| a.column + a.columns <= 17));
        assert!(areas.contains(&area(16, 4, 1, 4)), "{areas:?}");
        assert_eq!(shade_round(&[], 10, 60), []);
    }

    #[test]
    fn a_frame_with_shade_has_a_shade_surface_over_the_lines_and_under_the_bars() {
        let mut open = frame((60, 4), "s", Vec::new(), a_frame());
        open.shade = shade_round(&open.panel, 3, 60);
        let scene = open.scene(3, (60, 4));
        assert!(matches!(
            scene.surfaces[0],
            Surface::Lines { area, .. } if area == Area::window((60, 4))
        ));
        assert!(matches!(scene.surfaces[1], Surface::Bar { row: 4, .. }));
        let at = (scene.surfaces.iter())
            .position(|surface| matches!(surface, Surface::Shade { .. }))
            .expect("a shade");
        assert!(matches!(scene.surfaces[at + 1], Surface::Bar { .. }));
        let shut = frame((60, 4), "s", Vec::new(), Vec::new());
        let closed = shut.scene(3, (60, 4));
        assert!(
            closed
                .surfaces
                .iter()
                .all(|surface| !matches!(surface, Surface::Shade { .. }))
        );
    }

    // The frame of a panel.
    fn plain(count: usize) -> Vec<Line> {
        (0..count)
            .map(|n| Line::new(vec![Span::new(&format!("line {n}"), Style::default())]))
            .collect()
    }

    fn rows(placed: &[Placed]) -> Vec<String> {
        placed
            .iter()
            .map(|row| crate::typeset::style::text(&row.spans))
            .collect()
    }

    fn track() -> Style {
        Style {
            fg: Some(Color::Rgb(200, 200, 200)),
            bg: Some(Color::Rgb(40, 40, 40)),
            ..Style::default()
        }
    }

    /// `lines` from `scroll`, as wide as the text `inner`, in `window`.
    fn framed_with(
        lines: &[Line],
        scroll: usize,
        window: (usize, usize),
        inner: usize,
    ) -> Vec<Placed> {
        let style = Style::default();
        let shape = Shape::new(window, inner, lines.len());
        framed(lines, scroll, "Help", (&style, &track()), &shape)
    }

    fn framed_in(lines: &[Line], scroll: usize, window: (usize, usize)) -> Vec<Placed> {
        framed_with(lines, scroll, window, panels::width(window.0, 48))
    }

    #[test]
    fn the_frame_has_rounded_corners_a_title_and_nothing_on_the_bottom_edge() {
        let placed = framed_in(&plain(2), 0, (60, 10));
        let rows = rows(&placed);
        assert!(rows[0].starts_with("╭─ Help ─"), "{rows:#?}");
        assert!(rows[0].ends_with('╮'), "{rows:#?}");
        let width = rows[0].chars().count();
        assert_eq!(rows[3], format!("╰{}╯", "─".repeat(width - 2)));
    }

    #[test]
    fn the_frame_is_as_wide_as_the_text_needs_and_in_the_middle() {
        let placed = framed_with(&plain(2), 0, (60, 10), 20);
        // The text, two spaces and two edges: 24 cells, in the middle.
        assert!(rows(&placed).iter().all(|row| row.chars().count() == 24));
        assert!(placed.iter().all(|row| row.column == 19), "{placed:#?}");
        assert_eq!(
            placed.iter().map(|row| row.row).collect::<Vec<_>>(),
            [4, 5, 6, 7]
        );
        let rows = rows(&placed);
        assert!(rows[1].starts_with("│ line 0"), "{rows:#?}");
        assert!(rows[1].ends_with(" │"), "{rows:#?}");
    }

    #[test]
    fn a_help_that_fits_shows_no_bar() {
        let placed = framed_with(&plain(6), 0, (60, 10), 20);
        let rows = rows(&placed);
        assert!(
            rows.iter().all(|row| row.chars().count() == 24),
            "{rows:#?}"
        );
        assert!(
            rows.iter().all(|row| !row.contains(['█', '▀', '▄'])),
            "{rows:#?}"
        );
    }

    /// The cells of the bar's column in the rows of the lines.
    fn bar(placed: &[Placed]) -> String {
        let rows = rows(placed);
        let inside = &rows[1..rows.len() - 1];
        inside
            .iter()
            .map(|row| row.chars().rev().nth(1).unwrap())
            .collect()
    }

    #[test]
    fn the_bar_is_in_a_column_of_its_own_by_the_right_edge() {
        let placed = framed_with(&plain(30), 0, (60, 10), 20);
        let rows = rows(&placed);
        // The text, a space, the bar's cell and the edge: 25 cells.
        assert!(
            rows.iter().all(|row| row.chars().count() == 25),
            "{rows:#?}"
        );
        assert!(rows[1].ends_with("█│"), "{rows:#?}");
        assert_eq!(bar(&placed), "██      ");
    }

    #[test]
    fn the_bar_moves_by_half_a_row_and_stops_at_the_end() {
        assert_eq!(bar(&framed_with(&plain(30), 1, (60, 10), 20)), "▄█▀     ");
        assert_eq!(bar(&framed_with(&plain(30), 11, (60, 10), 20)), "   ██   ");
        assert_eq!(bar(&framed_with(&plain(30), 22, (60, 10), 20)), "      ██");
    }

    #[test]
    fn the_bar_is_the_thumb_colour_on_the_track_and_the_track_runs_the_whole_height() {
        let placed = framed_with(&plain(30), 0, (60, 10), 20);
        for row in &placed[1..placed.len() - 1] {
            let cell = &row.spans[row.spans.len() - 2];
            assert_eq!(cell.style, track(), "{row:#?}");
        }
    }

    #[test]
    fn the_frame_shows_the_lines_from_the_scroll() {
        let placed = framed_in(&plain(20), 3, (60, 6));
        let rows = rows(&placed);
        assert_eq!(rows.len(), 6);
        assert!(rows[1].starts_with("│ line 3 "), "{rows:#?}");
        assert!(rows[4].starts_with("│ line 6 "), "{rows:#?}");
    }

    #[test]
    fn a_window_too_short_shows_the_top_of_the_frame() {
        let rows_of = |height| rows(&framed_in(&plain(5), 0, (60, height)));
        assert_eq!(rows_of(1).len(), 1);
        assert!(rows_of(1)[0].starts_with("╭─ Help"));
        let two = rows_of(2);
        assert!(two[0].starts_with("╭─ Help") && two[1].starts_with("│ line 0"));
        let three = rows_of(3);
        assert!(three[1].starts_with("│ line 0") && three[2].starts_with('╰'));
    }

    #[test]
    fn a_very_narrow_window_cuts_the_title_to_the_text() {
        // 16 columns: the text is 11 wide, and the title is longer.
        let style = Style::default();
        let lines = plain(2);
        let shape = Shape::new((16, 10), panels::width(16, 48), lines.len());
        let framed = framed(&lines, 0, "A long title", (&style, &track()), &shape);
        let rows = rows(&framed);
        assert!(
            rows.iter().all(|row| row.chars().count() == 15),
            "{rows:#?}"
        );
        assert!(rows[0].ends_with('╮'), "{rows:#?}");
        assert!(rows.last().unwrap().ends_with('╯'), "{rows:#?}");
    }

    #[test]
    fn a_narrow_window_cuts_the_frame_to_its_columns() {
        let placed = framed_in(&plain(2), 0, (10, 10));
        assert!(placed.iter().all(|row| wrap::width(&row.spans) <= 10));
        let placed = framed_in(&plain(2), 0, (40, 10));
        assert!(placed.iter().all(|row| wrap::width(&row.spans) == 39));
        assert!(placed.iter().all(|row| row.column == 1));
    }
}
