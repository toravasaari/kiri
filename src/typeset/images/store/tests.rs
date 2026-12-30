use std::path::PathBuf;

use image::RgbaImage;

use super::*;
use crate::typeset::diagnostic::Code;
use crate::typeset::images::page_links::{LinkTarget, Piece};

/// The text of each of `diagnostics`, as standard error tells them.
fn texts(diagnostics: Vec<Diagnostic>) -> Vec<String> {
    diagnostics.iter().map(ToString::to_string).collect()
}

#[test]
fn forgetting_a_document_drops_all_that_is_held_of_it_and_only_that() {
    let mut images = Images::new();
    let key = |document: usize| ImageKey::from("a.png").in_document(document);
    let loading = ImageKey::from("b.png").in_document(3);
    for document in [0, 3] {
        images.insert(
            key(document),
            Ok(Source::Raster((RgbaImage::new(1, 1)).into())),
        );
        images.came(
            key(document),
            Ok(Source::Raster((RgbaImage::new(1, 1)).into())),
        );
        images.note_alt(&key(document), "alt");
        images.shown.push(key(document));
    }
    let measured = Measured {
        size: (3, 4),
        unit: Unit::Css,
        bytes: 48,
        print: None,
    };
    images.sized(ImageKey::from("c.png").in_document(3), measured);
    images.wait(loading.clone(), Placeholder::Unsized);
    images
        .replaced
        .insert(key(3), Source::Raster((RgbaImage::new(1, 1)).into()));
    images.forget(3);
    assert!(images.get(&key(3)).is_none());
    assert!(!images.late.contains(&key(3)));
    assert!(images.alt(&key(3)).is_none());
    assert!(!images.shown.contains(&key(3)));
    assert!(
        images
            .extent(&ImageKey::from("c.png").in_document(3))
            .is_none()
    );
    assert!(images.placeholder(&loading).is_none());
    assert!(!images.replaced.contains_key(&key(3)));
    // The base's own stay.
    assert!(images.get(&key(0)).is_some());
    assert!(images.late.contains(&key(0)));
    assert_eq!(images.alt(&key(0)).as_deref(), Some("alt"));
    assert_eq!(images.shown, [key(0)]);
    assert_eq!(images.iter().count(), 1);
}

fn raster(width: u32, height: u32) -> Result<Source, ImageError> {
    Ok(Source::Raster((RgbaImage::new(width, height)).into()))
}

#[test]
fn an_evicted_image_lets_go_of_its_pixels_and_keeps_its_size_its_place_and_its_late_mark() {
    let mut images = Images::new();
    let (a, b) = (ImageKey::from("a.png"), ImageKey::from("b.png"));
    images.insert(a.clone(), raster(40, 30));
    images.came(b.clone(), raster(10, 10));
    // The print the layout asked for stays, as it names the copies reading
    // mode scaled; the opaque rows go with the pixels.
    let print = images.print(&b);
    assert!(print.is_some() && images.opaque(&b).is_some());
    assert_eq!(images.evict(&b), Some(10 * 10 * 4));
    assert!(images.get(&b).is_none());
    assert!(images.is_evicted(&b));
    assert_eq!(images.evicted_bytes(&b), Some(400));
    assert_eq!(images.extent(&b), Some(((10, 10), Unit::Pixel)));
    assert_eq!(images.print(&b), print);
    assert!(images.opaque(&b).is_none());
    // `order` and `late` stay: `remove` would have dropped both.
    assert!(images.late.contains(&b));
    assert_eq!(images.order, [a.clone(), b.clone()]);
    assert_eq!(images.len(), 1);
    // The other is not touched, and a key cannot be evicted twice.
    assert!(images.get(&a).is_some() && !images.is_evicted(&a));
    assert_eq!(images.evict(&b), None);
    assert_eq!(images.evict(&ImageKey::from("never.png")), None);
}

#[test]
fn the_bytes_held_are_those_of_the_pixels_loaded_and_not_of_those_let_go_of() {
    let mut images = Images::new();
    let (a, b) = (ImageKey::from("a.png"), ImageKey::from("b.png"));
    assert_eq!(images.held_bytes(), 0);
    images.insert(a.clone(), raster(10, 10));
    images.insert(b.clone(), raster(20, 10));
    images.insert("failed.png", Err(ImageError::Remote));
    assert_eq!(images.held_bytes(), 400 + 800);
    assert!(!images.has_evicted());
    images.evict(&b);
    assert_eq!(images.held_bytes(), 400);
    assert!(images.has_evicted());
    images.insert(b, raster(20, 10));
    assert!(!images.has_evicted());
}

