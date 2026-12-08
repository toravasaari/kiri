//! What the output terminal can do: from the mode, the environment, the
//! window and the probe.
//!
//! `capabilities` and `examine` read the window, the environment and the
//! probe's answer, on the terminal. The answer is read by the terminal
//! layer (`src/present/answers.rs`); `profile` puts it together with what
//! carries the terminal, tmux, and makes the pair that the rest of kiri is
//! given: the typesetting engine's `Capabilities`, with the window's size
//! applied by `with_window`, and what the encoder sends by.

use std::ffi::OsStr;
use std::fs::File;

use super::probe;
use super::probe::GraphicsQuery;
use super::tmux::{self, Run};
use super::window::{WindowSize, window_size};
use crate::config::{Environment, Passthrough};
use crate::present::adapter::{Adapter as _, Sending};
use crate::present::answers;
use crate::present::kitty::adapter::Kitty;
use crate::present::kitty::query;
use crate::present::tmux::Pane;
use crate::typeset::caps::{
    BlockGraphics, Capabilities, Carrier, Depth, Effort, ForcedGraphics, Graphics, KittyGraphics,
    Playback, Showing, SixelGraphics,
};
use crate::typeset::facts::{self, Fact};

/// Which terminal features to use.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Ask the terminal; plain text in a pipe.
    Auto,
    /// Text only, no escape sequences.
    Plain,
    /// Colours and attributes, no kitty extensions.
    Ansi,
    /// All kitty features, without asking the terminal.
    Kitty,
    /// Sixel images whether or not the terminal's device attributes list
    /// them. The terminal is still asked for its cell size and its
    /// sixel limits.
    Sixel,
    /// Pictures in block characters whether or not the terminal draws any
    /// image protocol. The terminal is still asked, for its cell size and
    /// its 16 colours.
    Blocks,
}

/// What kiri learnt about a terminal and how, for `--doctor`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Detection {
    /// The capabilities kiri renders with: the layout half of the profile.
    pub caps: Capabilities,
    /// What the encoder sends by: the sending half of the profile, made
    /// with `caps` by [`profile`].
    pub sending: Sending,
    /// The window size the kernel reports.
    pub window: Option<WindowSize>,
    /// The terminal's answers to the probe; `None` when it was not asked or
    /// did not answer.
    pub answers: Option<Vec<u8>>,
    /// Whether kiri runs in the background of its terminal, where the probe
    /// does not ask it.
    pub background: bool,
    /// What kiri learnt from tmux, when it wraps graphics for tmux.
    pub tmux: Option<Pane>,
    /// The terminal's name from the environment, where its answers gave
    /// none and nothing carries it: Alacritty answers no version query.
    pub named: Option<String>,
}

/// How kiri learnt the size of a cell in pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CellSize {
    /// From the window size the kernel reports.
    Window(u16, u16),
    /// From the terminal's answer to the probe.
    Terminal(u16, u16),
    /// Not at all.
    Unknown,
}

impl Detection {
    /// The terminal's name and version as it answered them, such as
    /// `kitty(0.47.1)`.
    pub fn terminal(&self) -> Option<String> {
        let answers = String::from_utf8_lossy(self.answers.as_deref()?);
        answers::version(&answers).map(str::to_owned)
    }

    /// The image protocols the terminal answered to, by name, in the order
    /// "kitty", "sixel"; `None` when it was not asked or did not answer.
    pub fn protocols(&self) -> Option<Vec<&'static str>> {
        let probe = answers::interpret(self.answers.as_deref()?);
        let mut found = Vec::new();
        if probe.kitty_graphics {
            found.push("kitty");
        }
        if probe.sixel {
            found.push("sixel");
        }
        Some(found)
    }

    /// Where the cell size in `caps` comes from.
    pub fn cell_size(&self) -> CellSize {
        let window = self.window.and_then(|window| window.cell_pixels());
        match (self.caps.cell_pixels, window) {
            (Some((width, height)), Some(window)) if window == (width, height) => {
                CellSize::Window(width, height)
            }
            (Some((width, height)), _) => CellSize::Terminal(width, height),
            (None, _) => CellSize::Unknown,
        }
    }
}

