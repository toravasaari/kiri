//! The terminal's answers to the probe's queries, read without I/O.

use crate::present::kitty::query;
use crate::typeset::color::Color;
use crate::typeset::facts::{self, Fact};

/// Start of an answer to `probe::palette`:
/// `ESC ] 4 ; index ; rgb:…`.
pub(crate) const PALETTE_ANSWER: &str = "\x1b]4;";

/// Asks for the cursor's position, DSR 6: the terminal answers with a
/// cursor position report, `ESC [ row ; column R`, once it has handled
/// what came before the query.
pub(crate) const CURSOR_POSITION: &str = "\x1b[6n";

/// Start of the answer to `probe::VERSION`:
/// `ESC P > | name(version) ST`.
const VERSION_ANSWER: &str = "\x1bP>|";

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Probe {
    pub text_sizing: bool,
    /// The terminal answered kitty's graphics query.
    pub kitty_graphics: bool,
    /// The terminal answered the placeholder query,
    /// [`query::PLACEHOLDERS`], with an error, as zellij does: it draws no
    /// Unicode placeholders. A terminal that says nothing to the query, as
    /// one without kitty's graphics, is not known to reject them.
    pub placeholders_rejected: bool,
    /// Its device attributes list 4, sixel graphics: the first answer, or
    /// behind tmux both tmux's and the outer terminal's.
    pub sixel: bool,
    pub image_placeholders: bool,
    /// The widest sixel in pixels, from the answer to
    /// `probe::SIXEL_GEOMETRY`.
    pub sixel_max_width: Option<u16>,
    /// The number of sixel colour registers, from the answer to
    /// `probe::SIXEL_REGISTERS`.
    pub sixel_registers: Option<u16>,
    /// The terminal kept the 24-bit colour that `probe::TRUECOLOR_SET` set,
    /// as its answer to `probe::TRUECOLOR_ASK` shows.
    pub truecolor: bool,
    /// The terminal's name and version, as `version` reads them. Behind
    /// tmux the version answer is tmux's, and it is in `carrier`.
    pub terminal: Option<String>,
    /// The name and version of what carries the terminal's bytes, such as
    /// `tmux 3.8`, when the version answer is the carrier's own.
    pub carrier: Option<String>,
    pub dark_background: Option<bool>,
    pub foreground: Option<Color>,
    pub background: Option<Color>,
    pub palette: [Option<Color>; 16],
    /// Width and height of a cell in pixels, when asked and answered.
    pub cell_pixels: Option<(u16, u16)>,
}

/// How many primary device attributes answers, `ESC [ ? digits and
/// semicolons c`, there are in `answers`: behind tmux, both tmux and the
/// terminal outside it answer.
pub(crate) fn device_attributes(answers: &[u8]) -> usize {
    device_attribute_answers(&String::from_utf8_lossy(answers)).len()
}

pub fn interpret(answers: &[u8]) -> Probe {
    let text = String::from_utf8_lossy(answers);
    // No query tells that a terminal supports Unicode placeholders, and
    // some that answer the graphics query do not; the placeholder query
    // tells only that a terminal rejects them. A kitty from 0.28
    // on has them, which its version answer tells. Text sizing came to
    // kitty in 0.40, so kiri also takes a terminal with both protocols
    // to be a kitty that has placeholders. Other terminals with
    // placeholders get alt text for now.
    let text_sizing = query::text_sizing_answered(&cursor_columns(&text));
    let kitty_graphics = text.contains(query::GRAPHICS_ANSWER);
    // Behind tmux the answer is tmux's own: that is the carrier's name,
    // and the terminal's is not known from it.
    let named = version(&text);
    let by_carrier = facts::holds(Fact::AnswersBeforeTheTerminalOutside, named);
    let (terminal, carrier) = match by_carrier {
        true => (None, named),
        false => (named, None),
    };
    let placeholders_by_version = terminal.is_some_and(query::placeholders_by_version);
    Probe {
        text_sizing,
        kitty_graphics,
        placeholders_rejected: query::placeholders_rejected(&text),
        sixel: sixel(&text),
        image_placeholders: kitty_graphics && (text_sizing || placeholders_by_version),
        sixel_max_width: sixel_max_width(&text),
        sixel_registers: sixel_registers(&text),
        truecolor: kept_truecolor(&text),
        terminal: terminal.map(str::to_owned),
        carrier: carrier.map(str::to_owned),
        dark_background: background_is_dark(&text),
        foreground: foreground(&text),
        background: background(&text),
        palette: palette_colors(&text),
        cell_pixels: query::cell_size(&text),
    }
}

