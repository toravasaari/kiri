//! The setting types: where a value comes from, the names its values have, and
//! the types of the settings that are not the pager's. `Paging`, `SearchCase`,
//! `Follow` and `FollowJump` are in `src/session/settings.rs`.
//!
//! `Setting`, `Origin`, `Named` and `ThemeSource` are here, and the types of
//! the settings that are not the pager's, `Passthrough` among them:
//! capability detection, the command line and `--doctor` read it, and
//! capability detection takes its value, not `Environment`.

use std::fmt;
use std::marker::PhantomData;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::Deserialize;
use serde::de::{self, DeserializeSeed, Deserializer, EnumAccess, VariantAccess};

use crate::present::ledger::MEGABYTE;
use crate::session::settings::{
    Follow, FollowJump, ImageMode, InitialLoad, Paging, SearchCase, Toc,
};
use crate::typeset::caps::Depth;
use crate::typeset::images::page_links::LinkMarks;
use crate::typeset::inputs::{
    Bidi, FrontMatterStyle, Headings, HiddenCharacters, RenderErrors, TableRows,
};
use crate::typeset::parse::{HtmlLevel, HtmlTags};
use crate::typeset::reading::ZOOM_RANGE;
use crate::typeset::reading::page::Wide;
use crate::typeset::theme::Paper;

/// How the front matter at the start of a Markdown document shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FrontMatter {
    /// A table of its keys and values, as GitHub shows it.
    #[default]
    Table,
    /// A code block in its language, as GitLab shows it.
    Code,
    /// Not at all.
    Hide,
    /// Not recognised: the document is Markdown from its first line.
    Off,
}

impl FrontMatter {
    /// How the renderer shows recognised front matter; `None` when it is
    /// not to be recognised.
    pub fn style(self) -> Option<FrontMatterStyle> {
        match self {
            Self::Table => Some(FrontMatterStyle::Table),
            Self::Code => Some(FrontMatterStyle::Code),
            Self::Hide => Some(FrontMatterStyle::Hide),
            Self::Off => None,
        }
    }
}

/// Whether kitty's graphics sequences are wrapped in tmux's passthrough,
/// so that they reach the terminal outside tmux, as `kitten icat
/// --passthrough` does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Passthrough {
    /// Wrapped inside tmux, which also gets the pane's `allow-passthrough`
    /// turned on when it is off.
    #[default]
    Detect,
    /// Never wrapped, and tmux is left alone.
    None,
    /// Always wrapped, and tmux is left alone.
    Tmux,
}

/// Where a setting comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    /// kiri's default.
    Default,
    /// The configuration file.
    File,
    /// The environment variable of this name.
    Environment(&'static str),
    /// The command-line flag of this name.
    Flag(&'static str),
}

/// A setting's value and where it comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Setting<T> {
    pub value: T,
    pub origin: Origin,
}

impl<T> Setting<T> {
    pub fn new(value: T, origin: Origin) -> Self {
        Self { value, origin }
    }

    /// `f` of the value, from the same place.
    pub fn map<U>(self, f: impl FnOnce(T) -> U) -> Setting<U> {
        Setting::new(f(self.value), self.origin)
    }
}

/// Whether a theme value is a name, such as `dark`: it has no path
/// separator, no `.toml` ending and no leading `~`.
pub(super) fn is_name(value: &Path) -> bool {
    let text = value.to_string_lossy();
    let looks_like_path = text.contains(std::path::is_separator) || text.ends_with(".toml");
    !(text.is_empty() || looks_like_path || text.starts_with('~'))
}

/// Where the theme comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ThemeSource {
    /// A theme file the user chose; it must exist.
    File(PathBuf),
    /// `theme.toml` in the configuration directory, which exists.
    DefaultFile(PathBuf),
    /// The built-in theme, without a theme file.
    BuiltIn,
    /// A theme the user chose by name: `NAME.toml` in the themes directory.
    Named { name: String, path: PathBuf },
    /// A built-in paper theme, `light` or `dark`, chosen by name.
    Paper(Paper),
    /// A name that is no theme; `message` tells which names are.
    Unknown { name: String, message: String },
}

impl ThemeSource {
    /// The theme's file, when it has one: a file the user chose, which may
    /// not be there, `theme.toml` of the configuration directory, or a
    /// theme by name that is in the themes directory.
    pub fn path(&self) -> Option<&Path> {
        match self {
            Self::File(path) | Self::DefaultFile(path) | Self::Named { path, .. } => Some(path),
            Self::BuiltIn | Self::Paper(_) | Self::Unknown { .. } => None,
        }
    }
}

