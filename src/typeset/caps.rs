//! What the output terminal can do, as plain data: the renderer and the
//! pager take it as input, and `term` finds it out.

use flate2::Compression;

use crate::typeset::color::Color;

/// The most rows or columns one image can cover: one per placeholder
/// diacritic of kitty's graphics protocol. Detection gives a terminal the
/// limit of kitty's adapter; this is the same number for the capabilities
/// made without asking one, such as [`Graphics::kitty`], which kitty's
/// module keeps in step with its table.
pub const MAX_CELLS: u16 = 297;

/// How hard the pixels of an image are compressed before they are sent: a
/// zlib level from 0 to 9, the time it takes against the bytes that cross the
/// link to the terminal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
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
    /// Block characters in colours of the cells: pictures for terminals
    /// that draw no image protocol, or `--mode blocks`.
    Blocks(BlockGraphics),
}

/// The graphics a run is told to use, whatever the terminal answered:
/// `--mode sixel` and `--mode blocks`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ForcedGraphics {
    Sixel,
    Blocks,
}

/// What is known of a terminal that shows pictures in block characters.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlockGraphics {
    /// The groups of characters the terminal draws well.
    pub set: Set,
    /// The colours the pictures are made in.
    pub colours: Depth,
    /// The terminal's name and version as it told them; `None` when it did not.
    pub terminal: Option<String>,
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
    /// The most rows and the most columns one image may cover: the number
    /// of the protocol's placeholder diacritics, also where the images are
    /// placed directly ([`Showing::Placed`]), so that layout is the same.
    /// 0 when the terminal has no placeholders and is not known to place
    /// images: not all that answer the graphics query do.
    pub max_image_cells: u16,
    /// The terminal's name and version as it told them, such as
    /// `kitty(0.47.1)` or `ghostty 1.1.3`; `None` when it did not.
    pub terminal: Option<String>,
    /// How the images are shown.
    pub showing: Showing,
}

/// How a terminal that answers kitty's graphics protocol shows its images.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Showing {
    /// Through Unicode placeholders: an image is made of cells.
    #[default]
    Placeholders,
    /// Placed directly, each row of an image over blank cells, where the
    /// terminal draws no placeholders, as zellij does not.
    Placed,
}

impl Graphics {
    /// kitty's protocol as kitty has it, with every placeholder.
    pub fn kitty() -> Self {
        Self::Kitty(KittyGraphics {
            max_image_cells: MAX_CELLS,
            terminal: None,
            showing: Showing::Placeholders,
        })
    }

    /// kitty's protocol with every image placed directly, without
    /// placeholders.
    #[cfg_attr(kiri_dead_code, expect(dead_code, reason = "tests/it/render_files.rs"))]
    pub fn kitty_placed() -> Self {
        match Self::kitty() {
            Self::Kitty(kitty) => Self::Kitty(KittyGraphics {
                showing: Showing::Placed,
                ..kitty
            }),
            other => other,
        }
    }

    /// kitty's protocol with an image limit of `max_image_cells`.
    #[cfg_attr(
        kiri_dead_code,
        expect(dead_code, reason = "tests/it/render_images.rs")
    )]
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

    /// Blocks as `--mode blocks` forces them: every group, in true colour.
    pub fn blocks() -> Self {
        Self::Blocks(BlockGraphics {
            set: Set::ALL,
            colours: Depth::True,
            terminal: None,
        })
    }

    /// The protocol's name, for people.
    pub fn name(&self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Kitty(_) => "kitty",
            Self::Sixel(_) => "sixel",
            Self::Blocks(_) => "blocks",
        }
    }
}

impl BlockGraphics {
    /// Blocks in `colours` for the terminal that names itself `terminal`,
    /// with the groups of characters the table of facts says it draws well.
    pub fn for_terminal(colours: Depth, terminal: Option<String>) -> Self {
        Self {
            set: crate::typeset::facts::block_set(terminal.as_deref()),
            colours,
            terminal,
        }
    }
}

/// The groups of block characters, combined in a [`Set`]. They live here
/// because the capabilities say which a terminal draws; the characters
/// themselves are in `present::blocks`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    Half,
    Quad,
    Eighths,
    Sextant,
    Wedge,
    Octant,
}

