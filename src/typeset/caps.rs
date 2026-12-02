//! What the output terminal can do, as plain data: the renderer and the
//! pager take it as input, and `term` finds it out.

use flate2::Compression;

use crate::typeset::color::Color;

/// The most rows or columns one image can cover: one per placeholder
/// diacritic of kitty's graphics protocol.
pub const MAX_CELLS: u16 = 297;

/// How hard the pixels of an image are compressed before they are sent: a
/// zlib level from 0 to 9, the time it takes against the bytes that cross the
/// link to the terminal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Effort(u32);

impl Effort {
    /// Level 2: 4 to 5 ms for a part of a page, where level 6 takes 14 to
    /// 17, and about 40 % more bytes. Held wheel measured on this machine
    /// and behind tmux, in kitty and Ghostty: the time saved was worth more
    /// than the bytes sent. Over ssh it was not measured.
    pub const DEFAULT: Self = Self(2);

    /// `level`, or 9 when it is higher.
    pub fn new(level: u32) -> Self {
        Self(level.min(9))
    }

    pub(crate) fn level(self) -> Compression {
        Compression::new(self.0)
    }
}

/// The protocol a terminal shows images with. Sixel and others join here
/// as variants, each with what is true of that protocol alone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Graphics {
    /// No images.
    None,
    /// kitty's graphics protocol: the terminal answered its query.
    Kitty(KittyGraphics),
    /// Sixel: the terminal's device attributes list it, or `--mode sixel`
    /// says so.
    Sixel(SixelGraphics),
}

/// What is known of a terminal whose device attributes list sixel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SixelGraphics {
    /// The terminal's name and version as it told them; `None` when it did not.
    pub terminal: Option<String>,
    /// The widest sixel the terminal takes, in pixels; wider images are
    /// drawn as tiles side by side. The terminal's maximum when it told it,
    /// else [`SixelGraphics::DEFAULT_MAX_WIDTH`].
    pub max_width: u16,
    /// The number of colour registers a sixel may use; the terminal's
    /// answer, else [`SixelGraphics::DEFAULT_REGISTERS`].
    pub registers: u16,
}

impl SixelGraphics {
    /// The tile width when the terminal does not tell a maximum.
    pub const DEFAULT_MAX_WIDTH: u16 = 1000;
    /// The registers every sixel terminal has.
    pub const DEFAULT_REGISTERS: u16 = 256;

    /// A terminal that told nothing of its limits.
    pub fn unknown(terminal: Option<String>) -> Self {
        Self {
            terminal,
            max_width: Self::DEFAULT_MAX_WIDTH,
            registers: Self::DEFAULT_REGISTERS,
        }
    }
}

/// Who plays an animated image, so that it moves.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Playback {
    /// The terminal: it is sent every frame once, and told to start and
    /// stop.
    Terminal,
    /// kiri: the terminal shows an image it is sent, and kiri sends the
    /// next frame in its time, so only while the pager runs.
    Redraw,
    /// No one: the first frame.
    #[default]
    None,
}

/// What is known of a terminal that answers kitty's graphics protocol.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KittyGraphics {
    /// The most rows and the most columns one image may cover, placed with
    /// the protocol's Unicode placeholders, which is how kiri shows every
    /// image; the number of placeholder diacritics. 0 when the terminal has
    /// no placeholders: not all that answer the graphics query do.
    pub max_image_cells: u16,
    /// Who plays an animated image: kitty does itself, from the versions
    /// kiri shows images in; Ghostty shows the first frame, so kiri sends
    /// it the frames one after the other; kiri does not count on either
    /// behind tmux.
    pub playback: Playback,
    /// The terminal's name and version as it told them, such as
    /// `kitty(0.47.1)` or `ghostty 1.1.3`; `None` when it did not.
    pub terminal: Option<String>,
}

impl Graphics {
    /// kitty's protocol as kitty has it, with every placeholder.
    pub fn kitty() -> Self {
        Self::Kitty(KittyGraphics {
            max_image_cells: MAX_CELLS,
            playback: Playback::Terminal,
            terminal: None,
        })
    }

    /// kitty's protocol with an image limit of `max_image_cells`.
    pub fn kitty_cells(max_image_cells: u16) -> Self {
        match Self::kitty() {
            Self::Kitty(kitty) => Self::Kitty(KittyGraphics {
                max_image_cells,
                ..kitty
            }),
            other => other,
        }
    }