#[test]
fn the_use_clock_tells_which_picture_was_shown_longest_ago() {
    let mut images = Images::new();
    let key = |name: &str, document: usize| ImageKey::from(name).in_document(document);
    let (a, b, c) = (key("a.png", 0), key("b.png", 0), key("c.png", 3));
    assert_eq!(images.used(&a), 0, "never shown");
    images.touch([&a, &c]);
    images.touch([&b]);
    images.touch([&c]);
    assert!(images.used(&a) < images.used(&b) && images.used(&b) < images.used(&c));
    assert_eq!(images.used(&key("d.png", 0)), 0);
    // What is set aside of another document keeps its uses, and the
    // clock goes on from where it was.
    let (b_used, c_used) = (images.used(&b), images.used(&c));
    let taken = images.take_besides(&[0]);
    assert_eq!(images.used(&c), 0);
    let mut kept = Images::new();
    kept.restore(taken);
    assert_eq!(kept.used(&c), c_used);
    kept.touch([&a]);
    assert!(kept.used(&a) > c_used);
    assert!(b_used < c_used);
    // A document closed forgets its uses.
    kept.forget(3);
    assert_eq!(kept.used(&c), 0);
}

#[test]
fn a_store_whose_only_image_was_evicted_is_not_empty() {
    let mut images = Images::new();
    let a = ImageKey::from("a.png");
    images.insert(a.clone(), raster(4, 4));
    images.evict(&a);
    // The layout reads an empty store as one with no images at all.
    assert!(!images.is_empty());
    images.forget(0);
    assert!(images.is_empty());
}

#[test]
fn iterating_gives_the_images_that_are_held_and_skips_the_evicted_ones() {
    let mut images = Images::new();
    let (a, b) = (ImageKey::from("a.png"), ImageKey::from("b.png"));
    images.insert(a.clone(), raster(4, 4));
    images.insert(b.clone(), raster(4, 4));
    images.evict(&a);
    let keys: Vec<&ImageKey> = images.iter().map(|(key, _)| key).collect();
    assert_eq!(keys, [&b]);
}

#[test]
fn restoring_keeps_the_place_of_an_evicted_key_among_the_loaded_ones() {
    let mut images = Images::new();
    let key = |name: &str| ImageKey::from(name).in_document(3);
    for name in ["a.png", "b.png", "c.png"] {
        images.insert(key(name), raster(4, 4));
    }
    images.evict(&key("b.png"));
    let taken = images.take_besides(&[0]);
    assert_eq!(taken.order, [key("a.png"), key("b.png"), key("c.png")]);
    images.restore(taken);
    assert_eq!(images.order, [key("a.png"), key("b.png"), key("c.png")]);
    assert!(images.is_evicted(&key("b.png")));
}

#[test]
fn an_image_that_failed_has_no_pixels_to_evict() {
    let mut images = Images::new();
    let key = ImageKey::from("a.png");
    images.insert(key.clone(), Err(ImageError::Remote));
    assert_eq!(images.evict(&key), None);
    assert!(!images.is_evicted(&key));
    assert!(matches!(images.get(&key), Some(Err(_))));
}

#[test]
fn an_image_read_again_is_not_evicted_and_has_no_stale_size() {
    let mut images = Images::new();
    let key = ImageKey::from("a.png");
    images.insert(key.clone(), raster(40, 30));
    images.evict(&key);
    // The file changed and came again, at another size.
    images.came(key.clone(), raster(8, 6));
    assert!(!images.is_evicted(&key));
    assert_eq!(images.evicted_bytes(&key), None);
    assert_eq!(images.extent(&key), None);
    assert_eq!(images.order, std::slice::from_ref(&key));
}

#[test]
fn what_is_held_of_a_document_is_forgotten_and_taken_with_its_evicted_keys() {
    let mut images = Images::new();
    let key = |document: usize| ImageKey::from("a.png").in_document(document);
    for document in [0, 3] {
        images.insert(key(document), raster(4, 4));
        images.evict(&key(document));
    }
    let taken = images.take_besides(&[0]);
    assert!(images.is_evicted(&key(0)) && !images.is_evicted(&key(3)));
    assert!(taken.is_evicted(&key(3)) && !taken.is_evicted(&key(0)));
    assert_eq!(taken.order, [key(3)]);
    assert_eq!(taken.extent(&key(3)), Some(((4, 4), Unit::Pixel)));
    images.restore(taken);
    assert_eq!(images.order, [key(0), key(3)]);
    assert!(images.is_evicted(&key(3)));
    assert_eq!(images.extent(&key(3)), Some(((4, 4), Unit::Pixel)));
    images.forget(3);
    assert!(!images.is_evicted(&key(3)));
    assert!(images.is_evicted(&key(0)));
}