/// The terminal's name and version from the answer to
/// `probe::VERSION`, ended by ST or BEL.
pub fn version(text: &str) -> Option<&str> {
    let start = text.find(VERSION_ANSWER)? + VERSION_ANSWER.len();
    let rest = &text[start..];
    let end = rest.find(['\x1b', '\x07'])?;
    Some(&rest[..end])
}

/// Whether `text`'s primary device attributes answers list attribute 4,
/// sixel graphics: the first answer, or when the version answer in `text`
/// is tmux's, the first two, tmux's and the one of the terminal outside it,
/// which must both list it.
pub(crate) fn sixel(text: &str) -> bool {
    let behind_tmux = facts::holds(Fact::AnswersBeforeTheTerminalOutside, version(text));
    let needed = if behind_tmux { 2 } else { 1 };
    let answers = device_attribute_answers(text);
    answers.len() >= needed
        && answers[..needed]
            .iter()
            .all(|params| params.split(';').any(|param| param.parse::<u32>() == Ok(4)))
}

/// The widest sixel in pixels from the answer to `probe::SIXEL_GEOMETRY`:
/// `ESC [ ? 2 ; 0 ; width ; height S`, where 0 says it succeeded.
fn sixel_max_width(text: &str) -> Option<u16> {
    let (width, _height) = graphics_attribute(text, "2")?.split_once(';')?;
    width.parse().ok().filter(|&width| width > 0)
}

/// The number of colour registers from the answer to
/// `probe::SIXEL_REGISTERS`: `ESC [ ? 1 ; 0 ; count S`.
fn sixel_registers(text: &str) -> Option<u16> {
    graphics_attribute(text, "1")?
        .parse()
        .ok()
        .filter(|&count| count >= 2)
}

/// The values after the status 0 in a successful answer to a query about
/// graphics attribute `item`, `ESC [ ? item ; 0 ; values S`.
fn graphics_attribute<'a>(text: &'a str, item: &str) -> Option<&'a str> {
    let start = format!("\x1b[?{item};0;");
    text.match_indices(&start).find_map(|(at, _)| {
        let rest = &text[at + start.len()..];
        let end = rest.find(|c: char| !(c.is_ascii_digit() || c == ';'))?;
        rest[end..].starts_with('S').then(|| &rest[..end])
    })
}

/// Whether the answer to `probe::TRUECOLOR_ASK`, `ESC P 1 $ r … m ESC \`,
/// keeps the colour that was set: as `38:2::1:2:3`, or `38;2;1;2;3`.
fn kept_truecolor(text: &str) -> bool {
    let Some(start) = text.find("\x1bP1$r") else {
        return false;
    };
    let rest = &text[start + 1..];
    let answer = &rest[..rest.find('\x1b').unwrap_or(rest.len())];
    answer.contains("38:2::1:2:3") || answer.contains("38;2;1;2;3")
}

/// The parameters of each primary device attributes answer in `text`,
/// `ESC [ ? digits and semicolons c`, in order.
fn device_attribute_answers(text: &str) -> Vec<&str> {
    const START: &str = "\x1b[?";
    text.match_indices(START)
        .filter_map(|(start, _)| {
            let rest = &text[start + START.len()..];
            let end = rest.find(|c: char| !(c.is_ascii_digit() || c == ';'))?;
            rest[end..].starts_with('c').then(|| &rest[..end])
        })
        .collect()
}

/// Columns from cursor position reports: `ESC [ row ; column R`.
fn cursor_columns(text: &str) -> Vec<u32> {
    text.split("\x1b[")
        .filter_map(|part| cursor_report(&part[..part.find('R')?]))
        .map(|(_, column)| column)
        .collect()
}

