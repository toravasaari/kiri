//! The command line: the clap definition of kiri's options, and what each
//! of them asks for, as `Options`, with the flag it comes from. Settings
//! are declared in `src/config/registry.rs`; the help of a setting's flag
//! is declared there too, with the setting.
//!
//! The clap `Cli` has the flags, which take their help from the settings
//! registry, and `options()` turns the flags into settings. `worker()`
//! reads the one option that clap does not see, which starts kiri's worker.

use std::ffi::OsString;
use std::io::Write;
use std::path::PathBuf;
use std::sync::LazyLock;
use std::time::Duration;

use clap::builder::{PossibleValue, PossibleValuesParser, TypedValueParser};
use clap::{ArgGroup, Command, Parser, ValueEnum};
use clap_complete::Shell as BuiltIn;
use kiri::config::{
    FrontMatter, ImageBudget, ImageMemory, Megabytes, Named, Options, Origin, Passthrough, Setting,
    Value, Zoom, help_text, long_help_text, text,
};
use kiri::frontend::{Failure, shown};
use kiri::session::settings::{Follow, FollowJump, ImageMode, InitialLoad, Paging, Toc};
use kiri::term::Mode;
use kiri::typeset::caps::Depth;
use kiri::typeset::hidden::disarmed;
use kiri::typeset::images::page_links::LinkMarks;
use kiri::typeset::input::Input;
use kiri::typeset::inputs::{Bidi, Headings, HiddenCharacters, RenderErrors, TableRows};
use kiri::typeset::reading::page::Wide;

// What the --list- options conflict with: the file and the other reports.
// Two of them at once are refused by their group, `list`. Plain comments:
// a doc comment above the derive would become the help's first line.
const LIST_CONFLICTS: &[&str] = &["files", "format", "doctor", "raw", "completions"];

/// Render a Markdown document, or show an image, in the terminal.
#[derive(Parser)]
#[command(
    // The program's name, not the package's: --version and the completion
    // scripts tell it.
    name = "kiri",
    version,
    // Longer lines are hard to read, also in a wide terminal.
    max_term_width = 100,
    after_help = "Images and diagrams are drawn only in terminals that support \
                  kitty's graphics protocol with Unicode placeholders, such as \
                  kitty 0.28 or later and Ghostty 1.0 or later; elsewhere images \
                  show their alt text and diagrams their code.",
    // One of the --list- options at a time.
    group(
        ArgGroup::new("list")
            .multiple(false)
            .args(["list_emojis", "list_code_themes", "list_formats", "list_languages"])
    )
)]
pub struct Cli {
    /// Markdown, text, CSV or TSV, an image, a Mermaid diagram, or a directory
    ///
    /// A Markdown file is rendered, a CSV or TSV file shown as a table, an
    /// image or a Mermaid diagram (.mmd) shown on its own, any other text
    /// file shown as it is, highlighted when kiri knows its language, and a
    /// directory shows its README.
    /// Several files are shown one after another, each under a header
    /// that names it; one that cannot be shown is reported, and the others
    /// are still shown.
    /// Without one, or with -, kiri reads standard input unless it is a
    /// terminal; - can be given only once.
    #[arg(value_name = "FILE")]
    pub files: Vec<PathBuf>,

    /// Show what kiri finds out about the terminal, for a bug report
    ///
    /// The report also shows which settings kiri uses. It is Markdown when
    /// written to a file.
    #[arg(long, conflicts_with_all = ["files", "format"])]
    pub doctor: bool,

    /// List the emoji shortcodes, such as :smile:
    ///
    /// A terminal shows them as a table; a pipe or a file gets one line per
    /// emoji.
    #[arg(long, conflicts_with_all = LIST_CONFLICTS)]
    pub list_emojis: bool,

    /// List the themes for code_theme_dark and code_theme_light
    ///
    /// A terminal shows them as a table; a pipe or a file gets one line per
    /// theme, with dark or light after it.
    #[arg(long, conflicts_with_all = LIST_CONFLICTS)]
    pub list_code_themes: bool,