/// The capabilities to render with in `mode`. `width` overrides the
/// terminal's own width. `NO_COLOR` turns colours off in every mode,
/// including the forced ones. `passthrough` says whether kitty's graphics
/// go through tmux. `colours` is the colour depth the user chose, when they
/// chose one. The sending half of the profile comes with them.
pub fn capabilities(
    mode: Mode,
    width: Option<u16>,
    env: &Environment,
    passthrough: Passthrough,
    colours: Option<Depth>,
) -> (Capabilities, Sending) {
    let (window, terminal) = stdout_window();
    let forced = mode == Mode::Sixel;
    let ask = |ask_cell_size, graphics| probe::run(ask_cell_size, graphics, forced);
    let found = detect(
        mode,
        width,
        env,
        passthrough,
        window,
        terminal,
        ask,
        &tmux::run,
        colours,
    );
    (found.caps, found.sending)
}

/// What kiri finds out in `mode` about the controlling terminal, whatever
/// stdout is, so a report written to a file still tells of the terminal.
/// Without a controlling terminal, it tells what [`capabilities`] sees.
pub fn examine(
    mode: Mode,
    width: Option<u16>,
    env: &Environment,
    passthrough: Passthrough,
    colours: Option<Depth>,
) -> Detection {
    match probe::controlling_terminal() {
        Some(tty) => examine_on(&tty, mode, width, env, passthrough, colours, &tmux::run),
        None => {
            let (window, terminal) = stdout_window();
            let ask = |_, _| None;
            detect(
                mode,
                width,
                env,
                passthrough,
                window,
                terminal,
                ask,
                &tmux::run,
                colours,
            )
        }
    }
}

/// The window of stdout, and whether stdout is a terminal.
fn stdout_window() -> (Option<WindowSize>, bool) {
    let stdout = std::io::stdout();
    (window_size(&stdout), rustix::termios::isatty(&stdout))
}

/// [`examine`] on the terminal `tty`.
fn examine_on(
    tty: &File,
    mode: Mode,
    width: Option<u16>,
    env: &Environment,
    passthrough: Passthrough,
    colours: Option<Depth>,
    tmux: Run,
) -> Detection {
    let forced = mode == Mode::Sixel;
    let ask = |ask_cell_size, graphics| probe::ask(tty, ask_cell_size, graphics, forced);
    let window = window_size(tty);
    let detection = detect(
        mode,
        width,
        env,
        passthrough,
        window,
        true,
        ask,
        tmux,
        colours,
    );
    Detection {
        background: probe::runs_in_background(tty),
        ..detection
    }
}