/// A setting whose values have names, such as `table`: the names that the
/// command line, the environment and the configuration file take, and
/// that the `--doctor` report shows.
pub trait Named: Copy + PartialEq + 'static {
    /// Every value, in the order the help and the warnings list them.
    const ALL: &'static [Self];
    /// The name of each value in `ALL`, in the same order.
    const NAMES: &'static [&'static str];
    /// More names that an environment variable takes, such as `1` for
    /// `always`.
    const ALIASES: &'static [(&'static str, Self)] = &[];
    /// More spellings of a value that every place takes, the file too, and
    /// that no list shows, such as `grey` for `gray`.
    const SPELLINGS: &'static [(&'static str, Self)] = &[];

    /// The value as kiri writes it.
    fn name(self) -> &'static str {
        let at = Self::ALL.iter().position(|&value| value == self);
        Self::NAMES[at.expect("ALL holds every value")]
    }

    /// The value called `name`, if one is.
    fn named(name: &str) -> Option<Self> {
        let spelled = || {
            (Self::SPELLINGS.iter())
                .find(|(spelling, _)| *spelling == name)
                .map(|&(_, value)| value)
        };
        match Self::NAMES.iter().position(|&known| known == name) {
            Some(at) => Some(Self::ALL[at]),
            None => spelled(),
        }
    }
}

impl Named for Paging {
    const ALL: &'static [Self] = &[Self::Always, Self::Auto, Self::Never];
    const NAMES: &'static [&'static str] = &["always", "auto", "never"];
    const ALIASES: &'static [(&'static str, Self)] = &[("1", Self::Always), ("0", Self::Never)];
}

impl Named for SearchCase {
    const ALL: &'static [Self] = &[Self::Smart, Self::Literal];
    const NAMES: &'static [&'static str] = &["smart", "literal"];
}

impl Named for Follow {
    const ALL: &'static [Self] = &[Self::On, Self::Off, Self::Auto];
    const NAMES: &'static [&'static str] = &["on", "off", "auto"];
    const ALIASES: &'static [(&'static str, Self)] = &[("1", Self::On), ("0", Self::Off)];
}

impl Named for Toc {
    const ALL: &'static [Self] = &[Self::Auto, Self::On, Self::Off];
    const NAMES: &'static [&'static str] = &["auto", "on", "off"];
}

impl Named for FollowJump {
    const ALL: &'static [Self] = &[Self::First, Self::Last, Self::Most];
    const NAMES: &'static [&'static str] = &["first", "last", "most"];
}

impl Named for InitialLoad {
    const ALL: &'static [Self] = &[Self::Wait, Self::Background];
    const NAMES: &'static [&'static str] = &["wait", "background"];
}

impl Named for Depth {
    const ALL: &'static [Self] = &[Self::C16, Self::C256, Self::Gray, Self::Mono, Self::True];
    const NAMES: &'static [&'static str] = &["16", "256", "gray", "mono", "truecolor"];
    const SPELLINGS: &'static [(&'static str, Self)] = &[("grey", Self::Gray)];
}

impl Named for Passthrough {
    const ALL: &'static [Self] = &[Self::Detect, Self::None, Self::Tmux];
    const NAMES: &'static [&'static str] = &["detect", "none", "tmux"];
}

impl Named for FrontMatter {
    const ALL: &'static [Self] = &[Self::Table, Self::Code, Self::Hide, Self::Off];
    const NAMES: &'static [&'static str] = &["table", "code", "hide", "off"];
}

impl Named for HtmlLevel {
    const ALL: &'static [Self] = &[Self::Github, Self::All];
    const NAMES: &'static [&'static str] = &["github", "all"];
}

impl Named for HtmlTags {
    const ALL: &'static [Self] = &[Self::Dim, Self::Hide];
    const NAMES: &'static [&'static str] = &["dim", "hide"];
}

impl Named for LinkMarks {
    const ALL: &'static [Self] = &[Self::Off, Self::Document, Self::All];
    const NAMES: &'static [&'static str] = &LinkMarks::NAMES;
}

impl Named for Headings {
    const ALL: &'static [Self] = &[Self::Auto, Self::Sized, Self::Images, Self::Plain];
    const NAMES: &'static [&'static str] = &["auto", "sized", "images", "plain"];
}

