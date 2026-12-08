//! `kiri --doctor`: a report, in Markdown, of what kiri found out about the
//! terminal and which settings it uses.
//!
//! It searches `PATH` for the programs that draw diagrams through
//! `diagrams::find`.

use std::ffi::OsStr;
use std::fmt::Write;
use std::path::Path;

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use image::ImageFormat;

use crate::config::{AUTO_DETECT, Choices, Environment, Named, Origin, Passthrough, ThemeSource};
use crate::diagrams::find::{self, Choice, Search};
use crate::diagrams::{BuiltIn, Command, LANGUAGES};
use crate::present::chosen::Chosen;
use crate::present::tmux::Pane;
use crate::term::{CellSize, Detection, Mode};
use crate::typeset::caps::{Capabilities, Carrier, Depth, Graphics, Group, Playback};
use crate::typeset::color::Color;
use crate::typeset::facts;
use crate::typeset::images::size::DEFAULT_CELL;
use crate::typeset::size::TextSize;
use crate::typeset::theme::{Paper, Theme};

/// What the report tells.
#[derive(Debug)]
pub struct Facts<'a> {
    pub env: &'a Environment,
    pub detection: &'a Detection,
    pub choices: &'a Choices,
    /// The theme kiri uses: the default one when it could not be loaded.
    pub theme: &'a Theme,
    /// Why the configuration file could not be read.
    pub config_error: Option<String>,
    /// Why the theme could not be loaded.
    pub theme_error: Option<String>,
    pub output: Output,
}

/// Where the report goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Output {
    /// Rendered in a terminal.
    Rendered,
    /// As Markdown into a file or a pipe.
    Markdown,
    /// As Markdown without the sample, with `--raw`.
    Raw,
}

/// The test image in the sample: four coloured squares.
const TEST_IMAGE: &str = "<svg xmlns=\"http://www.w3.org/2000/svg\" \
    width=\"64\" height=\"64\">\
    <rect width=\"32\" height=\"32\" fill=\"#d33\"/>\
    <rect x=\"32\" width=\"32\" height=\"32\" fill=\"#3a3\"/>\
    <rect y=\"32\" width=\"32\" height=\"32\" fill=\"#36d\"/>\
    <rect x=\"32\" y=\"32\" width=\"32\" height=\"32\" fill=\"#eb3\"/>\
    </svg>";

/// The report on `facts`, as Markdown. Paths and values under the home
/// directory show it as `~`.
pub fn report(facts: &Facts) -> String {
    let mut out = String::new();
    // Writing to a String does not fail.
    let _ = write_report(facts, &mut out);
    out
}

fn write_report(facts: &Facts, out: &mut String) -> std::fmt::Result {
    let home_dir = crate::config::home_directory(facts.env);
    let home = Home(home_dir.as_deref().map(Path::as_os_str));
    writeln!(out, "# kiri doctor\n")?;
    writeln!(
        out,
        "kiri {}: terminal features and settings.\n",
        env!("CARGO_PKG_VERSION")
    )?;
    write_problems(facts, &home, out)?;
    write_terminal(facts, out)?;
    write_settings(facts, &home, out)?;
    write_files(facts, &home, out)?;
    writeln!(out, "## Image formats\n")?;
    writeln!(out, "{}\n", image_formats())?;
    write_diagrams(facts, &home, out)?;
    if facts.output != Output::Raw {
        write_sample(out)?;
    }
    if let Some(answers) = &facts.detection.answers {
        writeln!(out, "## Probe answers\n")?;
        writeln!(out, "```text\n{}\n```\n", escaped(answers))?;
    }
    if facts.output == Output::Rendered {
        writeln!(
            out,
            "Run `kiri --doctor --raw` to get this report as text for a bug \
             report."
        )?;
    }
    Ok(())
}

fn write_problems(facts: &Facts, home: &Home, out: &mut String) -> std::fmt::Result {
    let problems: Vec<String> = [&facts.config_error, &facts.theme_error]
        .into_iter()
        .flatten()
        .cloned()
        .chain(facts.choices.warnings.iter().map(ToString::to_string))
        .collect();
    if problems.is_empty() {
        return Ok(());
    }
    writeln!(out, "## Problems\n")?;
    for problem in &problems {
        // A problem starts with what it is about: the path of a file, or
        // the name of an environment variable. A longer error, such as one
        // that shows the line in the file, goes in a code block of its own.
        match problem.split_once(": ") {
            Some((path, error)) if error.contains('\n') => {
                writeln!(out, "- {}:\n\n  ```text", code(&home.hide(path)))?;
                for line in home.hide_in(error).trim_end().lines() {
                    writeln!(out, "  {line}")?;
                }
                writeln!(out, "  ```")?;
            }
            Some((path, error)) => {
                writeln!(out, "- {}: {}", code(&home.hide(path)), home.hide_in(error))?
            }
            None => writeln!(out, "- {}", home.hide_in(problem))?,
        }
    }
    writeln!(out)
}

/// Whether the mode asks the terminal; where it does, silence is no answer.
fn asks(facts: &Facts) -> bool {
    matches!(
        facts.choices.mode.value,
        Mode::Auto | Mode::Sixel | Mode::Blocks
    )
}

