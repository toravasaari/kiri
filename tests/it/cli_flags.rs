//! The kinds of file given alone, end to end: what the plain, text and
//! images flags of a run decide for each kind, as they are today. The flags
//! are computed from the files in `route.rs`; these pins are how a change to
//! them shows. Of the images flag only the document side is pinned: a
//! document's pictures are loaded, and text's answer is not observable from
//! outside. Not pinned here: the `text` flag, whose effect is not in plain or
//! kitty output, and `reloadable`, whose effect is the pager's paging on
//! `--follow`.

use crate::common::{Scratch, command, kiri_on, sent, text, write};

/// A reading-mode message, which kiri tells on standard error.
const READING: &str = "reading mode needs pictures fine enough for text";

/// Runs kiri on `path` in plain mode with reading mode named by the
/// environment (`KIRI_READING=1`).
fn plain_read(dir: &Scratch, path: &std::path::Path) -> std::process::Output {
    command(dir)
        .env("KIRI_READING", "1")
        .args(["--mode", "plain"])
        .arg(path)
        .output()
        .unwrap()
}

#[test]
fn the_reading_message_in_plain_mode_is_told_for_a_document_or_a_table_alone() {
    let dir = Scratch::new("flags-reading-told");
    let files = [
        ("a.md", "# Title\n"),
        ("t.csv", "a,b\n1,2\n"),
        ("t.txt", "hello\n"),
        ("f.mmd", "flowchart TD\n"),
    ];
    for (name, source) in files {
        let path = dir.join(name);
        write(&path, source);
        let out = plain_read(&dir, &path);
        assert!(out.status.success(), "{name}: {}", text(&out.stderr));
        let told = text(&out.stderr).contains(READING);
        // A document and a table are told; text and a diagram, shown as they
        // are, are not.
        let expected = matches!(name, "a.md" | "t.csv");
        assert_eq!(told, expected, "{name}: {}", text(&out.stderr));
    }
}

#[test]
fn each_kind_alone_is_printed_as_it_is_today() {
    let dir = Scratch::new("flags-kinds-alone");
    let cases = [
        ("t.txt", "hello\n", "hello\n"),
        ("f.mmd", "flowchart TD\n", "flowchart TD\n"),
    ];
    for (name, source, shown) in cases {
        let path = dir.join(name);
        write(&path, source);
        let out = kiri_on(&dir, &path, &["--mode", "plain"]);
        assert!(out.status.success(), "{name}: {}", text(&out.stderr));
        assert_eq!(text(&out.stdout), shown, "{name}");
    }
    // A table is drawn as a table, with its rules.
    let table = dir.join("t.csv");
    write(&table, "a,b\n1,2\n");
    let out = kiri_on(&dir, &table, &["--mode", "plain"]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    let drawn = text(&out.stdout);
    assert!(drawn.contains("│ a │ b │"), "{drawn:?}");
}

#[test]
fn an_image_alone_that_cannot_be_shown_fails_with_its_error_only() {
    let dir = Scratch::new("flags-image-alone");
    let image = dir.join("broken.png");
    write(&image, "not a picture\n");
    let out = kiri_on(&dir, &image, &["--mode", "plain"]);
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(text(&out.stdout), "", "a picture alone prints nothing else");
    assert!(
        text(&out.stderr).contains("broken.png: the terminal cannot show images"),
        "{}",
        text(&out.stderr)
    );
}

#[test]
fn an_image_among_documents_is_not_alone_and_the_documents_are_printed() {
    let dir = Scratch::new("flags-image-among");
    let image = dir.join("broken.png");
    write(&image, "not a picture\n");
    let document = dir.join("a.md");
    write(&document, "# Title\n");
    let several = command(&dir)
        .args(["--mode", "plain"])
        .arg(&document)
        .arg(&image)
        .output()
        .unwrap();
    assert_eq!(several.status.code(), Some(1));
    assert!(
        text(&several.stdout).contains("Title"),
        "{}",
        text(&several.stdout)
    );
}

#[test]
fn the_images_flag_loads_a_documents_pictures_and_leaves_text_as_it_is() {
    let dir = Scratch::new("flags-images");
    std::fs::copy(
        crate::common::fixtures().join("images/icon.png"),
        dir.join("a.png"),
    )
    .unwrap();
    let line = "![x](a.png)\n";
    let document = dir.join("a.md");
    write(&document, line);
    let plain_text = dir.join("t.txt");
    write(&plain_text, line);
    // In kitty mode a picture is sent to the terminal; text is not.
    let out = kiri_on(&dir, &document, &["--mode", "kitty"]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert!(!sent(&text(&out.stdout)).is_empty(), "a document's picture");
    let out = kiri_on(&dir, &plain_text, &["--mode", "kitty"]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert!(sent(&text(&out.stdout)).is_empty(), "text sends no picture");
    assert!(
        text(&out.stdout).contains(line.trim_end()),
        "{}",
        text(&out.stdout)
    );
    // In plain mode the document says there is a picture, the text does not.
    let out = kiri_on(&dir, &document, &["--mode", "plain"]);
    assert!(
        text(&out.stdout).contains("[image: x]"),
        "{}",
        text(&out.stdout)
    );
    let out = kiri_on(&dir, &plain_text, &["--mode", "plain"]);
    assert!(
        text(&out.stdout).contains(line.trim_end()),
        "{}",
        text(&out.stdout)
    );
}

#[test]
fn plain_reading_mode_is_on_for_a_document_or_a_table_alone_and_named_by_a_flag() {
    let dir = Scratch::new("flags-plain-reading");
    let document = dir.join("a.md");
    write(&document, "# Title\n");
    let table = dir.join("t.csv");
    write(&table, "a,b\n1,2\n");
    // Kitty mode, with the environment not naming reading mode: a document
    // alone is read and sends its picture, a table alone is not read.
    let run = |path: &std::path::Path, extra: &[&str]| {
        command(&dir)
            .env_remove("KIRI_READING")
            .args(["--mode", "kitty"])
            .args(extra)
            .arg(path)
            .output()
            .unwrap()
    };
    let out = run(&document, &[]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert!(!sent(&text(&out.stdout)).is_empty(), "a document alone");
    let out = run(&table, &[]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert!(sent(&text(&out.stdout)).is_empty(), "a table alone");
    // Named by a flag, the table is read and sends its picture.
    let out = run(&table, &["--reading"]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert!(
        !sent(&text(&out.stdout)).is_empty(),
        "a table named by --reading"
    );
}

#[test]
fn a_usage_error_shows_no_direction_control_or_tag_character() {
    let dir = Scratch::new("flags-usage-error");
    for args in [
        &["--x\u{202e}b\u{e0041}"][..],
        &["--width", "5\u{202e}\u{e0041}"],
    ] {
        for colored in [false, true] {
            let mut kiri = command(&dir);
            if colored {
                kiri.env("CLICOLOR_FORCE", "1");
            }
            let out = kiri.args(args).output().unwrap();
            assert_eq!(out.status.code(), Some(2), "{args:?}");
            assert_eq!(text(&out.stdout), "", "{args:?}");
            let told = text(&out.stderr);
            assert!(!told.contains(['\u{202e}', '\u{e0041}']), "{told:?}");
            assert!(told.contains('\u{fffd}'), "{told:?}");
            assert_eq!(told.contains('\x1b'), colored, "{told:?}");
        }
    }
}