/// The capabilities in `mode` for a window of `window`, which is a
/// terminal if `terminal`. In auto mode, `ask` sends the probe, with the
/// cell size question when its first argument is true and the graphics
/// query as its second says, and returns the answers. `tmux` runs tmux
/// commands. Falls back to plain text when the output is not a terminal,
/// and to ANSI styling when the terminal does not answer.
#[allow(clippy::too_many_arguments)]
pub(crate) fn detect(
    mode: Mode,
    width: Option<u16>,
    env: &Environment,
    passthrough: Passthrough,
    window: Option<WindowSize>,
    terminal: bool,
    ask: impl FnOnce(bool, GraphicsQuery) -> Option<Vec<u8>>,
    tmux: Run,
    colours: Option<Depth>,
) -> Detection {
    let width = width.or(window.map(|w| w.columns)).unwrap_or(80);
    let in_tmux = tmux::in_tmux(env);
    let asks_tmux =
        terminal && matches!(mode, Mode::Auto | Mode::Kitty | Mode::Sixel | Mode::Blocks);
    // tmux is asked before the probe, which needs passthrough on.
    let pane = match passthrough {
        Passthrough::Detect if asks_tmux && in_tmux => Some(tmux::prepare(env, tmux)),
        Passthrough::Tmux if asks_tmux => Some(Pane {
            client: None,
            passthrough: None,
            turned_on: false,
            focus_events: None,
            ..Pane::default()
        }),
        _ => None,
    };
    let graphics = match &pane {
        Some(_) => GraphicsQuery::Wrapped,
        None if in_tmux => GraphicsQuery::Skip,
        None => GraphicsQuery::Plain,
    };
    let asks_probe = terminal && matches!(mode, Mode::Auto | Mode::Sixel | Mode::Blocks);
    let mut answers = None;
    let mut probe = None;
    let caps = match mode {
        Mode::Auto | Mode::Sixel | Mode::Blocks if !terminal => Capabilities::plain(width),
        Mode::Auto | Mode::Sixel | Mode::Blocks => {
            let caps = with_environment(Capabilities::ansi(width), env);
            let caps = with_window(caps, window);
            // Inside tmux the window's pixel size may be tmux's guess, so
            // the terminal outside is asked for its cells as well.
            let wrapped = graphics == GraphicsQuery::Wrapped;
            answers = ask(caps.cell_pixels.is_none() || wrapped, graphics);
            probe = answers.as_deref().map(answers::interpret);
            caps
        }
        Mode::Plain => Capabilities::plain(width),
        Mode::Ansi => Capabilities::ansi(width),
        // The window size is not a probe: it does not ask the terminal.
        Mode::Kitty => {
            let caps = with_window(Capabilities::kitty(width), window);
            // tmux needs features of its own for links and underline
            // styles; links come below when tmux is asked.
            match pane {
                Some(_) => Capabilities {
                    hyperlinks: false,
                    styled_underlines: false,
                    ..caps
                },
                None => caps,
            }
        }
    };
    let named = (asks_probe && pane.is_none() && !in_tmux)
        .then(|| named_if_unnamed(probe.as_ref(), env))
        .flatten();
    let wanted = Wanted {
        passthrough,
        forced: match mode {
            Mode::Sixel if terminal => Some(ForcedGraphics::Sixel),
            Mode::Blocks if terminal => Some(ForcedGraphics::Blocks),
            _ => None,
        },
        effort: image_compression(env).map_or(Effort::DEFAULT, Effort::new),
        colours,
        fallback: mode == Mode::Auto,
        named: named.clone(),
    };
    // Colour is off before the profile, which makes pictures of blocks only
    // where the cells can take colours: `NO_COLOR` turns it off in every
    // mode, including the forced ones.
    let caps = Capabilities {
        color: caps.color && !no_color(env),
        ..caps
    };
    let (mut caps, sending) = profile(caps, probe.as_ref(), pane.as_ref(), &wanted);
    // `width` is the layout's; the window keeps its own columns, which
    // differ from it only when the command line gives another width.
    caps.window_width = window.map_or(width, |window| window.columns);
    Detection {
        caps,
        sending,
        window,
        answers,
        background: false,
        tmux: pane,
        named,
    }
}

/// The name of a terminal that answers no version query, from what it puts in
/// the environment: Alacritty by `TERM=alacritty` or `ALACRITTY_WINDOW_ID`,
/// VTE terminals such as GNOME Terminal by `VTE_VERSION` and Konsole by
/// `KONSOLE_VERSION`. Only these are named so; any other terminal that
/// names nothing stays unnamed. Never behind a carrier, where the
/// environment may be the one of the terminal tmux was started in.
pub(crate) fn terminal_from_environment(env: &Environment) -> Option<String> {
    let set = |value: &Option<std::ffi::OsString>| value.as_deref().is_some_and(|v| !v.is_empty());
    if env.term.as_deref() == Some(OsStr::new("alacritty")) || set(&env.alacritty_window_id) {
        return Some("Alacritty".into());
    }
    if let Some(version) = env.vte_version.as_deref().and_then(OsStr::to_str)
        && !version.is_empty()
    {
        return Some(format!("VTE({version})"));
    }
    set(&env.konsole_version).then(|| "Konsole".into())
}

/// The environment's name of the terminal, when its answers gave none and
/// nothing carries it (zellij and tmux answer in their own names).
fn named_if_unnamed(probe: Option<&answers::Probe>, env: &Environment) -> Option<String> {
    let told = probe.is_some_and(|probe| probe.terminal.is_some() || probe.carrier.is_some());
    terminal_from_environment(env).filter(|_| !told)
}