impl Group {
    /// Every group, from the safest to the newest.
    pub const ALL: [Group; 6] = [
        Group::Half,
        Group::Quad,
        Group::Eighths,
        Group::Sextant,
        Group::Wedge,
        Group::Octant,
    ];

    fn bit(self) -> u8 {
        1 << Self::ALL.iter().position(|&g| g == self).unwrap()
    }

    /// The group's name, for people.
    pub fn name(self) -> &'static str {
        match self {
            Group::Half => "half blocks",
            Group::Quad => "quadrants",
            Group::Eighths => "eighths",
            Group::Sextant => "sextants",
            Group::Wedge => "wedges",
            Group::Octant => "octants",
        }
    }
}

/// A set of groups: the characters a caller allows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Set(u8);

impl Set {
    /// Every group.
    pub const ALL: Set = Set(0b11_1111);

    pub fn of(groups: &[Group]) -> Set {
        Set(groups.iter().fold(0, |bits, g| bits | g.bit()))
    }

    /// The groups named `names`.
    #[cfg(test)]
    pub(crate) fn named(names: &[&str]) -> Set {
        let chosen: Vec<_> = Group::ALL
            .into_iter()
            .filter(|g| names.contains(&g.name()))
            .collect();
        Set::of(&chosen)
    }

    pub fn has(self, group: Group) -> bool {
        self.0 & group.bit() != 0
    }

    /// This set and `groups`.
    pub fn with(self, groups: impl IntoIterator<Item = Group>) -> Set {
        Set(groups.into_iter().fold(self.0, |bits, g| bits | g.bit()))
    }
}

/// How many colours the terminal shows. `True` is 24-bit; `C256` and `C16`
/// take the colours kiri asks for as the nearest of 256 or of 16. `Gray`
/// and `Mono` are for pictures only and never chosen by detection: the
/// user sets them. Text takes the 256 colours in both.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Depth {
    /// 24-bit colour: any RGB colour as it is.
    True,
    /// The 256 colours of the xterm palette.
    C256,
    /// The 16 colours of the terminal's own palette.
    C16,
    /// Pictures in the 256 palette's greys, with its black and white.
    Gray,
    /// Pictures in the terminal's own foreground and background only.
    Mono,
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
    /// How many colours the terminal shows; the RGB colours are approximated
    /// where it is not `Depth::True`. Read it through `truecolor()`.
    pub colours: Depth,
    /// OSC 8 hyperlinks.
    pub hyperlinks: bool,
    /// kitty's text sizing protocol (OSC 66).
    pub text_sizing: bool,
    /// How the terminal shows images: the protocol it answered to.
    pub graphics: Graphics,
    /// Who plays an animated image, whatever the protocol: kitty does
    /// itself, from the versions kiri shows images in; Ghostty shows the
    /// first frame, so kiri sends it the frames one after the other, behind
    /// tmux too; on sixel it redraws each frame too, except behind a carrier
    /// that wraps graphics; blocks are redrawn behind one too; where images
    /// are placed row by row, as zellij, kiri redraws each frame too, as that
    /// terminal plays nothing. The one
    /// home of the answer, which layout, loads and the encoder all read:
    /// `present::profile::playback`, which `profile` reaches, sets it from the
    /// table of facts and the placed case, and `profile` to `None` where
    /// no image is drawn. Capabilities built by hand must keep to that
    /// too: `playback` is `None` where no image is drawn, and `Redraw`
    /// where images are placed, as `profile` makes it.
    pub playback: Playback,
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
    /// Whether the terminal may scroll its whole screen for a frame that
    /// is the last one shifted (`CSI n S` and `CSI n T`), instead of kiri
    /// writing every row that moved. Set for the terminals that were
    /// measured to do it right, by name; see `present::profile`.
    pub scroll: bool,
    /// Whether `TERM` is `linux`, the console of the Linux kernel, whose
    /// font has few of the block characters.
    pub console: bool,
}

/// Where a pane's first cell is on the screen of the client that shows it,
/// counted from 1 as the cursor position is: what a program needs to put
/// something at a cell of the pane by an absolute move through a carrier
/// that does not move it there itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PanePlace {
    pub row: u16,
    pub column: u16,
}