/// What the Terminal row says: the terminal's name, or why there is none,
/// and the `TERM` it set.
fn terminal_text(facts: &Facts) -> Result<String, std::fmt::Error> {
    let detection = facts.detection;
    let caps = &detection.caps;
    let mode = facts.choices.mode.value;
    let asks = asks(facts);
    let mut terminal = match &detection.answers {
        Some(_) => detection
            .terminal()
            .map_or_else(|| "unknown".into(), |name| code(&name)),
        None if !asks => format!("not asked in mode {}", mode.name()),
        None if detection.background => "not asked: kiri runs in the background".into(),
        None if caps.styling => "did not answer".into(),
        None => "none".into(),
    };
    // The terminal's answers gave no name; the environment may.
    if let Some(named) = &detection.named {
        let from_env = format!("{}, from the environment", code(named));
        match terminal.as_str() {
            "unknown" => terminal = from_env,
            "did not answer" => terminal = format!("did not answer; {from_env}"),
            _ => {}
        }
    }
    if let Some(term) = &facts.env.term {
        let term = format!("TERM={}", term.to_string_lossy());
        write!(terminal, ", {}", code(&term))?;
    }
    Ok(terminal)
}

fn write_terminal(facts: &Facts, out: &mut String) -> std::fmt::Result {
    let detection = facts.detection;
    let caps = &detection.caps;
    let yes_no = |yes| if yes { "yes" } else { "no" };
    let asks = asks(facts);
    writeln!(out, "## Terminal\n")?;
    writeln!(out, "| What | Found |\n|---|---|")?;
    let terminal = terminal_text(facts)?;
    row(out, &["Terminal", &terminal])?;
    if let Some(pane) = &detection.tmux {
        let how = facts.choices.passthrough.value;
        row(out, &["tmux", &tmux(pane, how)])?;
    }
    let window = match detection.window {
        Some(w) => format!(
            "{} × {} cells, {} × {} pixels",
            w.columns, w.rows, w.width, w.height
        ),
        None => "unknown".into(),
    };
    row(out, &["Window", &window])?;
    let cell = match detection.cell_size() {
        CellSize::Window(w, h) => format!("{w} × {h} pixels, from the window size"),
        CellSize::Terminal(w, h) => format!("{w} × {h} pixels, from the terminal"),
        CellSize::Unknown => format!(
            "unknown; images take {} × {} pixels",
            DEFAULT_CELL.0, DEFAULT_CELL.1
        ),
    };
    row(out, &["Cell size", &cell])?;
    let protocols = detection.protocols();
    let graphics = graphics_text(caps, protocols.as_deref().unwrap_or_default());
    row(out, &["Graphics", graphics])?;
    if let Graphics::Sixel(sixel) = &caps.graphics {
        let limits = format!(
            "up to {} pixels wide, {} colours",
            sixel.max_width, sixel.registers
        );
        row(out, &["Sixel limits", &limits])?;
    }
    let terminal = match &caps.graphics {
        Graphics::Kitty(kitty) => Some(&kitty.terminal),
        Graphics::Sixel(sixel) => Some(&sixel.terminal),
        Graphics::None | Graphics::Blocks(_) => None,
    };
    if let Some(terminal) = terminal {
        let protocol = match terminal {
            Some(terminal) => format!("{}, from {}", caps.graphics.name(), code(terminal)),
            None => format!("{}, the terminal tells no version", caps.graphics.name()),
        };
        row(out, &["Graphics protocol", &protocol])?;
    }
    let found = match protocols {
        Some(found) if found.is_empty() => "none".to_owned(),
        Some(found) => found.join(", "),
        None if asks && !detection.background && caps.styling => "did not answer".to_owned(),
        None => "not asked".to_owned(),
    };
    row(out, &["Image protocols found", &found])?;
    write_drawing(caps, facts.choices.mode.value == Mode::Blocks, out)?;
    row(out, &["Text sizing", yes_no(caps.text_sizing)])?;
    let colours = match (caps.styling, caps.color, caps.colours) {
        (false, _, _) => "none",
        (true, false, _) => "off: `NO_COLOR`",
        (true, true, Depth::True) => "24-bit",
        (true, true, Depth::C256) => "256 colours",
        (true, true, Depth::C16) => "16 colours",
        (true, true, Depth::Gray) => "grey",
        (true, true, Depth::Mono) => "black and white",
    };
    row(out, &["Colours", colours])?;
    let background = match caps.dark_background {
        Some(true) => "dark",
        Some(false) => "light",
        None => "unknown",
    };
    row(out, &["Background", background])?;
    let hyperlinks = match &detection.tmux {
        Some(pane) if !caps.hyperlinks && pane.hyperlinks == Some(false) => tmux_links(pane),
        _ => yes_no(caps.hyperlinks).into(),
    };
    row(out, &["Hyperlinks", &hyperlinks])?;
    row(out, &["Underline styles", yes_no(caps.styled_underlines)])?;
    writeln!(out)
}

/// The rows of how images are drawn and sent: whether the terminal plays
/// the animations, the adapter that sends the images and the carrier.
fn write_drawing(caps: &Capabilities, forced: bool, out: &mut String) -> std::fmt::Result {
    if let Graphics::Kitty(_) | Graphics::Sixel(_) | Graphics::Blocks(_) = &caps.graphics {
        let animations = match caps.playback {
            Playback::Terminal => "played by the terminal itself",
            Playback::Redraw => "not played by the terminal: kiri redraws the frames in the pager",
            Playback::None => "the first frame only",
        };
        row(out, &["Plays animations", animations])?;
    }
    row(out, &["Adapter", adapter_text(caps)])?;
    write_blocks(caps, forced, out)?;
    row(out, &["Carrier", &carrier_text(&caps.carrier)])
}

/// What the Adapter row says: the adapter that sends the images of `caps`,
/// or none where no image is drawn.
fn adapter_text(caps: &Capabilities) -> &'static str {
    if matches!(caps.graphics, Graphics::None) {
        return "none";
    }
    if !caps.draws_images() {
        return "none: images show their alt text";
    }
    match Chosen::for_terminal(caps) {
        Chosen::Kitty(_) => "kitty's graphics protocol: the terminal holds each image",
        Chosen::Sixel(_) => "sixel: each row is written with its pixels, and nothing is held",
        Chosen::Placed(_) => {
            "kitty's graphics protocol, placed row by row: the terminal holds each image"
        }
        Chosen::Blocks(_) => {
            "block characters: each row is written as characters in two colours, and nothing is held"
        }
    }
}