/// What the profile takes besides what the terminal answered and what
/// carries it: the settings of the run.
#[derive(Debug, Clone)]
pub(crate) struct Wanted {
    /// Whether tmux was asked about links, with `Detect`, or told to be
    /// there, with `Tmux`.
    pub passthrough: Passthrough,
    /// The graphics `--mode sixel` or `--mode blocks` say, whatever the
    /// terminal answered.
    pub forced: Option<ForcedGraphics>,
    /// How hard the pixels of an image are compressed.
    pub effort: Effort,
    /// The colour depth the user chose, which wins over what the terminal
    /// and tmux say; `None` leaves it to them.
    pub colours: Option<Depth>,
    /// Whether pictures fall back to block characters where nothing draws
    /// them: in auto mode, not in the modes that name their graphics or
    /// ask for none.
    pub fallback: bool,
    /// The terminal's name from the environment, where its answers gave none.
    pub named: Option<String>,
}

/// The profile of a run: what the terminal answered in `probe` and what
/// carries it, `pane` when it is tmux, put together in one place and in the
/// one rule of every fact that depends on both, as a pair. The layout half is
/// `caps` with those facts, which layout and loads read; the sending half is
/// what only the encoder reads. `caps` is what the mode and the window made
/// before the answers. Only here are a terminal and a carrier put together;
/// the pager's loop is the only one that writes the profile later, as
/// `Effect::SetCells` does for the cells.
pub(crate) fn profile(
    caps: Capabilities,
    probe: Option<&answers::Probe>,
    pane: Option<&Pane>,
    wanted: &Wanted,
) -> (Capabilities, Sending) {
    let name = probe.and_then(|probe| probe.carrier.clone());
    let carrier = pane.map_or_else(Carrier::none, |pane| tmux_carrier(pane, name));
    // The terminal's name for the facts of blocks: behind tmux the pane's
    // client, whose own answer is tmux's; else the probe's, else the
    // environment's.
    let terminal = match pane {
        Some(pane) => pane.client.clone(),
        None => probe
            .and_then(|probe| probe.terminal.clone())
            .or_else(|| wanted.named.clone()),
    };
    let mut caps = match (probe, pane) {
        (Some(probe), None) => with_probe(caps, probe, &carrier),
        (Some(probe), Some(pane)) => behind_carrier(caps, probe, pane, &carrier),
        (None, _) => caps,
    };
    if wanted.forced == Some(ForcedGraphics::Sixel) {
        caps = forced_sixel(caps, probe, pane, &carrier);
    }
    // Behind tmux, the terminal outside says 24-bit colour in tmux's `RGB`
    // feature, whether or not it answered the probe.
    if pane.is_some_and(|pane| pane.rgb == Some(true)) {
        caps.colours = Depth::True;
    }
    if let Some(colours) = wanted.colours {
        caps.colours = colours;
    }
    // Blocks are made in the depth the terminal has, which is known now.
    if wanted.forced == Some(ForcedGraphics::Blocks) {
        caps = with_blocks(caps, terminal.clone(), &carrier);
    }
    // The carrier is the one source of what passes: tmux passes no text
    // sizing, and where none is between, every fact is passed.
    caps.text_sizing &= carrier.passes_text_sizing;
    // Once asked, tmux alone says whether links pass, whether or not the
    // terminal answered: a variable inherited from outside tmux does not
    // tell. `carrier` is tmux's only when there is a pane.
    if pane.is_some() && wanted.passthrough == Passthrough::Detect {
        caps.hyperlinks = carrier.passes_links == Some(true);
    }
    caps.carrier = carrier.clone();
    // Sixel placed at the pane's cells through tmux is not scrolled by the
    // terminal: tmux redraws a pane beside another instead of scrolling it,
    // and the pictures would go.
    if caps.sixel_through_carrier() {
        caps.scroll = false;
    }
    // Where nothing draws images, pictures are made of block characters, if
    // the output can show them. Sixel that waits for the size of a cell
    // draws once it is known, so it stays.
    if wanted.fallback
        && !caps.draws_images()
        && !caps.sixel_waits_for_cells()
        && caps.fits_blocks()
    {
        caps = with_blocks(caps, terminal, &carrier);
    }
    // Nobody plays an animation where no image is drawn, whatever
    // `playback` said of the graphics above.
    if !caps.draws_images() {
        caps.playback = Playback::None;
    }
    let sending = Sending {
        // Something unique to this run, where other programs share the
        // terminal's images: every pane of a kitty window does under tmux.
        image_run: pane.map(|_| tmux::run_id()),
        // Print mode's pieces are never deleted: no two runs may place
        // one image under the same number.
        print_start: tmux::run_id() as u32,
        effort: wanted.effort,
    };
    (caps, sending)
}