impl Named for TableRows {
    const ALL: &'static [Self] = &[
        Self::Off,
        Self::Zebra,
        Self::Lines,
        Self::Indent,
        Self::Underline,
    ];
    const NAMES: &'static [&'static str] = &["off", "zebra", "lines", "indent", "underline"];
}

impl Named for RenderErrors {
    const ALL: &'static [Self] = &[Self::Inline, Self::Stderr, Self::Both];
    const NAMES: &'static [&'static str] = &["inline", "stderr", "both"];
}

impl Named for HiddenCharacters {
    const ALL: &'static [Self] = &[Self::Mark, Self::Keep];
    const NAMES: &'static [&'static str] = &["mark", "keep"];
}

impl Named for Bidi {
    const ALL: &'static [Self] = &[Self::On, Self::Off];
    const NAMES: &'static [&'static str] = &["on", "off"];
    const ALIASES: &'static [(&'static str, Self)] = &[("1", Self::On), ("0", Self::Off)];
}

impl Named for Wide {
    const ALL: &'static [Self] = &[Self::Wrap, Self::Scroll];
    const NAMES: &'static [&'static str] = &["wrap", "scroll"];
}

impl Named for crate::term::Mode {
    const ALL: &'static [Self] = &[
        Self::Auto,
        Self::Plain,
        Self::Ansi,
        Self::Kitty,
        Self::Sixel,
        Self::Blocks,
    ];
    const NAMES: &'static [&'static str] = &["auto", "plain", "ansi", "kitty", "sixel", "blocks"];
}

/// An on or off switch, such as `diagrams`.
impl Named for bool {
    const ALL: &'static [Self] = &[true, false];
    const NAMES: &'static [&'static str] = &["on", "off"];
    const ALIASES: &'static [(&'static str, Self)] = &[("1", true), ("0", false)];
}

impl Named for ImageMode {
    const ALL: &'static [Self] = &[Self::Auto, Self::On, Self::Off];
    const NAMES: &'static [&'static str] = &["auto", "on", "off"];
    const ALIASES: &'static [(&'static str, Self)] = &[("1", Self::On), ("0", Self::Off)];
}

/// `auto`, `on` or `off` in text, and in the file those or true or false,
/// which `images` took before it had `auto`.
impl Value for ImageMode {
    fn from_text(text: &str) -> Option<Self> {
        named_text(text)
    }

    fn shown(&self) -> String {
        self.name().to_owned()
    }

    fn expected() -> String {
        named_expected::<Self>()
    }

    fn from_file<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Written {
            Switch(bool),
            Name(String),
        }
        match Written::deserialize(deserializer)? {
            Written::Switch(true) => Ok(Self::On),
            Written::Switch(false) => Ok(Self::Off),
            Written::Name(name) => Self::named(&name).ok_or_else(|| {
                de::Error::custom(format!("one of {}, true or false", Self::NAMES.join(", ")))
            }),
        }
    }

    /// `KIRI_NO_IMAGES=1` is images off, `0` images on, and `auto` stays.
    fn inverted(self) -> Self {
        match self {
            Self::On => Self::Off,
            Self::Off => Self::On,
            Self::Auto => Self::Auto,
        }
    }
}

/// The environment variable a setting reads, and whether its value means
/// the opposite, as `KIRI_NO_IMAGES=1` means images off.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Env(Option<(&'static str, bool)>);

impl Env {
    /// The setting has no environment variable.
    pub const NONE: Self = Self(None);

    /// The variable `name`, with the setting's own values.
    pub const fn is(name: &'static str) -> Self {
        Self(Some((name, false)))
    }

    /// The variable `name`, whose switch means the opposite of the
    /// setting's.
    pub const fn not(name: &'static str) -> Self {
        Self(Some((name, true)))
    }

    /// The variable's name.
    pub const fn name(self) -> Option<&'static str> {
        match self.0 {
            Some((name, _)) => Some(name),
            None => None,
        }
    }

    /// Whether the variable's value means the opposite.
    pub const fn inverted(self) -> bool {
        matches!(self.0, Some((_, true)))
    }
}

