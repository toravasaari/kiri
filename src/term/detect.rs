//! What the output terminal can do: from the mode, the environment, the
//! window and the probe.
//!
//! `capabilities` and `examine` read the window, the environment and the
//! probe's answer, on the terminal. The answer is read by the terminal
//! layer (`src/present/answers.rs`); `detect` gives it, the settings and the
//! run id to `profile` (`src/present/profile.rs`), which puts it together
//! with what carries the terminal, tmux, and makes the pair that the rest of
//! kiri is given: the typesetting engine's `Capabilities`, with the window's
//! size applied by `with_window`, and what the encoder sends by.

use std::ffi::OsStr;
use std::fs::File;
use std::time::Duration;

use super::probe;
use super::probe::GraphicsQuery;
use super::tmux::{self, Run};
use super::window::{WindowSize, window_size};
use crate::config::{Environment, Passthrough};
use crate::present::adapter::Sending;
use crate::present::answers;
use crate::present::profile::{Wanted, profile};
use crate::present::tmux::Pane;
use crate::typeset::caps::{Capabilities, Depth, Effort, ForcedGraphics};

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

/// Readies tmux for what the pager copies in ansi mode, where [`detect`] asks
/// tmux nothing, and returns whether the copy is to be wrapped in tmux's
/// passthrough. As the other modes do, it turns the pane's
/// `allow-passthrough` on when it is off, and leaves it so; `passthrough`
/// says whether it does, as it says for them. `false` in the other modes,
/// whose capabilities say how a copy is sent.
pub fn ready_copy(mode: Mode, env: &Environment, passthrough: Passthrough) -> bool {
    ready_copy_with(mode, env, passthrough, &tmux::run)
}

/// [`ready_copy`] with tmux's commands run by `tmux`.
pub(crate) fn ready_copy_with(
    mode: Mode,
    env: &Environment,
    passthrough: Passthrough,
    tmux: Run,
) -> bool {
    mode == Mode::Ansi
        && match passthrough {
            Passthrough::Detect if tmux::in_tmux(env) => {
                tmux::prepare(env, tmux);
                true
            }
            Passthrough::Tmux => true,
            Passthrough::Detect | Passthrough::None => false,
        }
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
        Some(tty) => examine_on(
            &tty,
            mode,
            width,
            env,
            passthrough,
            colours,
            &tmux::run,
            probe::TIMEOUT,
        ),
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

/// [`examine`] on the terminal `tty`, whose probe waits `timeout` at most
/// for each round of answers.
#[allow(clippy::too_many_arguments)]
fn examine_on(
    tty: &File,
    mode: Mode,
    width: Option<u16>,
    env: &Environment,
    passthrough: Passthrough,
    colours: Option<Depth>,
    tmux: Run,
    timeout: Duration,
) -> Detection {
    let forced = mode == Mode::Sixel;
    let ask = |ask_cell_size, graphics| probe::ask(tty, ask_cell_size, graphics, forced, timeout);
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
        run: tmux::run_id(),
        links_from_tmux: passthrough == Passthrough::Detect,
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