/// The rows of a picture in block characters: how they came to be drawn
/// (`forced` is `--mode blocks`), the characters the terminal is taken to
/// draw and why, and the colours the pictures are made in.
fn write_blocks(caps: &Capabilities, forced: bool, out: &mut String) -> std::fmt::Result {
    let Graphics::Blocks(blocks) = &caps.graphics else {
        return Ok(());
    };
    let chosen = match forced {
        true => "by `--mode blocks`",
        false => "automatically: no image protocol draws here",
    };
    row(out, &["Blocks chosen", chosen])?;
    let groups: Vec<&str> = (Group::ALL.iter())
        .filter(|group| blocks.set.has(**group))
        .map(|group| group.name())
        .collect();
    row(out, &["Block characters", &groups.join(", ")])?;
    let why = facts::block_why(blocks.terminal.as_deref());
    let why = match &blocks.terminal {
        Some(terminal) => format!("{}: {why}", code(terminal)),
        None => format!("the terminal told no name: {why}"),
    };
    row(out, &["Block characters, why", &why])?;
    let told_fg_bg = matches!(caps.foreground, Some(Color::Rgb(..)))
        && matches!(caps.background, Some(Color::Rgb(..)));
    let own = (caps.palette.iter()).all(|color| matches!(color, Some(Color::Rgb(..))));
    let colours = match blocks.colours {
        Depth::True => "24-bit",
        Depth::C256 => "256 colours, the nearest of the 256",
        Depth::C16 if own => "16 colours, the terminal's own",
        Depth::C16 => "16 colours, Tango's, as the terminal did not tell its own",
        Depth::Gray => "grey, the 256 palette's greys",
        Depth::Mono if told_fg_bg => "black and white, the terminal's own colours",
        Depth::Mono => "black and white, assumed colours, as the terminal did not tell its own",
    };
    row(out, &["Block colours", colours])
}

/// What the Carrier row says of what sits between kiri and the terminal.
/// Tmux is the only carrier that wraps graphics.
fn carrier_text(carrier: &Carrier) -> String {
    match (&carrier.name, carrier.wraps_graphics) {
        (None, false) => "none".into(),
        (Some(name), true) => format!("{}: graphics wrapped in its passthrough", code(name)),
        (None, true) => "tmux, which tells no version: graphics wrapped in its passthrough".into(),
        _ => "a carrier that passes no graphics".into(),
    }
}

/// What the Graphics row says of `caps`, given the image protocols the
/// terminal answered to.
fn graphics_text(caps: &Capabilities, protocols: &[&str]) -> &'static str {
    // Sixel wins over kitty's protocol only where kitty has no placeholders.
    let also_kitty = protocols.contains(&"kitty");
    match (&caps.graphics, caps.draws_images()) {
        (Graphics::None, _) => "no",
        (Graphics::Sixel(_), true) if caps.carrier.wraps_graphics => {
            "yes, sixel, drawn through tmux, in the pager: every image row is drawn as a slice \
             one cell high, at the pane's place; \
             tmux hooks tell kiri when the pane moves"
        }
        (Graphics::Sixel(_), true) if also_kitty => {
            "yes, sixel: every image row is drawn as a slice one cell high; the terminal also \
             has kitty's graphics protocol, but without Unicode placeholders"
        }
        (Graphics::Sixel(_), true) => {
            "yes, sixel: every image row is drawn as a slice one cell high"
        }
        (Graphics::Sixel(_), false)
            if caps.carrier.wraps_graphics && caps.carrier.place.is_none() =>
        {
            "sixel behind tmux, but the pane's place is unknown (a popup, tmux did not \
             tell, or the passthrough is forced): images show their alt text"
        }
        (Graphics::Sixel(_), false) => {
            "sixel, but the size of a cell is unknown: images show their alt text"
        }
        (Graphics::Blocks(_), true) => {
            "yes, block characters: every picture is drawn in coloured characters, \
             not as an image"
        }
        (Graphics::Blocks(_), false) => {
            "block characters, but colour is off (`NO_COLOR`): images show their alt text"
        }
        (Graphics::Kitty(_), true) if caps.places_images() => {
            "yes, kitty's protocol: every image row is placed directly over blank cells, \
             without Unicode placeholders"
        }
        (_, true) => "yes, with Unicode placeholders",
        (_, false) => "yes, without Unicode placeholders: images show their alt text",
    }
}

/// The row of the colour depth setting: the depth, or the terminal's own
/// answers when it is unset.
fn colours_row(facts: &Facts, home: &Home, out: &mut String) -> std::fmt::Result {
    let colors = &facts.choices.colors;
    let from = |origin| origin_text(origin, facts.env, home);
    match colors.value {
        Some(depth) => row(
            out,
            &["Colours setting", depth.name(), &from(colors.origin)],
        ),
        None => row(
            out,
            &["Colours setting", "terminal", &from(Origin::Default)],
        ),
    }
}

/// The rows of the settings of the images: the largest image file read, and
/// the memory the pager keeps for images in the terminal.
fn image_rows(facts: &Facts, home: &Home, out: &mut String) -> std::fmt::Result {
    let choices = facts.choices;
    let from = |origin| origin_text(origin, facts.env, home);
    let size = &choices.max_image_size;
    let mb = format!("{} MB", size.value.0);
    row(out, &["Largest image", &mb, &from(size.origin)])?;
    let memory = &choices.image_memory;
    let mb = format!("{} MB", memory.value.0);
    row(out, &["Image memory", &mb, &from(memory.origin)])
}