#[test]
fn an_evicted_image_keeps_its_print_until_an_image_is_put_in_its_place() {
    let mut images = Images::new();
    let key = ImageKey::from("a.png");
    let pixels = |red| {
        Ok(Source::Raster(
            (RgbaImage::from_pixel(4, 4, image::Rgba([red, 0, 0, 255]))).into(),
        ))
    };
    images.insert(key.clone(), pixels(1));
    let print = images.print(&key).expect("a loaded image has one");
    images.evict(&key);
    assert_eq!(images.print(&key), Some(print));
    // Other pixels read in its place have their own print.
    images.came(key.clone(), pixels(2));
    let other = images.print(&key).expect("a print of the new pixels");
    assert_ne!(other, print);
    // An image never asked for its print has none to keep.
    images.insert(key.clone(), pixels(1));
    images.evict(&key);
    assert_eq!(images.print(&key), None);
    // Removing the image, as a reload does with a changed file, drops it.
    images.insert(key.clone(), pixels(1));
    images.print(&key);
    images.evict(&key);
    images.remove(&key);
    assert_eq!(images.print(&key), None);
}

#[test]
fn the_prints_go_aside_and_come_back_with_their_images_evicted_or_not() {
    let mut images = Images::new();
    let key = |name: &str, document: usize| ImageKey::from(name).in_document(document);
    let pixels = |red| {
        Ok(Source::Raster(
            (RgbaImage::from_pixel(4, 4, image::Rgba([red, 0, 0, 255]))).into(),
        ))
    };
    let (held, evicted, mine) = (key("a.png", 3), key("b.png", 3), key("c.png", 0));
    images.insert(held.clone(), pixels(1));
    images.insert(evicted.clone(), pixels(2));
    images.insert(mine.clone(), pixels(3));
    let prints = [&held, &evicted, &mine].map(|key| images.print(key));
    images.evict(&evicted);
    let taken = images.take_besides(&[0]);
    // Each print went with its image, and the one of the evicted image too.
    assert_eq!(taken.prints.borrow().get(&held).copied(), prints[0]);
    assert_eq!(taken.prints.borrow().get(&evicted).copied(), prints[1]);
    assert_eq!(images.prints.borrow().keys().collect::<Vec<_>>(), [&mine]);
    images.restore(taken);
    assert_eq!(images.prints.borrow().len(), 3);
    assert_eq!(
        [&held, &evicted, &mine].map(|key| images.print(key)),
        prints
    );
    assert!(images.is_evicted(&evicted));
}

#[test]
fn removing_an_image_forgets_that_it_was_evicted() {
    let mut images = Images::new();
    let key = ImageKey::from("a.png");
    images.insert(key.clone(), raster(4, 4));
    images.evict(&key);
    images.remove(&key);
    assert!(!images.is_evicted(&key));
}

#[test]
fn removing_many_images_at_once_leaves_what_removing_each_in_turn_leaves() {
    let names = ["a.png", "b.png", "c.png", "d.png", "e.png"];
    let build = || {
        let mut images = Images::new();
        for name in names {
            images.insert(ImageKey::from(name), raster(4, 4));
        }
        images.evict(&ImageKey::from("b.png"));
        images.evict(&ImageKey::from("d.png"));
        images.late.insert(ImageKey::from("c.png"));
        images.print(&ImageKey::from("a.png"));
        images.print(&ImageKey::from("d.png"));
        images
    };
    let gone = ["b.png", "d.png", "x.png"].map(ImageKey::from);
    let (mut each, mut all) = (build(), build());
    for key in &gone {
        each.remove(key);
    }
    all.remove_all(&gone.into_iter().collect());
    let state = |images: &Images| {
        let order: Vec<ImageKey> = images.iter().map(|(key, _)| key.clone()).collect();
        let flags = names.map(|name| {
            let key = ImageKey::from(name);
            (
                images.is_evicted(&key),
                images.print(&key),
                images.late.contains(&key),
            )
        });
        (order, flags, images.len())
    };
    assert_eq!(state(&each), state(&all));
    // The kept images stay in the document's order.
    assert_eq!(
        state(&each).0,
        ["a.png", "c.png", "e.png"].map(ImageKey::from)
    );
}