/// `caps` with sixel as the graphics, whatever the terminal answered: the
/// limits and the name are the probe's, if it was heard.
fn forced_sixel(
    mut caps: Capabilities,
    probe: Option<&answers::Probe>,
    pane: Option<&Pane>,
    carrier: &Carrier,
) -> Capabilities {
    let mut sixel = SixelGraphics::unknown(None);
    // Behind tmux the probe's name is tmux's, and the pane's client is the
    // terminal's.
    let terminal = match pane {
        Some(pane) => pane.client.clone(),
        None => probe.and_then(|probe| probe.terminal.clone()),
    };
    if let Some(probe) = probe {
        sixel.terminal = terminal.clone();
        name_facts(&mut sixel, terminal.as_deref());
        sixel.max_width = probe.sixel_max_width.unwrap_or(sixel.max_width);
        sixel.registers = probe.sixel_registers.unwrap_or(sixel.registers);
    }
    caps.graphics = Graphics::Sixel(sixel);
    caps.playback = playback(&caps.graphics, terminal.as_deref(), carrier);
    caps.scroll = scrolls(terminal.as_deref(), &caps.graphics);
    caps
}

/// `caps` with blocks as the graphics, in the depth `caps` have and with the
/// groups of characters that the table of facts (`typeset::facts`) says the
/// terminal that names itself `terminal` draws well; a terminal the table
/// does not name gets the safe set, with `--mode blocks` too.
fn with_blocks(
    mut caps: Capabilities,
    terminal: Option<String>,
    carrier: &Carrier,
) -> Capabilities {
    caps.graphics = Graphics::Blocks(BlockGraphics::for_terminal(caps.colours, terminal.clone()));
    caps.playback = playback(&caps.graphics, terminal.as_deref(), carrier);
    caps.scroll = scrolls(terminal.as_deref(), &caps.graphics);
    caps
}

/// Whether the terminal that tells its name and version as `terminal`
/// scrolls its screen right for a shifted frame, as the table of facts
/// (`typeset::facts`) says of the terminals it was measured in. Any other
/// terminal gets every row written as before. Sixel is drawn on fewer of
/// them: the table has a fact of its own for that.
fn scrolls(terminal: Option<&str>, graphics: &Graphics) -> bool {
    let fact = match graphics {
        Graphics::Sixel(_) => Fact::ScrollsRightWithSixel,
        _ => Fact::ScrollsRight,
    };
    facts::holds(fact, terminal)
}

/// Sets the facts of `sixel` that the table (`typeset::facts`) holds of the
/// terminal that tells its name and version as `terminal`: whether an erase
/// keeps the pictures under the cells, and whether a picture is padded to
/// bands of six pixels.
fn name_facts(sixel: &mut SixelGraphics, terminal: Option<&str>) {
    sixel.erase_keeps_pictures = facts::holds(Fact::EraseKeepsSixel, terminal);
    sixel.pads_to_bands = facts::holds(Fact::PadsSixelToBands, terminal);
}

/// `caps` with what the environment tells without asking the terminal:
/// the colours, from `COLORTERM` or else from `TERM`, and hyperlinks.
fn with_environment(mut caps: Capabilities, env: &Environment) -> Capabilities {
    let colorterm = env.colorterm.as_deref();
    caps.colours = if colorterm.is_some_and(|v| v == "truecolor" || v == "24bit") {
        Depth::True
    } else {
        term_depth(env.term.as_deref().and_then(OsStr::to_str))
    };
    caps.hyperlinks = hyperlinks_by_environment(env);
    caps.console = env.term.as_deref() == Some(OsStr::new("linux"));
    caps
}

