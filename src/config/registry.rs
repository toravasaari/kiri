//! The registry of settings, each declared once below with its
//! configuration-file key, what a change needs and its medium. The types
//! that hold the settings, and the rule that resolves them, are generated
//! from it, so that a new setting is a new entry and nothing else in this
//! module.
//!
//! The generated types are `Config` (what the configuration file sets),
//! `Options` (what the command line asks for), `Choices` (the choice and
//! where it comes from) and `Settings` (the values, with the theme loaded),
//! and `choose`. The environment's table of variables reads the registry
//! for the variables of the settings.
//!
//! A setting that the command line sets also needs its flag in the clap
//! definition in `src/cli.rs`, with the help of the flag taken from its
//! entry here, and a line in the function that fills `Options` from it.
//!
//! An entry also names the setting's scope.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::time::Duration;

use serde::Deserialize;
use serde::de::MapAccess;

use super::environment::Environment;
use super::file::Reader;
use super::resolve::{resolve, theme_source, variable};
use super::types::{
    Env, File, FrontMatter, ImageBudget, ImageMemory, Megabytes, Origin, Setting, ThemeSource,
    Value, WorkerHeap, Zoom, file_value,
};
use crate::present::ledger::{DEFAULT_IMAGE_BUDGET_MB, DEFAULT_IMAGE_MEMORY_MB};
use crate::session::settings::{
    Follow, FollowJump, ImageMode, InitialLoad, Paging, SearchCase, SettingChange, SettingEffect,
    Toc,
};
use crate::term::Mode;
use crate::typeset::caps::Depth;
use crate::typeset::images::page_links::LinkMarks;
use crate::typeset::inputs::{Bidi, Headings, HiddenCharacters, RenderErrors, TableRows};
use crate::typeset::parse::{HtmlLevel, HtmlTags};
use crate::typeset::reading::DEFAULT_ZOOM;
use crate::typeset::reading::page::Wide;
use crate::typeset::theme::{Paper, Theme};

/// What a setting changes on the screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg(test)]
pub enum Medium {
    /// Characters in cells.
    Cells,
    /// Pixels: images, and text that is drawn as one.
    Pixels,
    /// Both.
    Both,
}

/// Where a setting is useful, which decides the levels it belongs on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg(test)]
pub enum Scope {
    /// It matters without the pager too (`-P`): it has a flag, an
    /// environment variable and a key in the file.
    General,
    /// It is about how the pager works: it has a key in the file, and may
    /// have a flag and a variable too, as `follow` and `toc` do.
    Pager,
    /// It has a key in the file and nothing else: no flag and no variable,
    /// though it matters without the pager too.
    File,
}

/// One setting, as the registry declares it.
#[derive(Debug, Clone, Copy)]
pub struct Entry {
    /// The name of the setting in the code.
    pub field: &'static str,
    /// The key in the configuration file, with the table it is in, such as
    /// `diagrams.timeout`; `None` when the file cannot set it.
    pub key: Option<&'static str>,
    pub effect: SettingEffect,
    #[cfg(test)]
    pub medium: Medium,
    #[cfg(test)]
    pub scope: Scope,
    /// The command-line flag, in its long form.
    pub flag: Option<&'static str>,
    /// The help of the flag, as clap shows it: the first paragraph, which
    /// `-h` shows, then a blank line and the rest, which `--help` shows
    /// too. `None` where the setting has no flag.
    pub help: Option<&'static str>,
    /// The environment variable.
    pub env: Env,
}

/// One row of the doctor's table: a setting, its value as the flag and the
/// variable write it, the unit of the value's number and where the value
/// comes from.
#[derive(Debug, Clone)]
pub struct Row {
    pub entry: &'static Entry,
    pub value: String,
    pub unit: Option<&'static str>,
    pub origin: Origin,
}

impl Row {
    /// The row of `entry`, whose value and origin are `setting`'s.
    fn of<T: Value>(entry: &'static Entry, setting: &Setting<T>) -> Self {
        Self {
            entry,
            value: setting.value.shown(),
            unit: T::UNIT,
            origin: setting.origin,
        }
    }
}