#[test]
fn a_note_is_kept_once_for_each_image_and_size_and_goes_with_a_new_image() {
    let mut images = Images::new();
    let key = ImageKey::from("a.gif");
    for _ in 0..3 {
        images.note_still(&key, (20, 200), "only the first frame shows".into());
    }
    images.note_still(&key, (40, 400), "only the first frame shows".into());
    assert_eq!(images.notes().len(), 2);
    let told: Vec<String> = images.notes().iter().map(|(_, n)| n.to_string()).collect();
    assert_eq!(told[0], "a.gif: only the first frame shows");
    // The quitting pager tells them with the late warnings.
    assert_eq!(images.late_warnings(true).len(), 2);
    images.insert("a.gif", Ok(Source::Raster((RgbaImage::new(1, 1)).into())));
    assert!(images.notes().is_empty());
}

#[test]
fn ending_the_notes_of_a_document_leaves_those_that_another_said() {
    let images = Images::new();
    let keys = [0, 1].map(|document| ImageKey::from("a.gif").in_document(document));
    for key in &keys {
        images.note_still(key, (20, 200), "only the first frame shows".into());
    }
    // The first document's layout ends while the second's goes on.
    images.end_notes(0..1);
    images.end_notes(1..2);
    assert_eq!(images.notes_in(1..2).len(), 1, "what it said is kept");
    images.end_notes(1..2);
    assert_eq!(images.notes_in(1..2).len(), 0, "not said again");
    assert_eq!(images.notes_in(0..1).len(), 1);
}

#[test]
fn evicting_an_animation_notes_the_bytes_of_all_its_frames() {
    use crate::typeset::images::animation::{Animation, Frame, Plays};
    let frame = Frame {
        image: RgbaImage::new(10, 10),
        gap: std::time::Duration::ZERO,
    };
    let animation = Source::Animated(std::sync::Arc::new(Animation {
        frames: vec![frame; 3],
        plays: Plays::Forever,
        over_budget: false,
    }));
    let mut images = Images::new();
    let key = ImageKey::from("three.gif");
    images.insert(key.clone(), Ok(animation));
    assert_eq!(images.evict(&key), Some(3 * 400));
    assert_eq!(images.evicted_bytes(&key), Some(3 * 400));
    assert_eq!(images.bytes_of(&key), 3 * 400);
}

#[test]
fn an_animation_over_the_budget_is_warned_of() {
    use crate::typeset::images::animation::{Animation, Frame, Plays};
    let frame = Frame {
        image: RgbaImage::new(2, 2),
        gap: std::time::Duration::ZERO,
    };
    let animation = |over_budget| {
        Ok(Source::Animated(std::sync::Arc::new(Animation {
            frames: vec![frame.clone()],
            plays: Plays::Forever,
            over_budget,
        })))
    };
    let mut images = Images::new();
    images.insert("big.gif", animation(true));
    images.insert("fine.gif", animation(false));
    assert_eq!(
        texts(images.warnings()),
        ["big.gif: shows only its first frame: its frames take more than the limit of 64 MiB"]
    );
}

#[test]
fn late_warnings_tell_what_came_failed_once_in_the_documents_order() {
    let missing = |url: &str| Err(ImageError::Missing(PathBuf::from(url)));
    let mut images = Images::new();
    let (a, b, c) = (
        ImageKey::from("a.png"),
        ImageKey::from("b.png"),
        ImageKey::from("c.png"),
    );
    images.shown = vec![a.clone(), b.clone(), c.clone(), b.clone()];
    images.came(b.clone(), missing("b.png"));
    images.came(a.clone(), missing("a.png"));
    // Told before the pager opened, as when it loaded first.
    images.insert(c.clone(), missing("c.png"));
    let told: Vec<_> = images
        .late_warnings(true)
        .into_iter()
        .map(|(_, w)| w.to_string())
        .collect();
    assert_eq!(told, [missing_text("a.png"), missing_text("b.png")]);
    // Loaded at last.
    images.came(a, Ok(Source::Raster((RgbaImage::new(1, 1)).into())));
    assert_eq!(images.late_warnings(true).len(), 1);
}

/// The warning about the missing file `url`.
fn missing_text(url: &str) -> String {
    ImageError::Missing(PathBuf::from(url)).to_string()
}