    /// List the values of --format
    ///
    /// A terminal shows them as a table; a pipe or a file gets one line per
    /// format, with its phrase after it.
    #[arg(long, conflicts_with_all = LIST_CONFLICTS)]
    pub list_formats: bool,

    /// List the languages of code blocks, with their names
    ///
    /// A terminal shows them as a table; a pipe or a file gets one line per
    /// language, with its names and file extensions after it.
    #[arg(long, conflicts_with_all = LIST_CONFLICTS)]
    pub list_languages: bool,

    /// Write the shell completion script to standard output
    ///
    /// Install it for bash with eval "$(kiri --completions bash)" in
    /// ~/.bashrc, or save it as a file in the shell's completion directory.
    #[arg(long, value_name = "SHELL", conflicts_with_all = ["files", "format", "doctor", "raw"])]
    pub completions: Option<Completions>,

    /// With --doctor: the report as Markdown, also in a terminal
    ///
    /// The report then leaves out its sample, so it can be copied into a
    /// bug report.
    #[arg(long)]
    pub raw: bool,

    #[arg(help = FORMAT_SUMMARY, long_help = format_help(), long, value_parser = format)]
    pub format: Option<Input>,

    #[arg(help = help_text("--width"), long_help = long_help_text("--width"), long, value_parser = text::<u16>)]
    pub width: Option<u16>,

    #[arg(help = help_text("--mode"), long_help = long_help_text("--mode"), long, value_parser = named_with_help(mode_help))]
    pub mode: Option<Mode>,

    #[arg(help = help_text("--colors"), long_help = long_help_text("--colors"), long, value_parser = named::<Depth>(), value_name = "DEPTH")]
    pub colors: Option<Depth>,

    #[arg(help = help_text("--theme"), long_help = long_help_text("--theme"), long, conflicts_with_all = ["light", "dark"])]
    pub theme: Option<PathBuf>,

    /// A light page in greys, as --theme light
    ///
    /// Whatever the terminal's colours. Code gets colours for a light background.
    #[arg(long, conflicts_with = "dark")]
    pub light: bool,

    /// A dark page in greys, as --theme dark
    ///
    /// Whatever the terminal's colours. Code gets colours for a dark background.
    #[arg(long)]
    pub dark: bool,

    /// No margins, indents or padding, for copying text
    ///
    /// Leaves out the margins, heading indents and code block padding.
    #[arg(short = 'M', long)]
    pub no_margins: bool,

    #[arg(help = help_text("--margins"), long_help = long_help_text("--margins"), long, conflicts_with = "no_margins")]
    pub margins: bool,

    /// Show images as their alt text and diagrams as code
    ///
    /// Images are not read. An image or diagram file given on its own is
    /// still shown.
    #[arg(short = 'I', long)]
    pub no_images: bool,

    #[arg(help = help_text("--images"), long_help = long_help_text("--images"), long, conflicts_with = "no_images")]
    pub images: bool,

    #[arg(help = help_text("--paging"), long_help = long_help_text("--paging"), long, value_parser = named::<Paging>(), value_name = "WHEN", conflicts_with_all = ["pager", "no_pager"])]
    pub paging: Option<Paging>,

    /// Show the document in the pager: --paging=always.
    #[arg(short = 'p', conflicts_with = "no_pager")]
    pub pager: bool,

    /// Print the document without the pager: --paging=never.
    #[arg(short = 'P')]
    pub no_pager: bool,

    #[arg(help = help_text("--follow"), long_help = long_help_text("--follow"), long, value_parser = named::<Follow>(), value_name = "WHEN", conflicts_with_all = ["follow_on", "follow_auto", "follow_off"])]
    pub follow: Option<Follow>,