/// The rows of the settings of the pager's mouse and contents bar.
fn pager_rows(facts: &Facts, home: &Home, out: &mut String) -> std::fmt::Result {
    let choices = facts.choices;
    let from = |origin| origin_text(origin, facts.env, home);
    let mouse = &choices.mouse;
    row(out, &["Mouse", mouse.value.name(), &from(mouse.origin)])?;
    let toc = &choices.toc;
    row(out, &["Contents", toc.value.name(), &from(toc.origin)])?;
    let preview = &choices.toc_preview;
    let name = preview.value.name();
    row(out, &["Contents preview", name, &from(preview.origin)])?;
    let sticky = &choices.sticky_header;
    row(
        out,
        &["Sticky header", sticky.value.name(), &from(sticky.origin)],
    )
}

fn write_settings(facts: &Facts, home: &Home, out: &mut String) -> std::fmt::Result {
    let choices = facts.choices;
    let from = |origin| origin_text(origin, facts.env, home);
    writeln!(out, "## Settings\n")?;
    writeln!(out, "| Setting | Value | From |\n|---|---|---|")?;
    let mode = &choices.mode;
    row(out, &["Mode", mode.value.name(), &from(mode.origin)])?;
    let theme = match &choices.theme.value {
        ThemeSource::File(path) | ThemeSource::DefaultFile(path) => home.path(path),
        ThemeSource::Named { name, path } => format!("{} ({})", code(name), home.path(path)),
        ThemeSource::Unknown { name, .. } => format!("{} (unknown)", code(name)),
        ThemeSource::BuiltIn => "built-in".into(),
        ThemeSource::Paper(Paper::Light) => "light paper".into(),
        ThemeSource::Paper(Paper::Dark) => "dark paper".into(),
    };
    row(out, &["Theme", &theme, &from(choices.theme.origin)])?;
    let sizes = heading_sizes(facts.theme);
    // A theme that does not load leaves the default sizes.
    let origin = match facts.theme_error {
        Some(_) => Origin::Default,
        None => choices.theme.origin,
    };
    row(out, &["Heading sizes", &sizes, &from(origin)])?;
    let margins = &choices.margins;
    row(
        out,
        &["Margins", margins.value.name(), &from(margins.origin)],
    )?;
    let images = &choices.images;
    row(out, &["Images", images.value.name(), &from(images.origin)])?;
    let paging = &choices.paging;
    row(out, &["Paging", paging.value.name(), &from(paging.origin)])?;
    let follow = &choices.follow;
    row(out, &["Follow", follow.value.name(), &from(follow.origin)])?;
    let jump = &choices.follow_jump;
    row(out, &["Follow jump", jump.value.name(), &from(jump.origin)])?;
    let first = &choices.initial_load;
    row(
        out,
        &["Initial load", first.value.name(), &from(first.origin)],
    )?;
    let passthrough = &choices.passthrough;
    let how = passthrough.value.name();
    row(out, &["Passthrough", how, &from(passthrough.origin)])?;
    let search_case = &choices.search_case;
    let case = search_case.value.name();
    row(out, &["Search case", case, &from(search_case.origin)])?;
    let front_matter = &choices.front_matter;
    let style = front_matter.value.name();
    row(out, &["Front matter", style, &from(front_matter.origin)])?;
    let headings = &choices.headings;
    let how = headings.value.name();
    row(out, &["Headings", how, &from(headings.origin)])?;
    let rows = &choices.table_rows;
    let name = rows.value.name();
    row(out, &["Table rows", name, &from(rows.origin)])?;
    let diagrams = &choices.diagrams;
    let on = diagrams.value.name();
    row(out, &["Diagrams", on, &from(diagrams.origin)])?;
    let limit = &choices.diagram_timeout;
    let seconds = format!("{} s", limit.value.as_secs_f64());
    row(out, &["Diagram time limit", &seconds, &from(limit.origin)])?;
    let panel = &choices.diagram_background_panel;
    let on = panel.value.name();
    row(out, &["Diagram panels", on, &from(panel.origin)])?;
    let errors = &choices.render_errors;
    let name = errors.value.name();
    row(out, &["Render errors", name, &from(errors.origin)])?;
    pager_rows(facts, home, out)?;
    let reading = &choices.reading;
    row(
        out,
        &["Reading", reading.value.name(), &from(reading.origin)],
    )?;
    let plays = &choices.animation_plays;
    let value = plays.value.to_string();
    row(out, &["Animation plays", &value, &from(plays.origin)])?;
    let wide = &choices.wide;
    row(out, &["Wide", wide.value.name(), &from(wide.origin)])?;
    let zoom = &choices.zoom;
    row(
        out,
        &["Zoom", &format!("{} %", zoom.value.0), &from(zoom.origin)],
    )?;
    let snap = &choices.snap_to_rows;
    row(
        out,
        &["Snap to rows", snap.value.name(), &from(snap.origin)],
    )?;
    image_rows(facts, home, out)?;
    colours_row(facts, home, out)?;
    let given = choices.width.value.is_some() || choices.width.origin != Origin::Default;
    let width = match (given, facts.detection.window) {
        (true, _) => from(choices.width.origin),
        (false, Some(_)) => "terminal".to_owned(),
        (false, None) => from(Origin::Default),
    };
    // The layout's width, which `--width` may narrow; the Window row above
    // has the window's columns.
    let cells = format!("{} cells", facts.detection.caps.width);
    row(out, &["Width", &cells, &width])?;
    writeln!(out)
}