#[test]
fn the_opaque_rows_of_an_image_are_found_once() {
    let mut images = Images::new();
    let svg = br#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="20">
        <rect x="0" y="5" width="10" height="10" fill="red"/></svg>"#;
    let source = crate::typeset::images::decode::decode(
        svg,
        crate::typeset::images::decode::DEFAULT_MAX_FILE_SIZE,
        &crate::typeset::fonts::Fonts::none(),
    )
    .expect("an SVG");
    images.insert("a.svg", Ok(source));
    let mut pixels = RgbaImage::new(4, 8);
    pixels.put_pixel(0, 2, image::Rgba([0, 0, 0, 255]));
    images.insert("b.png", Ok(Source::Raster((pixels).into())));
    images.insert("c.png", Ok(Source::Raster((RgbaImage::new(4, 8)).into())));
    let (a, b, c) = (
        ImageKey::from("a.svg"),
        ImageKey::from("b.png"),
        ImageKey::from("c.png"),
    );
    assert_eq!(images.opaque(&a), Some(0.25..0.75));
    assert_eq!(images.opaque(&b), Some(0.25..0.375));
    assert_eq!(images.opaque(&c), Some(0.0..1.0));
    assert_eq!(images.opaque(&ImageKey::from("none.png")), None);
    // A second call reads the answer kept, not the image.
    images.by_key.remove(&a);
    assert_eq!(images.opaque(&a), Some(0.25..0.75));
    // A new image under the key has its own.
    images.insert("b.png", Ok(Source::Raster((RgbaImage::new(4, 8)).into())));
    assert_eq!(images.opaque(&b), Some(0.0..1.0));
}

#[test]
fn the_opaque_rows_of_a_large_svg_are_found_on_a_small_drawing() {
    // Drawn at their natural size, these would take 25 MB, and 4 GB.
    for (width, height) in [(2_500, 2_500), (1_000_000_000, 40), (40, 100_000_000)] {
        let svg = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}">
            <rect y="25%" width="100%" height="50%" fill="red"/></svg>"#
        );
        let Ok(Source::Svg(svg)) = crate::typeset::images::decode::decode(
            svg.as_bytes(),
            crate::typeset::images::decode::DEFAULT_MAX_FILE_SIZE,
            &crate::typeset::fonts::Fonts::none(),
        ) else {
            panic!("not an SVG");
        };
        let (wide, high) = measuring_size(&svg);
        assert!(wide <= 4096 && high <= 1024, "{wide} by {high}");
        let mut images = Images::new();
        images.insert("a.svg", Ok(Source::Svg(svg)));
        assert_eq!(images.opaque(&ImageKey::from("a.svg")), Some(0.25..0.75));
    }
}

#[test]
fn an_image_is_hashed_when_asked_and_once_and_not_when_it_is_inserted() {
    let mut images = Images::new();
    let pixels = |red| image::RgbaImage::from_pixel(8, 8, image::Rgba([red, 0, 0, 255]));
    images.insert("a.png", Ok(Source::Raster((pixels(1)).into())));
    // Inserting costs no hash: it is made when the cache asks.
    assert!(images.prints.borrow().is_empty());
    let key = ImageKey::from("a.png");
    let first = images.print(&key).expect("a loaded image has one");
    assert_eq!(images.prints.borrow().len(), 1);
    assert_eq!(images.print(&key), Some(first));
    // The same pixels loaded again are the same, other pixels not, and
    // a failure has none.
    images.insert("a.png", Ok(Source::Raster((pixels(1)).into())));
    assert_eq!(images.print(&key), Some(first));
    images.insert("a.png", Ok(Source::Raster((pixels(2)).into())));
    assert_ne!(images.print(&key), Some(first));
    images.insert("a.png", Err(ImageError::Missing("a.png".into())));
    assert_eq!(images.print(&key), None);
}

#[test]
fn keeps_the_document_order() {
    let mut images = Images::new();
    for url in ["b.png", "a.png", "c.png"] {
        images.insert(url, Err(ImageError::Remote));
    }
    images.insert("a.png", Err(ImageError::InvalidData));
    let urls: Vec<String> = images.iter().map(|(key, _)| key.to_string()).collect();
    assert_eq!(urls, ["b.png", "a.png", "c.png"]);
    assert_eq!(
        images.get(&"a.png".into()),
        Some(&Err(ImageError::InvalidData))
    );
}

#[test]
fn keeps_a_block_apart_from_a_url_with_the_same_text() {
    let block = ImageKey::rendered("mermaid", "a.png");
    let mut images = Images::new();
    images.insert("a.png", Err(ImageError::Remote));
    images.insert(block.clone(), Err(ImageError::UnknownFormat));
    assert_eq!(images.len(), 2);
    assert_eq!(images.get(&block), Some(&Err(ImageError::UnknownFormat)));
    assert_eq!(
        texts(images.warnings()),
        [
            "a.png: remote images are not loaded",
            "mermaid block: not an image format kiri knows",
        ]
    );
}