    /// Follow the file, in the pager: --follow=on.
    #[arg(short = 'f', conflicts_with_all = ["follow_auto", "follow_off"])]
    pub follow_on: bool,

    /// Follow the file and move to a change: --follow=auto.
    #[arg(long = "fa", conflicts_with = "follow_off")]
    pub follow_auto: bool,

    /// Do not follow the file: --follow=off.
    #[arg(short = 'F')]
    pub follow_off: bool,

    #[arg(help = help_text("--follow-jump"), long_help = long_help_text("--follow-jump"), long, value_parser = named::<FollowJump>(), value_name = "WHICH")]
    pub follow_jump: Option<FollowJump>,

    #[arg(help = help_text("--toc"), long_help = long_help_text("--toc"), long, value_parser = named::<Toc>(), value_name = "WHEN")]
    pub toc: Option<Toc>,

    #[arg(help = help_text("--pdf-links"), long_help = long_help_text("--pdf-links"), long, value_parser = named::<LinkMarks>(), value_name = "HOW")]
    pub pdf_links: Option<LinkMarks>,

    #[arg(help = help_text("--initial-load"), long_help = long_help_text("--initial-load"), long, value_parser = named::<InitialLoad>(), value_name = "HOW")]
    pub initial_load: Option<InitialLoad>,

    #[arg(help = help_text("--passthrough"), long_help = long_help_text("--passthrough"), long, value_parser = named::<Passthrough>(), value_name = "HOW")]
    pub passthrough: Option<Passthrough>,

    #[arg(help = help_text("--front-matter"), long_help = long_help_text("--front-matter"), long, value_parser = named::<FrontMatter>(), value_name = "STYLE")]
    pub front_matter: Option<FrontMatter>,

    #[arg(help = help_text("--headings"), long_help = long_help_text("--headings"), long, value_parser = named::<Headings>(), value_name = "HOW")]
    pub headings: Option<Headings>,

    #[arg(help = help_text("--table-rows"), long_help = long_help_text("--table-rows"), long, value_parser = named::<TableRows>(), value_name = "STYLE")]
    pub table_rows: Option<TableRows>,

    #[arg(help = help_text("--diagrams"), long_help = long_help_text("--diagrams"), long, value_parser = named::<bool>(), value_name = "SWITCH")]
    pub diagrams: Option<bool>,

    #[arg(help = help_text("--diagram-timeout"), long_help = long_help_text("--diagram-timeout"), long, value_parser = text::<Duration>, value_name = "SECS")]
    pub diagram_timeout: Option<Duration>,

    #[arg(help = help_text("--diagram-panel"), long_help = long_help_text("--diagram-panel"), long, value_parser = named::<bool>(), value_name = "SWITCH")]
    pub diagram_panel: Option<bool>,

    #[arg(help = help_text("--render-errors"), long_help = long_help_text("--render-errors"), long, value_parser = named::<RenderErrors>(), value_name = "WHERE")]
    pub render_errors: Option<RenderErrors>,

    #[arg(help = help_text("--hidden-characters"), long_help = long_help_text("--hidden-characters"), long, value_parser = named::<HiddenCharacters>(), value_name = "HOW")]
    pub hidden_characters: Option<HiddenCharacters>,

    #[arg(help = help_text("--bidi"), long_help = long_help_text("--bidi"), long, value_parser = named::<Bidi>(), value_name = "SWITCH")]
    pub bidi: Option<Bidi>,

    /// Leave the mouse to the terminal in the pager
    ///
    /// The pager takes the mouse unless set, so that the wheel scrolls it,
    /// also inside tmux. While it has the mouse, kitty selects text with
    /// Shift and the mouse.
    #[arg(long)]
    pub no_mouse: bool,

    #[arg(help = help_text("--mouse"), long_help = long_help_text("--mouse"), long, conflicts_with = "no_mouse")]
    pub mouse: bool,

    #[arg(help = help_text("--reading"), long_help = long_help_text("--reading"), long, conflicts_with = "no_reading")]
    pub reading: bool,