    /// Sixel as `--mode sixel` forces it, with the default limits.
    pub fn sixel() -> Self {
        Self::Sixel(SixelGraphics::unknown(None))
    }

    /// The protocol's name, for people.
    pub fn name(&self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Kitty(_) => "kitty",
            Self::Sixel(_) => "sixel",
        }
    }
}

/// Terminal features the renderer may use. Built once at start-up and passed
/// to the renderer, so rendering itself never talks to the terminal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Capabilities {
    /// Width of the layout in cells: the text, rules, images and tables
    /// are laid out in it, and `--width` sets it.
    pub width: u16,
    /// Width of the window in cells: `width` unless `--width` gives
    /// another. Uses placed against the window's edges read this one.
    pub window_width: u16,
    /// Height of the terminal window in cells; `None` when it is not known
    /// or the terminal reports no rows.
    pub height: Option<u16>,
    /// Colours and text attributes through escape sequences.
    pub styling: bool,
    /// Foreground and background colours, with `styling`. Off when the user
    /// sets `NO_COLOR`; text attributes, links and sizes stay.
    pub color: bool,
    /// 24-bit colour; without it, RGB colours are approximated.
    pub truecolor: bool,
    /// OSC 8 hyperlinks.
    pub hyperlinks: bool,
    /// kitty's text sizing protocol (OSC 66).
    pub text_sizing: bool,
    /// How the terminal shows images: the protocol it answered to.
    pub graphics: Graphics,
    /// Underline styles other than single (SGR `4:x`), which kitty
    /// introduced; without them every underline is single. Only the probe
    /// sets it, apart from `--mode kitty`.
    pub styled_underlines: bool,
    /// Size of one cell in pixels, when the terminal reports it: in the
    /// window size, or else in an answer to the probe.
    pub cell_pixels: Option<(u16, u16)>,
    /// Whether the background is dark; `None` when unknown.
    pub dark_background: Option<bool>,
    /// The foreground and background colours and the 16 palette colours
    /// as RGB, when the terminal tells them, for colours mixed from them.
    pub foreground: Option<Color>,
    pub background: Option<Color>,
    pub palette: [Option<Color>; 16],
    /// What sits between kiri and the terminal, such as tmux.
    pub carrier: Carrier,
    /// Whether kiri runs over ssh, where every byte it writes crosses a
    /// link that may be slow.
    pub over_ssh: bool,
    /// The zlib level, 0 to 9, that the reader asked for with
    /// `KIRI_IMAGE_COMPRESSION`, which is used instead of the one the
    /// medium decides.
    pub image_compression: Option<u32>,
    /// Something unique to this run, mixed into every image id, where
    /// other programs share the terminal's images and may show the same
    /// image under kiri's id: under tmux, every pane of a kitty window
    /// shares them. `None` gives an image the same id on every run.
    pub image_run: Option<u64>,
    /// Whether the terminal may scroll its whole screen for a frame that
    /// is the last one shifted (`CSI n S` and `CSI n T`), instead of kiri
    /// writing every row that moved. Set for the terminals that were
    /// measured to do it right, by name; see `term::detect`.
    pub scroll: bool,
}

/// What sits between kiri and the terminal, with the facts that matter:
/// plain data, made from what tmux told about the pane (`term::detect`).
/// It keeps no version of its own; tmux's is in `name`, which the table of
/// facts matches.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Carrier {
    /// Its name and version as it answered the version query, such as
    /// `tmux 3.8`; `None` when there is no carrier or it did not answer.
    pub name: Option<String>,
    /// Whether graphics sequences reach the terminal only wrapped in the
    /// carrier's passthrough, as tmux's, which `present::tmux` writes.
    pub wraps_graphics: bool,
    /// Whether text sizing (OSC 66) passes. tmux passes none of it.
    pub passes_text_sizing: bool,
    /// Whether OSC 8 links pass: what the carrier said when asked, `None`
    /// when it was not asked.
    pub passes_links: Option<bool>,
    /// Whether synchronized output (`CSI ? 2026`) passes. `None`: from
    /// tmux 3.7 on, tmux buffers such updates itself, so passing is
    /// neither yes nor no.
    pub passes_synchronized_output: Option<bool>,
    /// How much output it takes in one piece before it drops it, in
    /// bytes; `None` when it drops none. tmux's input buffer is at least
    /// 1 MB, and it drops a whole sequence that does not fit it.
    pub drops_past: Option<usize>,
}