#[test]
fn a_warning_has_the_kind_and_the_subject_it_is_about() {
    let mut images = Images::new();
    images.insert("gone.png", Err(ImageError::Missing("/doc/gone.png".into())));
    images.insert(
        ImageKey::rendered("mermaid", "x"),
        Err(ImageError::Diagram {
            name: "mermaid diagram on line 3".into(),
            reason: "parse error".into(),
        }),
    );
    images.insert("https://example.com/a.png", Err(ImageError::Remote));
    images.insert("", Err(ImageError::NoPath));
    let told = images.warnings();
    let seen: Vec<_> = told
        .iter()
        .map(|d| (d.code, d.subject.as_deref(), d.message.as_str()))
        .collect();
    assert_eq!(
        seen,
        [
            (Code::Image, Some("/doc/gone.png"), "file not found"),
            (
                Code::Diagram,
                Some("mermaid diagram on line 3"),
                "parse error"
            ),
            (
                Code::Image,
                Some("https://example.com/a.png"),
                "remote images are not loaded"
            ),
            (Code::Image, None, "an image URL is empty"),
        ]
    );
    assert!(told.iter().all(|d| d.file.is_none()));
}

#[test]
fn warns_about_each_image_that_did_not_load_in_document_order() {
    let mut images = Images::new();
    images.insert("https://example.com/a.png", Err(ImageError::Remote));
    images.insert("ok.png", Ok(Source::Raster((RgbaImage::new(1, 1)).into())));
    images.insert("gone.png", Err(ImageError::Missing("/doc/gone.png".into())));
    images.insert("data:image/png;base64,AAAA", Err(ImageError::UnknownFormat));
    images.insert("file://?x", Err(ImageError::NoPath));
    images.insert("", Err(ImageError::NoPath));
    assert_eq!(
        texts(images.warnings()),
        [
            "https://example.com/a.png: remote images are not loaded",
            "/doc/gone.png: file not found",
            "data: URL: not an image format kiri knows",
            "file://?x: the URL names no file",
            "an image URL is empty",
        ]
    );
}

fn measured(size: (u32, u32), bytes: u64) -> Measured {
    Measured {
        size,
        unit: Unit::Pixel,
        bytes,
        print: None,
    }
}

#[test]
fn a_sized_key_is_as_one_whose_pixels_were_let_go_of() {
    let mut images = Images::new();
    let a = ImageKey::from("a.png");
    images.wait(a.clone(), Placeholder::Unsized);
    images.sized(a.clone(), measured((40, 30), 4800));
    assert!(images.get(&a).is_none());
    assert!(images.is_evicted(&a));
    assert!(images.has_evicted());
    assert_eq!(images.evicted_size(&a), Some((40, 30)));
    assert_eq!(images.evicted_bytes(&a), Some(4800));
    assert_eq!(images.extent(&a), Some(((40, 30), Unit::Pixel)));
    // It holds no bytes of pixels, and it is a picture of the store.
    assert_eq!(images.held_bytes(), 0);
    assert!(!images.is_empty());
    // The size is no outcome to tell of: no late mark, and the
    // placeholder of a size not yet known is gone.
    assert!(images.late.is_empty());
    assert!(images.placeholder(&a).is_none());
    assert!(images.late_warnings(true).is_empty());
}

#[test]
fn a_size_note_carries_the_print_of_the_pixels_let_go_of_and_a_new_measure_has_none() {
    let mut images = Images::new();
    let (a, b) = (ImageKey::from("a.png"), ImageKey::from("b.png"));
    images.insert(a.clone(), raster(10, 10));
    images.insert(b.clone(), raster(9, 9));
    let print = images.print(&a).expect("a print");
    images.evict(&a);
    // The notes of the keys without pixels carry the print, and a store
    // that takes them has it, as a reload's does.
    let notes = images.size_notes(&[0]);
    assert_eq!(notes[&a].print, Some(print));
    let mut kept = Images::new();
    kept.sized(a.clone(), notes[&a]);
    assert_eq!(kept.print(&a), Some(print));
    // A measure of the file knows nothing of the pixels: no print stays.
    kept.sized(a.clone(), measured((10, 10), 400));
    assert_eq!(kept.print(&a), None);
    // A key whose print was never made has none in its note.
    images.evict(&b);
    assert_eq!(images.size_notes(&[0])[&b].print, None);
}