/// What tmux says of kiri's pane when asked again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PaneView {
    /// Where it is; `None` when the answer was not understood.
    pub place: Option<PanePlace>,
    /// Whether it is hidden, as it is behind a zoomed pane, where nothing is
    /// to be drawn.
    pub hidden: bool,
    /// Whether what the terminal answers now reaches kiri: its pane is the
    /// active one of a window that a client shows, and is in no mode of
    /// tmux's own, such as copy mode. An answer goes to the active pane,
    /// whichever pane asked.
    pub active: bool,
    /// The pixels of a cell of the client's terminal, its width and height;
    /// `None` when tmux does not know them.
    pub cells: Option<(u16, u16)>,
}

impl From<PanePlace> for PaneView {
    fn from(place: PanePlace) -> Self {
        Self {
            place: Some(place),
            hidden: false,
            active: true,
            cells: None,
        }
    }
}

/// What sits between kiri and the terminal, with the facts that matter:
/// plain data, made from what tmux told about the pane (`present::profile`).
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
    /// Whether synchronized output (`CSI ? 2026`) passes. `None` where the
    /// carrier buffers such updates itself, as `BuffersSynchronizedOutput`
    /// in `typeset::facts` says; `Some(false)` otherwise, and where the
    /// carrier gave no name. `Carrier::tmux()` alone leaves it `None` too,
    /// meaning "not asked".
    pub passes_synchronized_output: Option<bool>,
    /// Whether it drops what is sent to kiri's pane while it does not show
    /// the pane, as tmux does while another of its windows is shown: focus
    /// reporting tells when the pane goes and when it comes back.
    pub drops_while_hidden: bool,
    /// Whether the size in pixels that the window tells of its cells may be
    /// the carrier's own guess rather than the terminal's, as tmux's may:
    /// a new font size is then asked of the carrier and, when that does not
    /// know it, of the terminal.
    pub guesses_cells: bool,
    /// Where the pane kiri runs in starts on the client's screen; `None`
    /// when there is no carrier, or it is not known: tmux was not asked,
    /// kiri runs in a popup, which has no pane of its own, or the answer
    /// was not understood. The pager asks again when the pane may have moved
    /// (`Effect::AskPlace`), and keeps the old place when tmux does not tell.
    pub place: Option<PanePlace>,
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
            drops_while_hidden: false,
            guesses_cells: false,
            place: None,
        }
    }

    /// tmux, as far as it is known before it is asked: its name and what
    /// it says about links are set by `present::profile`.
    pub fn tmux() -> Self {
        Self {
            name: None,
            wraps_graphics: true,
            passes_text_sizing: false,
            passes_links: None,
            passes_synchronized_output: None,
            drops_while_hidden: true,
            guesses_cells: true,
            place: None,
        }
    }

    /// [`Carrier::tmux`] in a pane whose first cell is at `row` and `column`
    /// of the client's screen, for a test.
    #[cfg(test)]
    pub fn tmux_at(row: u16, column: u16) -> Self {
        Self {
            place: Some(PanePlace { row, column }),
            ..Self::tmux()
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
    /// Whether the terminal shows 24-bit colour, so that RGB colours are
    /// written as they are.
    pub fn truecolor(&self) -> bool {
        self.colours == Depth::True
    }

    /// No escape sequences at all, for pipes and files.
    pub fn plain(width: u16) -> Self {
        Self {
            width,
            window_width: width,
            height: None,
            styling: false,
            color: false,
            colours: Depth::C256,
            hyperlinks: false,
            text_sizing: false,
            graphics: Graphics::None,
            playback: Playback::None,
            styled_underlines: false,
            cell_pixels: None,
            dark_background: None,
            foreground: None,
            background: None,
            palette: [None; 16],
            carrier: Carrier::none(),
            scroll: false,
            console: false,
        }
    }

    /// Whether pictures may be made of block characters where nothing else
    /// draws them: the output takes styles and colours, and is not the
    /// Linux console. The one condition of that, for the profile and for
    /// print mode.
    pub fn fits_blocks(&self) -> bool {
        self.styling && self.color && !self.console
    }

    /// Whether the graphics are sixel that would draw as soon as the size of
    /// a cell is known: nothing is wrong with the terminal, so no other
    /// graphics stand in for it.
    pub fn sixel_waits_for_cells(&self) -> bool {
        matches!(&self.graphics, Graphics::Sixel(_))
            && self.draws_sixel()
            && self.cell_pixels.is_none()
    }

    /// Whether images are drawn rather than shown as alt text.
    /// Blocks need colour: the cells show the picture by their colours
    /// alone, so under `NO_COLOR` the images show their alt text.
    pub fn draws_images(&self) -> bool {
        self.styling
            && self.max_image_cells() > 0
            && (self.color || !matches!(self.graphics, Graphics::Blocks(_)))
    }

    /// Whether the pictures are fine enough to carry text: kitty's and
    /// sixel's are, and reading mode, headings as images, formulas and
    /// diagrams need that. Blocks draw pictures, but not fine ones.
    pub fn draws_fine_images(&self) -> bool {
        self.draws_images() && !matches!(self.graphics, Graphics::Blocks(_))
    }

    /// The most rows and the most columns one image may cover; 0 when the
    /// terminal draws no images. See [`KittyGraphics::max_image_cells`].
    /// Blocks have none, as a row of cells is as many as the layout gives.
    /// Sixel has no limit: its slices are one cell high and tiles go
    /// across. It needs the size of a cell in pixels, as a slice has the
    /// height of exactly one.
    pub fn max_image_cells(&self) -> u16 {
        match &self.graphics {
            Graphics::None => 0,
            Graphics::Kitty(kitty) => kitty.max_image_cells,
            Graphics::Sixel(_) if self.draws_sixel() && self.cell_pixels.is_some() => u16::MAX,
            Graphics::Sixel(_) => 0,
            Graphics::Blocks(_) => u16::MAX,
        }
    }

    /// Whether images are placed directly over blank cells, without
    /// Unicode placeholders, and drawn so.
    pub fn places_images(&self) -> bool {
        self.draws_images()
            && matches!(
                &self.graphics,
                Graphics::Kitty(KittyGraphics {
                    showing: Showing::Placed,
                    ..
                })
            )
    }

    /// Whether the background of the cells an image is in shows where the
    /// image is transparent, and changes without the image being sent or
    /// placed again: with Unicode placeholders, where an image is made of
    /// cells.
    pub fn shows_cells_behind_images(&self) -> bool {
        self.draws_images()
            && matches!(
                &self.graphics,
                Graphics::Kitty(KittyGraphics {
                    showing: Showing::Placeholders,
                    ..
                })
            )
    }

    /// Whether a loading band is drawn as an image placed over its line:
    /// only kitty's graphics do that, and not through tmux, where a
    /// placement lands at kitty's cursor rather than tmux's. Where it is
    /// false the lines carry no band, and the status line tells the
    /// progress.
    ///
    /// This is the one fact for placing, and it lies in the layout half
    /// because layout reads it; the adapter's `Facts` carry no copy.
    pub fn places_bands(&self) -> bool {
        self.draws_images()
            && matches!(&self.graphics, Graphics::Kitty(_))
            && !self.carrier.wraps_graphics
    }

    /// Whether the graphics are drawn as sixels and may be written to the
    /// terminal. Behind a carrier that wraps graphics, as tmux, only where
    /// the place of kiri's pane is known: each tile goes through the
    /// passthrough with a move to its cell of the client's screen. Without
    /// it, in a popup or where tmux did not tell, the images show their alt
    /// text.
    pub fn draws_sixel(&self) -> bool {
        matches!(&self.graphics, Graphics::Sixel(_))
            && (!self.carrier.wraps_graphics || self.carrier.place.is_some())
    }

    /// Whether the graphics are sixel behind a carrier that wraps graphics,
    /// as tmux, with the place of kiri's pane known: each picture is then
    /// placed at a cell of the client's screen after a frame is written,
    /// which only the pager's frames do. Print mode, which writes rows at
    /// the cursor, shows block characters or alt text there
    /// (`session::plan::for_printing`).
    /// The one predicate of that fact, for the print gate and the paging.
    pub fn sixel_through_carrier(&self) -> bool {
        matches!(&self.graphics, Graphics::Sixel(_))
            && self.carrier.wraps_graphics
            && self.carrier.place.is_some()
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
    #[cfg_attr(kiri_dead_code, expect(dead_code, reason = "tests/it/cli_doctor.rs"))]
    pub fn sixel(width: u16) -> Self {
        Self {
            styling: true,
            color: true,
            colours: Depth::True,
            graphics: Graphics::sixel(),
            cell_pixels: Some((10, 20)),
            ..Self::plain(width)
        }
    }

    /// A terminal with 24-bit colour that shows pictures in block
    /// characters, as `--mode blocks` does.
    #[cfg_attr(
        kiri_dead_code,
        expect(dead_code, reason = "tests/it/render_images.rs")
    )]
    pub fn blocks(width: u16) -> Self {
        Self {
            styling: true,
            color: true,
            colours: Depth::True,
            graphics: Graphics::blocks(),
            ..Self::plain(width)
        }
    }

    /// Everything kitty supports, with the cell size that reading mode
    /// needs, for tests.
    #[cfg(test)]
    pub(crate) fn kitty_with_cells(width: u16) -> Self {
        Self {
            cell_pixels: Some((10, 20)),
            ..Self::kitty(width)
        }
    }

    /// Everything kitty supports.
    pub fn kitty(width: u16) -> Self {
        Self {
            styling: true,
            color: true,
            colours: Depth::True,
            hyperlinks: true,
            text_sizing: true,
            graphics: Graphics::kitty(),
            playback: Playback::Terminal,
            styled_underlines: true,
            ..Self::plain(width)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn draws_images_only_when_an_image_may_cover_a_cell() {
        // Images would be loaded and then not drawn.
        let caps = Capabilities {
            graphics: Graphics::Kitty(KittyGraphics {
                max_image_cells: 0,
                terminal: None,
                showing: Showing::Placeholders,
            }),
            ..Capabilities::kitty(80)
        };
        assert!(!caps.draws_images());
        assert!(Capabilities::kitty(80).draws_images());
    }

    #[test]
    fn cells_show_behind_images_only_with_placeholders() {
        assert!(Capabilities::kitty(80).shows_cells_behind_images());
        let placed = Capabilities {
            graphics: Graphics::kitty_placed(),
            ..Capabilities::kitty(80)
        };
        assert!(!placed.shows_cells_behind_images());
        assert!(!Capabilities::sixel(80).shows_cells_behind_images());
        assert!(!Capabilities::ansi(80).shows_cells_behind_images());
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
    fn fine_images_are_drawn_where_images_are_except_for_blocks() {
        for caps in [
            Capabilities::kitty(80),
            Capabilities::sixel(80),
            Capabilities::ansi(80),
        ] {
            assert_eq!(caps.draws_fine_images(), caps.draws_images());
        }
        assert!(Capabilities::kitty(80).draws_fine_images());
        assert!(Capabilities::sixel(80).draws_fine_images());
        assert!(!Capabilities::ansi(80).draws_fine_images());
    }

    #[test]
    fn blocks_draw_pictures_where_there_is_colour_but_not_fine_ones() {
        let blocks = Capabilities::blocks(80);
        assert_eq!(blocks.max_image_cells(), u16::MAX);
        assert!(blocks.draws_images());
        assert!(!blocks.draws_fine_images());
        assert_eq!(blocks.graphics.name(), "blocks");
        // NO_COLOR: the cells would show nothing but characters.
        let plain = Capabilities {
            color: false,
            ..Capabilities::blocks(80)
        };
        assert!(!plain.draws_images());
        assert!(!plain.draws_fine_images());
        // Neither kitty's pictures nor sixel's change.
        assert!(Capabilities::kitty(80).draws_fine_images());
        assert!(Capabilities::sixel(80).draws_fine_images());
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
    fn sixel_is_drawn_behind_tmux_where_the_pane_s_place_is_known() {
        let behind = |carrier| Capabilities {
            carrier,
            ..Capabilities::sixel(80)
        };
        let placed = behind(Carrier::tmux_at(2, 41));
        assert!(placed.draws_images());
        assert!(placed.draws_sixel());
        assert!(placed.sixel_through_carrier());
        // A popup, or a tmux that did not tell: the pictures show alt text.
        let unplaced = behind(Carrier::tmux());
        assert!(!unplaced.draws_images());
        assert!(!unplaced.draws_sixel());
        assert!(!unplaced.sixel_through_carrier());
        // Outside tmux, nothing goes through a carrier.
        assert!(Capabilities::sixel(80).draws_sixel());
        assert!(!Capabilities::sixel(80).sixel_through_carrier());
    }
}