/// The colours of a terminal that says its type as `term`, when the
/// environment says no 24-bit colour: 16 for the console, `vt` and a
/// number (`vt100`) and `ansi`, which have 16 colours, and 256 for the rest,
/// `vte` and `vte-256color` too.
fn term_depth(term: Option<&str>) -> Depth {
    match term {
        Some("linux" | "ansi") => Depth::C16,
        Some(term)
            if term
                .strip_prefix("vt")
                .is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_digit())) =>
        {
            Depth::C16
        }
        _ => Depth::C256,
    }
}

/// `caps` with what the terminal's answers to the probe tell, behind
/// `carrier`.
fn with_probe(mut caps: Capabilities, probe: &answers::Probe, carrier: &Carrier) -> Capabilities {
    caps.text_sizing = probe.text_sizing;
    let kitty = |max_image_cells, showing| {
        Graphics::Kitty(KittyGraphics {
            max_image_cells,
            terminal: probe.terminal.clone(),
            showing,
        })
    };
    // The most cells an image may cover, as kitty's adapter has them.
    let most = Kitty::default().facts().max_cells.unwrap_or(u16::MAX);
    caps.graphics = if probe.image_placeholders {
        kitty(most, Showing::Placeholders)
    } else if probe.sixel {
        let mut sixel = SixelGraphics {
            terminal: probe.terminal.clone(),
            max_width: (probe.sixel_max_width).unwrap_or(SixelGraphics::DEFAULT_MAX_WIDTH),
            registers: (probe.sixel_registers).unwrap_or(SixelGraphics::DEFAULT_REGISTERS),
            ..SixelGraphics::unknown(None)
        };
        name_facts(&mut sixel, probe.terminal.as_deref());
        Graphics::Sixel(sixel)
    } else if probe.kitty_graphics && probe.placeholders_rejected && !carrier.wraps_graphics {
        // The terminal, as zellij, answers the graphics query and says it
        // has no placeholders: the images are placed over blank cells.
        kitty(most, Showing::Placed)
    } else if probe.kitty_graphics {
        // No placeholders, and no word that placing works: alt text.
        kitty(0, Showing::Placeholders)
    } else {
        Graphics::None
    };
    caps.playback = playback(&caps.graphics, probe.terminal.as_deref(), carrier);
    caps.scroll = scrolls(probe.terminal.as_deref(), &caps.graphics);
    // A terminal scroll would move the placements with the text, and a
    // piece placed again under the id its cell gave it would meet another
    // there: nothing scrolls where images are placed.
    if caps.places_images() {
        caps.scroll = false;
    }
    caps.dark_background = probe.dark_background;
    caps.foreground = probe.foreground;
    caps.background = probe.background;
    caps.palette = probe.palette;
    // The window size in pixels, when the kernel has it, comes first.
    caps.cell_pixels = caps.cell_pixels.or(probe.cell_pixels);
    // Only kitty-compatible terminals implement these protocols, and all
    // of them also do 24-bit colour, OSC 8 and underline styles.
    // A terminal that kept a colour it was set in 24 bits has 24-bit colour,
    // whatever its environment says; xterm sets no `COLORTERM`.
    if probe.truecolor {
        caps.colours = Depth::True;
    }
    if probe.text_sizing || probe.kitty_graphics {
        caps.colours = Depth::True;
        caps.hyperlinks = true;
        caps.styled_underlines = true;
    }
    caps
}

/// `caps` with what the answers to a probe sent through tmux tell: the
/// graphics answer comes from the terminal outside tmux, the rest from
/// tmux itself, which `pane` tells about; `carrier` is tmux.
fn behind_carrier(
    caps: Capabilities,
    probe: &answers::Probe,
    pane: &Pane,
    carrier: &Carrier,
) -> Capabilities {
    // Links come from the environment here; `profile` puts tmux's word in
    // their place when it asked tmux.
    let hyperlinks = caps.hyperlinks;
    // Only tmux's name says which terminal is outside; without it, the
    // terminal's answer to the graphics query decides.
    let client = pane.client.as_deref();
    let placeholders = probe.kitty_graphics && client.is_none_or(query::placeholders_by_version);
    let probe = answers::Probe {
        text_sizing: false,
        image_placeholders: placeholders,
        terminal: client.map(str::to_owned),
        ..probe.clone()
    };
    // The terminal outside knows its cells. tmux gives a pane 16 x 32
    // pixels a cell when its own terminal does not tell the pixel size,
    // as in a container.
    let caps = Capabilities {
        cell_pixels: probe.cell_pixels.or(caps.cell_pixels),
        ..caps
    };
    Capabilities {
        hyperlinks,
        styled_underlines: false,
        ..with_probe(caps, &probe, carrier)
    }
}

