//! The types of the settings that decide how the pager works. They say when it
//! opens, whether it waits for the images, how a search treats case, whether
//! and where it follows a file, and whether the contents bar shows at the
//! start. The platform's `src/config/` reads them from the flags, the
//! environment and the file; the state engine only uses the values.
//!
//! The types are `Paging`, `SearchCase`, `Follow`, `FollowJump`, `InitialLoad`
//! and `Toc` (with `Toc::visibility`, the contents bar's visibility at the
//! start), without the code that reads them, and `SettingEffect`, what a
//! change of a setting needs while kiri runs, with `SettingChange`, a setting
//! that differs between two resolutions.

use super::animation::Pacing;
use super::sidebar::Visibility;

/// When the document is shown in the pager rather than printed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Paging {
    /// Whenever the output is a terminal.
    Always,
    /// When the output is a terminal and the document is longer than the
    /// window, unless it comes from standard input or is the `--doctor`
    /// report.
    #[default]
    Auto,
    /// Never: the document is printed.
    Never,
}

/// Whether images are shown, or only their alt text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ImageMode {
    /// Shown, as with `On`, except where kiri finds they would only be blank
    /// cells: sixel behind tmux with no keys to read, where the document is
    /// printed with alt text.
    #[default]
    Auto,
    /// Shown, wherever the terminal draws them.
    On,
    /// Not shown.
    Off,
}

impl ImageMode {
    /// Whether images are shown at all: any but `Off`.
    pub fn shown(self) -> bool {
        self != Self::Off
    }
}

/// How a search in the pager treats upper and lower case.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SearchCase {
    /// A search term with no upper-case letter ignores case; one with an
    /// upper-case letter matches case exactly.
    #[default]
    Smart,
    /// Case matches exactly.
    Literal,
}

/// Whether the pager follows a lone file, reading it again whenever it
/// changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Follow {
    #[default]
    Off,
    /// Read again, with the view kept where it is.
    On,
    /// Read again, with the view moved to a change.
    Auto,
}

/// Which change auto-follow moves the view to, after a reload that
/// changed the document in more than one place.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FollowJump {
    /// The first change in the document.
    #[default]
    First,
    /// The last change in the document.
    Last,
    /// The change that takes the most rows.
    Most,
}

/// Whether the pager, when it surely opens, waits for the images and
/// diagrams of the document before it shows it, or shows the text at
/// once while they load in the background, as after a reload.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum InitialLoad {
    /// Every image is loaded before the document shows.
    #[default]
    Wait,
    /// The text shows at once, and the images as they come.
    Background,
}

/// Whether the contents bar shows when the pager opens: `auto` as the
/// window leaves room for it, `on` where the document keeps 40 columns,
/// and `off` until `T` or `t` opens it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Toc {
    #[default]
    Auto,
    On,
    Off,
}

impl Toc {
    /// The bar's visibility at the start, which `T` and `t` then change.
    pub fn visibility(self) -> Visibility {
        match self {
            Self::Auto => Visibility::Auto,
            Self::On => Visibility::Open,
            Self::Off => Visibility::Closed,
        }
    }
}

/// What a change of a setting needs, while kiri runs. The pager does not
/// change settings yet, so this is what the menu will need to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingEffect {
    /// The next frame: nothing is laid out or loaded again.
    Paint,
    /// The document is laid out again.
    Layout,
    /// The images and diagrams are loaded or drawn again.
    Images,
    /// The terminal is set up again: its mode, its mouse, its passthrough.
    Display,
    /// The next start: the setting is read once.
    Restart,
}

/// A setting whose value is not the same in two resolutions, by its key in
/// the configuration file, with what the change of it needs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SettingChange {
    /// The key, such as `paging` or `diagrams.timeout`; for a setting the
    /// file cannot set, its name in the code.
    pub key: &'static str,
    pub effect: SettingEffect,
}

/// What resolving the settings again, after the configuration file changed,
/// found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Checked {
    /// They resolved: the settings that differ from those in effect, none
    /// when the file changed in no setting.
    Changes(Vec<SettingChange>),
    /// They could not be resolved: why, as it is told at the start.
    Broken(String),
}

/// What the reader's settings ask of the pager: the state engine's share of
/// them, as one value. `State::apply` takes up four of them; the pager's
/// driver sets `follow`, `animation` and `background_offset`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PagerSettings {
    /// How a search treats case.
    pub case: SearchCase,
    /// Whether the pager follows the document from the start: reads it again
    /// whenever it changes.
    pub follow: Follow,
    /// Which change following on auto moves the view to.
    pub jump: FollowJump,
    /// Whether the contents bar shows: `Auto` at the start of a run, and what
    /// the reader's setting asks for.
    pub sidebar: Visibility,
    /// Whether moving the selection in the contents bar moves the document.
    pub toc_preview: bool,
    /// Whether, with several files, a file's name stays on the top row.
    pub sticky_header: bool,
    /// How animated images play.
    pub animation: Pacing,
    /// Whether `B` paints the terminal's background one shade off.
    pub background_offset: bool,
}

impl PagerSettings {
    /// The defaults: searches that treat case as `case` says, the offset on,
    /// no following, the first change, quick animations, the bar on auto and
    /// no preview or sticky header.
    pub fn new(case: SearchCase) -> Self {
        Self {
            case,
            follow: Follow::Off,
            jump: FollowJump::First,
            sidebar: Visibility::Auto,
            toc_preview: false,
            sticky_header: false,
            animation: Pacing::quick(),
            background_offset: true,
        }
    }
}