/// Declares the settings, and generates what holds and resolves them.
macro_rules! settings {
    (
        // The keys of the file's top level, each resolved the same way.
        top {$(
            $(#[$tdoc:meta])*
            $tfield:ident: $ttype:ty = $tdefault:expr;
            key $tkey:literal, effect $teffect:ident,
            medium $tmedium:ident, scope $tscope:ident, flag $tflag:expr, help $thelp:expr, env $tenv:expr;
        )*}
        // The keys of the `[diagrams]` table.
        diagrams {$(
            $(#[$ddoc:meta])*
            $dfield:ident in $dkey:ident: $dtype:ty = $ddefault:expr;
            key $dfull:literal, effect $deffect:ident,
            medium $dmedium:ident, scope $dscope:ident, flag $dflag:expr, help $dhelp:expr, env $denv:expr;
        )*}
        // The keys of the `[markdown]` table.
        markdown {$(
            $(#[$mdoc:meta])*
            $mfield:ident in $mkey:ident: $mtype:ty = $mdefault:expr;
            key $mfull:literal, effect $meffect:ident,
            medium $mmedium:ident, scope $mscope:ident, flag $mflag:expr, help $mhelp:expr, env $menv:expr;
        )*}
        // The keys of the `[pdf]` table.
        pdf {$(
            $(#[$pdoc:meta])*
            $pfield:ident in $pkey:ident: $ptype:ty = $pdefault:expr;
            key $pfull:literal, effect $peffect:ident,
            medium $pmedium:ident, scope $pscope:ident, flag $pflag:expr, help $phelp:expr, env $penv:expr;
        )*}
        // The settings that are resolved by hand.
        special {$(
            $sfield:ident, key $skey:expr, effect $seffect:ident,
            medium $smedium:ident, scope $sscope:ident, flag $sflag:expr, help $shelp:expr, env $senv:expr;
        )*}
    ) => {
        /// The settings that are resolved by hand, which
        /// `Settings::differences` compares by hand too: a test changes
        /// each of them.
        #[cfg(test)]
        pub(crate) const SPECIAL: &[&str] = &[$(stringify!($sfield)),*];

        /// Every setting, in the order they are declared below.
        pub const SETTINGS: &[Entry] = &[
            $(Entry {
                field: stringify!($tfield),
                key: Some($tkey),
                effect: SettingEffect::$teffect,
                #[cfg(test)]
                medium: Medium::$tmedium,
                #[cfg(test)]
                scope: Scope::$tscope,
                flag: $tflag,
                help: $thelp,
                env: $tenv,
            },)*
            $(Entry {
                field: stringify!($dfield),
                key: Some($dfull),
                effect: SettingEffect::$deffect,
                #[cfg(test)]
                medium: Medium::$dmedium,
                #[cfg(test)]
                scope: Scope::$dscope,
                flag: $dflag,
                help: $dhelp,
                env: $denv,
            },)*
            $(Entry {
                field: stringify!($mfield),
                key: Some($mfull),
                effect: SettingEffect::$meffect,
                #[cfg(test)]
                medium: Medium::$mmedium,
                #[cfg(test)]
                scope: Scope::$mscope,
                flag: $mflag,
                help: $mhelp,
                env: $menv,
            },)*
            $(Entry {
                field: stringify!($pfield),
                key: Some($pfull),
                effect: SettingEffect::$peffect,
                #[cfg(test)]
                medium: Medium::$pmedium,
                #[cfg(test)]
                scope: Scope::$pscope,
                flag: $pflag,
                help: $phelp,
                env: $penv,
            },)*
            $(Entry {
                field: stringify!($sfield),
                key: $skey,
                effect: SettingEffect::$seffect,
                #[cfg(test)]
                medium: Medium::$smedium,
                #[cfg(test)]
                scope: Scope::$sscope,
                flag: $sflag,
                help: $shelp,
                env: $senv,
            },)*
        ];

        /// What the configuration file sets; `None` for what it leaves out.
        #[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
        #[serde(deny_unknown_fields)]
        pub struct Config {
            /// A theme file, relative to the configuration file's directory
            /// unless it starts with `~/`, the home directory.
            pub theme: Option<PathBuf>,
            $(
                $(#[$tdoc])*
                #[serde(default, deserialize_with = "file_value")]
                pub $tfield: Option<$ttype>,
            )*
            /// The `diagrams` key: a `[diagrams]` table of the settings for
            /// every diagram, beside a table for each language, such as
            /// `[diagrams.mermaid]`; or `true` or `false`, short for
            /// `enabled` in it.
            #[serde(default)]
            pub diagrams: DiagramsFile,
            /// The `[markdown]` table: how Markdown and the HTML in it is
            /// read.
            #[serde(default)]
            pub markdown: MarkdownFile,
            /// The `[pdf]` table: how a PDF is shown.
            #[serde(default)]
            pub pdf: PdfFile,
        }

        /// The `[markdown]` table of the configuration file.
        #[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
        #[serde(deny_unknown_fields)]
        pub struct MarkdownFile {
            $(
                $(#[$mdoc])*
                #[serde(default, deserialize_with = "file_value")]
                pub $mkey: Option<$mtype>,
            )*
        }

        /// The `[pdf]` table of the configuration file.
        #[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
        #[serde(deny_unknown_fields)]
        pub struct PdfFile {
            $(
                $(#[$pdoc])*
                #[serde(default, deserialize_with = "file_value")]
                pub $pkey: Option<$ptype>,
            )*
        }

        /// The `[diagrams]` table of the configuration file.
        #[derive(Debug, Clone, Default, PartialEq, Eq)]
        pub struct DiagramsFile {
            $(
                $(#[$ddoc])*
                pub $dkey: Option<$dtype>,
            )*
            /// The external command for each diagram language that has one,
            /// from `[diagrams.<language>]`: the program and its arguments,
            /// with `{input}`, `{output}`, `{theme}`, `{config}` and
            /// `{scale}` in them.
            pub commands: BTreeMap<String, Vec<String>>,
            /// The diagram languages whose program kiri is not to look for.
            pub no_search: BTreeSet<String>,
        }

        impl DiagramsFile {
            /// Reads the value of `key` from `map` when it is one of the
            /// table's own settings, not a language; tells whether it was.
            pub(super) fn read_key<'de, A: MapAccess<'de>>(
                &mut self,
                key: &str,
                map: &mut A,
            ) -> Result<bool, A::Error> {
                $(if key == stringify!($dkey) {
                    self.$dkey = Some(map.next_value::<File<$dtype>>()?.0);
                    return Ok(true);
                })*
                Ok(false)
            }
        }

        /// The keys of the `[diagrams]` table other than the languages.
        pub(super) const DIAGRAMS_KEYS: &[&str] = &[$(stringify!($dkey)),*];

        /// What the command line asks for, each with the flag it comes
        /// from; `None` where it leaves the choice to the environment and
        /// the configuration file.
        #[derive(Debug, Clone, Default, PartialEq, Eq)]
        pub struct Options {
            /// A theme: a file, or a name in the themes directory.
            pub theme: Option<Setting<PathBuf>>,
            $(
                $(#[$tdoc])*
                pub $tfield: Option<Setting<$ttype>>,
            )*
            $(
                $(#[$ddoc])*
                pub $dfield: Option<Setting<$dtype>>,
            )*
            $(
                $(#[$pdoc])*
                pub $pfield: Option<Setting<$ptype>>,
            )*
        }

        /// What the options, the environment and the configuration file
        /// choose, before the theme is loaded, with where each choice comes
        /// from.
        #[derive(Debug, Clone, PartialEq, Eq)]
        pub struct Choices {
            pub theme: Setting<ThemeSource>,
            $(
                $(#[$tdoc])*
                pub $tfield: Setting<$ttype>,
            )*
            $(
                $(#[$ddoc])*
                pub $dfield: Setting<$dtype>,
            )*
            $(
                $(#[$mdoc])*
                pub $mfield: Setting<$mtype>,
            )*
            $(
                $(#[$pdoc])*
                pub $pfield: Setting<$ptype>,
            )*
            /// The external command for each diagram language that has one,
            /// all from the configuration file.
            pub diagram_commands: BTreeMap<String, Vec<String>>,
            /// The diagram languages whose program kiri is not to look for,
            /// all from the configuration file.
            pub diagram_no_search: BTreeSet<String>,
            /// What the user should know about settings that were left out.
            pub warnings: Vec<crate::typeset::diagnostic::Diagnostic>,
        }

        /// What the options, the environment and the configuration file
        /// choose together.
        #[derive(Debug)]
        pub struct Settings {
            /// The theme, loaded, without margins if the options say so.
            pub theme: Theme,
            /// The paper, when the theme is `light` or `dark`, which also
            /// decides whether the background counts as dark.
            pub paper: Option<Paper>,
            $(
                $(#[$tdoc])*
                pub $tfield: $ttype,
            )*
            $(
                $(#[$ddoc])*
                pub $dfield: $dtype,
            )*
            $(
                $(#[$mdoc])*
                pub $mfield: $mtype,
            )*
            $(
                $(#[$pdoc])*
                pub $pfield: $ptype,
            )*
            /// The external command for each diagram language that has one.
            pub diagram_commands: BTreeMap<String, Vec<String>>,
            /// The diagram languages whose program kiri is not to look for.
            pub diagram_no_search: BTreeSet<String>,
        }

        impl Choices {
            /// The rows of the doctor's table for the settings of the
            /// file's top level and of its two tables, in the registry's
            /// order.
            pub fn rows(&self) -> Vec<Row> {
                SETTINGS
                    .iter()
                    .filter_map(|entry| match entry.field {
                        $(stringify!($tfield) => Some(Row::of(entry, &self.$tfield)),)*
                        $(stringify!($dfield) => Some(Row::of(entry, &self.$dfield)),)*
                        $(stringify!($mfield) => Some(Row::of(entry, &self.$mfield)),)*
                        $(stringify!($pfield) => Some(Row::of(entry, &self.$pfield)),)*
                        _ => None,
                    })
                    .collect()
            }

            /// The settings these choices make with `theme`, the theme they
            /// chose, loaded.
            pub fn with_theme(&self, theme: Theme) -> Settings {
                Settings {
                    theme: if self.margins.value {
                        theme
                    } else {
                        theme.without_margins()
                    },
                    paper: match self.theme.value {
                        ThemeSource::Paper(paper) => Some(paper),
                        _ => None,
                    },
                    $($tfield: self.$tfield.value.clone(),)*
                    $($dfield: self.$dfield.value.clone(),)*
                    $($mfield: self.$mfield.value.clone(),)*
                    $($pfield: self.$pfield.value.clone(),)*
                    diagram_commands: self.diagram_commands.clone(),
                    diagram_no_search: self.diagram_no_search.clone(),
                }
            }
        }

        impl Settings {
            /// The settings of `self` whose values differ from those of
            /// `other`, by key and with what a change of each needs, in the
            /// order of the registry. The theme counts as one setting, with
            /// its paper.
            pub fn differences(&self, other: &Settings) -> Vec<SettingChange> {
                let mut changed: Vec<&'static str> = Vec::new();
                $(if self.$tfield != other.$tfield {
                    changed.push(stringify!($tfield));
                })*
                $(if self.$dfield != other.$dfield {
                    changed.push(stringify!($dfield));
                })*
                $(if self.$mfield != other.$mfield {
                    changed.push(stringify!($mfield));
                })*
                $(if self.$pfield != other.$pfield {
                    changed.push(stringify!($pfield));
                })*
                // The margins are dropped from the theme when `margins` is
                // off, so a change of `margins` is not a change of the theme
                // chosen: the themes are compared as they are without them.
                let theme_differs = if self.margins != other.margins {
                    self.theme.clone().without_margins() != other.theme.clone().without_margins()
                } else {
                    self.theme != other.theme
                };
                if theme_differs || self.paper != other.paper {
                    changed.push("theme");
                }
                if self.diagram_commands != other.diagram_commands {
                    changed.push("diagram_commands");
                }
                if self.diagram_no_search != other.diagram_no_search {
                    changed.push("diagram_no_search");
                }
                SETTINGS
                    .iter()
                    .filter(|entry| changed.contains(&entry.field))
                    .map(|entry| SettingChange {
                        key: entry.key.unwrap_or(entry.field),
                        effect: entry.effect,
                    })
                    .collect()
            }
        }

        /// What `options`, `env` and `config` choose, without looking at
        /// the disk: no theme file or themes directory is there.
        pub fn choose(options: &Options, env: &Environment, config: &Config) -> Choices {
            choose_with(options, env, config, &Reader::none())
        }

        /// What `options`, `env` and `config` choose, with `reader` for
        /// what the theme's choice looks for on the disk.
        pub fn choose_with(
            options: &Options,
            env: &Environment,
            config: &Config,
            reader: &Reader,
        ) -> Choices {
            let mut warnings = Vec::new();
            let w = &mut warnings;
            Choices {
                theme: theme_source(options, env, config, reader),
                $($tfield: resolve(
                    options.$tfield.clone(),
                    variable(env, $tenv),
                    config.$tfield.clone(),
                    $tdefault,
                    w,
                ),)*
                $($dfield: resolve(
                    options.$dfield.clone(),
                    variable(env, $denv),
                    config.diagrams.$dkey.clone(),
                    $ddefault,
                    w,
                ),)*
                $($mfield: resolve(
                    None,
                    variable(env, $menv),
                    config.markdown.$mkey.clone(),
                    $mdefault,
                    w,
                ),)*
                $($pfield: resolve(
                    options.$pfield.clone(),
                    variable(env, $penv),
                    config.pdf.$pkey.clone(),
                    $pdefault,
                    w,
                ),)*
                diagram_commands: config.diagrams.commands.clone(),
                diagram_no_search: config.diagrams.no_search.clone(),
                warnings,
            }
        }
    };
}

settings! {
    top {
        /// Which terminal features to use.
        mode: Mode = Mode::Auto;
        key "mode", effect Display, medium Both, scope General,
        flag Some("--mode"), help Some("Which terminal features to use [default: auto]\n\n\
        Colours stay off when NO_COLOR is set."), env Env::is("KIRI_MODE");

        /// The colours the terminal shows, when not what it says.
        colors: Option<Depth> = None;
        key "colors", effect Display, medium Both, scope General,
        flag Some("--colors"), help Some("Colours the terminal shows: 16, 256, gray, mono or truecolor\n\n\
        Gray and mono are for pictures in block characters only. Unset, the terminal's own answers decide, as `colors` in the configuration file does."), env Env::is("KIRI_COLORS");

        /// The width in cells, when not the terminal's.
        width: Option<u16> = None;
        key "width", effect Layout, medium Cells, scope General,
        flag Some("--width"), help Some("Width in cells; defaults to the terminal width"), env Env::is("KIRI_WIDTH");

        /// The largest image file to read, in megabytes.
        max_image_size: Megabytes = Megabytes(10);
        key "max_image_size", effect Images, medium Pixels, scope General,
        flag Some("--max-image-size"), help Some("Largest image file to read, in megabytes [default: 10]\n\n\
        At most 100; larger images show their alt text."), env Env::is("KIRI_MAX_IMAGE_SIZE");

        /// The most image bytes the pager keeps in the terminal, in megabytes.
        image_memory: ImageMemory = ImageMemory(DEFAULT_IMAGE_MEMORY_MB);
        key "image_memory", effect Restart, medium Pixels, scope Pager,
        flag Some("--image-memory"), help Some("Image memory the pager keeps in the terminal, in MB [default: 128]\n\n\
        From 16 to 4000, in whole megabytes of 1 000 000 bytes. Past it, the pager \
        lets go of the images far from the view before the terminal drops the \
        oldest without reporting it; kitty and Ghostty keep about 320 MB for a screen, \
        so several kiri windows in one of them share it. Printing has no budget. \
        KIRI_IMAGE_MEMORY and the configuration file set it too."), env Env::is("KIRI_IMAGE_MEMORY");

        /// The most decoded pictures the pager keeps in its own memory, in megabytes.
        image_budget: ImageBudget = ImageMemory(DEFAULT_IMAGE_BUDGET_MB);
        key "image_budget", effect Restart, medium Pixels, scope Pager,
        flag Some("--image-budget"), help Some("Decoded pictures the pager keeps in kiri's memory, in MB [default: 256]\n\n\
        From 16 to 4000, in whole megabytes of 1 000 000 bytes. The pictures on the \
        screen are always kept, even when they alone take more. Past the budget the \
        pager lets go of the others, those shown longest ago first, and reads them \
        again when they come near. A picture counts once it is read; reading it \
        takes more for a moment. It counts decoded pictures, and the pictures made ready \
        to be sent to the terminal that are waiting to be sent, up to 32 MB of them, \
        and never more than an eighth of the budget. \
        It does not count the terminal's copies of them. \
        Printing has no budget. \
        KIRI_IMAGE_BUDGET and the configuration file set it too."), env Env::is("KIRI_IMAGE_BUDGET");

        /// The heap limit of the worker that draws a PDF's pages, in MB.
        max_worker_heap: WorkerHeap = WorkerHeap(2048);
        key "max_worker_heap", effect Restart, medium Pixels, scope Pager,
        flag None, help None, env Env::NONE;

        /// Whether the theme keeps its margins.
        margins: bool = true;
        key "margins", effect Layout, medium Cells, scope General,
        flag Some("--margins"), help Some("Keep the margins, whatever KIRI_MARGINS and the configuration set"), env Env::is("KIRI_MARGINS");

        /// Whether images are shown, or only their alt text.
        images: ImageMode = ImageMode::Auto;
        key "images", effect Images, medium Pixels, scope General,
        flag Some("--images"), help Some("Show images, whatever KIRI_NO_IMAGES and the configuration set\n\n\
        Diagrams are shown too, unless they are off. Behind tmux with sixel and no \
        keys to read, the setting auto prints alt text; this flag keeps the pictures."), env Env::not("KIRI_NO_IMAGES");

        /// When the document is shown in the pager.
        paging: Paging = Paging::default();
        key "paging", effect Restart, medium Cells, scope General,
        flag Some("--paging"), help Some("When to show the document in the pager\n\n\
        With auto, the pager opens when the output is a terminal and all the \
        files together, images and diagrams too, are longer than the window. \
        Standard input and --doctor are paged only with always."), env Env::is("KIRI_PAGING");

        /// How a search in the pager treats case.
        search_case: SearchCase = SearchCase::default();
        key "search_case", effect Paint, medium Cells, scope Pager,
        flag None, help None, env Env::NONE;

        /// Whether `B` paints the terminal's background one shade off, which kitty
        /// paints instead of showing its own background through.
        background_offset: bool = true;
        key "background_offset", effect Layout, medium Both, scope Pager,
        flag None, help None, env Env::NONE;

        /// Whether the pager follows a file, reading it again whenever it
        /// changes.
        follow: Follow = Follow::default();
        key "follow", effect Paint, medium Cells, scope Pager,
        flag Some("--follow"), help Some("Follow a lone file in the pager\n\n\
        With on, kiri reads the file again whenever it changes, with the \
        view kept where it is; with auto it also moves the view to a change; \
        off unless set. Following pages the file, however short, unless \
        paging is never. F goes from off to on to auto in the pager."), env Env::is("KIRI_FOLLOW");

        /// Which change auto-follow moves the view to.
        follow_jump: FollowJump = FollowJump::default();
        key "follow_jump", effect Paint, medium Cells, scope Pager,
        flag Some("--follow-jump"), help Some("Which change auto-follow moves the view to\n\n\
        When a reload changed the document in more than one place: first, \
        last or most (the one that takes the most rows); first unless set."), env Env::is("KIRI_FOLLOW_JUMP");

        /// Whether the contents bar shows when the pager opens.
        toc: Toc = Toc::Auto;
        key "toc", effect Restart, medium Cells, scope Pager,
        flag Some("--toc"), help Some("Whether the contents bar shows in the pager at the start\n\n\
        With auto, the bar shows when the document keeps 80 columns; with \
        on, when it keeps 40; with off, not until T or t opens it. Printing \
        never shows it. auto unless set."), env Env::is("KIRI_TOC");

        /// Whether moving the selection in the contents bar moves the
        /// document to the heading selected, with Esc going back.
        toc_preview: bool = false;
        key "toc_preview", effect Restart, medium Cells, scope Pager,
        flag None, help None, env Env::NONE;

        /// Whether the pager waits for the images before it opens.
        initial_load: InitialLoad = InitialLoad::default();
        key "initial_load", effect Restart, medium Pixels, scope Pager,
        flag Some("--initial-load"), help Some("Whether the pager waits for images before it shows the document\n\n\
        With wait, the document is shown once its images and diagrams have \
        loaded; with background, at once, with each image as it comes; wait \
        unless set. Only where the pager surely opens: with -p or -f, or \
        with paging on auto for a document longer than the window, each \
        image counted at three rows; otherwise kiri waits."), env Env::is("KIRI_INITIAL_LOAD");

        /// Whether kitty's graphics are wrapped for tmux.
        passthrough: super::types::Passthrough = super::types::Passthrough::default();
        key "passthrough", effect Display, medium Pixels, scope General,
        flag Some("--passthrough"), help Some("Whether kitty's images pass through tmux\n\n\
        With detect, kiri wraps them for tmux when it runs inside tmux and \
        turns on the pane's allow-passthrough, as `kitten icat` does; with \
        tmux, it wraps them always; with none, never; detect unless set."), env Env::is("KIRI_PASSTHROUGH");

        /// How front matter shows.
        front_matter: FrontMatter = FrontMatter::default();
        key "front_matter", effect Layout, medium Cells, scope General,
        flag Some("--front-matter"), help Some("How to show the front matter\n\n\
        Front matter is the metadata block at the start of a Markdown file. \
        The styles are table, code (a code block), hide, or off (read as \
        Markdown); table unless set."), env Env::is("KIRI_FRONT_MATTER");

        /// How top-level headings show.
        headings: Headings = Headings::default();
        key "headings", effect Layout, medium Both, scope General,
        flag Some("--headings"), help Some("How headings show\n\n\
        auto draws them large with text sizing, or as images where the \
        terminal has no text sizing; sized only with text sizing; images \
        always where images can be drawn; plain in one row; auto unless set."), env Env::is("KIRI_HEADINGS");

        /// How the rows of a table are told apart.
        table_rows: TableRows = TableRows::default();
        key "table_rows", effect Layout, medium Cells, scope General,
        flag Some("--table-rows"), help Some("Table row style\n\n\
        The styles are zebra (every second row shaded where the terminal's \
        colours are known), lines, indent (the lines after the first of a \
        wrapped value start two cells in), underline (each row's last line \
        underlined), or off; zebra unless set."), env Env::is("KIRI_TABLE_ROWS");

        /// Where kiri shows why a diagram could not be drawn.
        render_errors: RenderErrors = RenderErrors::default();
        key "render_errors", effect Images, medium Both, scope General,
        flag Some("--render-errors"), help Some("Where to show why a diagram could not be drawn\n\n\
        The places are inline (in the document, below its code), stderr (a \
        warning) or both; both unless set."), env Env::is("KIRI_RENDER_ERRORS");

        /// Whether a hidden character is shown as a mark or written as it is.
        hidden_characters: HiddenCharacters = HiddenCharacters::default();
        key "hidden_characters", effect Layout, medium Both, scope General,
        flag Some("--hidden-characters"), help Some("How characters that are hidden show\n\n\
        mark (a highlighted mark in their place, with a message below a code \
        block) or keep (written as they are); mark unless set."), env Env::is("KIRI_HIDDEN_CHARACTERS");

        /// Whether direction controls turn the text they are in.
        bidi: Bidi = Bidi::default();
        key "bidi", effect Layout, medium Both, scope General,
        flag Some("--bidi"), help Some("Whether direction controls reorder the text\n\n\
        on (the text between a control and its end is reordered) or off (it is not \
        reordered; with mark it shows a highlighted mark, with keep nothing); on unless set."), env Env::is("KIRI_BIDI");

        /// Whether the pager takes the mouse, to scroll on the wheel.
        mouse: bool = true;
        key "mouse", effect Display, medium Cells, scope Pager,
        flag Some("--mouse"), help Some("Let the pager take the mouse\n\n\
        Whatever KIRI_MOUSE and the configuration set."), env Env::is("KIRI_MOUSE");

        /// How many times an animation plays at most, once the reader has
        /// started it; 0 is no limit.
        animation_plays: u32 = 3;
        key "animation_plays", effect Paint, medium Pixels, scope Pager,
        flag None, help None, env Env::NONE;

        /// Whether reading mode is on: headings, paragraphs, lists and quotes
        /// are drawn as images, in the system's fonts.
        reading: bool = true;
        key "reading", effect Layout, medium Pixels, scope General,
        flag Some("--reading"), help Some("Experimental: text in a proportional font, as a browser shows it\n\n\
        Headings, paragraphs, lists and quotes are drawn as images, so their \
        text cannot be selected or copied. It needs a terminal that draws \
        images, such as kitty; elsewhere the document shows as text. The \
        option's name may still change. On unless turned off; KIRI_READING \
        and the configuration file set it too, and --no-reading turns it off."), env Env::is("KIRI_READING");

        /// What becomes of code blocks and tables wider than reading mode's
        /// area in the pager: wrapped to fit it, or scrolled sideways.
        wide: Wide = Wide::default();
        key "wide", effect Layout, medium Pixels, scope General,
        flag Some("--wide"), help Some("Experimental: wide code and tables wrap or scroll in reading mode\n\n\
        With wrap, a code block or table wider than reading mode's area \
        wraps to fit it; with scroll, it keeps its lines and words whole and \
        scrolls sideways in the pager, where W switches between the two. \
        Printing always wraps. wrap unless set; KIRI_WIDE and the \
        configuration file set it too. The option's name may still change."), env Env::is("KIRI_WIDE");

        /// How large reading mode shows its text and pictures, and a PDF its
        /// pages, as a factor from 0.5 to 2.
        zoom: Zoom = Zoom(DEFAULT_ZOOM);
        key "zoom", effect Layout, medium Pixels, scope General,
        flag Some("--zoom"), help Some("Size of text, pictures and PDF pages \
        [default: 1]\n\n\
        A factor from 0.5 to 2, such as 1.25. Reading mode's text and pictures grow or \
        shrink together, as a browser zooms a page; text mode follows the \
        terminal's font and does not change. At 1 a PDF page is its natural size, \
        and no page is wider than the window. In the pager z and Z change \
        the zoom until kiri exits. KIRI_ZOOM and the configuration file set \
        it too."), env Env::is("KIRI_ZOOM");

        /// Experimental: whether reading mode starts headings on whole
        /// terminal rows, so that a jump to one lands on it exactly.
        snap_to_rows: bool = false;
        key "snap_to_rows", effect Layout, medium Pixels, scope Pager,
        flag None, help None, env Env::is("KIRI_SNAP_TO_ROWS");

        /// With several files in the pager, whether the current file's name
        /// stays on the top row as the text scrolls.
        sticky_header: bool = false;
        key "sticky_header", effect Restart, medium Cells, scope Pager,
        flag None, help None, env Env::is("KIRI_STICKY_HEADER");
    }
    diagrams {
        /// Whether diagrams in code blocks are drawn, or shown as code:
        /// `enabled` in the `[diagrams]` table, or `diagrams` on its own.
        diagrams in enabled: bool = true;
        key "diagrams", effect Images, medium Pixels, scope General,
        flag Some("--diagrams"), help Some("Whether to draw diagrams and formulas\n\n\
        Diagrams in code blocks, such as Mermaid, and formulas: on (drawn as \
        images) or off (shown as code); on unless set."), env Env::is("KIRI_DIAGRAMS");

        /// How long an external command may take to draw one diagram.
        diagram_timeout in timeout: Duration = crate::diagrams::external::TIME_LIMIT;
        key "diagrams.timeout", effect Images, medium Pixels,
        scope General, flag Some("--diagram-timeout"), help Some("How long a program may take to draw one diagram, in seconds"), env Env::is("KIRI_DIAGRAM_TIMEOUT");

        /// Whether a diagram in colours for the other page, light or dark,
        /// lies on a panel.
        diagram_background_panel in background_panel: bool = true;
        key "diagrams.background_panel", effect Images,
        medium Pixels, scope General, flag Some("--diagram-panel"), help Some("Whether a diagram in the other page's colours lies on a panel\n\n\
        on or off; on unless set."), env Env::is("KIRI_DIAGRAM_BACKGROUND_PANEL");
    }
    markdown {
        /// The level of HTML in Markdown that is read: what GitHub shows, or
        /// all that kiri reads, `<u>`, `<center>` and task boxes as well.
        markdown_html in html: HtmlLevel = HtmlLevel::Github;
        key "markdown.html", effect Layout, medium Both, scope File,
        flag None, help None, env Env::NONE;

        /// What becomes of the tags of HTML that have no effect, such as
        /// unknown or broken ones: shown dim, or left out.
        markdown_html_tags in html_tags: HtmlTags = HtmlTags::Dim;
        key "markdown.html_tags", effect Layout, medium Both, scope File,
        flag None, help None, env Env::NONE;
    }
    pdf {
        /// How the links of a PDF are marked: none, the frames the PDF asks
        /// for, or a thin frame on every link. `A` changes it for the run.
        pdf_links in links: LinkMarks = LinkMarks::default();
        key "pdf.links", effect Layout, medium Pixels, scope General,
        flag Some("--pdf-links"), help Some("How the links of a PDF are marked\n\n\
        With off, no frame is drawn on a link; with document, the frames \
        the PDF asks for, as it asks for them; with all, a thin frame on \
        every link, blue for a web address and magenta for a page of the \
        document. A link that the PDF draws itself keeps that look with off too; \
        all draws its frame over it. document unless set. A to change it in \
        the pager."), env Env::is("KIRI_PDF_LINKS");
    }
    special {
        theme, key Some("theme"), effect Layout, medium Both,
        scope General, flag Some("--theme"), help Some("Theme file, or a theme's name\n\n\
        A name, such as dark, is NAME.toml in the themes directory, or the \
        built-in light or dark paper. It overrides KIRI_THEME and the \
        configuration file."), env Env::is("KIRI_THEME");
        diagram_commands, key Some("diagrams.<language>.command"), effect Images, medium Pixels, scope General, flag None, help None, env Env::NONE;
        diagram_no_search, key Some("diagrams.<language>.auto_detect"), effect Images, medium Pixels, scope General, flag None, help None, env Env::NONE;
    }
}

/// The text of the flag `flag`, from the setting that has it.
fn flag_text(flag: &str) -> &'static str {
    let entry = SETTINGS.iter().find(|entry| entry.flag == Some(flag));
    entry
        .and_then(|entry| entry.help)
        .unwrap_or_else(|| panic!("the registry has no help for {flag}"))
}

/// The summary of the help of `flag`, which `-h` shows.
pub fn help_text(flag: &str) -> &'static str {
    let text = flag_text(flag);
    text.split_once("\n\n").map_or(text, |(summary, _)| summary)
}

/// The whole help of `flag`, which `--help` shows, or `None` when the
/// summary is all of it.
pub fn long_help_text(flag: &str) -> Option<&'static str> {
    let text = flag_text(flag);
    text.contains("\n\n").then_some(text)
}