/// The sizes of h1 to h6 as times the normal size. A size the theme gave
/// that kiri rounded to draw it shows what was written and what is drawn,
/// such as `1.3 (drawn 1.27 = 2 · 7/11)`.
fn heading_sizes(theme: &Theme) -> String {
    let sizes: Vec<String> = (1..=6)
        .map(|level| {
            let heading = theme.heading(level);
            let drawn = decimal(heading.size);
            match (&heading.written_scale, heading.size.fraction()) {
                (Some(written), Some(fraction)) => format!(
                    "{written} (drawn {drawn} = {} · {}/{})",
                    heading.size.scale(),
                    fraction.numerator(),
                    fraction.denominator()
                ),
                (Some(written), None) => format!("{written} (drawn {drawn})"),
                (None, _) => drawn,
            }
        })
        .collect();
    sizes.join(", ")
}

/// `size` as a decimal with at most two places, such as `1.75` or `2`.
fn decimal(size: TextSize) -> String {
    let text = format!("{:.2}", size.value());
    text.trim_end_matches('0').trim_end_matches('.').to_owned()
}

fn write_files(facts: &Facts, home: &Home, out: &mut String) -> std::fmt::Result {
    writeln!(out, "## Files\n")?;
    writeln!(out, "| File | Path | From | Status |\n|---|---|---|---|")?;
    match crate::config::file(facts.env) {
        Some(file) => {
            let status = match (&facts.config_error, file.path.exists()) {
                (Some(_), _) => "not read",
                (None, true) => "read",
                (None, false) => "not found",
            };
            let path = home.path(&file.path);
            let from = origin_text(file.origin, facts.env, home);
            row(out, &["Configuration file", &path, &from, status])?;
        }
        None => row(
            out,
            &["Configuration file", "none: `HOME` is not set", "", ""],
        )?,
    }
    if let Some(dir) = crate::config::directory(facts.env) {
        let path = dir.value.join("theme.toml");
        let status = if path.exists() { "found" } else { "not found" };
        let from = origin_text(dir.origin, facts.env, home);
        row(out, &["Theme file", &home.path(&path), &from, status])?;
    }
    write_work_files(facts, home, out)?;
    writeln!(out)
}

/// Rows for where programs that draw diagrams keep their files: the
/// cache directory, and the temporary directory when that cannot be used.
fn write_work_files(facts: &Facts, home: &Home, out: &mut String) -> std::fmt::Result {
    use crate::diagrams::external::{LONGEST_WORK_DIR, Unusable, not_writable, unusable};

    const WORK_FILES: &str = "Diagram work files";
    let env = facts.env;
    let why = |problem: Unusable| match problem {
        Unusable::TooLong => format!("its path is longer than {LONGEST_WORK_DIR} bytes"),
        Unusable::NotADirectory(path) => format!("{} is not a directory", home.path(&path)),
        Unusable::NotWritable(path) => format!("{} cannot be written to", home.path(&path)),
    };
    match crate::config::cache_directory_setting(env) {
        Some(cache) => {
            let work = cache.value.join("diagrams");
            let from = origin_text(cache.origin, env, home);
            let Some(problem) = unusable(&work) else {
                return row(out, &[WORK_FILES, &home.path(&work), &from, "usable"]);
            };
            let status = format!("not usable: {}", why(problem));
            row(out, &[WORK_FILES, &home.path(&work), &from, &status])?;
        }
        None => row(out, &[WORK_FILES, "none: `HOME` is not set", "", ""])?,
    }
    let temp = crate::config::temp_directory_setting(env);
    let from = origin_text(temp.origin, env, home);
    let temp = temp.value;
    let status = match not_writable(&temp) {
        None => "usable".to_owned(),
        Some(problem) => format!("not usable: {}", why(problem)),
    };
    row(out, &[WORK_FILES, &home.path(&temp), &from, &status])
}

/// The renderers for each diagram language: the built-in one and the
/// external command, a row for each.
fn write_diagrams(facts: &Facts, home: &Home, out: &mut String) -> std::fmt::Result {
    let on = facts.choices.diagrams.value;
    let search = Search::new(facts.env);
    writeln!(out, "## Diagrams\n")?;
    writeln!(out, "| Language | Renderer | Status |\n|---|---|---|")?;
    for language in LANGUAGES.iter().map(|language| language.name) {
        let choices = facts.choices;
        let configured = &choices.diagram_commands;
        let choice = find::choose(language, configured, &choices.diagram_no_search, &search);
        let command = |found: &str, command: &Command| {
            format!(
                "command {found}: {}",
                code(&home.hide_in(&command.argv.join(" ")))
            )
        };
        let (external, used) = match &choice {
            Choice::Configured(argv) => (command("configured", argv), true),
            Choice::Found(argv) => (command("found", argv), true),
            Choice::NotFound(program) => (format!("command: {} not found", code(program)), false),
            Choice::NotLookedFor(program) => {
                let off = code(&format!("{AUTO_DETECT} = false"));
                (
                    format!("command: {} not looked for: {off}", code(program)),
                    false,
                )
            }
            Choice::None => ("command: none configured".to_owned(), false),
        };
        let (built_in, status) = match BuiltIn::version(language) {
            Some(version) if used => (
                format!("built-in: {version}"),
                "not used: a command is configured",
            ),
            Some(version) if on => (format!("built-in: {version}"), "used"),
            Some(version) => (format!("built-in: {version}"), "not used: diagrams are off"),
            None => ("built-in".to_owned(), "not in this build"),
        };
        row(out, &[&code(language), &built_in, status])?;
        let status = match (used, on) {
            (true, true) => "used",
            (true, false) => "not used: diagrams are off",
            (false, _) => "not used",
        };
        row(out, &[&code(language), &external, status])?;
    }
    writeln!(out)
}

