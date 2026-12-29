//! What a file is for `E`, as the frontend records it in the session.

use std::ffi::OsString;

use crate::config::{Environment, Options as Choices, Origin, Setting};
use crate::frontend::pager::editor_of;
use crate::frontend::sim::Sim;
use crate::session::settings::Paging;
use crate::typeset::caps::Capabilities;

use super::long;
use super::paging::png;

/// What `E` comes to on a file.
#[derive(Debug, Clone, Copy)]
enum On {
    /// The editor gets the terminal, and the status line then tells this of
    /// reading the file again.
    Opens(&'static str),
    NotText,
    NotOpened,
    StandardInput,
}

impl On {
    fn status(self) -> &'static str {
        match self {
            On::Opens(after) => after,
            On::NotText => "nothing to edit: not a text file",
            On::NotOpened => "nothing to edit: the file was not opened",
            On::StandardInput => "nothing to edit: the document came from standard input",
        }
    }
}

const RELOADED: &str = "reloaded";
const RESTART: &str = "restart kiri to see the changes";

/// A window wide enough for the whole of each message, paged, with `vi` as
/// the reader's editor.
fn editing() -> Sim {
    let choices = Choices {
        paging: Some(Setting::new(Paging::Always, Origin::Flag("--paging"))),
        // The theme that a diagram's key is made with.
        theme: Some(Setting::new("/t.toml".into(), Origin::Flag("--theme"))),
        ..Choices::default()
    };
    let env = Environment {
        editor: Some("vi".into()),
        ..Environment::default()
    };
    Sim::new(100, 8)
        .caps(Capabilities::kitty(100))
        .resolves(choices, env)
        .file(
            "/t.toml",
            include_str!("../../../tests/fixtures/test-theme.toml"),
        )
}

/// The last frame's text after `E`, pressed on the first file of `files`, or
/// on the second one after `:n` when there are several.
fn after_e(sim: Sim, files: &[&str]) -> String {
    let sim = match files.len() {
        1 => sim,
        _ => sim.keys(100, ":n"),
    };
    let ran = sim.keys(200, "E").keys(300, "q").kiri(files);
    ran.texts()
        .pop()
        .unwrap_or_else(|| panic!("no frame: {:?}", ran.result))
}

/// A header row of more cells than a CSV is shown with.
fn too_wide() -> String {
    "a,".repeat(crate::typeset::parse::csv::MAX_CELLS + 1) + "\n"
}

/// The bytes of a PNG that cannot be read.
fn corrupt_png() -> Vec<u8> {
    png(20, 20)[..20].to_vec()
}

const PDF: &[u8] = include_bytes!("../../../tests/fixtures/pdf/one-page.pdf");

/// A file for `E`: what it is, its path, what puts it on the disk or on
/// standard input, and what `E` then comes to.
type Case = (&'static str, &'static str, fn(Sim) -> Sim, On);

/// The files that are shown alone.
fn lone_cases() -> [Case; 7] {
    [
        (
            "text",
            "b.md",
            |sim| sim.file("b.md", &long()),
            On::Opens(RELOADED),
        ),
        ("PDF", "b.pdf", |sim| sim.file_of("b.pdf", PDF), On::NotText),
        (
            "image",
            "b.png",
            |sim| sim.file_of("b.png", &png(20, 20)),
            On::NotText,
        ),
        ("piped PDF", "-", |sim| sim.stdin_bytes(PDF), On::NotText),
        (
            "piped image",
            "-",
            |sim| sim.stdin_bytes(&png(20, 20)),
            On::NotText,
        ),
        (
            "standard input",
            "-",
            |sim| sim.stdin(&long()),
            On::StandardInput,
        ),
        // Its path is dropped, and it is read as standard input is.
        (
            "pipe",
            "b.md",
            |sim| sim.device("b.md", &long()),
            On::StandardInput,
        ),
    ]
}