/// The row and the column of a cursor position report, the answer to
/// [`CURSOR_POSITION`], from its parameters: `row;column` of
/// `ESC [ row ; column R`. The probe reads them, and so does the key
/// reader, for the reports it is owed.
pub(crate) fn cursor_report(parameters: &str) -> Option<(u32, u32)> {
    let (row, column) = parameters.split_once(';')?;
    Some((row.parse().ok()?, column.parse().ok()?))
}

/// The channels of `rgb:RRRR/GGGG/BBBB` at the start of `text`, with
/// one to four hex digits each, as fractions of their maximum.
fn channels(text: &str) -> Option<[f64; 3]> {
    let rest = text.strip_prefix("rgb:")?;
    let end = rest.find(|c: char| !(c.is_ascii_hexdigit() || c == '/'))?;
    let channels: Vec<f64> = rest[..end]
        .split('/')
        .map(|hex| {
            let max = 16f64.powi(hex.len() as i32) - 1.0;
            u32::from_str_radix(hex, 16)
                .ok()
                .map(|v| f64::from(v) / max)
        })
        .collect::<Option<_>>()?;
    channels.try_into().ok()
}

fn rgb([r, g, b]: [f64; 3]) -> Color {
    let byte = |channel: f64| (channel * 255.0).round() as u8;
    Color::Rgb(byte(r), byte(g), byte(b))
}

/// The channels of the answer to `probe::BACKGROUND`.
fn background_channels(text: &str) -> Option<[f64; 3]> {
    let start = text.find("\x1b]11;")? + "\x1b]11;".len();
    channels(&text[start..])
}

/// The colour in the answer to `probe::FOREGROUND`.
fn foreground(text: &str) -> Option<Color> {
    let start = text.find("\x1b]10;")? + "\x1b]10;".len();
    channels(&text[start..]).map(rgb)
}

fn background_is_dark(text: &str) -> Option<bool> {
    let [r, g, b] = background_channels(text)?;
    Some(0.2126 * r + 0.7152 * g + 0.0722 * b < 0.5)
}

fn background(text: &str) -> Option<Color> {
    background_channels(text).map(rgb)
}

/// The colours among the answers to `probe::palette`.
fn palette_colors(text: &str) -> [Option<Color>; 16] {
    let mut palette = [None; 16];
    for (start, _) in text.match_indices(PALETTE_ANSWER) {
        let rest = &text[start + PALETTE_ANSWER.len()..];
        let Some((index, color)) = rest.split_once(';') else {
            continue;
        };
        if let Ok(index) = index.parse::<usize>()
            && let Some(entry) = palette.get_mut(index)
        {
            *entry = channels(color).map(rgb);
        }
    }
    palette
}

#[cfg(test)]
mod props;

#[cfg(test)]
mod tests {
    use super::*;

    const KITTY: &str = concat!(
        "\x1b[5;1R\x1b[5;3R\x1b[5;5R",
        "\x1b_Gi=31;OK\x1b\\",
        "\x1b]11;rgb:1e1e/1e1e/2e2e\x1b\\",
        "\x1b[?62;c",
    );

    #[test]
    fn reads_the_foreground_background_and_palette_colours() {
        // Four hex digits a channel ended by ST, two ended by BEL.
        let answers = concat!(
            "\x1b]10;rgb:d4/d4/d4\x07",
            "\x1b]11;rgb:1e1e/1e1e/2e2e\x1b\\",
            "\x1b]4;1;rgb:cccc/0000/0000\x1b\\",
            "\x1b]4;12;rgb:44/93/f8\x07",
            "\x1b]4;16;rgb:ff/ff/ff\x07",
            "\x1b[?62;c",
        );
        let probe = interpret(answers.as_bytes());
        assert_eq!(probe.foreground, Some(Color::Rgb(0xd4, 0xd4, 0xd4)));
        assert_eq!(probe.background, Some(Color::Rgb(0x1e, 0x1e, 0x2e)));
        let mut palette = [None; 16];
        palette[1] = Some(Color::Rgb(0xcc, 0, 0));
        palette[12] = Some(Color::Rgb(0x44, 0x93, 0xf8));
        // Entries beyond the 16 kiri asks for are left out.
        assert_eq!(probe.palette, palette);
    }