/// A sample of what kiri renders, with a test image as a `data:` URL so
/// that the report needs no file of its own.
fn write_sample(out: &mut String) -> std::fmt::Result {
    let image = BASE64.encode(TEST_IMAGE);
    writeln!(out, "## Sample\n")?;
    writeln!(out, "### A third-level heading\n")?;
    writeln!(
        out,
        "Text in **bold**, *italics* and `code`, with a \
         [link](https://example.com/).\n"
    )?;
    writeln!(
        out,
        "| Left | Centre | Right |\n|:-----|:------:|------:|\n| one | two | three |\n"
    )?;
    writeln!(
        out,
        "```rust\nfn main() {{\n    println!(\"kiri\");\n}}\n```\n"
    )?;
    writeln!(
        out,
        "![A test image: four coloured squares](data:image/svg+xml;base64,{image})\n"
    )
}

/// The image formats this build decodes, in alphabetical order.
fn image_formats() -> String {
    let mut names: Vec<String> = ImageFormat::all()
        .filter(ImageFormat::reading_enabled)
        .map(|format| match format {
            ImageFormat::WebP => "WebP".into(),
            format => format!("{format:?}").to_uppercase(),
        })
        .collect();
    names.sort_by_key(|name| name.to_lowercase());
    let last = names.pop().unwrap_or_default();
    format!("{}, {last} and SVG.", names.join(", "))
}

/// Where a setting comes from, in words; an environment variable with its
/// value.
fn origin_text(origin: Origin, env: &Environment, home: &Home) -> String {
    match origin {
        Origin::Default => "default".into(),
        Origin::File => "configuration file".into(),
        Origin::Environment(name) => match env.get(name) {
            Some(value) => code(&format!("{name}={}", home.hide(&value.to_string_lossy()))),
            None => code(name),
        },
        Origin::Flag(flag) => format!("`{flag}`"),
    }
}

/// The home directory, which the report shows as `~` so that it does not
/// tell the user's name.
struct Home<'a>(Option<&'a OsStr>);

impl Home<'_> {
    /// The path `text` with the home directory at its start as `~`.
    fn hide(&self, text: &str) -> String {
        let home = self.0.map(Path::new).filter(|home| home.parent().is_some());
        match home.and_then(|home| Path::new(text).strip_prefix(home).ok()) {
            Some(rest) if rest.as_os_str().is_empty() => "~".into(),
            Some(rest) => format!("~/{}", rest.to_string_lossy()),
            None => text.to_owned(),
        }
    }

    /// `text` with the home directory as `~` wherever a path starts with
    /// it: after the start, a space, a quote or a bracket, and before a
    /// `/` or the end of the path.
    fn hide_in(&self, text: &str) -> String {
        let Some(home) = self
            .0
            .map(Path::new)
            .filter(|home| home.parent().is_some())
            .and_then(|home| home.to_str())
        else {
            return text.to_owned();
        };
        let home = home.trim_end_matches('/');
        let ends_path = |c: char| !(c.is_alphanumeric() || matches!(c, '.' | '_' | '-'));
        let mut out = String::new();
        let mut rest = text;
        // The character of `text` before `rest`, which a match at the start
        // of `rest` follows.
        let mut previous = None;
        while let Some(at) = rest.find(home) {
            let (before, after) = (&rest[..at], &rest[at + home.len()..]);
            let starts = before
                .chars()
                .next_back()
                .or(previous)
                .is_none_or(|c| c.is_whitespace() || "\"'`([{=:".contains(c));
            let ends = after.chars().next().is_none_or(ends_path);
            out.push_str(before);
            out.push_str(if starts && ends { "~" } else { home });
            previous = home.chars().next_back();
            rest = after;
        }
        out.push_str(rest);
        out
    }

    /// `path` as code, with the home directory as `~`.
    fn path(&self, path: &Path) -> String {
        code(&self.hide(&path.to_string_lossy()))
    }
}

/// A table row of `cells`. A `|` in a cell, also in code, is escaped so
/// that it does not end the cell.
/// What kiri learnt about the tmux pane it wraps graphics for, with the
/// passthrough setting `how`.
fn tmux(pane: &Pane, how: Passthrough) -> String {
    let mut found = match &pane.client {
        Some(client) => format!("passthrough for {}", code(client)),
        None => "passthrough".into(),
    };
    match (&pane.passthrough, how) {
        (None, Passthrough::Tmux) => found += "; tmux not asked, as passthrough is `tmux`",
        (None, _) if pane.client.is_none() => found += "; tmux did not answer",
        (None, _) => found += ", allow-passthrough unknown",
        _ if pane.turned_on => found += ", allow-passthrough `on`, turned on by kiri",
        (Some(value), _) if value == "off" => {
            found += ", allow-passthrough `off`: images cannot pass";
        }
        (Some(value), _) => found += &format!(", allow-passthrough {}", code(value)),
    }
    // Whether images come back matters only where they can pass.
    let passes = pane.turned_on
        || pane
            .passthrough
            .as_ref()
            .is_some_and(|value| value != "off");
    if passes {
        found += match pane.focus_events {
            Some(true) => ", focus-events `on`",
            Some(false) => {
                ", focus-events `off`: images come back after a window switch only \
                 with `set -g focus-events on` in tmux.conf, or with Ctrl+L"
            }
            None => ", focus-events unknown",
        };
    }
    // Unknown is said only where tmux was asked.
    let asked = pane.client.is_some() || pane.passthrough.is_some();
    match pane.place {
        Some(place) => found += &format!(", pane at row {}, column {}", place.row, place.column),
        None if asked => found += ", pane's place unknown",
        None => {}
    }
    found
}

