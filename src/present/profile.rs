//! The profile of a run: what the terminal answered and what carries it, put
//! together in one place, as the pair that layout and the encoder are given.
//!
//! `profile` takes the probe's answers (read by `answers`), the pane when tmux
//! carries the terminal, and the settings of the run in `Wanted`, and makes
//! the layout half, the typesetting engine's `Capabilities`, and the sending
//! half, [`Sending`], which holds what only sending reads, among it the
//! terminal's facts that the table (`typeset::facts`) holds for the name
//! `profile` gives it. It does no I/O: the platform (`src/term/detect.rs`)
//! reads the window, the environment, the probe's reply and the run id, and
//! passes them in.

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

/// What the profile takes besides what the terminal answered and what
/// carries it: the settings of the run.
#[derive(Debug, Clone)]
pub(crate) struct Wanted {
    /// Something unique to this run, read once by the platform: behind
    /// tmux it goes into the image ids, and it gives the first number of
    /// printed pieces.
    pub run: u64,
    /// Whether tmux was asked about links (`Passthrough::Detect`) and so
    /// has the last word on them; with `Tmux`, told to be there, it is
    /// not asked and the environment's answer stays.
    pub links_from_tmux: bool,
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
/// what only sending reads, with the terminal's facts from the table. `caps`
/// is what the mode and the window made before the answers. Only here are a
/// terminal and a carrier put together; the pager's loop is the only one that writes the profile later, as
/// `Effect::SetCells` does for the cells.
pub(crate) fn profile(
    caps: Capabilities,
    probe: Option<&answers::Probe>,
    pane: Option<&Pane>,
    wanted: &Wanted,
) -> (Capabilities, Sending) {
    let name = probe.and_then(|probe| probe.carrier.clone());
    let carrier = pane.map_or_else(Carrier::none, |pane| tmux_carrier(pane, name));
    // The terminal's name for the table's facts, those of blocks and those
    // in `Sending`: behind tmux the pane's client, whose own answer is
    // tmux's; else the probe's, else the environment's.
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
    if pane.is_some() && wanted.links_from_tmux {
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
        caps = with_blocks(caps, terminal.clone(), &carrier);
    }
    // Nobody plays an animation where no image is drawn, whatever
    // `playback` said of the graphics above.
    if !caps.draws_images() {
        caps.playback = Playback::None;
    }
    let sending = Sending {
        // Something unique to this run, where other programs share the
        // terminal's images: every pane of a kitty window does under tmux.
        image_run: pane.map(|_| wanted.run),
        // Print mode's pieces are never deleted: no two runs may place
        // one image under the same number.
        print_start: wanted.run as u32,
        effort: wanted.effort,
        erase_keeps_sixel: facts::holds(Fact::EraseKeepsSixel, terminal.as_deref()),
        pads_sixel_to_bands: facts::holds(Fact::PadsSixelToBands, terminal.as_deref()),
        stops_storing_images: facts::holds(Fact::StopsStoringImages, terminal.as_deref()),
        loses_images_on_resize: facts::holds(Fact::LosesImagesOnResize, terminal.as_deref()),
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
        let sixel = SixelGraphics {
            terminal: probe.terminal.clone(),
            max_width: (probe.sixel_max_width).unwrap_or(SixelGraphics::DEFAULT_MAX_WIDTH),
            registers: (probe.sixel_registers).unwrap_or(SixelGraphics::DEFAULT_REGISTERS),
        };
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

#[cfg(test)]
pub(crate) mod tests;