/// A value a setting can have, as the command line and the environment
/// write it in text and as the configuration file writes it.
pub trait Value: Sized + Clone + PartialEq + 'static {
    /// The unit of the value's number, such as `MB`, which the doctor's table
    /// shows after the key; `None` where the value has none.
    const UNIT: Option<&'static str> = None;

    /// The value that `text` is, if it is one.
    fn from_text(text: &str) -> Option<Self>;

    /// The value as `from_text` reads it back, without its unit. The unset
    /// value of an `Option` is `terminal`, which no flag reads back.
    fn shown(&self) -> String;

    /// What the values are, for the warning about a wrong one: "one of" is
    /// not part of it, as in `always, auto, never, 1 or 0`.
    fn expected() -> String;

    /// The value in the configuration file, with serde's error when it is
    /// not one.
    fn from_file<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error>;

    /// The opposite value, for a variable that says the opposite. Only a
    /// switch has one.
    fn inverted(self) -> Self {
        self
    }

    /// Whether the value says the setting is left to its default, as a
    /// width of 0 leaves it to the terminal.
    fn is_unset(&self) -> bool {
        false
    }

    /// The value, unless it leaves the setting to its default.
    fn or_unset(self) -> Option<Self> {
        let unset = self.is_unset();
        (!unset).then_some(self)
    }
}

/// The value of a setting that takes text, such as `--width`, for the
/// command line's parser.
pub fn text<T: Value>(value: &str) -> Result<T, String> {
    T::from_text(value).ok_or_else(|| format!("give {}", T::expected()))
}

/// `Value` for a type with names, by its `Named` impl.
macro_rules! named_values {
    ($($type:ty),* $(,)?) => {
        $(impl Value for $type {
            fn from_text(text: &str) -> Option<Self> {
                named_text(text)
            }

            fn shown(&self) -> String {
                self.name().to_owned()
            }

            fn expected() -> String {
                named_expected::<Self>()
            }

            fn from_file<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                named_file(deserializer)
            }
        })*
    };
}

named_values!(
    Paging,
    SearchCase,
    Follow,
    FollowJump,
    InitialLoad,
    Toc,
    Passthrough,
    Depth,
    FrontMatter,
    Headings,
    TableRows,
    RenderErrors,
    HiddenCharacters,
    Bidi,
    Wide,
    HtmlLevel,
    HtmlTags,
    LinkMarks,
    crate::term::Mode,
);

/// The value of `T` that `text` names, or has an alias for.
fn named_text<T: Named>(text: &str) -> Option<T> {
    let alias = || {
        let mut aliases = T::ALIASES.iter();
        aliases
            .find(|(alias, _)| *alias == text)
            .map(|&(_, value)| value)
    };
    T::named(text).or_else(alias)
}

/// The names and the aliases of `T`'s values, as a list that ends in `or`.
fn named_expected<T: Named>() -> String {
    let aliases = T::ALIASES.iter().map(|&(alias, _)| alias);
    let names: Vec<&str> = T::NAMES.iter().copied().chain(aliases).collect();
    let (last, rest) = names.split_last().expect("a setting has values");
    format!("{} or {last}", rest.join(", "))
}

/// An on or off switch: `on` or `off`, or `1` or `0` in text, and true or
/// false in the file.
impl Value for bool {
    fn from_text(text: &str) -> Option<Self> {
        named_text(text)
    }

    fn shown(&self) -> String {
        self.name().to_owned()
    }

    fn expected() -> String {
        named_expected::<Self>()
    }

    fn from_file<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        bool::deserialize(deserializer)
    }

    fn inverted(self) -> Self {
        !self
    }
}

/// A setting that may stay unset, such as the width, which is the
/// terminal's unless given.
impl<T: Value> Value for Option<T> {
    const UNIT: Option<&'static str> = T::UNIT;

    fn from_text(text: &str) -> Option<Self> {
        T::from_text(text).map(T::or_unset)
    }

    fn shown(&self) -> String {
        match self {
            Some(value) => value.shown(),
            None => "terminal".to_owned(),
        }
    }

    fn expected() -> String {
        T::expected()
    }

    fn from_file<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = T::from_file(deserializer)?;
        Ok(value.or_unset())
    }
}

/// How many times an animation plays at most, where 0 is no limit.
impl Value for u32 {
    fn from_text(text: &str) -> Option<Self> {
        text.parse().ok()
    }

    fn shown(&self) -> String {
        self.to_string()
    }

    fn expected() -> String {
        "a whole number of plays, 0 for no limit".to_owned()
    }