/// The Hyperlinks row when tmux does not pass links on: the line for
/// tmux.conf that lets it, with the terminal's name when tmux told it.
/// tmux gives a client its terminal features when it attaches, so the
/// line counts only for a client that attaches after tmux has read it.
fn tmux_links(pane: &Pane) -> String {
    let line = |name: &str| code(&format!("set -as terminal-features ',{name}:hyperlinks'"));
    let then = "then reload tmux.conf, detach and attach again";
    match &pane.term_name {
        Some(name) => format!(
            "no: tmux does not pass them on; {} in tmux.conf lets it; {then}",
            line(name)
        ),
        None => format!(
            "no: tmux does not pass them on; {} in tmux.conf, with the `TERM` of \
             the terminal outside tmux, lets it; {then}",
            line("TERM")
        ),
    }
}

fn row(out: &mut String, cells: &[&str]) -> std::fmt::Result {
    for cell in cells {
        write!(out, "| {} ", cell.replace('|', "\\|"))?;
    }
    writeln!(out, "|")
}

/// `text` as a code span: between more backticks than it has in a row, and
/// with spaces inside them when it starts or ends with one. Control
/// characters show as `\xNN`.
fn code(text: &str) -> String {
    let text = printable(text);
    let longest = text.split(|c| c != '`').map(str::len).max().unwrap_or(0);
    let fence = "`".repeat(longest + 1);
    let pad = if text.starts_with('`') || text.ends_with('`') {
        " "
    } else {
        ""
    };
    format!("{fence}{pad}{text}{pad}{fence}")
}

/// `text` with control characters, such as a tab or a newline, as `\xNN`,
/// so that they cannot break the Markdown they are in.
fn printable(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        match c {
            c if c.is_control() => out.push_str(&format!("\\x{:02x}", u32::from(c))),
            c => out.push(c),
        }
    }
    out
}

