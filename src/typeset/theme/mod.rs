//! Colours and sizes the renderer uses, and the theme file that changes them.
//!
//! Colours default to the terminal's own 16-colour palette, so kiri follows
//! the user's kitty theme instead of imposing one.

use crate::typeset::caps::Capabilities;
use crate::typeset::color::{Color, Underline};
use crate::typeset::model::AlertKind;
use crate::typeset::size::{TextSize, VerticalAlign};

mod file;
mod look;
mod paper;

pub use file::parse;
pub use look::{GITHUB, InlineCode, Look, PixelTable};
pub use paper::Paper;

/// The code block colour themes the highlighter offers: the themes of
/// two-face, less `ansi`, `base16` and `base16-256` (their colours are codes
/// of the terminal's palette, not RGB) and `DarkNeon` (its licence does not
/// suit kiri's). The notices name the origin and licence of each.
pub const CODE_THEMES: [&str; 28] = [
    "1337",
    "Catppuccin Frappe",
    "Catppuccin Latte",
    "Catppuccin Macchiato",
    "Catppuccin Mocha",
    "Coldark-Cold",
    "Coldark-Dark",
    "Dracula",
    "GitHub",
    "InspiredGitHub",
    "Monokai Extended",
    "Monokai Extended Bright",
    "Monokai Extended Light",
    "Monokai Extended Origin",
    "Nord",
    "OneHalfDark",
    "OneHalfLight",
    "Solarized (dark)",
    "Solarized (light)",
    "Sublime Snazzy",
    "TwoDark",
    "base16-eighties.dark",
    "base16-mocha.dark",
    "base16-ocean.dark",
    "base16-ocean.light",
    "gruvbox-dark",
    "gruvbox-light",
    "zenburn",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Theme {
    /// Maximum text width in cells; long lines are hard to read. 0 = none.
    pub max_width: u16,
    /// Painted behind the whole document; `None` shows the terminal's own.
    pub background: Option<Color>,
    /// Text that has no colour of its own; `None` uses the terminal's.
    pub foreground: Option<Color>,
    /// Text kiri plays down, such as image alt text, raw HTML and link
    /// targets; `None` dims it instead.
    pub muted: Option<Color>,
    /// Cells kept free on both sides of everything but headings and rules.
    pub text_margin: u8,
    /// Styles for heading levels 1 to 6.
    pub headings: [HeadingTheme; 6],
    pub link: Option<Color>,
    pub inline_code: Option<Color>,
    pub inline_code_background: CodeBackground,
    /// A space of background colour on each side of inline code.
    pub inline_code_padding: bool,
    /// Inline code may wrap at its spaces. Without it, code moves to the
    /// next line instead, unless it is longer than a line.
    pub inline_code_wrap: bool,
    pub quote_bar: Option<Color>,
    pub rule: Option<Color>,
    pub list_marker: Option<Color>,
    pub table_border: Option<Color>,
    /// How reading mode draws tables; the text layout has its own frame.
    pub table_style: TableStyle,
    /// Messages kiri writes into the document, such as why a diagram
    /// could not be drawn.
    pub error: Option<Color>,
    /// Whether this is kiri's built-in theme rather than one the user
    /// chose, so that kiri may adjust its colours to the terminal's.
    pub built_in: bool,
    /// A box of background colour around code blocks, with one cell and one
    /// line of padding. Without it, code starts at the margin.
    pub code_padding: bool,
    /// Code block colour themes by background, from `CODE_THEMES`.
    pub code_theme_dark: String,
    pub code_theme_light: String,
    /// The language of a code block named in its top right corner, on the
    /// padding line above the code. It needs `code_padding` and colours.
    pub show_language_label: bool,
    pub language_label: LabelColor,
    pub alerts: AlertTheme,
    /// The colour the status line and the file headers share, unless they
    /// have one of their own.
    pub bar_background: BarColor,
    pub status_line: StatusLineTheme,
    pub search: SearchTheme,
    pub mark: MarkTheme,
    pub file_header: FileHeaderTheme,
    pub contents: ContentsTheme,
    pub formula: FormulaTheme,
}

/// The colours of the contents bar at the window's left. A key left out is
/// `Auto`: the bar derives it from the theme's other colours.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ContentsTheme {
    /// Behind the whole bar.
    pub background: ContentsColor,
    /// The headings of levels 1 and 2, in bold.
    pub title: ContentsColor,
    /// The deeper headings.
    pub text: ContentsColor,
    /// The fold glyphs.
    pub glyph: ContentsColor,
    /// The left edge of the row of the heading the reader is in.
    pub current: ContentsColor,
    /// The background of that row.
    pub current_background: ContentsColor,
    /// The selected row while the bar has the focus.
    pub selected: ContentsColor,
    /// The vertical line between the bar and the document.
    pub border: ContentsColor,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ContentsColor {
    /// Derived from the theme's other colours.
    #[default]
    Auto,
    Color(Option<Color>),
}

/// The colours of a formula drawn as an image.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FormulaTheme {
    /// Its letters and lines; `None` for the colour of the text.
    pub text: Option<Color>,
    /// Behind it; `None` for no background of its own.
    pub background: Option<Color>,
}