    fn from_file<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        u32::deserialize(deserializer)
    }
}

/// A width in cells, where 0 is the terminal's own width.
impl Value for u16 {
    fn from_text(text: &str) -> Option<Self> {
        text.parse().ok()
    }

    fn shown(&self) -> String {
        self.to_string()
    }

    fn expected() -> String {
        "a whole number of cells".to_owned()
    }

    fn from_file<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        u16::deserialize(deserializer)
    }

    fn is_unset(&self) -> bool {
        *self == 0
    }
}

/// The largest image file kiri reads, in whole megabytes, from 1 to 100.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Megabytes(pub u64);

impl Value for Megabytes {
    const UNIT: Option<&'static str> = Some("MB");

    fn from_text(text: &str) -> Option<Self> {
        match text.parse() {
            Ok(megabytes @ 1..=100) => Some(Self(megabytes)),
            _ => None,
        }
    }

    fn shown(&self) -> String {
        self.0.to_string()
    }

    fn expected() -> String {
        "a whole number of MB from 1 to 100".to_owned()
    }

    fn from_file<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let megabytes = u64::deserialize(deserializer)?;
        Self::from_text(&megabytes.to_string())
            .ok_or_else(|| de::Error::custom(format!("max_image_size: give {}", Self::expected())))
    }
}

/// The heap limit of the worker that draws a PDF's pages, in whole
/// megabytes of 1 000 000 bytes, from 64 to 65536: the setting
/// `max_worker_heap`. Megabytes, like kiri's other memory settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WorkerHeap(pub u64);

impl WorkerHeap {
    /// The least and the most megabytes the setting takes.
    const RANGE: std::ops::RangeInclusive<u64> = 64..=65536;

    /// The limit in bytes, as the worker is given it.
    pub fn bytes(self) -> usize {
        usize::try_from(self.0)
            .unwrap_or(usize::MAX)
            .saturating_mul(MEGABYTE)
    }
}

impl Value for WorkerHeap {
    const UNIT: Option<&'static str> = Some("MB");

    fn from_text(text: &str) -> Option<Self> {
        let megabytes = text.parse().ok()?;
        Self::RANGE.contains(&megabytes).then_some(Self(megabytes))
    }

    fn shown(&self) -> String {
        self.0.to_string()
    }

    fn expected() -> String {
        "a whole number of MB from 64 to 65536".to_owned()
    }

    fn from_file<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let megabytes = u64::deserialize(deserializer)?;
        Self::from_text(&megabytes.to_string())
            .ok_or_else(|| de::Error::custom(format!("max_worker_heap: give {}", Self::expected())))
    }
}

/// A number of megabytes of 1 000 000 bytes of images the pager keeps, from
/// 16 to 4000: `image_memory`, what it keeps in the terminal, or with
/// `BUDGET`, `image_budget`, the decoded pictures it keeps in its own memory
/// ([`ImageBudget`]). The two differ in the name an error gives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ImageMemory<const BUDGET: bool = false>(pub u64);

/// The most decoded pictures the pager keeps in its own memory, in
/// megabytes: the setting `image_budget`.
pub type ImageBudget = ImageMemory<true>;

impl<const BUDGET: bool> ImageMemory<BUDGET> {
    /// The setting's name, as an error gives it.
    const KEY: &'static str = if BUDGET {
        "image_budget"
    } else {
        "image_memory"
    };

    /// The least and the most megabytes the setting takes.
    pub(crate) const RANGE: std::ops::RangeInclusive<u64> = 16..=4000;

    /// The value of `megabytes`, when it is within the range.
    fn of(megabytes: u64) -> Option<Self> {
        Self::RANGE.contains(&megabytes).then_some(Self(megabytes))
    }

    /// The size in bytes, as the pager gives the encoder it makes, or keeps
    /// its pictures within.
    pub fn bytes(self) -> usize {
        usize::try_from(self.0)
            .unwrap_or(usize::MAX)
            .saturating_mul(MEGABYTE)
    }
}

impl<const BUDGET: bool> Value for ImageMemory<BUDGET> {
    const UNIT: Option<&'static str> = Some("MB");

    fn from_text(text: &str) -> Option<Self> {
        text.parse().ok().and_then(Self::of)
    }

    fn shown(&self) -> String {
        self.0.to_string()
    }

    fn expected() -> String {
        let range = Self::RANGE;
        format!(
            "a whole number of MB from {} to {}",
            range.start(),
            range.end()
        )
    }

