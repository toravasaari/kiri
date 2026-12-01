//! Reloading in the simulated frontend: `r` reads the shown file again
//! from the simulated disk, and standard input and several files have
//! nothing to reload. The images of a reloaded document are loaded again
//! when their files changed, as the stamps on the simulated disk tell.

use std::time::Duration;

use super::{fresh, long, on_kitty, paged, paragraphs};
use crate::frontend::sim::Sim;
use crate::images::Source;
use crate::session::settings::{InitialLoad, Paging};

#[test]
fn r_reads_the_file_again() {
    let ran = Sim::new(40, 5)
        .file("long.md", &long())
        .write(50, "long.md", &fresh())
        .keys(100, "r")
        .keys(200, "q")
        .kiri(&["long.md"])
        .quiet();
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    let screens: Vec<String> = ran.shown().iter().map(|seen| seen.text()).collect();
    assert!(screens[0].contains("Line 1"), "{screens:?}");
    // The frame that says it is reloading, and the one of the new document.
    assert!(
        screens.iter().any(|text| text.contains("reloading")),
        "{screens:?}"
    );
    let last = screens.last().expect("a frame");
    assert!(last.contains("Fresh 1"), "{screens:?}");
    assert!(last.contains("reloaded"), "{screens:?}");
}

#[test]
fn standard_input_and_several_files_reload_nothing() {
    let ran = Sim::new(40, 5)
        .stdin(&long())
        .settings(|settings| settings.paging = Paging::Always)
        .keys(10, "r")
        .keys(20, "q")
        .kiri(&["-"])
        .quiet();
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    assert!(
        ran.texts()
            .iter()
            .any(|text| text.contains("nothing to reload")),
        "{:?}",
        ran.texts()
    );

    let ran = Sim::new(40, 5)
        .file("long.md", &long())
        .file("document.md", &paragraphs(3))
        .keys(10, "r")
        .keys(20, "q")
        .kiri(&["long.md", "document.md"])
        .quiet();
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    assert!(
        ran.texts()
            .iter()
            .any(|text| text.contains("nothing to reload")),
        "{:?}",
        ran.texts()
    );
}

/// A red picture `width` pixels wide, which a scripted load brings.
fn red_of(width: u32) -> Result<Source, crate::images::ImageError> {
    let pixel = image::Rgba([255, 0, 0, 255]);
    Ok(Source::Raster(image::RgbaImage::from_pixel(
        width, 16, pixel,
    )))
}

/// The width in pixels of each image sent to the terminal in `out`, in the
/// order they were sent.
fn sent_widths(out: &str) -> Vec<String> {
    out.split("\x1b_Ga=T,")
        .skip(1)
        .filter_map(|image| image.split(',').find(|key| key.starts_with("s=")))
        .map(str::to_owned)
        .collect()
}

#[test]
fn a_reload_shows_an_image_whose_file_changed_and_keeps_the_others() {
    let document = format!("![a](a.png)\n\n![b](b.png)\n\n![c](c.png)\n\n{}", long());
    let sim = paged(on_kitty(12), InitialLoad::Wait)
        .file("images.md", &document)
        .file_of("a.png", b"a")
        .file_of("b.png", b"b")
        .file_of("c.png", b"c")
        // `a.png` is wider, and later than it was; `b.png` is wider too,
        // but as late as it was, and `c.png` is as it was.
        .write(50, "a.png", "wider")
        .write_keeping_time(50, "b.png", "wider")
        .keys(100, "r")
        .keys(2000, "q")
        .loads("a.png", Duration::ZERO, red_of(16))
        .loads("b.png", Duration::ZERO, red_of(16))
        .loads("c.png", Duration::ZERO, red_of(16))
        .loads("a.png", Duration::from_millis(300), red_of(32))
        .loads("b.png", Duration::from_millis(300), red_of(32));
    let ran = sim.kiri(&["images.md"]).quiet();
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    // `a.png` and `b.png` are sent again, once they have loaded, for a file
    // that is longer is another file whatever its time says; the terminal
    // still holds `c.png` as it was. Meanwhile they show their alt text,
    // with the band, sent apart and placed over the screen, below it.
    let (widths, texts) = (sent_widths(&ran.out), ran.texts());
    assert_eq!(
        widths,
        ["s=20", "s=20", "s=20", "s=40", "s=40"],
        "{:?}",
        ran.out
    );
    for name in ["a", "b"] {
        let alt = format!("[image: {name}]");
        assert!(texts.iter().any(|text| text.contains(&alt)), "{texts:?}");
    }
    // `c.png` is not loaded again, so that it is never without its picture.
    assert!(
        !texts.iter().any(|text| text.contains("[image: c]")),
        "{texts:?}"
    );
    // The band is sent apart in each frame of the wait, where the pty's
    // run had one.
    assert!(ran.out.contains("\x1b_Ga=t,"), "{:?}", ran.out);
    assert!(ran.out.contains("\x1b_Ga=p,"), "{:?}", ran.out);
}

#[test]
fn a_reload_loads_an_image_it_adds_to_the_document() {
    let before = format!("![a](a.png)\n\n{}", long());
    // The document gains an image that was not in it.
    let after = format!("![a](a.png)\n\n![c](c.png)\n\n{}", long());
    let sim = paged(on_kitty(12), InitialLoad::Wait)
        .file("images.md", &before)
        .file_of("a.png", b"a")
        .file_of("c.png", b"c")
        .write(50, "images.md", &after)
        .keys(100, "r")
        .keys(2000, "q")
        .loads("a.png", Duration::ZERO, red_of(16))
        .loads("c.png", Duration::from_millis(300), red_of(32));
    let ran = sim.kiri(&["images.md"]).quiet();
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    // `a.png` stays as it was; `c.png` shows its alt text while it loads
    // and is sent once it has come.
    let (widths, texts) = (sent_widths(&ran.out), ran.texts());
    assert_eq!(widths, ["s=20", "s=40"], "{:?}", ran.out);
    assert!(
        texts.iter().any(|text| text.contains("[image: c]")),
        "{texts:?}"
    );
}