/// Who plays an animated image on a terminal that names itself `terminal`
/// and has placeholders. A terminal that names nothing but has both
/// protocols is taken as kitty, which plays the frames itself, as kiri sends
/// them once and tells it to start. One that shows only the first frame,
/// Ghostty, gets each frame from kiri, behind any carrier: a carrier passes
/// a redrawn frame's bracket, as the table of facts (`typeset::facts`) and
/// the presenter say. A sixel terminal gets each frame from kiri, drawn
/// again as a still is, unless a carrier that wraps graphics is between:
/// tmux drops output over about 8 bytes a cell, and a frame is far more.
/// Block characters are drawn again for each frame behind any carrier, as
/// they are text.
/// Where images are placed row by row, as zellij, the terminal answers no
/// animation command, so kiri gets each frame too, whatever the name says.
/// No graphics, no playback.
fn playback(graphics: &Graphics, terminal: Option<&str>, carrier: &Carrier) -> Playback {
    match graphics {
        Graphics::None => return Playback::None,
        Graphics::Sixel(_) => {
            return match carrier.wraps_graphics {
                false => Playback::Redraw,
                true => Playback::None,
            };
        }
        // Block characters are text, written again for each frame, and a
        // carrier passes them as it does any text: tmux 3.6 kept up with a
        // window-sized animation at ten frames a second, and with a
        // terminal that reads slower it drops the frames it cannot send and
        // shows the later ones.
        Graphics::Blocks(_) => return Playback::Redraw,
        Graphics::Kitty(KittyGraphics {
            showing: Showing::Placed,
            ..
        }) => return Playback::Redraw,
        Graphics::Kitty(_) => {}
    }
    match facts::holds(Fact::FirstFrameOnly, terminal) {
        false => Playback::Terminal,
        true => Playback::Redraw,
    }
}

/// The carrier that tmux is, from what it told about `pane` and the name it
/// gave in answer to the version query.
fn tmux_carrier(pane: &Pane, name: Option<String>) -> Carrier {
    // Without a name, `holds` is false: the wrapped bracket is then sent.
    let buffers = facts::holds(Fact::BuffersSynchronizedOutput, name.as_deref());
    Carrier {
        passes_synchronized_output: (!buffers).then_some(false),
        name,
        passes_links: pane.hyperlinks,
        place: pane.place,
        ..Carrier::tmux()
    }
}

/// Whether the user asked for output without colour: `NO_COLOR` set and not
/// empty, as <https://no-color.org> defines it.
pub fn no_color(env: &Environment) -> bool {
    env.no_color
        .as_deref()
        .is_some_and(|value| !value.is_empty())
}

/// The zlib level in `KIRI_IMAGE_COMPRESSION`: a whole number from 0 to 9.
/// A value that is anything else is left out, and the medium decides.
pub fn image_compression(env: &Environment) -> Option<u32> {
    let level = env.kiri_image_compression.as_deref()?.to_str()?;
    level.parse().ok().filter(|level| *level <= 9)
}

/// `caps` with the height and the cell size of `window`.
fn with_window(mut caps: Capabilities, window: Option<WindowSize>) -> Capabilities {
    caps.height = window.and_then(|w| w.height_in_rows());
    caps.cell_pixels = window.and_then(|w| w.cell_pixels());
    caps
}

/// Terminals known to support OSC 8 that cannot be recognised by a probe.
fn hyperlinks_by_environment(env: &Environment) -> bool {
    let program = env.term_program.as_deref().and_then(OsStr::to_str);
    matches!(
        program,
        Some("WezTerm" | "iTerm.app" | "vscode" | "ghostty" | "Hyper")
    ) || (env.vte_version.as_deref())
        .and_then(OsStr::to_str)
        .and_then(|v| v.parse::<u32>().ok())
        .is_some_and(|v| v >= 5000)
}

#[cfg(test)]
mod tests;
