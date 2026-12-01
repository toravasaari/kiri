//! A followed document's local image files are watched too: when one
//! changes on the simulated disk, the pager reads the document again and
//! shows the new picture, as it does when the document itself changes.

use std::time::Duration;

use super::{long, on_kitty, paged, pictured};
use crate::frontend::sim::{Ran, Sim};
use crate::images::{ImageError, Source};
use crate::session::settings::{Follow, FollowJump, InitialLoad};
use crate::typeset::images::animation::{Animation, Frame, Plays};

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

/// How many times `images.md` was read: when the pager opened, and again
/// for each reload.
fn reads(ran: &Ran) -> usize {
    let opened = ran.opened.iter();
    opened.filter(|(path, _)| path == "images.md").count()
}

/// A followed `images.md` with the pictures `a.png` and `b.png`, which the
/// first loads of are 16 pixels wide, quitting at 3 s.
fn followed() -> Sim {
    let document = format!("![a](a.png)\n\n![b](b.png)\n\n{}", long());
    paged(on_kitty(12), InitialLoad::Wait)
        .follow(Follow::On, FollowJump::First)
        .file("images.md", &document)
        .file_of("a.png", b"a")
        .file_of("b.png", b"b")
        .loads("a.png", Duration::ZERO, red_of(16))
        .loads("b.png", Duration::ZERO, red_of(16))
        .keys(3000, "q")
}

#[test]
fn a_followed_document_shows_an_image_whose_file_changed_and_keeps_the_others() {
    let sim = followed()
        .write(500, "a.png", "wider")
        .loads("a.png", Duration::ZERO, red_of(32));
    let ran = sim.kiri(&["images.md"]).quiet();
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    // Only `a.png` is sent again; the terminal still holds `b.png`.
    assert_eq!(
        sent_widths(&ran.out),
        ["s=20", "s=20", "s=40"],
        "{:?}",
        ran.out
    );
    assert_eq!(reads(&ran), 2, "{:?}", ran.opened);
}

#[test]
fn a_document_that_is_not_followed_keeps_the_image_whose_file_changed() {
    let sim = followed()
        .follow(Follow::Off, FollowJump::First)
        .write(500, "a.png", "wider")
        .loads("a.png", Duration::ZERO, red_of(32));
    let ran = sim.kiri(&["images.md"]).quiet();
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    assert_eq!(sent_widths(&ran.out), ["s=20", "s=20"], "{:?}", ran.out);
    assert_eq!(reads(&ran), 1, "{:?}", ran.opened);
}

#[test]
fn a_removed_image_file_shows_what_a_missing_image_shows() {
    let missing = Err(ImageError::Missing("a.png".into()));
    let sim = followed()
        .remove(500, "a.png")
        .loads("a.png", Duration::ZERO, missing);
    let ran = sim.kiri(&["images.md"]);
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    let texts = ran.texts();
    // The reload is read once, and the status line says the file is gone
    // only for a document.
    assert_eq!(reads(&ran), 2, "{:?}", ran.opened);
    assert!(!texts.iter().any(|text| text.contains("gone")), "{texts:?}");
    assert!(texts.last().unwrap().contains("[image: a]"), "{texts:?}");
    assert!(!texts.last().unwrap().contains("[image: b]"), "{texts:?}");
    assert_eq!(
        ran.told_after_the_pager_left(),
        "kiri: a.png: file not found\n"
    );
}

#[test]
fn an_image_missing_from_the_start_is_not_a_change_until_it_appears() {
    let missing = Err(ImageError::Missing("a.png".into()));
    let document = format!("![a](a.png)\n\n{}", long());
    let base = || {
        paged(on_kitty(12), InitialLoad::Wait)
            .follow(Follow::On, FollowJump::First)
            .file("images.md", &document)
            .keys(3000, "q")
    };
    // Still missing, it is no change: the document is read once.
    let ran = base()
        .loads("a.png", Duration::ZERO, missing.clone())
        .kiri(&["images.md"]);
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    assert_eq!(reads(&ran), 1, "{:?}", ran.opened);
    assert!(!ran.out.contains("\x1b_Ga=T,"), "{:?}", ran.out);
    // Once the file is there, it is loaded.
    let ran = base()
        .loads("a.png", Duration::ZERO, missing)
        .write(500, "a.png", "here")
        .loads("a.png", Duration::ZERO, red_of(16))
        .kiri(&["images.md"]);
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    assert_eq!(reads(&ran), 2, "{:?}", ran.opened);
    assert_eq!(sent_widths(&ran.out), ["s=20"], "{:?}", ran.out);
}