    /// Reading mode off, whatever KIRI_READING and the configuration set
    #[arg(long, conflicts_with = "reading")]
    pub no_reading: bool,

    #[arg(help = help_text("--wide"), long_help = long_help_text("--wide"), long, value_name = "HOW", value_parser = named::<Wide>())]
    pub wide: Option<Wide>,

    #[arg(help = help_text("--max-image-size"), long_help = long_help_text("--max-image-size"), long, value_name = "MB", value_parser = text::<Megabytes>)]
    pub max_image_size: Option<Megabytes>,

    #[arg(help = help_text("--image-memory"), long_help = long_help_text("--image-memory"), long, value_name = "MB", value_parser = text::<ImageMemory>)]
    pub image_memory: Option<ImageMemory>,

    #[arg(help = help_text("--image-budget"), long_help = long_help_text("--image-budget"), long, value_name = "MB", value_parser = text::<ImageBudget>)]
    pub image_budget: Option<ImageBudget>,

    #[arg(help = help_text("--zoom"), long_help = long_help_text("--zoom"), long, value_name = "FACTOR", value_parser = text::<Zoom>)]
    pub zoom: Option<Zoom>,
}

/// The shells `--completions` writes a script for.
#[derive(Clone, Copy, ValueEnum)]
pub enum Completions {
    Bash,
    Zsh,
    Fish,
    Elvish,
    Powershell,
    Nushell,
}

/// Writes the completion script of `command` for `shell` to `out`.
pub fn completions(
    command: &mut Command,
    shell: Completions,
    out: &mut dyn Write,
) -> Result<(), Failure> {
    let name = command.get_name().to_owned();
    // clap_complete panics when a write fails, as in a closed pipe, so the
    // script is written once; a closed pipe is no failure, as with a document.
    let mut script = Vec::new();
    match shell {
        Completions::Bash => clap_complete::generate(BuiltIn::Bash, command, name, &mut script),
        Completions::Zsh => clap_complete::generate(BuiltIn::Zsh, command, name, &mut script),
        Completions::Fish => clap_complete::generate(BuiltIn::Fish, command, name, &mut script),
        Completions::Elvish => clap_complete::generate(BuiltIn::Elvish, command, name, &mut script),
        Completions::Powershell => {
            clap_complete::generate(BuiltIn::PowerShell, command, name, &mut script)
        }
        Completions::Nushell => {
            clap_complete::generate(clap_complete_nushell::Nushell, command, name, &mut script)
        }
    }
    shown(out.write_all(&script).and_then(|()| out.flush()))
}

/// The arguments of kiri's worker, when `args`, kiri's own name first,
/// start it: `kiri --worker ARG…`, with the option first. It is no clap
/// option, so that neither the help nor a completion script shows it: kiri
/// starts its worker itself (docs/pdf.md).
pub fn worker(mut args: impl Iterator<Item = OsString>) -> Option<Vec<String>> {
    let _ = args.next();
    let worker = args.next()? == "--worker";
    worker.then(|| args.map(|arg| arg.to_string_lossy().into_owned()).collect())
}

/// The `--format` value.
fn format(value: &str) -> Result<Input, String> {
    kiri::typeset::input::format(value)
        .ok_or_else(|| format!("give {}, or {IMAGE_FORMATS}", format_names()))
}

/// The image formats that `--format` takes beyond the names of the table,
/// as help and errors say them.
const IMAGE_FORMATS: &str = "an image format such as svg, png or jpg";

/// The summary of `--format`, as the short help and the first line of the
/// long help say it.
const FORMAT_SUMMARY: &str = "What the file is, such as markdown, csv or png";

/// The `--format` names that help and errors list, comma-separated.
fn format_names() -> String {
    let names: Vec<&str> = kiri::typeset::input::listed()
        .map(|(name, _)| name)
        .collect();
    names.join(", ")
}