/// The colours of the header above each of several files: a band across
/// the text with a bar down its left edge.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileHeaderTheme {
    pub background: BarColor,
    pub bar: Option<Color>,
}

impl Default for FileHeaderTheme {
    fn default() -> Self {
        Self {
            background: BarColor::Auto,
            bar: BLUE,
        }
    }
}

/// The colours of marked text, HTML's `<mark>`. Without colours, marked
/// text is in reverse video.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MarkTheme {
    pub foreground: Option<Color>,
    pub background: Option<Color>,
}

/// The colours of the pager's status line.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct StatusLineTheme {
    pub background: BarColor,
    pub foreground: BarColor,
    pub badge_background: BarColor,
    pub badge_foreground: BarColor,
}

/// The colours of the search matches in the pager: every match shown, and
/// the one the reader is at.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SearchTheme {
    pub match_foreground: SearchColor,
    pub match_background: SearchColor,
    pub current_foreground: SearchColor,
    pub current_background: SearchColor,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum SearchColor {
    /// Reverse video when both colours of a match are auto; otherwise the
    /// text's own colour.
    #[default]
    Auto,
    Color(Option<Color>),
}

/// A colour of the status line or the file header: a colour, none, or auto.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum BarColor {
    /// Chosen from the page and the terminal's colours.
    #[default]
    Auto,
    Color(Option<Color>),
}