#[test]
fn a_sized_key_comes_once_in_the_order_whether_or_not_its_pixels_come_after() {
    let mut images = Images::new();
    let (a, b, c) = (
        ImageKey::from("a.png"),
        ImageKey::from("b.png"),
        ImageKey::from("c.png"),
    );
    images.insert(a.clone(), raster(2, 2));
    images.sized(b.clone(), measured((9, 9), 324));
    images.sized(b.clone(), measured((9, 9), 324));
    images.insert(c.clone(), raster(2, 2));
    // The pixels of the sized key come at last, in the order it had.
    images.came(b.clone(), Ok(Source::Raster((RgbaImage::new(9, 9)).into())));
    let keys: Vec<_> = images.iter().map(|(key, _)| key.clone()).collect();
    assert_eq!(keys, [a, b.clone(), c]);
    assert_eq!(images.order.iter().filter(|key| **key == b).count(), 1);
    // Reading it brings the note away, as it does for an evicted key.
    assert!(!images.is_evicted(&b));
    assert_eq!(images.extent(&b), None);
}

#[test]
fn a_size_does_not_replace_an_outcome_and_an_evicted_key_gets_the_new_note() {
    let mut images = Images::new();
    let a = ImageKey::from("a.png");
    images.insert(a.clone(), raster(2, 2));
    images.sized(a.clone(), measured((9, 9), 324));
    assert!(images.get(&a).is_some() && !images.is_evicted(&a));
    // A key that was let go of and is measured again, as when its file
    // changed, has the new size and bytes, and is in the order once.
    images.evict(&a);
    images.sized(a.clone(), measured((5, 5), 100));
    assert_eq!(images.evicted_size(&a), Some((5, 5)));
    assert_eq!(images.evicted_bytes(&a), Some(100));
    assert_eq!(images.order.iter().filter(|key| **key == a).count(), 1);
}

#[test]
fn a_sized_key_is_taken_aside_restored_and_forgotten_as_an_evicted_one() {
    let mut images = Images::new();
    let key = |name: &str, document: usize| ImageKey::from(name).in_document(document);
    images.insert(key("a.png", 3), raster(4, 4));
    images.sized(key("b.png", 3), measured((9, 7), 252));
    images.insert(key("c.png", 3), raster(4, 4));
    images.sized(key("d.png", 0), measured((5, 5), 100));
    let taken = images.take_besides(&[0]);
    // The sized key of document 3 went, with its place and its note.
    assert_eq!(
        taken.order,
        [key("a.png", 3), key("b.png", 3), key("c.png", 3)]
    );
    assert!(taken.is_evicted(&key("b.png", 3)));
    assert_eq!(taken.extent(&key("b.png", 3)), Some(((9, 7), Unit::Pixel)));
    assert!(!images.is_evicted(&key("b.png", 3)));
    assert_eq!(images.extent(&key("b.png", 3)), None);
    assert!(images.is_evicted(&key("d.png", 0)));
    images.restore(taken);
    assert_eq!(
        images.order,
        [
            key("d.png", 0),
            key("a.png", 3),
            key("b.png", 3),
            key("c.png", 3)
        ]
    );
    assert!(images.is_evicted(&key("b.png", 3)));
    assert_eq!(images.evicted_size(&key("b.png", 3)), Some((9, 7)));
    assert_eq!(images.evicted_bytes(&key("b.png", 3)), Some(252));
    let keys: Vec<_> = images.iter().map(|(key, _)| key.clone()).collect();
    assert_eq!(keys, [key("a.png", 3), key("c.png", 3)]);
    // Forgetting the document takes the note and the place away.
    images.forget(3);
    assert!(!images.is_evicted(&key("b.png", 3)));
    assert_eq!(images.extent(&key("b.png", 3)), None);
    assert_eq!(images.order, [key("d.png", 0)]);
}

/// The links of a test: one to page `to`.
fn links_to(to: usize) -> Vec<PageLink> {
    vec![PageLink {
        pieces: vec![Piece {
            left: 1.0,
            top: 2.0,
            right: 3.0,
            bottom: 4.0,
        }],
        target: LinkTarget::Page(to),
        spot: 0,
        frame: None,
    }]
}

/// The key of page `number` of the document numbered `document`, `width`
/// pixels wide.
fn page_key(document: usize, number: usize, width: u32) -> ImageKey {
    ImageKey::Page {
        document,
        number,
        width,
    }
}

#[test]
fn the_links_of_a_page_stay_when_its_pictures_go() {
    let mut images = Images::new();
    let (narrow, wide) = (page_key(0, 3, 100), page_key(0, 3, 200));
    images.insert(narrow.clone(), raster(100, 50));
    images.set_page_links(&narrow, links_to(7));
    assert_eq!(images.page_links(0, 3), links_to(7));
    images.evict(&narrow);
    assert_eq!(images.page_links(0, 3), links_to(7), "evicted");
    images.insert(wide.clone(), raster(200, 100));
    images.remove(&narrow);
    assert_eq!(images.page_links(0, 3), links_to(7), "another width");
    images.remove_all(&HashSet::from([wide.clone()]));
    assert_eq!(images.page_links(0, 3), links_to(7), "all removed");
    // A picture of the page drawn again has its links anew.
    images.set_page_links(&wide, Vec::new());
    assert_eq!(images.page_links(0, 3), []);
}