impl Carrier {
    /// Nothing between kiri and the terminal.
    pub fn none() -> Self {
        Self {
            name: None,
            wraps_graphics: false,
            passes_text_sizing: true,
            passes_links: None,
            passes_synchronized_output: None,
            drops_past: None,
        }
    }

    /// tmux, as far as it is known before it is asked: its name and what
    /// it says about links are set by `term::detect`.
    pub fn tmux() -> Self {
        Self {
            name: None,
            wraps_graphics: true,
            passes_text_sizing: false,
            passes_links: None,
            passes_synchronized_output: None,
            drops_past: Some(1024 * 1024),
        }
    }

    /// [`Carrier::tmux`] when `behind` is true, else none, for a test that
    /// sets one as it used to set the flag.
    #[cfg(test)]
    pub fn tmux_if(behind: bool) -> Self {
        if behind { Self::tmux() } else { Self::none() }
    }
}

impl Capabilities {
    /// No escape sequences at all, for pipes and files.
    pub fn plain(width: u16) -> Self {
        Self {
            width,
            window_width: width,
            height: None,
            styling: false,
            color: false,
            truecolor: false,
            hyperlinks: false,
            text_sizing: false,
            graphics: Graphics::None,
            styled_underlines: false,
            cell_pixels: None,
            dark_background: None,
            foreground: None,
            background: None,
            palette: [None; 16],
            carrier: Carrier::none(),
            over_ssh: false,
            image_compression: None,
            image_run: None,
            scroll: false,
        }
    }

    /// How hard to compress an image before it is sent: the level that
    /// `KIRI_IMAGE_COMPRESSION` asked for, or else the default, the same
    /// for every medium.
    pub fn effort(&self) -> Effort {
        (self.image_compression).map_or(Effort::DEFAULT, Effort::new)
    }

    /// Whether images are drawn rather than shown as alt text.
    pub fn draws_images(&self) -> bool {
        self.styling && self.max_image_cells() > 0
    }

    /// The most rows and the most columns one image may cover; 0 when the
    /// terminal draws no images. See [`KittyGraphics::max_image_cells`].
    /// Sixel has no limit: its slices are one cell high and tiles go
    /// across. It needs the size of a cell in pixels, as a slice has the
    /// height of exactly one.
    pub fn max_image_cells(&self) -> u16 {
        match &self.graphics {
            Graphics::None => 0,
            Graphics::Kitty(kitty) => kitty.max_image_cells,
            Graphics::Sixel(_) if self.draws_sixel() && self.cell_pixels.is_some() => u16::MAX,
            Graphics::Sixel(_) => 0,
        }
    }

    /// Whether a loading band is drawn as an image placed over its line:
    /// only kitty's graphics do that, and not through tmux, where a
    /// placement lands at kitty's cursor rather than tmux's. Where it is
    /// false the lines carry no band, and the status line tells the
    /// progress.
    pub fn places_bands(&self) -> bool {
        self.draws_images()
            && matches!(&self.graphics, Graphics::Kitty(_))
            && !self.carrier.wraps_graphics
    }

    /// Whether the terminal holds images by id, as kitty's graphics do: an
    /// image is sent once, placed by its id and deleted by it. Sixel holds
    /// none, as its pixels are written into each row when the row is drawn.
    /// This is the negation of [`Capabilities::draws_sixel`], so it answers
    /// true behind tmux, where no sixel is drawn, and with no graphics at
    /// all (`Graphics::None`).
    pub fn holds_images(&self) -> bool {
        !self.draws_sixel()
    }

    /// Whether the graphics are drawn as sixels and may be written to the
    /// terminal. Behind tmux they are not: what tmux does with a sixel has
    /// not been measured, so the sixel paths stay off and the images show
    /// their alt text.
    pub fn draws_sixel(&self) -> bool {
        matches!(&self.graphics, Graphics::Sixel(_)) && !self.carrier.wraps_graphics
    }

    /// Whether the terminal plays an animated image on its own once it has
    /// all the frames and is told to start.
    pub fn plays_animations(&self) -> bool {
        self.playback() == Playback::Terminal
    }

    /// Who plays an animated image on this terminal.
    pub fn playback(&self) -> Playback {
        match &self.graphics {
            Graphics::Kitty(kitty) if self.draws_images() => kitty.playback,
            _ => Playback::None,
        }
    }