    #[test]
    fn malformed_colour_answers_are_left_out() {
        let answers = concat!(
            "\x1b]4;99;rgb:ff/ff/ff\x1b\\",
            "\x1b]4;x;rgb:ff/ff/ff\x1b\\",
            "\x1b]4;2;#ffffff\x1b\\",
            "\x1b]4;3;rgb:ff/ff\x1b\\",
            "\x1b]4;5;rgb:zz/00/00\x1b\\",
            "\x1b]4;6;rgb:12/34",
        );
        let probe = interpret(answers.as_bytes());
        assert_eq!(probe.palette, [None; 16]);
        // An answer cut short has no colour.
        let cut = "\x1b]11;rgb:1e1e/1e";
        assert_eq!(interpret(cut.as_bytes()).background, None);
    }

    #[test]
    fn reads_the_cell_size_among_the_answers() {
        let answers = KITTY.replace("\x1b[?62;c", "\x1b[6;19;9t\x1b[?62;c");
        assert_eq!(interpret(answers.as_bytes()).cell_pixels, Some((9, 19)));
        assert_eq!(interpret(KITTY.as_bytes()).cell_pixels, None);
    }

    #[test]
    fn a_carriers_version_answer_is_its_name_and_not_the_terminals() {
        let probe = interpret(b"\x1bP>|tmux 3.8\x1b\\");
        assert_eq!(probe.carrier.as_deref(), Some("tmux 3.8"));
        assert_eq!(probe.terminal, None);
        let probe = interpret(b"\x1bP>|kitty(0.47.1)\x1b\\");
        assert_eq!(probe.carrier, None);
        assert_eq!(probe.terminal.as_deref(), Some("kitty(0.47.1)"));
    }

    #[test]
    fn recognises_kitty() {
        let probe = interpret(KITTY.as_bytes());
        assert_eq!(
            probe,
            Probe {
                text_sizing: true,
                kitty_graphics: true,
                placeholders_rejected: false,
                sixel: false,
                image_placeholders: true,
                sixel_max_width: None,
                sixel_registers: None,
                truecolor: false,
                terminal: None,
                carrier: None,
                dark_background: Some(true),
                foreground: None,
                background: Some(Color::Rgb(0x1e, 0x1e, 0x2e)),
                palette: [None; 16],
                cell_pixels: None,
            }
        );
        assert_eq!(device_attributes(KITTY.as_bytes()), 1);
    }

    #[test]
    fn recognises_a_terminal_without_kitty_protocols() {
        let answers = "\x1b[5;1R\x1b[5;1R\x1b[5;1R\x1b]11;rgb:ffff/ffff/ffff\x07\x1b[?1;2c";
        assert_eq!(
            interpret(answers.as_bytes()),
            Probe {
                text_sizing: false,
                kitty_graphics: false,
                placeholders_rejected: false,
                sixel: false,
                image_placeholders: false,
                sixel_max_width: None,
                sixel_registers: None,
                truecolor: false,
                terminal: None,
                carrier: None,
                dark_background: Some(false),
                foreground: None,
                background: Some(Color::Rgb(0xff, 0xff, 0xff)),
                palette: [None; 16],
                cell_pixels: None,
            }
        );
    }

    /// What the probe reads from `answers` about kitty's graphics: whether
    /// the graphics query was answered `OK`, and whether placeholders were
    /// rejected.
    fn graphics_and_rejection(answers: &str) -> (bool, bool) {
        let probe = interpret(answers.as_bytes());
        (probe.kitty_graphics, probe.placeholders_rejected)
    }

    #[test]
    fn kitty_and_ghostty_answer_the_placeholder_query_ok() {
        use crate::term::testing::placeholders::{GHOSTTY_1_4_0, KITTY_0_48_2};
        assert_eq!(graphics_and_rejection(KITTY_0_48_2), (true, false));
        assert_eq!(graphics_and_rejection(GHOSTTY_1_4_0), (true, false));
    }

    #[test]
    fn zellij_rejects_placeholders_under_kitty_and_ghostty() {
        use crate::term::testing::placeholders::{ZELLIJ_IN_GHOSTTY, ZELLIJ_IN_KITTY};
        assert_eq!(graphics_and_rejection(ZELLIJ_IN_KITTY), (true, true));
        assert_eq!(graphics_and_rejection(ZELLIJ_IN_GHOSTTY), (true, true));
    }