/// The long help of `--format`: its summary, then the names with their
/// phrases, which come from the table of formats.
fn format_help() -> &'static str {
    static HELP: LazyLock<String> = LazyLock::new(|| {
        let names: Vec<String> = kiri::typeset::input::listed()
            .map(|(name, phrase)| match phrase {
                Some(phrase) => format!("{name} ({phrase})"),
                None => name.to_owned(),
            })
            .collect();
        format!(
            "{FORMAT_SUMMARY}\n\n\
             The formats are {}, or {IMAGE_FORMATS}. By default its extension and \
             content decide.",
            names.join(", ")
        )
    });
    &HELP
}

/// A parser for the values of `T`, by their names.
fn named<T: Named + Send + Sync>() -> impl TypedValueParser<Value = T> {
    named_with_help(|_| None)
}

/// A parser for the values of `T`, by their names, with the help on each
/// value that `help` gives.
fn named_with_help<T: Named + Send + Sync>(
    help: fn(T) -> Option<&'static str>,
) -> impl TypedValueParser<Value = T> {
    // The other spellings (`grey`) are accepted, not shown.
    let values = (T::ALL.iter().zip(T::NAMES))
        .map(|(&value, &name)| PossibleValue::new(name).help(help(value)))
        .chain((T::SPELLINGS.iter()).map(|&(spelling, _)| PossibleValue::new(spelling).hide(true)));
    PossibleValuesParser::new(values).map(|name| T::named(&name).expect("a value's name"))
}

/// What `--help` tells of each mode.
fn mode_help(mode: Mode) -> Option<&'static str> {
    Some(match mode {
        Mode::Auto => "Ask the terminal; plain text in a pipe",
        Mode::Plain => "Text only, no escape sequences",
        Mode::Ansi => "Colours and attributes, no kitty extensions",
        Mode::Kitty => "All kitty features, without asking the terminal",
        Mode::Sixel => "Sixel images, whether or not the terminal lists sixel",
        Mode::Blocks => "Pictures in block characters, whatever the terminal reports",
    })
}

/// What the command line asks for, each with the flag it comes from.
pub fn options(cli: &Cli) -> Options {
    Options {
        width: flag(cli.width.map(Value::or_unset), "--width"),
        mode: flag(cli.mode, "--mode"),
        colors: flag(cli.colors.map(Value::or_unset), "--colors"),
        max_image_size: flag(cli.max_image_size, "--max-image-size"),
        image_memory: flag(cli.image_memory, "--image-memory"),
        image_budget: flag(cli.image_budget, "--image-budget"),
        diagram_timeout: flag(cli.diagram_timeout, "--diagram-timeout"),
        diagram_background_panel: flag(cli.diagram_panel, "--diagram-panel"),
        theme: (flag(cli.theme.clone(), "--theme"))
            .or(flag(cli.light.then(|| PathBuf::from("light")), "--light"))
            .or(flag(cli.dark.then(|| PathBuf::from("dark")), "--dark")),
        margins: (flag(cli.margins.then_some(true), "--margins"))
            .or(flag(cli.no_margins.then_some(false), "--no-margins")),
        images: (flag(cli.images.then_some(ImageMode::On), "--images"))
            .or(flag(cli.no_images.then_some(ImageMode::Off), "--no-images")),
        paging: (flag(cli.paging, "--paging"))
            .or(flag(cli.pager.then_some(Paging::Always), "-p"))
            .or(flag(cli.no_pager.then_some(Paging::Never), "-P")),
        follow: follow(cli),
        follow_jump: flag(cli.follow_jump, "--follow-jump"),
        toc: flag(cli.toc, "--toc"),
        pdf_links: flag(cli.pdf_links, "--pdf-links"),
        initial_load: flag(cli.initial_load, "--initial-load"),
        passthrough: flag(cli.passthrough, "--passthrough"),
        front_matter: flag(cli.front_matter, "--front-matter"),
        headings: flag(cli.headings, "--headings"),
        table_rows: flag(cli.table_rows, "--table-rows"),
        diagrams: flag(cli.diagrams, "--diagrams"),
        render_errors: flag(cli.render_errors, "--render-errors"),
        hidden_characters: flag(cli.hidden_characters, "--hidden-characters"),
        bidi: flag(cli.bidi, "--bidi"),
        mouse: (flag(cli.mouse.then_some(true), "--mouse"))
            .or(flag(cli.no_mouse.then_some(false), "--no-mouse")),
        reading: (flag(cli.reading.then_some(true), "--reading"))
            .or(flag(cli.no_reading.then_some(false), "--no-reading")),
        wide: flag(cli.wide, "--wide"),
        zoom: flag(cli.zoom, "--zoom"),
        ..Options::default()
    }
}