    fn from_file<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        // Whatever the file gives that is no whole number in the range, a
        // negative one among them, is named, not the parser's error.
        let memory = u64::deserialize(deserializer).ok().and_then(Self::of);
        memory.ok_or_else(|| de::Error::custom(format!("{}: give {}", Self::KEY, Self::expected())))
    }
}

/// How large reading mode shows its text and pictures, in whole percent
/// from 50 to 200: written as a number from 0.5 to 2, such as `1.25`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Zoom(pub u16);

impl Value for Zoom {
    const UNIT: Option<&'static str> = Some("×");

    fn from_text(text: &str) -> Option<Self> {
        Self::of(text.parse().ok()?)
    }

    fn shown(&self) -> String {
        (f64::from(self.0) / 100.0).to_string()
    }

    fn expected() -> String {
        "a number from 0.5 to 2".to_owned()
    }

    fn from_file<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        // A TOML integer is read as a float too: `zoom = 2`.
        let zoom = f64::deserialize(deserializer).ok().and_then(Self::of);
        zoom.ok_or_else(|| de::Error::custom(format!("zoom: give {}", Self::expected())))
    }
}

impl Zoom {
    /// The zoom of `factor`, rounded to whole percent, when that is within
    /// the range.
    fn of(factor: f64) -> Option<Self> {
        let percent = (factor * 100.0).round();
        let range = f64::from(*ZOOM_RANGE.start())..=f64::from(*ZOOM_RANGE.end());
        // NaN and infinity are in no range.
        range.contains(&percent).then_some(Self(percent as u16))
    }
}

/// A time in seconds: a positive number, with a fraction if need be.
impl Value for Duration {
    const UNIT: Option<&'static str> = Some("s");

    fn from_text(text: &str) -> Option<Self> {
        seconds(text.parse().ok()?)
    }

    fn shown(&self) -> String {
        self.as_secs_f64().to_string()
    }

    fn expected() -> String {
        "a positive number of seconds".to_owned()
    }

    fn from_file<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let seconds = f64::deserialize(deserializer).ok().and_then(seconds);
        let error = "timeout: give a positive number of seconds";
        seconds.ok_or_else(|| de::Error::custom(error))
    }
}

/// `seconds` as a duration, when it is a positive number of them that a
/// duration can hold.
fn seconds(seconds: f64) -> Option<Duration> {
    (seconds > 0.0)
        .then(|| Duration::try_from_secs_f64(seconds).ok())
        .flatten()
}

/// A `T` in the configuration file, for serde.
pub struct File<T>(pub T);

impl<'de, T: Value> Deserialize<'de> for File<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        T::from_file(deserializer).map(File)
    }
}

/// The value of a key that may be left out, for serde.
pub fn file_value<'de, D: Deserializer<'de>, T: Value>(
    deserializer: D,
) -> Result<Option<T>, D::Error> {
    T::from_file(deserializer).map(Some)
}

/// A value of `T` by its name, as serde reads an enum of unit variants.
fn named_file<'de, D: Deserializer<'de>, T: Named>(deserializer: D) -> Result<T, D::Error> {
    struct Visitor<T>(PhantomData<T>);

    impl<'de, T: Named> de::Visitor<'de> for Visitor<T> {
        type Value = T;

        fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
            f.write_str("one of ")?;
            f.write_str(&T::NAMES.join(", "))
        }

        fn visit_enum<A: EnumAccess<'de>>(self, data: A) -> Result<T, A::Error> {
            let (value, variant) = data.variant_seed(Name(PhantomData))?;
            variant.unit_variant()?;
            Ok(value)
        }
    }

    /// The name of the variant, which must be one of `T`'s.
    struct Name<T>(PhantomData<T>);

    impl<'de, T: Named> DeserializeSeed<'de> for Name<T> {
        type Value = T;

        fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<T, D::Error> {
            deserializer.deserialize_identifier(self)
        }
    }

    impl<'de, T: Named> de::Visitor<'de> for Name<T> {
        type Value = T;

        fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
            f.write_str("variant identifier")
        }

        fn visit_str<E: de::Error>(self, name: &str) -> Result<T, E> {
            T::named(name).ok_or_else(|| E::unknown_variant(name, T::NAMES))
        }
    }

    deserializer.deserialize_enum("", T::NAMES, Visitor(PhantomData))
}