    #[test]
    fn zellij_under_xterm_rejects_both_queries_and_keeps_sixel() {
        use crate::term::testing::placeholders::ZELLIJ_IN_XTERM;
        assert_eq!(graphics_and_rejection(ZELLIJ_IN_XTERM), (false, true));
        assert!(interpret(ZELLIJ_IN_XTERM.as_bytes()).sixel);
    }

    #[test]
    fn a_terminal_without_kitty_graphics_says_nothing_about_placeholders() {
        use crate::term::testing::placeholders::{GNOME_TERMINAL, XTERM_411};
        // Silence is not a rejection: nothing is known.
        assert_eq!(graphics_and_rejection(XTERM_411), (false, false));
        assert_eq!(graphics_and_rejection(GNOME_TERMINAL), (false, false));
    }

    #[test]
    fn graphics_alone_does_not_promise_placeholders() {
        // A terminal that answers the graphics query but has no text
        // sizing, as WezTerm and Konsole do: they show images but not
        // through Unicode placeholders.
        let answers = "\x1b[5;1R\x1b[5;1R\x1b[5;1R\x1b_Gi=31;OK\x1b\\\x1b[?62;c";
        let probe = interpret(answers.as_bytes());
        assert!(probe.kitty_graphics);
        assert!(!probe.image_placeholders);
    }

    /// Answers from a kitty that names itself `version` in its
    /// XTVERSION answer, with or without text sizing.
    fn kitty_answers(version: &str, text_sizing: bool) -> String {
        let columns = if text_sizing {
            "\x1b[5;1R\x1b[5;3R\x1b[5;5R"
        } else {
            "\x1b[5;1R\x1b[5;1R\x1b[5;1R"
        };
        format!(
            "{columns}\x1b_Gi=31;OK\x1b\\\x1b]11;rgb:0000/0000/0000\x1b\\\
             \x1bP>|kitty({version})\x1b\\\x1b[?62;c"
        )
    }

    #[test]
    fn kitty_0_28_has_placeholders_without_text_sizing() {
        let probe = interpret(kitty_answers("0.28.0", false).as_bytes());
        assert!(!probe.text_sizing);
        assert!(probe.kitty_graphics);
        assert!(probe.image_placeholders);
    }

    #[test]
    fn kitty_0_27_has_no_placeholders() {
        let probe = interpret(kitty_answers("0.27.1", false).as_bytes());
        assert!(probe.kitty_graphics);
        assert!(!probe.image_placeholders);
    }

    #[test]
    fn kitty_0_47_1_has_placeholders_and_text_sizing() {
        let answers = kitty_answers("0.47.1", true);
        let probe = interpret(answers.as_bytes());
        assert!(probe.text_sizing);
        assert!(probe.image_placeholders);
        assert_eq!(device_attributes(answers.as_bytes()), 1);
    }

    #[test]
    fn a_kitty_version_without_graphics_has_no_placeholders() {
        let answers = "\x1b[5;1R\x1b[5;1R\x1b[5;1R\x1bP>|kitty(0.30.0)\x1b\\\x1b[?62;c";
        assert!(!interpret(answers.as_bytes()).image_placeholders);
    }

    #[test]
    fn an_unknown_terminal_version_promises_no_placeholders() {
        let answers = "\x1b[5;1R\x1b[5;1R\x1b[5;1R\x1b_Gi=31;OK\x1b\\\
                       \x1bP>|WezTerm 20240203-110809-5046fc22\x1b\\\x1b[?62;c";
        let probe = interpret(answers.as_bytes());
        assert!(probe.kitty_graphics);
        assert!(!probe.image_placeholders);
    }

    #[test]
    fn reads_a_version_answer_ended_by_bel() {
        let answers = "\x1b_Gi=31;OK\x1b\\\x1bP>|kitty(0.28.0)\x07\x1b[?62;c";
        assert!(interpret(answers.as_bytes()).image_placeholders);
    }

    #[test]
    fn needs_both_width_and_scale_for_text_sizing() {
        let answers = "\x1b[5;1R\x1b[5;3R\x1b[5;3R\x1b[?62;c";
        assert!(!interpret(answers.as_bytes()).text_sizing);
    }