/// The files that are shown between two others.
fn several_cases() -> [Case; 11] {
    [
        (
            "text",
            "b.md",
            |sim| sim.file("b.md", &long()),
            On::Opens(RESTART),
        ),
        (
            "too wide CSV",
            "b.csv",
            |sim| sim.file("b.csv", &too_wide()),
            On::Opens(RESTART),
        ),
        ("PDF", "b.pdf", |sim| sim.file_of("b.pdf", PDF), On::NotText),
        (
            "broken PDF",
            "b.pdf",
            |sim| sim.file_of("b.pdf", PDF).worker("exit 1"),
            On::NotText,
        ),
        (
            "image",
            "b.png",
            |sim| sim.file_of("b.png", &png(20, 20)),
            On::NotText,
        ),
        (
            "corrupt image",
            "b.png",
            |sim| sim.file_of("b.png", &corrupt_png()),
            On::NotText,
        ),
        (
            "pipe",
            "b.md",
            |sim| sim.device("b.md", &long()),
            On::NotText,
        ),
        (
            "pipe too wide",
            "b.csv",
            |sim| sim.device("b.csv", &too_wide()),
            On::NotText,
        ),
        (
            "standard input",
            "-",
            |sim| sim.stdin(&long()),
            On::StandardInput,
        ),
        ("missing", "b.md", |sim| sim, On::NotOpened),
        (
            "binary",
            "b.md",
            |sim| sim.file_of("b.md", &[0xff, 0, 0xfe]),
            On::NotOpened,
        ),
    ]
}

/// `E` on each kind of file, alone and among several, as the rule at
/// [`crate::session::sources::FileKind`] says. A lone file that cannot be
/// opened or parsed ends kiri before the pager, so it has no row.
#[test]
fn e_opens_every_text_file_with_a_path_and_nothing_else() {
    let mut wrong = Vec::new();
    for (case, path, with, want) in lone_cases() {
        let status = after_e(with(editing()), &[path]);
        if !status.contains(want.status()) {
            wrong.push(format!("lone {case}: want {want:?}, got {status:?}"));
        }
    }
    for (case, path, with, want) in several_cases() {
        // The files around it are long, so that `:n` puts it at the top.
        let sim = with(editing().file("a.md", &long()).file("z.md", &long()));
        let status = after_e(sim, &["a.md", path, "z.md"]);
        if !status.contains(want.status()) {
            wrong.push(format!(
                "among several {case}: want {want:?}, got {status:?}"
            ));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// A diagram file is text, also where it is shown as its picture, which is
/// not read again.
#[cfg(feature = "mermaid")]
#[test]
fn e_opens_a_diagram_file_that_is_shown_as_its_picture() {
    use crate::images::{ImageKey, Source};
    use crate::typeset::images::{Looks, diagram_look_for};

    let flow = "flowchart TD\n  A --> B\n";
    let fixed = crate::frontend::sim::fixed_theme();
    let looks = Looks {
        diagram_base: diagram_look_for(&fixed, &Capabilities::kitty(100), true),
        // The fonts of the sim's platform, which the look holds.
        fonts: Some(std::sync::Arc::new(
            crate::typeset::fonts::Fonts::reading_fixture(),
        )),
        ..Default::default()
    };
    let drawn = |sim: Sim| {
        let key = ImageKey::rendered("mermaid", flow).with_look(looks.diagram_look_loading());
        let picture = image::RgbaImage::from_pixel(20, 20, image::Rgba([255, 0, 0, 255]));
        let picture = Source::Raster(picture.into());
        let after = std::time::Duration::ZERO;
        sim.file("b.mmd", flow).loads_key(key, after, Ok(picture))
    };
    let status = after_e(drawn(editing()), &["b.mmd"]);
    assert!(status.contains(RESTART), "alone: {status:?}");
    let among = editing().file("a.md", &long()).file("z.md", &long());
    let status = after_e(drawn(among), &["a.md", "b.mmd", "z.md"]);
    assert!(status.contains(RESTART), "among several: {status:?}");
}

#[test]
fn visual_then_editor_is_the_editor_of_the_pager_and_a_blank_one_is_not_used() {
    let env = |visual: Option<&str>, editor: Option<&str>| Environment {
        visual: visual.map(OsString::from),
        editor: editor.map(OsString::from),
        ..Environment::default()
    };
    let editor = |env: &Environment| editor_of(env);
    assert_eq!(
        editor(&env(Some("code --wait"), Some("vi"))),
        Some("code --wait".into())
    );
    assert_eq!(editor(&env(Some("  "), Some("vi"))), Some("vi".into()));
    assert_eq!(editor(&env(None, Some("nano"))), Some("nano".into()));
    assert_eq!(editor(&env(None, None)), None);
}