    /// Colours and attributes that any modern terminal understands.
    pub fn ansi(width: u16) -> Self {
        Self {
            styling: true,
            color: true,
            ..Self::plain(width)
        }
    }

    /// A sixel terminal with 24-bit colour and cells of 10 × 20 pixels,
    /// drawn on as `--mode sixel` does.
    pub fn sixel(width: u16) -> Self {
        Self {
            styling: true,
            color: true,
            truecolor: true,
            graphics: Graphics::sixel(),
            cell_pixels: Some((10, 20)),
            ..Self::plain(width)
        }
    }

    /// Everything kitty supports.
    pub fn kitty(width: u16) -> Self {
        Self {
            styling: true,
            color: true,
            truecolor: true,
            hyperlinks: true,
            text_sizing: true,
            graphics: Graphics::kitty(),
            styled_underlines: true,
            ..Self::plain(width)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn images_are_compressed_at_the_default_wherever_kiri_runs() {
        let plain = Capabilities::kitty(80);
        let tmux = Capabilities {
            carrier: Carrier::tmux(),
            ..plain.clone()
        };
        let ssh = Capabilities {
            over_ssh: true,
            ..plain.clone()
        };
        let both = Capabilities {
            over_ssh: true,
            ..tmux.clone()
        };
        for caps in [plain, tmux, ssh, both] {
            assert_eq!(caps.effort(), Effort::DEFAULT);
        }
    }

    #[test]
    fn a_level_the_reader_asked_for_beats_the_default() {
        let asked = Capabilities {
            image_compression: Some(4),
            ..Capabilities::kitty(80)
        };
        assert_eq!(asked.effort(), Effort::new(4));
        assert_ne!(asked.effort(), Effort::DEFAULT);
    }

    #[test]
    fn draws_images_only_when_an_image_may_cover_a_cell() {
        // Images would be loaded and then not drawn.
        let caps = Capabilities {
            graphics: Graphics::Kitty(KittyGraphics {
                max_image_cells: 0,
                playback: Playback::Terminal,
                terminal: None,
            }),
            ..Capabilities::kitty(80)
        };
        assert!(!caps.draws_images());
        assert!(Capabilities::kitty(80).draws_images());
    }

    #[test]
    fn sixel_draws_images_when_the_cell_size_is_known() {
        // A slice of exactly one cell's height needs the cell's height.
        assert!(Capabilities::sixel(80).draws_images());
        let unknown = Capabilities {
            cell_pixels: None,
            ..Capabilities::sixel(80)
        };
        assert!(!unknown.draws_images());
        assert_eq!(unknown.max_image_cells(), 0);
    }

    #[test]
    fn bands_are_placed_only_on_kitty_outside_tmux() {
        let tmux = |caps: Capabilities| Capabilities {
            carrier: Carrier::tmux(),
            ..caps
        };
        let cases = [
            ("kitty", Capabilities::kitty(80), true),
            ("kitty under tmux", tmux(Capabilities::kitty(80)), false),
            ("sixel", Capabilities::sixel(80), false),
            ("sixel under tmux", tmux(Capabilities::sixel(80)), false),
            ("plain ANSI", Capabilities::ansi(80), false),
            ("plain", Capabilities::plain(80), false),
        ];
        for (name, caps, placed) in cases {
            assert_eq!(caps.places_bands(), placed, "{name}");
        }
    }

    #[test]
    fn sixel_is_not_drawn_behind_tmux() {
        let behind = Capabilities {
            carrier: Carrier::tmux(),
            ..Capabilities::sixel(80)
        };
        assert!(!behind.draws_images());
        assert!(!behind.draws_sixel());
        assert!(Capabilities::sixel(80).draws_sixel());
    }

    #[test]
    fn kitty_holds_images_and_sixel_does_not() {
        assert!(Capabilities::kitty(80).holds_images());
        assert!(!Capabilities::sixel(80).holds_images());
    }

    #[test]
    fn holds_images_is_also_true_behind_tmux_and_with_no_graphics() {
        // The current answers, not the wished ones: sixel behind tmux and
        // no graphics at all count as holding images, as the guards did
        // when they asked `is_sixel` (see the ledger doubt on it).
        let behind = Capabilities {
            carrier: Carrier::tmux(),
            ..Capabilities::sixel(80)
        };
        assert!(behind.holds_images());
        let none = Capabilities {
            graphics: Graphics::None,
            ..Capabilities::sixel(80)
        };
        assert!(none.holds_images());
    }
}