    #[test]
    fn waits_for_device_attributes() {
        assert_eq!(device_attributes(b"\x1b[5;1R\x1b[5;3R"), 0);
        assert_eq!(device_attributes(b"\x1b[?62;"), 0);
    }

    #[test]
    fn counts_the_device_attributes_of_tmux_and_kitty() {
        let tmux = "\x1bP>|tmux 3.8\x1b\\\x1b[?1;2;4c";
        assert_eq!(device_attributes(tmux.as_bytes()), 1);
        let both = format!("{tmux}\x1b_Gi=31;OK\x1b\\\x1b[?62;52;c");
        assert_eq!(device_attributes(both.as_bytes()), 2);
        assert_eq!(device_attributes(b"\x1b[?62;"), 0);
    }

    fn sixel_of(answers: &str) -> bool {
        interpret(answers.as_bytes()).sixel
    }

    #[test]
    fn sixel_is_attribute_4_of_the_device_attributes() {
        assert!(sixel_of("\x1b[?62;4;22c"));
        assert!(sixel_of("\x1b[?1;2;4c"));
        assert!(!sixel_of("\x1b[?62;c"));
        assert!(!sixel_of("\x1b[?62;22c"));
    }

    #[test]
    fn sixel_is_attribute_4_and_not_a_number_that_contains_it() {
        assert!(!sixel_of("\x1b[?64;14;24;42c"));
    }

    #[test]
    fn without_tmux_only_the_first_answer_counts() {
        assert!(!sixel_of("\x1b[?62;c\x1b[?1;2;4c"));
    }

    #[test]
    fn behind_tmux_sixel_needs_tmux_s_answer_and_the_outer_terminal_s_both() {
        let tmux = "\x1bP>|tmux 3.8\x1b\\";
        // Kitty outside tmux does not list 4.
        assert!(!sixel_of(&format!(
            "{tmux}\x1b[?1;2;4c\x1b_Gi=31;OK\x1b\\\x1b[?62;52;c"
        )));
        // A sixel terminal outside tmux.
        assert!(sixel_of(&format!("{tmux}\x1b[?1;2;4c\x1b[?65;4;22c")));
        // tmux itself without sixel.
        assert!(!sixel_of(&format!("{tmux}\x1b[?1;2c\x1b[?65;4;22c")));
        // No answer from outside, as when the query is skipped.
        assert!(!sixel_of(&format!("{tmux}\x1b[?1;2;4c")));
    }

    #[test]
    fn xterm_tells_the_widest_sixel_and_its_registers() {
        let answers = "\x1b[?2;0;1000;1000S\x1b[?1;0;256S\x1b[?62;4c";
        let probe = interpret(answers.as_bytes());
        assert_eq!(probe.sixel_max_width, Some(1000));
        assert_eq!(probe.sixel_registers, Some(256));
        let none = interpret(b"\x1b[?62;4c");
        assert_eq!((none.sixel_max_width, none.sixel_registers), (None, None));
    }

    #[test]
    fn a_refused_sixel_query_tells_no_limit() {
        // Status 3 is "failure": the terminal has no such item.
        let probe = interpret(b"\x1b[?2;3;0S\x1b[?1;3;0S\x1b[?62;4c");
        assert_eq!((probe.sixel_max_width, probe.sixel_registers), (None, None));
    }

    #[test]
    fn a_terminal_that_keeps_the_colour_it_was_set_has_truecolor() {
        let xterm = interpret(b"\x1bP1$r0;38:2::1:2:3m\x1b\\\x1b[?62;4c");
        assert!(xterm.truecolor);
        let semicolons = interpret(b"\x1bP1$r0;38;2;1;2;3m\x1b\\\x1b[?62;4c");
        assert!(semicolons.truecolor);
        // A terminal that rounds it to the 256 colours.
        let rounded = interpret(b"\x1bP1$r0;38;5;16m\x1b\\\x1b[?62;4c");
        assert!(!rounded.truecolor);
        // One that does not know the request.
        assert!(!interpret(b"\x1bP0$r\x1b\\\x1b[?62;4c").truecolor);
        assert!(!interpret(b"\x1b[?62;4c").truecolor);
    }
}