/// How alert blocks, such as `> [!NOTE]`, are coloured.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AlertTheme {
    /// Where the colours of the kinds come from.
    pub colors: AlertColors,
    /// A background mixed from the page and the kind's colour.
    pub tint: bool,
    pub note: AlertColor,
    pub tip: AlertColor,
    pub important: AlertColor,
    pub warning: AlertColor,
    pub caution: AlertColor,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AlertColors {
    /// GitHub's colours for a dark or a light background.
    Github,
    /// The terminal's palette: blue, green, magenta, yellow and red.
    Terminal,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AlertColor {
    /// The colour `AlertTheme::colors` gives the kind.
    Auto,
    Color(Option<Color>),
}

impl AlertTheme {
    /// The colour of alerts of `kind` on a dark background if `dark`.
    pub fn color(&self, kind: AlertKind, dark: bool) -> Option<Color> {
        let color = match kind {
            AlertKind::Note => self.note,
            AlertKind::Tip => self.tip,
            AlertKind::Important => self.important,
            AlertKind::Warning => self.warning,
            AlertKind::Caution => self.caution,
        };
        match (color, self.colors) {
            (AlertColor::Color(color), _) => color,
            (AlertColor::Auto, AlertColors::Github) => Some(github_alert_color(kind, dark)),
            (AlertColor::Auto, AlertColors::Terminal) => Some(Color::Palette(match kind {
                AlertKind::Note => 4,
                AlertKind::Tip => 2,
                AlertKind::Important => 5,
                AlertKind::Warning => 3,
                AlertKind::Caution => 1,
            })),
        }
    }
}

impl AlertTheme {
    /// The pale background GitHub gives alerts of `kind` on a light page,
    /// when the kind has GitHub's own colour, which is not the case for a
    /// colour the theme sets, or on a dark page, where mixing the colour
    /// with the page does well.
    pub fn github_background(&self, kind: AlertKind, dark: bool) -> Option<[u8; 3]> {
        let automatic = match kind {
            AlertKind::Note => self.note,
            AlertKind::Tip => self.tip,
            AlertKind::Important => self.important,
            AlertKind::Warning => self.warning,
            AlertKind::Caution => self.caution,
        } == AlertColor::Auto;
        if dark || !automatic || self.colors != AlertColors::Github {
            return None;
        }
        let [_, r, g, b] = (match kind {
            AlertKind::Note => 0xddf4ff_u32,
            AlertKind::Tip => 0xdafbe1,
            AlertKind::Important => 0xfbefff,
            AlertKind::Warning => 0xfff8c5,
            AlertKind::Caution => 0xffebe9,
        })
        .to_be_bytes();
        Some([r, g, b])
    }
}

impl AlertTheme {
    /// The bar and the title of a warning on a light page, when it has
    /// GitHub's colour and the page GitHub's pale yellow: the gold of
    /// GitHub's attention emphasis, #bf8700, for the bar, and for the
    /// title and the icon a darker one, #ac7a00, which has 3.5:1 contrast
    /// with the pale yellow where the bar's gold has 2.9:1. GitHub's
    /// darker #9a6700 reads as brown on that yellow. Without tints the
    /// page stays plain, and the warning keeps GitHub's colour.
    pub fn github_gold(&self, kind: AlertKind, dark: bool) -> Option<(Color, Color)> {
        if !self.tint {
            return None;
        }
        let pale = self.github_background(kind, dark)?;
        (kind == AlertKind::Warning && pale == [0xff, 0xf8, 0xc5])
            .then_some((Color::Rgb(0xbf, 0x87, 0x00), Color::Rgb(0xac, 0x7a, 0x00)))
    }
}

impl Default for AlertTheme {
    fn default() -> Self {
        Self {
            colors: AlertColors::Github,
            tint: true,
            note: AlertColor::Auto,
            tip: AlertColor::Auto,
            important: AlertColor::Auto,
            warning: AlertColor::Auto,
            caution: AlertColor::Auto,
        }
    }
}

/// The colours GitHub gives alerts in its dark and light themes.
fn github_alert_color(kind: AlertKind, dark: bool) -> Color {
    let rgb = |hex: u32| {
        let [_, r, g, b] = hex.to_be_bytes();
        Color::Rgb(r, g, b)
    };
    rgb(match (kind, dark) {
        (AlertKind::Note, true) => 0x4493f8,
        (AlertKind::Tip, true) => 0x3fb950,
        (AlertKind::Important, true) => 0xab7df8,
        (AlertKind::Warning, true) => 0xd29922,
        (AlertKind::Caution, true) => 0xf85149,
        (AlertKind::Note, false) => 0x0969da,
        (AlertKind::Tip, false) => 0x1a7f37,
        (AlertKind::Important, false) => 0x8250df,
        (AlertKind::Warning, false) => 0x9a6700,
        (AlertKind::Caution, false) => 0xd1242f,
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeadingTheme {
    /// The heading's size, drawn with kitty's text sizing.
    pub size: TextSize,
    /// The scale as the theme file wrote it, when kiri had to round it to
    /// a size it can draw.
    pub written_scale: Option<String>,
    pub color: Option<Color>,
    pub bold: bool,
    pub italic: bool,
    /// Draw a rule under the heading, as GitHub does for levels 1 and 2.
    pub rule: bool,
    pub underline: Underline,
    /// Filled across the whole width.
    pub background: Option<Color>,
    /// Indent in normal-size cells.
    pub indent: u8,
}

/// The colour of a code block's language label.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LabelColor {
    /// Halfway between the code block colour theme's text and background.
    CodeBlock,
    Color(Option<Color>),
}

/// How reading mode draws tables and front matter.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum TableStyle {
    /// A rounded frame, lines between the columns and under the header
    /// row, and none between the rows, which the shading tells apart: as
    /// the text layout draws a table.
    #[default]
    Frame,
    /// A line round every cell and square corners, as GitHub draws it.
    Grid,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CodeBackground {
    /// The background of the code block colour theme.
    CodeBlock,
    Color(Option<Color>),
}

impl HeadingTheme {
    /// A bold heading in `color`, `size` times the normal size.
    fn new(size: f64, color: Option<Color>) -> Self {
        Self {
            size: TextSize::nearest(size, VerticalAlign::Bottom)
                .expect("a default heading size is from 0.5 to 7"),
            written_scale: None,
            color,
            bold: true,
            italic: false,
            rule: false,
            underline: Underline::None,
            background: None,
            indent: 2,
        }
    }
}

const RED: Option<Color> = Some(Color::Palette(1));
const BLUE: Option<Color> = Some(Color::Palette(4));
const MAGENTA: Option<Color> = Some(Color::Palette(5));
const GREY: Option<Color> = Some(Color::Palette(8));

/// The least contrast with the background that WCAG asks for lines and
/// other parts of a page that are not text.
pub const VISIBLE: f64 = 3.0;

impl Default for Theme {
    fn default() -> Self {
        Self {
            max_width: 100,
            background: None,
            foreground: None,
            muted: None,
            text_margin: 2,
            // The sizes and the rules are reading mode's (`GITHUB`), so that
            // the two layouts agree, but no heading is smaller than the text.
            // The levels differ in colour as well. All line up with the text.
            headings: {
                let colors = [BLUE, BLUE, BLUE, None, None, GREY];
                std::array::from_fn(|index| HeadingTheme {
                    rule: index < usize::from(GITHUB.heading_rules),
                    ..HeadingTheme::new(
                        f64::from(GITHUB.heading_sizes[index]).max(1.0),
                        colors[index],
                    )
                })
            },
            link: BLUE,
            inline_code: MAGENTA,
            inline_code_background: CodeBackground::CodeBlock,
            inline_code_padding: true,
            inline_code_wrap: true,
            quote_bar: GREY,
            rule: GREY,
            list_marker: GREY,
            table_border: GREY,
            table_style: TableStyle::default(),
            error: RED,
            built_in: true,
            code_padding: true,
            code_theme_dark: "OneHalfDark".into(),
            code_theme_light: "OneHalfLight".into(),
            show_language_label: true,
            language_label: LabelColor::CodeBlock,
            alerts: AlertTheme::default(),
            bar_background: BarColor::Auto,
            status_line: StatusLineTheme::default(),
            search: SearchTheme::default(),
            // Black on yellow, as a browser shows it.
            mark: MarkTheme {
                foreground: Some(Color::Palette(0)),
                background: Some(Color::Palette(3)),
            },
            file_header: FileHeaderTheme::default(),
            contents: ContentsTheme::default(),
            formula: FormulaTheme::default(),
        }
    }
}

impl Theme {
    /// The background of the status line on a terminal with `caps`:
    /// `Some(None)` for none, and `None` for reverse video, where it is
    /// auto and the page is not known as RGB, or without colours.
    pub fn status_background(&self, caps: &Capabilities) -> Option<Option<Color>> {
        match self.status_line.background {
            _ if !caps.color => None,
            BarColor::Color(color) => Some(color),
            BarColor::Auto => self.shared_bar(caps),
        }
    }

    /// The band of a file's header on a terminal with `caps`; `None` for
    /// no band, also where it is auto and the page is not known as RGB.
    pub fn header_background(&self, caps: &Capabilities) -> Option<Color> {
        match self.file_header.background {
            _ if !caps.color => None,
            BarColor::Color(color) => color,
            BarColor::Auto => self.shared_bar(caps).flatten(),
        }
    }

    /// The colour the status line and the file headers share: the theme's
    /// `bar_background`, or else the page mixed halfway with bright black,
    /// a grey in most palettes. `None` when it is auto and either is not
    /// known as RGB. The built-in theme lightens a grey the palette makes
    /// too close to the page, as it does its lines.
    fn shared_bar(&self, caps: &Capabilities) -> Option<Option<Color>> {
        if let BarColor::Color(color) = self.bar_background {
            return Some(color);
        }
        let page = self.background.or(caps.background)?.rgb(&caps.palette)?;
        let grey = Color::Palette(8).rgb(&caps.palette)?;
        let grey = if self.built_in {
            grey.readable_on(page, VISIBLE)
        } else {
            grey
        };
        page.mix(grey, 0.5).map(Some)
    }

    pub fn heading(&self, level: u8) -> &HeadingTheme {
        let index = usize::from(level.clamp(1, 6)) - 1;
        &self.headings[index]
    }

    /// The default theme with large headings at the edge, from 2 1/2 for
    /// `h1` down by quarters to 1, for tests of large and fractional
    /// headings, which the defaults no longer draw.
    #[cfg(test)]
    pub fn large_headings() -> Self {
        Self {
            headings: [2.5, 2.0, 1.75, 1.5, 1.25, 1.0].map(|size| HeadingTheme {
                indent: 0,
                ..HeadingTheme::new(size, BLUE)
            }),
            ..Self::default()
        }
    }

    /// Drops every margin, indent and code padding, so text and code start
    /// at the left edge and copy cleanly. List nesting stays. Inline code
    /// loses its padding too: copied no-break spaces break shell commands.
    pub fn without_margins(mut self) -> Self {
        self.text_margin = 0;
        self.code_padding = false;
        self.inline_code_padding = false;
        for heading in &mut self.headings {
            heading.indent = 0;
        }
        self
    }

    /// The theme with its quote bars, rules, list markers and table borders
    /// visible on the terminal's `background`, where the terminal's
    /// `palette` makes their colour too close to it.
    /// Some palettes make bright black the background colour, such as
    /// Solarized Dark's and Ghostty's Bright Lights.
    pub fn with_visible_greys(
        mut self,
        palette: &[Option<Color>; 16],
        background: Option<Color>,
    ) -> Self {
        let Some(background) = background else {
            return self;
        };
        let visible = |color: Option<Color>| match color {
            Some(Color::Palette(_)) => match color?.rgb(palette) {
                Some(rgb)
                    if rgb
                        .contrast(background)
                        .is_some_and(|ratio| ratio < VISIBLE) =>
                {
                    Some(rgb.readable_on(background, VISIBLE))
                }
                _ => color,
            },
            _ => color,
        };
        self.quote_bar = visible(self.quote_bar);
        self.rule = visible(self.rule);
        self.list_marker = visible(self.list_marker);
        self.table_border = visible(self.table_border);
        self
    }

    /// Every colour set to the terminal's default, for `NO_COLOR`.
    pub fn without_colors(mut self) -> Self {
        self.background = None;
        self.foreground = None;
        self.muted = None;
        self.link = None;
        self.inline_code = None;
        self.inline_code_background = CodeBackground::Color(None);
        self.quote_bar = None;
        self.rule = None;
        self.list_marker = None;
        self.table_border = None;
        self.error = None;
        self.language_label = LabelColor::Color(None);
        self.alerts = AlertTheme {
            tint: false,
            note: AlertColor::Color(None),
            tip: AlertColor::Color(None),
            important: AlertColor::Color(None),
            warning: AlertColor::Color(None),
            caution: AlertColor::Color(None),
            ..self.alerts
        };
        for heading in &mut self.headings {
            heading.color = None;
            heading.background = None;
        }
        self.bar_background = BarColor::Auto;
        self.status_line = StatusLineTheme::default();
        self.search = SearchTheme::default();
        self.mark = MarkTheme::default();
        self.file_header = FileHeaderTheme {
            background: BarColor::Color(None),
            bar: None,
        };
        self.contents = ContentsTheme::default();
        self.formula = FormulaTheme::default();
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The quote bar, rule, list marker and table border colours.
    fn greys(theme: &Theme) -> [Option<Color>; 4] {
        [
            theme.quote_bar,
            theme.rule,
            theme.list_marker,
            theme.table_border,
        ]
    }

    #[test]
    fn greys_the_palette_hides_on_the_background_are_made_visible() {
        // Ghostty's Bright Lights theme: bright black is the background.
        let background = Color::Rgb(0x19, 0x19, 0x19);
        let mut palette = [None; 16];
        palette[8] = Some(background);
        let theme = Theme::default().with_visible_greys(&palette, Some(background));
        for grey in greys(&theme) {
            let contrast = grey.unwrap().contrast(background);
            assert!(contrast.is_some_and(|ratio| ratio >= 3.0), "{grey:?}");
        }
    }

    #[test]
    fn greys_that_show_stay_the_terminal_s_own() {
        // kitty's default bright black on black.
        let black = Color::Rgb(0, 0, 0);
        let mut palette = [None; 16];
        palette[8] = Some(Color::Rgb(0x76, 0x76, 0x76));
        let theme = Theme::default().with_visible_greys(&palette, Some(black));
        assert_eq!(theme, Theme::default());
        // Without the palette or the background nothing is known.
        let unknown = Theme::default().with_visible_greys(&[None; 16], Some(black));
        assert_eq!(unknown, Theme::default());
        let theme = Theme::default().with_visible_greys(&palette, None);
        assert_eq!(theme, Theme::default());
    }

    #[test]
    fn the_built_in_theme_takes_one_half_for_code() {
        let theme = Theme::default();
        assert_eq!(theme.code_theme_dark, "OneHalfDark");
        assert_eq!(theme.code_theme_light, "OneHalfLight");
    }

    #[test]
    fn default_headings_take_two_rows_at_most_and_line_up_with_the_text() {
        let theme = Theme::default();
        let sizes: Vec<f64> = (theme.headings.iter())
            .map(|heading| heading.size.value())
            .collect();
        // The sizes and rules are reading mode's, none smaller than the text.
        let github = look::GITHUB;
        let wanted: Vec<f64> = (github.heading_sizes.iter())
            .map(|size| f64::from(*size).max(1.0))
            .collect();
        assert_eq!(sizes, wanted);
        let colors: Vec<Option<Color>> = (theme.headings.iter())
            .map(|heading| heading.color)
            .collect();
        assert_eq!(colors, [BLUE, BLUE, BLUE, None, None, GREY]);
        for (level, heading) in (1..).zip(&theme.headings) {
            // The spare room of the rows goes above the text.
            if heading.size.fraction().is_some() {
                assert_eq!(heading.size.align(), VerticalAlign::Bottom, "h{level}");
            }
            assert!(heading.bold, "h{level}");
            assert!(!heading.italic, "h{level}");
            assert_eq!(heading.underline, Underline::None, "h{level}");
            assert_eq!(heading.rule, level <= github.heading_rules, "h{level}");
            assert_eq!(heading.indent, theme.text_margin, "h{level}");
        }
    }

    #[test]
    fn muted_text_is_dimmed_unless_the_theme_gives_it_a_colour() {
        assert_eq!(Theme::default().muted, None);
        assert_eq!(
            parse("muted = \"#808080\"\n").unwrap().muted,
            Some(Color::Rgb(0x80, 0x80, 0x80))
        );
        assert_eq!(Theme::paper(Paper::Light).without_colors().muted, None);
    }

    #[test]
    fn errors_are_red_on_every_page() {
        // The terminal's own red, unless the page has colours of its own.
        assert_eq!(Theme::default().error, Some(Color::Palette(1)));
        // A dark red on the light paper page, a light one on the dark.
        let light = Theme::paper(Paper::Light).error;
        assert_eq!(light, Some(Color::Rgb(0xb3, 0x26, 0x1e)));
        let dark = Theme::paper(Paper::Dark).error;
        assert_eq!(dark, Some(Color::Rgb(0xff, 0x78, 0x6e)));
        assert_eq!(
            parse("error = \"#00ff00\"\n").unwrap().error,
            Some(Color::Rgb(0, 0xff, 0))
        );
        assert_eq!(parse("error = \"none\"\n").unwrap().error, None);
        assert_eq!(Theme::default().without_colors().error, None);
    }

    #[test]
    #[expect(clippy::too_many_lines)]
    fn without_colors_leaves_not_one_colour() {
        // Every field is named, so a new one does not compile until it is
        // sorted here into the colours, which must go, and the rest.
        for theme in [
            Theme::default(),
            Theme::paper(Paper::Light),
            Theme::paper(Paper::Dark),
        ] {
            let Theme {
                max_width: _,
                background,
                foreground,
                muted,
                text_margin: _,
                headings,
                link,
                inline_code,
                inline_code_background,
                inline_code_padding: _,
                inline_code_wrap: _,
                quote_bar,
                rule,
                list_marker,
                table_border,
                table_style: _,
                error,
                built_in: _,
                code_padding: _,
                code_theme_dark: _,
                code_theme_light: _,
                show_language_label: _,
                language_label,
                alerts,
                bar_background,
                status_line,
                search,
                mark,
                file_header,
                contents,
                formula,
            } = theme.without_colors();
            let colors = [
                background,
                foreground,
                muted,
                link,
                inline_code,
                quote_bar,
                rule,
                list_marker,
                table_border,
                error,
            ];
            assert_eq!(colors, [None; 10]);
            assert_eq!(inline_code_background, CodeBackground::Color(None));
            assert_eq!(language_label, LabelColor::Color(None));
            for heading in headings {
                let HeadingTheme {
                    size: _,
                    written_scale: _,
                    color,
                    bold: _,
                    italic: _,
                    rule: _,
                    underline: _,
                    background,
                    indent: _,
                } = heading;
                assert_eq!((color, background), (None, None));
            }
            let AlertTheme {
                colors: _,
                tint,
                note,
                tip,
                important,
                warning,
                caution,
            } = alerts;
            assert!(!tint);
            let none = AlertColor::Color(None);
            assert_eq!([note, tip, important, warning, caution], [none; 5]);
            // Auto: the status line has no colours either way.
            assert_eq!(bar_background, BarColor::Auto);
            let StatusLineTheme {
                background,
                foreground,
                badge_background,
                badge_foreground,
            } = status_line;
            let status = [background, foreground, badge_background, badge_foreground];
            assert_eq!(status, [BarColor::Auto; 4]);
            let SearchTheme {
                match_foreground,
                match_background,
                current_foreground,
                current_background,
            } = search;
            let search = [
                match_foreground,
                match_background,
                current_foreground,
                current_background,
            ];
            assert_eq!(search, [SearchColor::Auto; 4]);
            let MarkTheme {
                foreground,
                background,
            } = mark;
            assert_eq!([foreground, background], [None; 2]);
            let FileHeaderTheme { background, bar } = file_header;
            assert_eq!((background, bar), (BarColor::Color(None), None));
            // Auto asks for a colour, but the bar draws none without colours.
            assert_eq!(contents, ContentsTheme::default());
            let FormulaTheme { text, background } = formula;
            assert_eq!([text, background], [None; 2]);
        }
    }

    /// A terminal that knows its page and its bright black as RGB.
    fn known_page() -> Capabilities {
        let mut caps = Capabilities::kitty(80);
        caps.background = Some(Color::Rgb(0, 0, 0));
        caps.palette[8] = Some(Color::Rgb(100, 100, 100));
        caps
    }

    const RED_BAR: Option<Color> = Some(Color::Rgb(200, 0, 0));
    const BLUE_BAR: Option<Color> = Some(Color::Rgb(0, 0, 200));

    #[test]
    fn the_default_theme_gives_the_status_line_and_the_header_the_same_grey() {
        let theme = Theme::default();
        let caps = known_page();
        // The page halfway to bright black, as the status line has had it.
        let grey = Some(Color::Rgb(50, 50, 50));
        assert_eq!(theme.status_background(&caps), Some(grey));
        assert_eq!(theme.header_background(&caps), grey);
    }

    #[test]
    fn bar_background_alone_changes_both() {
        let theme = Theme {
            bar_background: BarColor::Color(RED_BAR),
            ..Theme::default()
        };
        let caps = known_page();
        assert_eq!(theme.status_background(&caps), Some(RED_BAR));
        assert_eq!(theme.header_background(&caps), RED_BAR);
        let none = Theme {
            bar_background: BarColor::Color(None),
            ..Theme::default()
        };
        assert_eq!(none.status_background(&caps), Some(None));
        assert_eq!(none.header_background(&caps), None);
    }

    #[test]
    fn a_colour_of_their_own_wins_over_bar_background() {
        let caps = known_page();
        let mut header = Theme::default();
        header.file_header.background = BarColor::Color(BLUE_BAR);
        let grey = Theme::default().status_background(&caps);
        assert_eq!(header.header_background(&caps), BLUE_BAR);
        assert_eq!(header.status_background(&caps), grey);
        let mut status = Theme::default();
        status.status_line.background = BarColor::Color(BLUE_BAR);
        let grey = Theme::default().header_background(&caps);
        assert_eq!(status.status_background(&caps), Some(BLUE_BAR));
        assert_eq!(status.header_background(&caps), grey);
        // Also over a bar_background of the theme.
        status.bar_background = BarColor::Color(RED_BAR);
        status.file_header.background = BarColor::Color(None);
        assert_eq!(status.status_background(&caps), Some(BLUE_BAR));
        assert_eq!(status.header_background(&caps), None);
    }

    #[test]
    fn where_the_page_is_not_known_auto_gives_no_colour() {
        let theme = Theme::default();
        let caps = Capabilities::kitty(80);
        assert_eq!(theme.status_background(&caps), None);
        assert_eq!(theme.header_background(&caps), None);
    }

    #[test]
    fn where_bright_black_is_not_known_auto_gives_no_colour_either() {
        let mut caps = known_page();
        caps.palette[8] = None;
        let theme = Theme::default();
        assert_eq!(theme.status_background(&caps), None);
        assert_eq!(theme.header_background(&caps), None);
    }

    #[test]
    fn without_colours_there_is_no_band_and_the_bar_is_reverse_video() {
        let mut caps = known_page();
        caps.color = false;
        // Also an explicit colour gives way.
        let mut explicit = Theme {
            bar_background: BarColor::Color(RED_BAR),
            ..Theme::default()
        };
        explicit.status_line.background = BarColor::Color(BLUE_BAR);
        explicit.file_header.background = BarColor::Color(BLUE_BAR);
        for theme in [Theme::default().without_colors(), explicit] {
            assert_eq!(theme.status_background(&caps), None);
            assert_eq!(theme.header_background(&caps), None);
        }
    }
}