/// The terminal's answers with ESC as `\e`, a backslash as `\\` and other
/// bytes that are not printable ASCII, or a backtick, as `\xNN`.
fn escaped(answers: &[u8]) -> String {
    let mut out = String::new();
    for &byte in answers {
        match byte {
            0x1b => out.push_str("\\e"),
            b'\\' => out.push_str("\\\\"),
            b'`' => out.push_str("\\x60"),
            b' '..=b'~' => out.push(char::from(byte)),
            _ => out.push_str(&format!("\\x{byte:02x}")),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::typeset::caps::{BlockGraphics, Set};

    /// kitty's protocol placed directly, as for zellij.
    fn placed() -> Capabilities {
        Capabilities {
            graphics: Graphics::kitty_placed(),
            playback: Playback::None,
            ..Capabilities::kitty(80)
        }
    }

    #[test]
    fn the_adapter_row_says_images_are_placed_row_by_row() {
        assert_eq!(
            adapter_text(&placed()),
            "kitty's graphics protocol, placed row by row: the terminal holds each image"
        );
        // Placeholders are told apart from it.
        assert_eq!(
            adapter_text(&Capabilities::kitty(80)),
            "kitty's graphics protocol: the terminal holds each image"
        );
    }

    #[test]
    fn the_graphics_row_says_images_are_placed_without_placeholders() {
        let text = graphics_text(&placed(), &["kitty"]);
        assert!(text.starts_with("yes, "), "{text}");
        assert!(text.contains("placed directly"), "{text}");
        assert!(text.contains("without Unicode placeholders"), "{text}");
        assert_eq!(
            graphics_text(&Capabilities::kitty(80), &["kitty"]),
            "yes, with Unicode placeholders"
        );
    }

    #[test]
    fn the_adapter_row_and_the_block_rows_say_what_blocks_are_drawn_with() {
        assert!(adapter_text(&Capabilities::blocks(80)).starts_with("block characters"));
        let rows = |caps: &Capabilities| {
            let mut out = String::new();
            write_blocks(caps, false, &mut out).unwrap();
            out
        };
        let all = rows(&Capabilities::blocks(80));
        assert!(
            all.contains(
                "| Block characters | half blocks, quadrants, eighths, sextants, wedges, octants |"
            ),
            "{all}"
        );
        assert!(all.contains("| Block colours | 24-bit |"), "{all}");
        let safe = Capabilities {
            graphics: Graphics::Blocks(BlockGraphics {
                set: Set::of(&[Group::Half, Group::Quad]),
                colours: Depth::C16,
                terminal: None,
            }),
            ..Capabilities::blocks(80)
        };
        let text = rows(&safe);
        assert!(
            text.contains("| Block characters | half blocks, quadrants |"),
            "{text}"
        );
        assert!(
            text.contains("| Block colours | 16 colours, Tango's, as the terminal did not tell"),
            "{text}"
        );
        let told = Capabilities {
            palette: [Some(Color::Rgb(1, 2, 3)); 16],
            ..safe
        };
        assert!(
            rows(&told).contains("| Block colours | 16 colours, the terminal's own |"),
            "{text}"
        );
        for (depth, text) in [
            (
                Depth::Gray,
                "| Block colours | grey, the 256 palette's greys |",
            ),
            (
                Depth::Mono,
                "| Block colours | black and white, assumed colours, as the terminal did not tell its own |",
            ),
        ] {
            let caps = Capabilities {
                graphics: Graphics::Blocks(BlockGraphics::for_terminal(depth, None)),
                ..Capabilities::blocks(80)
            };
            let text_of = rows(&caps);
            assert!(text_of.contains(text), "{text_of}");
        }
        // Nothing else has these rows.
        assert_eq!(rows(&Capabilities::kitty(80)), "");
    }

    fn hide(home: &str, text: &str) -> String {
        Home(Some(OsStr::new(home))).hide(text)
    }

    #[test]
    fn hides_the_home_directory_at_the_start_of_a_path() {
        assert_eq!(hide("/home/u", "/home/u/.config/kiri"), "~/.config/kiri");
        assert_eq!(hide("/home/u/", "/home/u/.config/kiri"), "~/.config/kiri");
        assert_eq!(hide("/home/u", "/home/u"), "~");
    }

    #[test]
    fn leaves_the_home_directory_elsewhere_alone() {
        assert_eq!(hide("/home/u", "/x/home/u/t.toml"), "/x/home/u/t.toml");
        assert_eq!(hide("/home/u", "/home/u2/t.toml"), "/home/u2/t.toml");
        assert_eq!(hide("/home/u", "relative/t.toml"), "relative/t.toml");
    }

    fn hide_in(home: &str, text: &str) -> String {
        Home(Some(OsStr::new(home))).hide_in(text)
    }

    #[test]
    fn hides_the_home_directory_where_paths_start_inside_a_text() {
        assert_eq!(
            hide_in("/home/u", "theme = \"/home/u/x.toml\" (/home/u)"),
            "theme = \"~/x.toml\" (~)"
        );
        assert_eq!(hide_in("/home/u/", "at /home/u/x: no"), "at ~/x: no");
        assert_eq!(hide_in("/home/u", "/home/u/home/u"), "~/home/u");
        assert_eq!(hide_in("/home/u", "x/home/u/home/u"), "x/home/u/home/u");
    }

    #[test]
    fn leaves_the_home_directory_alone_inside_other_paths_in_a_text() {
        let text = "/x/home/u/t.toml and /home/u2/t.toml and a/home/u";
        assert_eq!(hide_in("/home/u", text), text);
        assert_eq!(hide_in("/", text), text);
        assert_eq!(Home(None).hide_in("/home/u/t"), "/home/u/t");
    }

    #[test]
    fn hides_nothing_without_a_home_directory() {
        assert_eq!(hide("", "/home/u/t.toml"), "/home/u/t.toml");
        assert_eq!(hide("/", "/t.toml"), "/t.toml");
        assert_eq!(Home(None).hide("/home/u/t.toml"), "/home/u/t.toml");
    }

    /// The answers of a kitty 0.47.1 behind tmux 3.8, to the probe's
    /// sixel query; as the detection tests have them.
    const BEHIND_TMUX: &str = "\x1b[1;1R\x1b[1;1R\x1b[1;1R\x1b_Gi=31;OK\x1b\\\
                               \x1bP>|tmux 3.8\x1b\\\x1b[?1;2;4c";

    #[test]
    fn the_tmux_row_shows_the_panes_place() {
        use crate::typeset::caps::PanePlace;
        let pane = Pane {
            client: Some("kitty(0.47.1)".into()),
            passthrough: Some("on".into()),
            place: Some(PanePlace { row: 6, column: 21 }),
            ..Pane::default()
        };
        let text = tmux(&pane, Passthrough::Detect);
        assert!(text.contains(", pane at row 6, column 21"), "{text}");
        let popup = Pane {
            place: None,
            ..pane
        };
        let text = tmux(&popup, Passthrough::Detect);
        assert!(text.contains("pane's place unknown"), "{text}");
    }

    /// The Graphics and Carrier rows of `--mode sixel` inside tmux, in a pane
    /// when `pane`, and in a popup, which has no `TMUX_PANE`, otherwise.
    fn sixel_in_tmux_report(pane: bool) -> String {
        use crate::config::{Options, choose};
        use crate::term::WindowSize;
        // The detection runs as the pager runs it: inside tmux, with
        // `--mode sixel`, which finds the pane as the other modes do.
        let env = Environment {
            tmux: Some("/tmp/tmux-1000/default,1,0".into()),
            tmux_pane: pane.then(|| "%3".into()),
            ..Environment::default()
        };
        let run = |args: &[&str]| {
            let display = args[0] == "display-message";
            Some(
                if display {
                    "kitty(0.47.1)|on|1||xterm-kitty|0|0|off|top"
                } else {
                    ""
                }
                .to_owned(),
            )
        };
        let window = WindowSize {
            columns: 100,
            rows: 30,
            width: 1204,
            height: 694,
        };
        let found = crate::term::detect(
            Mode::Sixel,
            None,
            &env,
            Passthrough::Detect,
            Some(window),
            true,
            |_, _| Some(BEHIND_TMUX.as_bytes().to_vec()),
            &run,
            None,
        );
        let choices = choose(&Options::default(), &env, &Default::default());
        report(&Facts {
            env: &env,
            detection: &found,
            choices: &choices,
            theme: &Theme::default(),
            config_error: None,
            theme_error: None,
            output: Output::Rendered,
        })
    }

    #[test]
    fn sixel_in_a_tmux_pane_says_it_is_drawn_through_tmux_in_the_pager() {
        let text = sixel_in_tmux_report(true);
        assert!(
            text.contains("| Graphics | yes, sixel, drawn through tmux, in the pager"),
            "{text}"
        );
        assert!(
            text.contains("hooks tell kiri when the pane moves"),
            "{text}"
        );
        assert!(
            text.contains("| Graphics protocol | sixel, from `kitty(0.47.1)` |"),
            "{text}"
        );
    }

    #[test]
    fn sixel_in_a_tmux_popup_says_the_panes_place_is_unknown() {
        let text = sixel_in_tmux_report(false);
        assert!(
            text.contains("| Graphics | sixel behind tmux, but the pane's place is unknown"),
            "{text}"
        );
        assert!(
            text.contains("or the passthrough is forced): images show"),
            "{text}"
        );
        assert!(!text.contains("forced outside tmux"), "{text}");
    }
}