#[test]
fn the_links_of_a_document_go_with_it_and_come_back_with_it() {
    let mut images = Images::new();
    for (document, to) in [(0, 2), (3, 5)] {
        images.set_page_links(&page_key(document, 1, 10), links_to(to));
    }
    let taken = images.take_besides(&[0]);
    assert_eq!(images.page_links(0, 1), links_to(2));
    assert_eq!(images.page_links(3, 1), []);
    images.restore(taken);
    assert_eq!(images.page_links(3, 1), links_to(5));
    images.forget(3);
    assert_eq!(images.page_links(3, 1), []);
    assert_eq!(images.page_links(0, 1), links_to(2), "another document");
}

#[test]
fn the_links_of_what_is_taken_in_come_with_it() {
    let mut images = Images::new();
    let mut other = Images::new();
    let key = page_key(0, 1, 10);
    other.insert(key.clone(), raster(10, 10));
    other.set_page_links(&key, links_to(2));
    images.extend(other);
    assert_eq!(images.page_links(0, 1), links_to(2));
}

#[test]
fn an_image_that_is_no_page_has_no_links() {
    let mut images = Images::new();
    images.set_page_links(&ImageKey::from("a.png"), links_to(2));
    assert_eq!(images.page_links(0, 0), []);
}

/// The bytes that the links of `links_to` are counted as.
fn bytes_of_links() -> u64 {
    (size_of::<PageLink>() + size_of::<Piece>()) as u64
}

/// Draws page `number` with a link to it and lets go of its picture.
fn drawn_and_let_go(images: &mut Images, number: usize) {
    let key = page_key(0, number, 100);
    images.set_page_links(&key, links_to(number));
    images.insert(key.clone(), raster(100, 50));
    images.evict(&key);
}

/// Which of the pages 1 to `pages` have links.
fn with_links(images: &Images, pages: usize) -> Vec<usize> {
    (1..=pages)
        .filter(|&number| !images.page_links(0, number).is_empty())
        .collect()
}

#[test]
fn past_the_limit_the_links_of_the_least_recently_drawn_pages_are_dropped() {
    let mut images = Images::new();
    images.set_link_limit(2 * bytes_of_links());
    drawn_and_let_go(&mut images, 1);
    drawn_and_let_go(&mut images, 2);
    assert_eq!(with_links(&images, 4), [1, 2]);
    // Drawn again, page 1 is the newer of the two.
    drawn_and_let_go(&mut images, 1);
    drawn_and_let_go(&mut images, 3);
    assert_eq!(with_links(&images, 4), [1, 3]);
    drawn_and_let_go(&mut images, 4);
    assert_eq!(with_links(&images, 4), [3, 4]);
    // A page whose links were dropped has them again once it is drawn.
    drawn_and_let_go(&mut images, 2);
    assert_eq!(images.page_links(0, 2), links_to(2));
}

#[test]
fn a_page_with_a_picture_or_a_stand_in_keeps_its_links_past_the_limit() {
    let mut images = Images::new();
    images.set_link_limit(0);
    let held = page_key(0, 1, 100);
    images.set_page_links(&held, links_to(1));
    images.insert(held.clone(), raster(100, 50));
    // Page 2 shows its picture of the width before while the new one loads.
    drawn_and_let_go(&mut images, 2);
    images.wait(
        page_key(0, 2, 200),
        Placeholder::Old(raster(100, 50).unwrap()),
    );
    drawn_and_let_go(&mut images, 3);
    // Page 4 is being kept now, before its picture goes in.
    images.set_page_links(&page_key(0, 4, 100), links_to(4));
    assert_eq!(with_links(&images, 4), [1, 2, 4]);
}

#[test]
fn links_count_as_what_their_vectors_and_addresses_hold() {
    let piece = Piece {
        left: 1.0,
        top: 2.0,
        right: 3.0,
        bottom: 4.0,
    };
    // Room for four pieces and two links, of which three and one are used.
    let mut pieces = Vec::with_capacity(4);
    pieces.extend([piece; 3]);
    let address = "https://kiri.example/a".to_owned();
    let mut links = Vec::with_capacity(2);
    links.push(PageLink {
        pieces,
        target: LinkTarget::Address(address),
        spot: 0,
        frame: None,
    });
    let held = 2 * size_of::<PageLink>() + 4 * size_of::<Piece>() + 22;
    assert_eq!(links::bytes(&links), held as u64);
}