/// How the command line asks to follow the file, with the flag it comes
/// from.
pub fn follow(cli: &Cli) -> Option<Setting<Follow>> {
    (flag(cli.follow, "--follow"))
        .or(flag(cli.follow_on.then_some(Follow::On), "-f"))
        .or(flag(cli.follow_auto.then_some(Follow::Auto), "--fa"))
        .or(flag(cli.follow_off.then_some(Follow::Off), "-F"))
}

/// How the command line asks to follow the file, `Off` when it does not.
pub fn followed(cli: &Cli) -> Follow {
    follow(cli).map_or(Follow::Off, |follow| follow.value)
}

/// `value`, when the command line gives it, from the flag `name`: the
/// flag's long name, or its short one where it has no long one, as clap
/// does not tell which of them the user gave.
fn flag<T>(value: Option<T>, name: &'static str) -> Option<Setting<T>> {
    value.map(|value| Setting::new(value, Origin::Flag(name)))
}

/// Ends kiri as [`clap::Error::exit`] does, but shows the arguments that the
/// error quotes with no direction control or tag character, so that they cannot
/// turn the message. Help and the version quote none and are left to clap.
pub(crate) fn refuse(error: &clap::Error) -> ! {
    if !error.use_stderr() {
        error.exit();
    }
    // clap's own printing takes no text of ours. Its colours are escape
    // sequences, which stay, and `anstream` keeps or drops them as clap does.
    let shown = error.render().ansi().to_string();
    let _ = write!(anstream::stderr(), "{}", disarmed(&shown));
    std::process::exit(error.exit_code())
}

#[cfg(test)]
mod tests {
    use clap::error::ErrorKind;
    use kiri::config::{Choices, Config, Environment, Origin, Setting, choose};
    use kiri::session::settings::{Follow, InitialLoad, Paging};
    use kiri::typeset::input::Input;
    use kiri::typeset::reading::page::Wide;

    use super::*;

    fn worker_of(args: &[&str]) -> Option<Vec<String>> {
        worker(args.iter().map(OsString::from))
    }

    #[test]
    fn the_worker_starts_only_with_the_option_first() {
        assert_eq!(
            worker_of(&["kiri", "--worker", "1", "10"]),
            Some(vec!["1".into(), "10".into()])
        );
        assert_eq!(worker_of(&["kiri", "--worker"]), Some(vec![]));
        assert_eq!(worker_of(&["kiri", "a.md", "--worker", "1"]), None);
        assert_eq!(worker_of(&["kiri", "--worker=1"]), None);
        assert_eq!(worker_of(&["kiri"]), None);
    }

    /// `args` as the command line of kiri, parsed by clap.
    fn parse(args: &[&str]) -> Result<Cli, clap::Error> {
        Cli::try_parse_from(std::iter::once("kiri").chain(args.iter().copied()))
    }

    /// What `args` choose, with no environment variable and no
    /// configuration file.
    fn chosen(args: &[&str]) -> Choices {
        let cli = parse(args).expect("valid arguments");
        choose(&options(&cli), &Environment::default(), &Config::default())
    }