#[test]
fn an_image_file_written_again_before_it_settles_is_read_once() {
    // The look is the same on two looks one `POLL` apart only after the
    // last write.
    let sim = followed()
        .write(500, "a.png", "half")
        .write(550, "a.png", "half written")
        .write(580, "a.png", "wider")
        .loads("a.png", Duration::ZERO, red_of(32));
    let ran = sim.kiri(&["images.md"]).quiet();
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    assert_eq!(reads(&ran), 2, "{:?}", ran.opened);
    assert_eq!(
        sent_widths(&ran.out),
        ["s=20", "s=20", "s=40"],
        "{:?}",
        ran.out
    );
}

#[test]
fn an_image_whose_file_changes_while_it_loads_starts_loading_again() {
    let document = format!("![a](a.png)\n\n{}", long());
    let sim = paged(on_kitty(12), InitialLoad::Background)
        .follow(Follow::On, FollowJump::First)
        .file("images.md", &document)
        .file_of("a.png", b"a")
        // The first load is slow; the file changes before it comes.
        .loads("a.png", Duration::from_millis(1500), red_of(16))
        .write(500, "a.png", "wider")
        .loads("a.png", Duration::from_millis(300), red_of(32))
        .keys(3000, "q");
    let ran = sim.kiri(&["images.md"]).quiet();
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    // The picture the file was before is never sent.
    assert_eq!(sent_widths(&ran.out), ["s=40"], "{:?}", ran.out);
    assert_eq!(reads(&ran), 2, "{:?}", ran.opened);
}

/// A clip of three frames of a second each, `side` pixels square.
fn clip(side: u32) -> Result<Source, ImageError> {
    let frames = [[255, 0, 0, 255], [0, 255, 0, 255], [0, 0, 255, 255]]
        .into_iter()
        .map(|rgba| Frame {
            image: image::RgbaImage::from_pixel(side, side, image::Rgba(rgba)),
            gap: Duration::from_secs(1),
        })
        .collect();
    Ok(Source::Animated(std::sync::Arc::new(Animation {
        frames,
        plays: Plays::Forever,
        over_budget: false,
    })))
}

#[test]
fn an_animation_whose_file_changes_while_it_plays_is_replaced() {
    let sim = paged(on_kitty(12), InitialLoad::Wait)
        .follow(Follow::On, FollowJump::First)
        .file("images.md", &pictured("anim.gif"))
        .file_of("anim.gif", b"clip")
        .loads("anim.gif", Duration::ZERO, clip(20))
        // The reader starts it with a click on its third row, and the
        // file changes while it plays.
        .keys(1000, "\x1b[<0;3;3M\x1b[<0;3;3m")
        .write(2500, "anim.gif", "another clip")
        .loads("anim.gif", Duration::ZERO, clip(40))
        .keys(6000, "q");
    let ran = sim.kiri(&["images.md"]).quiet();
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    let out = ran.frames().concat();
    // The clip played, with the frames sent for it, until the file changed.
    assert!(ran.texts().iter().any(|text| text.contains("playing")));
    assert_eq!(out.matches("\x1b_Ga=f,").count(), 2, "{out:?}");
    // The new picture is sent after the last of what played, and it does
    // not play on its own: nothing of the old clip goes on.
    let (played, sent) = (out.rfind("\x1b_Ga=a,"), out.find("s=40,"));
    assert!(played < sent && sent.is_some(), "{out:?}");
    assert!(
        !ran.texts().last().unwrap().contains("playing"),
        "{:?}",
        ran.texts()
    );
    assert_eq!(reads(&ran), 2, "{:?}", ran.opened);
}