    #[test]
    fn each_flag_chooses_its_setting() {
        let choices = chosen(&["-p"]);
        assert_eq!(
            choices.paging,
            Setting::new(Paging::Always, Origin::Flag("-p"))
        );
        let choices = chosen(&["--paging", "always"]);
        assert_eq!(
            choices.paging,
            Setting::new(Paging::Always, Origin::Flag("--paging"))
        );
        let choices = chosen(&["--follow", "on"]);
        assert_eq!(
            choices.follow,
            Setting::new(Follow::On, Origin::Flag("--follow"))
        );
        let choices = chosen(&["-P"]);
        assert_eq!(
            choices.paging,
            Setting::new(Paging::Never, Origin::Flag("-P"))
        );
        let choices = chosen(&["-f"]);
        assert_eq!(choices.follow, Setting::new(Follow::On, Origin::Flag("-f")));
        let choices = chosen(&["--fa"]);
        assert_eq!(
            choices.follow,
            Setting::new(Follow::Auto, Origin::Flag("--fa"))
        );
        let choices = chosen(&["-F"]);
        assert_eq!(
            choices.follow,
            Setting::new(Follow::Off, Origin::Flag("-F"))
        );
        let choices = chosen(&["--no-mouse"]);
        assert_eq!(
            choices.mouse,
            Setting::new(false, Origin::Flag("--no-mouse"))
        );
        let choices = chosen(&["--initial-load", "background"]);
        assert_eq!(
            choices.initial_load,
            Setting::new(InitialLoad::Background, Origin::Flag("--initial-load"))
        );
        let choices = chosen(&["--no-images"]);
        assert_eq!(
            choices.images,
            Setting::new(
                kiri::session::settings::ImageMode::Off,
                Origin::Flag("--no-images")
            )
        );
        let choices = chosen(&["--wide", "scroll"]);
        assert_eq!(
            choices.wide,
            Setting::new(Wide::Scroll, Origin::Flag("--wide"))
        );
    }

    #[test]
    fn without_a_flag_the_defaults_stand() {
        let choices = chosen(&[]);
        assert_eq!(choices.paging, Setting::new(Paging::Auto, Origin::Default));
        assert_eq!(choices.follow, Setting::new(Follow::Off, Origin::Default));
        assert_eq!(choices.wide, Setting::new(Wide::Wrap, Origin::Default));
    }

    #[test]
    fn format_names_the_input_the_file_is() {
        let cli = parse(&["--format", "mermaid", "-"]).expect("valid arguments");
        assert_eq!(cli.format, Some(Input::Diagram("mermaid")));
    }

    #[test]
    fn format_help_lists_the_diagram_formats_from_the_table() {
        use clap::CommandFactory;
        let command = Cli::command();
        let arg = command
            .get_arguments()
            .find(|arg| arg.get_id() == "format")
            .expect("a --format argument");
        let help = arg.get_long_help().expect("a long help").to_string();
        assert!(help.contains("math (a formula shown on its own)"), "{help}");
    }

    #[test]
    fn follow_takes_on_off_or_auto_and_one_flag_of_them() {
        for value in ["yes", "Auto"] {
            let error = parse(&["--follow", value, "-"]).err().expect(value);
            assert_eq!(error.kind(), ErrorKind::InvalidValue, "{value}");
            let message = error.to_string();
            assert!(
                message.contains(&format!("invalid value '{value}'")),
                "{message}"
            );
        }
        for flags in [
            ["-f", "-F"],
            ["--fa", "-F"],
            ["-f", "--fa"],
            ["--fa", "--follow=on"],
        ] {
            let args = [flags[0], flags[1], "-"];
            let error = parse(&args).err().unwrap_or_else(|| panic!("{flags:?}"));
            assert_eq!(error.kind(), ErrorKind::ArgumentConflict, "{flags:?}");
        }
    }
}
