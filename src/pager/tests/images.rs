use std::cell::Cell;
use std::rc::Rc;

use super::*;

/// All the pager writes for `document` with `inputs` on `terminal`,
/// reloading it from `then` when there is one.
fn written(
    document: &Document,
    mut inputs: Inputs,
    terminal: &mut Fake,
    then: Option<&mut Then>,
) -> String {
    run_document(
        document,
        &mut inputs,
        Options {
            files: then.map(|then| then as &mut dyn SourceFiles),
            ..Options::new(SearchCase::Smart)
        },
        terminal,
    );
    String::from_utf8(terminal.out.clone()).unwrap()
}

/// How many images `out` sends.
pub(super) fn transmits(out: &str) -> usize {
    out.matches("\x1b_Ga=T,").count()
}

#[test]
fn an_image_is_sent_before_its_first_row() {
    let (document, inputs) = pictured([255, 0, 0, 255]);
    let mut terminal = Fake::new(60, 6, &[b"q"]);
    let out = written(&document, inputs, &mut terminal, None);
    assert_eq!(transmits(&out), 1, "{out:?}");
    let sent = out.find("\x1b_Ga=T,").unwrap();
    let shown = out
        .find(crate::present::kitty::graphics::PLACEHOLDER)
        .unwrap();
    assert!(sent < shown, "{out:?}");
}

#[test]
fn on_sixel_an_image_is_drawn_with_its_rows_and_no_kitty_command_is_written() {
    let (document, mut inputs) = pictured([255, 0, 0, 255]);
    inputs.caps = Capabilities::sixel(80);
    let mut terminal = Fake::new(60, 6, &[b"q"]);
    let out = written(&document, inputs, &mut terminal, None);
    // The square is one row of cells: a sixel for it, and nothing for
    // kitty, not even the deletion of the image when the pager quits.
    assert_eq!(out.matches("\x1bP").count(), 1, "{out:?}");
    assert!(!out.contains("\x1b_G"), "{out:?}");
    assert!(!out.contains(crate::present::kitty::graphics::PLACEHOLDER));
}

/// A document with a picture of 4 × 2 cells in four stripes, red, blue,
/// green and yellow, whose cells are each two colours one above the other,
/// and the capabilities of a terminal that shows it in blocks.
fn striped() -> (Document, Inputs) {
    let document = crate::typeset::parse::parse("Above\n\n![stripes](stripes.png)\n\nBelow\n");
    let mut inputs = Inputs::new(Capabilities::blocks(80));
    let stripes = image::RgbaImage::from_fn(40, 40, |_, y| {
        image::Rgba(match y / 10 {
            0 => [255, 0, 0, 255],
            1 => [0, 0, 255, 255],
            2 => [0, 255, 0, 255],
            _ => [255, 255, 0, 255],
        })
    });
    inputs.images.insert(
        "stripes.png",
        Ok(crate::images::Source::Raster((stripes).into())),
    );
    (document, inputs)
}

// Blocks are not among the terminals of `on_both`: that would grow the
// slowest suite by half, and a frame of blocks has no sends or ids to
// compare with kitty's. Their frame is pinned here and in the output tests.
#[test]
fn in_blocks_a_picture_is_two_rows_of_characters_and_nothing_else_is_written() {
    let (document, inputs) = striped();
    let mut terminal = Fake::new(60, 8, &[b"q"]);
    let out = written(&document, inputs, &mut terminal, None);
    assert!(!out.contains("\x1b_G"), "no kitty command: {out:?}");
    assert!(!out.contains("\x1bP"), "no sixel: {out:?}");
    assert_eq!(out.matches('▀').count(), 8, "{out:?}");
    // The first frame, one piece to a line, as the pager writes it.
    let frame = terminal.frames().remove(0);
    let pieces: Vec<String> = (frame.split('\x1b'))
        .filter(|piece| !piece.is_empty())
        .map(|piece| format!("ESC{}", piece.escape_debug()))
        .collect();
    insta::assert_snapshot!(pieces.join("\n"));
}

/// The file of `document`, whose image `square.png` is in `rgba` when it is
/// read, which a test may change meanwhile.
pub(super) struct Repaint {
    document: Document,
    rgba: Rc<Cell<[u8; 4]>>,
    /// The colour at the start, with which the file is as it was [`READ`].
    first: [u8; 4],
}

impl Repaint {
    pub(super) fn new(document: &Document, rgba: Rc<Cell<[u8; 4]>>) -> Self {
        let document = document.clone();
        let first = rgba.get();
        Self {
            document,
            rgba,
            first,
        }
    }

    /// The file as it is now: another colour than the first is another
    /// length.
    fn looks(&self) -> Look {
        let changed = u32::from_le_bytes(self.rgba.get()) ^ u32::from_le_bytes(self.first);
        Look {
            length: changed.into(),
            ..READ
        }
    }
}

impl SourceFiles for Repaint {
    fn reread(
        &mut self,
        _: &Reread,
        _: Option<&crate::typeset::model::Document>,
        images: &mut Images,
        _: &mut Loads,
        _: &Capabilities,
    ) -> (Option<Look>, Reloaded) {
        images.insert("square.png", Ok(square(self.rgba.get())));
        let document = Reloaded::Document(self.document.clone());
        (Some(self.looks()), document)
    }

    fn look(&mut self, _: &Path) -> Result<Look, String> {
        Ok(self.looks())
    }
}

/// All the pager writes for `document`, whose image is `square.png`
/// in `before`, when `r` reloads it with the image in `after`.
fn repainted(document: &Document, before: [u8; 4], after: [u8; 4]) -> String {
    let (_, mut inputs) = pictured(before);
    let mut terminal = Fake::new(60, 6, &[b"r"]);
    let mut repaint = Repaint::new(document, Rc::new(Cell::new(after)));
    let reload: &mut dyn SourceFiles = &mut repaint;
    run_document(
        document,
        &mut inputs,
        Options {
            files: Some(reload),
            ..Options::new(SearchCase::Smart)
        },
        &mut terminal,
    );
    String::from_utf8(terminal.out).unwrap()
}

#[test]
fn an_image_the_terminal_holds_is_not_sent_again_after_a_resize() {
    let (document, inputs) = pictured([255, 0, 0, 255]);
    let mut terminal = Fake::new(60, 6, &[b""]);
    // Wider, and the image at the same size.
    terminal.sizes.push_back(window(70, 6));
    let out = written(&document, inputs, &mut terminal, None);
    assert_eq!(terminal.frames().len(), 2, "{out:?}");
    assert_eq!(
        out.matches(crate::present::kitty::graphics::PLACEHOLDER)
            .count(),
        4
    );
    assert_eq!(transmits(&out), 1, "{out:?}");
}

#[test]
fn a_reload_that_leaves_the_image_as_it_was_does_not_send_it_again() {
    let (document, _) = pictured([255, 0, 0, 255]);
    let out = repainted(&document, [255, 0, 0, 255], [255, 0, 0, 255]);
    assert_eq!(transmits(&out), 1, "{out:?}");
}

#[test]
fn a_changed_image_is_sent_anew_and_the_old_one_deleted() {
    let (document, _) = pictured([255, 0, 0, 255]);
    let out = repainted(&document, [255, 0, 0, 255], [0, 0, 255, 255]);
    let sent = sent_ids(&out);
    assert_eq!(sent.len(), 2, "{out:?}");
    assert_ne!(sent[0], sent[1]);
    // The old image goes before the new one comes, and the new one on
    // quitting.
    assert_eq!(deleted_ids(&out), sent, "{out:?}");
    let deleted = out.find("\x1b_Ga=d,").unwrap();
    assert!(deleted < out.rfind("\x1b_Ga=T,").unwrap(), "{out:?}");
}

#[test]
fn a_layout_without_the_image_deletes_it_as_its_frame_is_drawn() {
    let (document, inputs) = pictured([255, 0, 0, 255]);
    let without = crate::typeset::parse::parse("Above\n\nBelow\n");
    let mut then = Then::new([Reloaded::Document(without)]);
    let mut terminal = Fake::new(60, 6, &[b"r"]);
    let out = written(&document, inputs, &mut terminal, Some(&mut then));
    let sent = sent_ids(&out);
    assert_eq!(sent.len(), 1, "{out:?}");
    assert_eq!(deleted_ids(&out), sent, "{out:?}");
    // In the frame of the new layout, before anything else in it.
    let frames = terminal.frames();
    let last = frames.last().unwrap();
    assert!(last.starts_with("\x1b_Ga=d,"), "{frames:#?}");
}

#[test]
fn a_resize_that_shows_the_image_smaller_deletes_the_larger_one() {
    let (document, mut inputs) = pictured([255, 0, 0, 255]);
    let wide = image::RgbaImage::from_pixel(400, 20, image::Rgba([0, 255, 0, 255]));
    let wide = crate::images::Source::Raster((wide).into());
    inputs.images.insert("square.png", Ok(wide));
    let mut terminal = Fake::new(60, 6, &[b""]);
    terminal.sizes.push_back(window(30, 6));
    let out = written(&document, inputs, &mut terminal, None);
    let sent = sent_ids(&out);
    assert_eq!(sent.len(), 2, "{out:?}");
    // The smaller one goes on quitting.
    assert_eq!(deleted_ids(&out), sent, "{out:?}");
}

#[test]
fn quitting_deletes_every_image_the_terminal_holds() {
    // q, and Ctrl+C once the keys run out, each after a resize.
    for keys in [&[b"".as_slice(), b"q"][..], &[b""]] {
        let (document, mut inputs) = pictured([255, 0, 0, 255]);
        let wide = image::RgbaImage::from_pixel(400, 20, image::Rgba([0, 255, 0, 255]));
        let wide = crate::images::Source::Raster((wide).into());
        inputs.images.insert("square.png", Ok(wide));
        let mut terminal = Fake::new(60, 6, keys);
        // The image smaller in a narrower window.
        terminal.sizes.push_back(window(30, 6));
        let out = written(&document, inputs, &mut terminal, None);
        let sent = sent_ids(&out);
        assert_eq!(sent.len(), 2, "{out:?}");
        // The wide image as the window narrows, the narrow one on
        // quitting, after the last frame.
        assert_eq!(deleted_ids(&out), sent, "{out:?}");
        let last = out.rsplit("\x1b[?2026l").next().unwrap();
        let quit = format!("\x1b_Ga=d,d=I,i={},q=2\x1b\\", sent[1]);
        assert_eq!(last, quit, "{out:?}");
    }
}

/// All the pager writes for a document that shows `square.png` and
/// `twin.png`, both of the same red pixels and so of the same id,
/// when `r` reloads it as `after` with `square.png` in `rgba`.
fn twins_reloaded(after: &str, rgba: [u8; 4]) -> String {
    let red = [255, 0, 0, 255];
    let document = crate::typeset::parse::parse("![a](square.png)\n\n![b](twin.png)\n");
    let (_, mut inputs) = pictured(red);
    inputs.images.insert("twin.png", Ok(square(red)));
    let mut repaint = Repaint::new(
        &crate::typeset::parse::parse(after),
        Rc::new(Cell::new(rgba)),
    );
    let reload: &mut dyn SourceFiles = &mut repaint;
    let mut terminal = Fake::new(60, 6, &[b"r"]);
    run_document(
        &document,
        &mut inputs,
        Options {
            files: Some(reload),
            ..Options::new(SearchCase::Smart)
        },
        &mut terminal,
    );
    String::from_utf8(terminal.out).unwrap()
}

#[test]
fn a_changed_image_keeps_the_id_another_placement_still_shows() {
    let out = twins_reloaded("![a](square.png)\n\n![b](twin.png)\n", [0, 0, 255, 255]);
    let sent = sent_ids(&out);
    // The twins are sent once, under one id, and `square.png` anew.
    assert_eq!(sent.len(), 2, "{out:?}");
    assert_ne!(sent[0], sent[1], "{out:?}");
    // `twin.png` still shows the red one until the pager quits.
    let (running, quitting) = until_quit(&out);
    assert_eq!(deleted_ids(running), [0; 0], "{out:?}");
    assert_eq!(sorted(deleted_ids(quitting)), sorted(sent), "{out:?}");
}

#[test]
fn a_layout_without_one_placement_keeps_the_id_the_other_shows() {
    let out = twins_reloaded("![b](twin.png)\n", [255, 0, 0, 255]);
    let sent = sent_ids(&out);
    assert_eq!(sent.len(), 1, "{out:?}");
    let (running, quitting) = until_quit(&out);
    assert_eq!(deleted_ids(running), [0; 0], "{out:?}");
    assert_eq!(deleted_ids(quitting), [sent[0]], "{out:?}");
}

#[test]
fn new_cell_pixels_send_the_image_again_and_delete_the_old_one() {
    let (document, inputs) = pictured([255, 0, 0, 255]);
    let mut terminal = Fake::new(60, 6, &[b""]);
    // Wider cells, as after another font: 12 × 20 pixels. The image
    // is as large and covers as many cells, but they are others.
    terminal.sizes.push_back(WindowSize {
        width: 720,
        height: 120,
        ..window(60, 6)
    });
    let out = written(&document, inputs, &mut terminal, None);
    let sent = sent_ids(&out);
    assert_eq!(sent.len(), 2, "{out:?}");
    assert_ne!(sent[0], sent[1], "{out:?}");
    // The old one goes as the new layout's frame starts, and the new one
    // is sent right after it, both before the screen is cleared; the new
    // one is deleted on quitting.
    let frames = terminal.frames();
    let first = format!("\x1b_Ga=d,d=I,i={},q=2\x1b\\\x1b_Ga=T", sent[0]);
    assert!(frames[1].starts_with(&first), "{frames:#?}");
    let (data, clear) = (
        frames[1].find("a=T").unwrap(),
        frames[1].find("\x1b[H").unwrap(),
    );
    assert!(data < clear, "{frames:#?}");
    assert_eq!(deleted_ids(&out), sent, "{out:?}");
}

#[test]
fn a_new_cell_size_loads_the_heading_images_for_it() {
    let key = |cell, headings| kiri_heading(cell, headings);
    // Cells of 10 × 20 pixels, then of 8 × 16 when the font gets smaller,
    // or of the same size in a wider window. Without images, as
    // `--no-images` makes `auto` `sized`, nothing loads.
    let pixels = |columns: u16, cell: (u16, u16)| WindowSize {
        columns,
        rows: 6,
        width: columns * cell.0,
        height: 6 * cell.1,
    };
    let auto = crate::typeset::inputs::Headings::Auto;
    let sized = crate::typeset::inputs::Headings::Sized;
    for (after, headings, loads) in [
        ((8, 16), auto, true),
        ((10, 20), auto, false),
        ((8, 16), sized, false),
    ] {
        let mut terminal = Fake::new(60, 6, &[b"", b"", b"q"]);
        terminal.size = pixels(60, (10, 20));
        terminal.sizes = [pixels(60, (10, 20)), pixels(70, after)].into();
        let mut inputs = Inputs::new(Capabilities {
            text_sizing: false,
            cell_pixels: Some((10, 20)),
            ..Capabilities::kitty(60)
        });
        let image = image::RgbaImage::from_pixel(100, 40, image::Rgba([200, 30, 30, 255]));
        let text = crate::images::Source::Text {
            image,
            breaks: Vec::new(),
            ends: vec![10],
        };
        inputs.images.insert(key((10, 20), headings), Ok(text));
        inputs.headings = headings;
        let mut background = Loads::new();
        let (settings, env) = (plain_settings(), crate::config::Environment::default());
        let options = Options {
            planner: Some(heading_planner(
                headings,
                inputs.theme.clone(),
                &settings,
                &env,
            )),
            ..Options::new(SearchCase::Smart)
        };
        run_document_in(
            &crate::typeset::parse::parse("# Kiri\n\nText\n"),
            &mut inputs,
            options,
            &mut background,
            &mut terminal,
        );
        let wanted = key(after, headings);
        // Asked for once the window told the new cells: loading, or come.
        let asked = background.loading(&wanted)
            || inputs.images.placeholder(&wanted).is_some()
            || (wanted != key((10, 20), headings) && inputs.images.get(&wanted).is_some());
        let keys: Vec<_> = inputs.images.iter().map(|(key, _)| key.clone()).collect();
        assert_eq!(asked, loads, "{after:?} {headings:?}: {keys:?}");
        background.halt();
    }
}

#[test]
fn a_heading_picture_of_an_old_cell_size_is_removed_for_room_and_loads_again() {
    // Two heading pictures of 100 × 40 pixels, 16 000 bytes each, and a
    // budget of 10 000: not even one fits, and the one in view stays only
    // because it is protected. After the zoom to the cells of 8 × 16 the
    // picture of 10 × 20 is in no view's note, so it is removed (not let go
    // of, which keeps it as a placeholder) and read again for the old cells.
    let key = |cell| kiri_heading(cell, crate::typeset::inputs::Headings::Auto);
    let (old, new) = ((10, 20), (8, 16));
    let pixels = |columns: u16, cell: (u16, u16)| WindowSize {
        columns,
        rows: 6,
        width: columns * cell.0,
        height: 6 * cell.1,
    };
    let picture = || {
        let image = image::RgbaImage::from_pixel(100, 40, image::Rgba([200, 30, 30, 255]));
        crate::images::Source::Text {
            image,
            breaks: Vec::new(),
            ends: vec![10],
        }
    };
    let mut inputs = Inputs::new(Capabilities {
        text_sizing: false,
        cell_pixels: Some(old),
        ..Capabilities::kitty(60)
    });
    inputs.images.insert(key(old), Ok(picture()));
    inputs.headings = crate::typeset::inputs::Headings::Auto;
    let asked = crate::load::testing::Expecting::default();
    let came = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let deliver = || {
        let (asked, came) = (asked.clone(), came.clone());
        Some(Box::new(move |_| {
            for (key, arrival) in asked.0.borrow_mut().drain(..) {
                if !arrival.stopped() {
                    came.borrow_mut().push(key);
                    arrival.come(Ok(picture()));
                }
            }
        }) as Box<dyn FnMut(usize)>)
    };
    let mut loads = Loads::with(Box::new(asked.clone()));
    let (settings, env) = (plain_settings(), crate::config::Environment::default());
    let theme = inputs.theme.clone();
    let options = || Options {
        planner: Some(heading_planner(
            crate::typeset::inputs::Headings::Auto,
            theme.clone(),
            &settings,
            &env,
        )),
        image_budget: 10_000,
        ..Options::new(SearchCase::Smart)
    };
    let mut terminal = Fake::new(60, 6, &[b"", b"", b"", b"", b"q"]);
    terminal.hook = deliver();
    terminal.size = pixels(60, old);
    terminal.sizes = [pixels(60, old), pixels(70, new)].into();
    run_document_in(
        &crate::typeset::parse::parse("# Kiri\n\nText\n"),
        &mut inputs,
        options(),
        &mut loads,
        &mut terminal,
    );
    let old_key = key(old);
    assert!(
        inputs.images.get(&old_key).is_none() && inputs.images.evicted_bytes(&old_key).is_none(),
        "the old heading was not removed: {:?}",
        inputs.images.iter().map(|(key, _)| key).collect::<Vec<_>>(),
    );
    // Back to the old cells, the heading is read again.
    let mut back = Fake::new(70, 6, &[b"", b"", b"", b"", b"q"]);
    back.hook = deliver();
    came.borrow_mut().clear();
    back.size = pixels(70, new);
    back.sizes = [pixels(70, new), pixels(60, old)].into();
    run_document_in(
        &crate::typeset::parse::parse("# Kiri\n\nText\n"),
        &mut inputs,
        options(),
        &mut loads,
        &mut back,
    );
    let came = came.borrow();
    assert!(
        came.contains(&old_key) && inputs.images.get(&old_key).is_some(),
        "the old heading was not read again: {came:?}"
    );
    loads.halt();
}

#[test]
fn a_cell_size_answer_loads_the_heading_images_for_it() {
    let key = |cell| kiri_heading(cell, crate::typeset::inputs::Headings::Auto);
    // Inside tmux the window tells tmux's guess of 16 x 32 pixels a cell
    // before and after the font changes, and kitty's answer tells 8 × 16
    // instead of the 10 × 20 detection found.
    let pixels = |columns: u16| WindowSize {
        columns,
        rows: 6,
        width: columns * 16,
        height: 6 * 32,
    };
    let mut terminal = Fake::new(60, 6, &[b"", b"\x1b[6;16;8t", b"q"]);
    terminal.size = pixels(60);
    terminal.sizes = [pixels(70)].into();
    let mut inputs = Inputs::new(Capabilities {
        text_sizing: false,
        cell_pixels: Some((10, 20)),
        carrier: crate::typeset::caps::Carrier::tmux(),
        ..Capabilities::kitty(60)
    });
    let image = image::RgbaImage::from_pixel(100, 40, image::Rgba([200, 30, 30, 255]));
    let text = crate::images::Source::Text {
        image,
        breaks: Vec::new(),
        ends: vec![10],
    };
    inputs.images.insert(key((10, 20)), Ok(text));
    inputs.headings = crate::typeset::inputs::Headings::Auto;
    let mut background = Loads::new();
    let (settings, env) = (plain_settings(), crate::config::Environment::default());
    let options = Options {
        planner: Some(heading_planner(
            crate::typeset::inputs::Headings::Auto,
            inputs.theme.clone(),
            &settings,
            &env,
        )),
        ..Options::new(SearchCase::Smart)
    };
    run_document_in(
        &crate::typeset::parse::parse("# Kiri\n\nText\n"),
        &mut inputs,
        options,
        &mut background,
        &mut terminal,
    );
    let wanted = key((8, 16));
    let asked = background.loading(&wanted)
        || inputs.images.placeholder(&wanted).is_some()
        || inputs.images.get(&wanted).is_some();
    let keys: Vec<_> = inputs.images.iter().map(|(key, _)| key.clone()).collect();
    assert!(asked, "{keys:?}");
    background.halt();
}

/// Reloads `document` and notes the cell size the terminal had then.
struct NoteCells<'a> {
    document: Document,
    cells: &'a std::cell::RefCell<Vec<Option<(u16, u16)>>>,
}

impl SourceFiles for NoteCells<'_> {
    fn reread(
        &mut self,
        _: &Reread,
        _: Option<&crate::typeset::model::Document>,
        _: &mut Images,
        _: &mut Loads,
        caps: &Capabilities,
    ) -> (Option<Look>, Reloaded) {
        self.cells.borrow_mut().push(caps.cell_pixels);
        (Some(READ), Reloaded::Document(self.document.clone()))
    }

    fn look(&mut self, _: &Path) -> Result<Look, String> {
        Ok(READ)
    }
}

#[test]
fn r_after_a_cell_size_answer_reloads_for_the_new_cells() {
    // The answer and `r` come in one read: the reload starts its loads
    // for the cells the answer tells.
    let cells = std::cell::RefCell::new(Vec::new());
    let document = crate::typeset::parse::parse("Text\n");
    let mut then = NoteCells {
        document: document.clone(),
        cells: &cells,
    };
    let mut terminal = Fake::new(60, 6, &[b"\x1b[6;16;8tr", b"q"]);
    let mut inputs = Inputs::new(Capabilities {
        cell_pixels: Some((10, 20)),
        ..Capabilities::kitty(60)
    });
    run_document(
        &document,
        &mut inputs,
        Options {
            files: Some(&mut then),
            ..Options::new(SearchCase::Smart)
        },
        &mut terminal,
    );
    assert_eq!(*cells.borrow(), [Some((8, 16))]);
}

#[test]
fn an_answer_after_r_in_one_read_reloads_for_the_new_cells() {
    // `r` ends the read's keys at once, but the answer behind it in the
    // same read still tells the cells the reload starts its loads for.
    let cells = std::cell::RefCell::new(Vec::new());
    let document = crate::typeset::parse::parse("Text\n");
    let mut then = NoteCells {
        document: document.clone(),
        cells: &cells,
    };
    let mut terminal = Fake::new(60, 6, &[b"r\x1b[6;16;8t", b"q"]);
    let mut inputs = Inputs::new(Capabilities {
        cell_pixels: Some((10, 20)),
        ..Capabilities::kitty(60)
    });
    run_document(
        &document,
        &mut inputs,
        Options {
            files: Some(&mut then),
            ..Options::new(SearchCase::Smart)
        },
        &mut terminal,
    );
    assert_eq!(*cells.borrow(), [Some((8, 16))]);
    // The answer is not lost for the layouts after the reload.
    assert_eq!(inputs.caps.cell_pixels, Some((8, 16)));
}

#[test]
fn the_terminal_s_cell_size_stays_until_the_window_s_changes() {
    // Inside tmux in a container the window tells tmux's guess of 16 x 32
    // pixels a cell, and kitty's answer of 10 x 20 came first. A window
    // whose cells stay the same does not replace it; a new font, which
    // changes the window's cells, does.
    let pixels = |cell: (u16, u16)| WindowSize {
        columns: 60,
        rows: 6,
        width: 60 * cell.0,
        height: 6 * cell.1,
    };
    let sent = |after| {
        let (document, mut inputs) = pictured([255, 0, 0, 255]);
        inputs.caps.cell_pixels = Some((10, 20));
        let mut terminal = Fake::new(60, 6, &[b"", b"", b"q"]);
        terminal.size = pixels((16, 32));
        terminal.sizes = [pixels((16, 32)), pixels(after)].into();
        let out = written(&document, inputs, &mut terminal, None);
        // The square's size in pixels, as many as a row's height.
        (out.split("\x1b_Ga=T,").skip(1))
            .map(|rest| {
                let at = rest.find(",s=").unwrap() + 3;
                let digits = rest[at..].chars().take_while(char::is_ascii_digit);
                digits.collect::<String>().parse::<u16>().unwrap()
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(sent((16, 32)), [20]);
    assert_eq!(sent((8, 16)), [20, 16]);
}

/// The size in pixels of each square the pager sends when the window
/// goes from 60 to 72 columns, with the cells of `cells` pixels before and
/// after as the window tells them, where detection found 10 × 20, and
/// `answer` comes after that: the terminal's answer to the query for its
/// cell size, if any. Also all that was written.
fn squares_after_a_new_font(
    tmux: bool,
    cells: [(u16, u16); 2],
    answer: &[u8],
) -> (Vec<u16>, String) {
    let pixels = |columns: u16, cell: (u16, u16)| WindowSize {
        columns,
        rows: 6,
        width: columns * cell.0,
        height: 6 * cell.1,
    };
    let (document, mut inputs) = pictured([255, 0, 0, 255]);
    inputs.caps.cell_pixels = Some((10, 20));
    inputs.caps.carrier = crate::typeset::caps::Carrier::tmux_if(tmux);
    let mut terminal = Fake::new(60, 6, &[b"", answer, b"q"]);
    terminal.size = pixels(60, cells[0]);
    terminal.sizes = [pixels(72, cells[1])].into();
    let out = written(&document, inputs, &mut terminal, None);
    // The square's size in pixels, as many as a row's height.
    let sent = (out.split("\x1b_Ga=T,").skip(1))
        .map(|rest| {
            let at = rest.find(",s=").unwrap() + 3;
            let digits = rest[at..].chars().take_while(char::is_ascii_digit);
            digits.collect::<String>().parse::<u16>().unwrap()
        })
        .collect();
    (sent, out)
}

/// kitty's answer to the cell size query for cells of 10 × 24 pixels, which
/// make a 20 × 20 square 30 × 24 (whole cells).
const TEN_BY_24: &[u8] = b"\x1b[6;24;10t";

#[test]
fn in_tmux_a_new_font_is_followed_by_the_cell_size_kitty_answers() {
    // The window tells tmux's guess of 16 x 32 pixels a cell before and
    // after the font changes. The page is laid out at once for the cells
    // known, and again when the answer tells others.
    let (sent, out) = squares_after_a_new_font(true, [(16, 32); 2], TEN_BY_24);
    assert_eq!(sent, [20, 30], "{out:?}");
    let query = "\x1bPtmux;\x1b\x1b[16t\x1b\\";
    assert_eq!(out.matches(query).count(), 1, "{out:?}");
    assert_eq!(out.matches("\x1b[16t").count(), 1, "wrapped: {out:?}");
}

#[test]
fn outside_tmux_a_window_without_pixels_is_asked_for_the_cell_size_too() {
    let (sent, out) = squares_after_a_new_font(false, [(0, 0); 2], TEN_BY_24);
    assert_eq!(sent, [20, 30], "{out:?}");
    assert_eq!(out.matches("\x1b[16t").count(), 1, "{out:?}");
    assert!(!out.contains("\x1bPtmux;"), "{out:?}");
}

#[test]
fn a_window_that_tells_its_pixels_outside_tmux_is_not_asked() {
    // As in kitty on the host: the window's cells are the terminal's.
    let (sent, out) = squares_after_a_new_font(false, [(10, 20), (10, 24)], b"");
    assert_eq!(sent, [20, 30], "{out:?}");
    assert!(!out.contains("\x1b[16t"), "{out:?}");
}

#[test]
fn an_answer_that_is_the_cell_size_in_use_does_not_lay_the_page_out_again() {
    let (sent, out) = squares_after_a_new_font(true, [(16, 32); 2], b"\x1b[6;20;10t");
    assert_eq!(sent, [20], "{out:?}");
    let drawn = out.matches("\x1b[?2026h").count();
    assert_eq!(drawn, 2, "the first frame and the one after the resize");
}

#[test]
fn of_several_answers_in_one_read_the_last_one_counts() {
    // Two font changes before the pager reads: 20 × 40 pixels a cell and
    // then 10 × 24, which makes the square 30 × 24.
    let both = b"\x1b[6;40;20t\x1b[6;24;10t";
    let (sent, out) = squares_after_a_new_font(true, [(16, 32); 2], both);
    assert_eq!(sent, [20, 30], "{out:?}");
    // The last one is the cells in use: nothing is laid out again.
    let both = b"\x1b[6;40;20t\x1b[6;20;10t";
    let (sent, out) = squares_after_a_new_font(true, [(16, 32); 2], both);
    assert_eq!(sent, [20], "{out:?}");
}

#[test]
fn a_key_after_an_answer_in_the_same_read_counts() {
    let (sent, out) = squares_after_a_new_font(true, [(16, 32); 2], b"\x1b[6;24;10t?");
    assert_eq!(sent, [20, 30], "{out:?}");
    assert!(out.contains(" Help "), "{out:?}");
}

#[test]
fn an_answer_kept_across_a_key_that_ends_the_frame_counts() {
    // `W` lays the page out again, and the answer before it in the read
    // is applied to that layout.
    let (sent, out) = squares_after_a_new_font(true, [(16, 32); 2], b"\x1b[6;24;10tW");
    assert_eq!(sent, [20, 30], "{out:?}");
}

#[test]
fn without_an_answer_the_pager_keeps_the_cell_size_it_has() {
    let (sent, out) = squares_after_a_new_font(true, [(16, 32); 2], b"");
    assert_eq!(sent, [20], "{out:?}");
    assert_eq!(out.matches("\x1b[16t").count(), 1, "{out:?}");
}

#[test]
fn a_narrower_window_rewraps_a_heading_image_without_a_new_image() {
    let mut terminal = Fake::new(100, 12, &[b"", b"", b"q"]);
    terminal.sizes = [window(100, 12), window(30, 12)].into();
    let mut inputs = Inputs::new(Capabilities {
        text_sizing: false,
        cell_pixels: Some((10, 20)),
        ..Capabilities::kitty(100)
    });
    inputs.theme = crate::typeset::theme::Theme::large_headings();
    let image = image::RgbaImage::from_pixel(900, 40, image::Rgba([200, 30, 30, 255]));
    let text = crate::images::Source::Text {
        image,
        breaks: vec![30, 60],
        ends: vec![28, 58, 90],
    };
    let key = inputs.drawn(crate::images::ImageKey::heading(
        1,
        "One two three",
        (10, 20),
    ));
    inputs.images.insert(key, Ok(text));
    run_document(
        &crate::typeset::parse::parse("# One two three\n\nText\n"),
        &mut inputs,
        Options::new(SearchCase::Smart),
        &mut terminal,
    );
    let frames = terminal.frames();
    let out: String = frames.concat();
    // Sent once, and shown whole, then with a line that starts at its
    // column 60: the colour of the id, then that column's placeholder.
    assert_eq!(out.matches("a=T").count(), 1, "{frames:#?}");
    let column = |at: usize| {
        let diacritic = crate::present::kitty::graphics::DIACRITICS[at];
        format!("m\u{10EEEE}\u{0305}{diacritic}")
    };
    assert!(frames[0].contains(&column(0)), "{frames:#?}");
    assert!(!frames[0].contains(&column(60)), "{frames:#?}");
    assert!(frames.last().unwrap().contains(&column(60)), "{frames:#?}");
}

/// All the pager writes for the picture on a terminal with kitty's
/// graphics wrapped for tmux if `tmux`, and the frames it draws, when the
/// terminal gives `keys`.
fn pictured_with(tmux: bool, keys: &[&[u8]]) -> (String, Vec<String>) {
    let (document, mut inputs) = pictured([255, 0, 0, 255]);
    inputs.caps.carrier = crate::typeset::caps::Carrier::tmux_if(tmux);
    let mut terminal = Fake::new(60, 6, keys);
    let out = written(&document, inputs, &mut terminal, None);
    (out, terminal.frames())
}

#[test]
fn under_tmux_the_images_are_sent_again_when_the_pane_comes_back() {
    // tmux dropped what was sent while the pane was not shown.
    let (out, frames) = pictured_with(true, &[b"\x1b[I"]);
    assert_eq!(frames.len(), 2, "{out:?}");
    let sent = sent_ids(&out);
    assert_eq!(sent.len(), 2, "{out:?}");
    assert_eq!(sent[0], sent[1]);
    let again = frames[1].find("\x1b_Ga=T,").unwrap();
    let shown = frames[1]
        .find(crate::present::kitty::graphics::PLACEHOLDER)
        .unwrap();
    assert!(again < shown, "{out:?}");
}

#[test]
fn after_tmux_shows_the_pane_again_the_frame_is_drawn_whole() {
    let (out, frames) = pictured_with(true, &[b"\x1b[O", b"", b"\x1b[I"]);
    assert!(frames.last().unwrap().contains("\x1b[2J"), "{out:?}");
}

#[test]
fn the_focus_coming_back_outside_tmux_changes_nothing() {
    let (out, frames) = pictured_with(false, &[b"\x1b[I"]);
    assert_eq!(frames.len(), 1, "{out:?}");
    assert_eq!(transmits(&out), 1, "{out:?}");
}

#[test]
fn on_sixel_the_focus_coming_back_and_a_lend_draw_the_screen_anew_with_its_sixel() {
    // xterm keeps only some of the sixels it drew when it redraws its
    // window, as it does when it gets the focus back. Ctrl+Z lends the
    // terminal for a stop.
    for key in [b"\x1b[I".as_slice(), b"\x1a"] {
        let (document, mut inputs) = pictured([255, 0, 0, 255]);
        inputs.caps = Capabilities::sixel(80);
        let mut terminal = Fake::new(60, 6, &[key]);
        let out = written(&document, inputs, &mut terminal, None);
        let frames = terminal.frames();
        assert_eq!(frames.len(), 2, "{out:?}");
        let last = frames.last().unwrap();
        assert!(last.contains("\x1b[2J"), "{out:?}");
        assert_eq!(last.matches("\x1bP").count(), 1, "{out:?}");
    }
}

#[test]
fn placed_pictures_are_sent_and_placed_again_after_a_lend() {
    let (document, mut inputs) = pictured([255, 0, 0, 255]);
    inputs.caps = super::placed::caps(80);
    let mut terminal = Fake::new(60, 6, &[b"\x1a"]);
    let out = written(&document, inputs, &mut terminal, None);
    let (before, after) = out.split_once(LENT).expect("lent");
    let sent = |out: &str| out.matches("\x1b_Ga=t,").count();
    let placed = |out: &str| out.matches("\x1b_Ga=p,").count();
    assert_eq!((sent(before), placed(before)), (1, 1), "{out:?}");
    assert!(before.contains("\x1b_Ga=d,d=I,"), "{out:?}");
    assert_eq!((sent(after), placed(after)), (1, 1), "{out:?}");
    let last = terminal.frames().pop().unwrap();
    assert!(last.contains("\x1b[2J"), "{out:?}");
}

#[test]
fn the_focus_going_and_coming_back_leaves_the_help_open() {
    for tmux in [false, true] {
        let (out, frames) = pictured_with(tmux, &[b"?", b"\x1b[O", b"\x1b[I"]);
        let last = frames.last().unwrap();
        assert!(last.contains(" Help "), "{out:?}");
    }
}

#[test]
fn ctrl_l_and_a_lend_draw_the_screen_and_send_its_images_again() {
    // Ctrl+L, and Ctrl+Z, which lends the terminal for a stop.
    for (tmux, key) in [
        (false, b"\x0c"),
        (true, b"\x0c"),
        (false, b"\x1a"),
        (true, b"\x1a"),
    ] {
        let (out, frames) = pictured_with(tmux, &[key]);
        assert_eq!(frames.len(), 2, "{key:?} {out:?}");
        assert!(frames[1].contains("\x1b[2J"), "{key:?} {out:?}");
        // Before a lend the picture is deleted, and after it sent again.
        if let Some((before, after)) = out.split_once(LENT) {
            assert_eq!(deleted_ids(before), sent_ids(before), "{out:?}");
            assert_eq!(sent_ids(after), sent_ids(before), "{out:?}");
        }
        let sent = sent_ids(&out);
        assert_eq!(sent.len(), 2, "{out:?}");
        assert_eq!(sent[0], sent[1]);
        assert_eq!(
            frames[1]
                .matches(crate::present::kitty::graphics::PLACEHOLDER)
                .count(),
            2
        );
    }
}

/// The id of the picture's image, as the pager sends it.
fn picture_id() -> u32 {
    let (out, _) = pictured_with(true, &[b""]);
    sent_ids(&out)[0]
}

/// kitty's answer to a check of the picture's image, `ENOENT` unless
/// `held`.
fn checked(held: bool) -> Vec<u8> {
    answer(picture_id(), held)
}

/// kitty's answer to a check of the image `id`, `ENOENT` unless `held`.
pub(super) fn answer(id: u32, held: bool) -> Vec<u8> {
    let message = match held {
        true => "OK".to_owned(),
        false => format!("ENOENT:Put command refers to non-existent image with id: {id}"),
    };
    format!("\x1b_Gi={id},p=1263096393;{message}\x1b\\").into_bytes()
}

/// Reads without a key for as long as the reader rests: behind tmux, kitty
/// is asked about the images sent before the read that follows them.
pub(super) const RESTED: [&[u8]; 3] = [b""; 3];

/// [`RESTED`], and then `keys`.
pub(super) fn rested<'a>(keys: &[&'a [u8]]) -> Vec<&'a [u8]> {
    [&RESTED, keys].concat()
}

/// The start of a check of an image, up to its id.
pub(super) const CHECK: &str = "\x1b_Ga=p,U=1,i=";

/// What the pager writes when `r` shows `square.png`, red, anew in blue,
/// on kitty behind tmux if `tmux`, and the terminal then gives `keys`, one
/// a read, with the window sizes `sizes` after each read from the `r` on;
/// the terminal, and the ids of the red and the blue image.
fn recoloured(tmux: bool, keys: &[&[u8]], sizes: &[WindowSize]) -> (String, Fake, [u32; 2]) {
    let (document, mut inputs) = pictured([255, 0, 0, 255]);
    inputs.caps.carrier = crate::typeset::caps::Carrier::tmux_if(tmux);
    let mut repaint = Repaint::new(&document, Rc::new(Cell::new([0, 0, 255, 255])));
    let reload: &mut dyn SourceFiles = &mut repaint;
    let reads: Vec<&[u8]> = std::iter::once(b"r".as_slice())
        .chain(keys.iter().copied())
        .collect();
    let mut terminal = Fake::new(60, 6, &reads);
    terminal.sizes.extend(sizes.iter().copied());
    run_document(
        &document,
        &mut inputs,
        Options {
            files: Some(reload),
            ..Options::new(SearchCase::Smart)
        },
        &mut terminal,
    );
    let out = String::from_utf8(terminal.out.clone()).unwrap();
    let sent = sent_ids(&out);
    (out, terminal, [sent[0], sent[1]])
}

/// The update of `terminal`'s frames that sent the image `id`.
fn update_sending(terminal: &Fake, id: u32) -> String {
    (terminal.updates().into_iter())
        .find(|update| sent_ids(update).contains(&id))
        .expect("an update that sends it")
}

/// What `terminal` was given to write before it was last read, when the
/// keys had run out and the pager quit.
pub(super) fn before_quitting(terminal: &Fake) -> String {
    let (written, _) = terminal.marks.last().unwrap();
    String::from_utf8(terminal.out[..*written].to_vec()).unwrap()
}

#[test]
fn under_tmux_a_changed_image_is_not_deleted_in_the_update_that_shows_the_new_one() {
    // tmux passes the delete on at once, but draws the cells of the update
    // only after it: until then kitty would show the old cells, of an image
    // deleted, which is nothing.
    let (out, terminal, [red, blue]) = recoloured(true, &[], &[]);
    assert!(
        deleted_ids(&update_sending(&terminal, blue)).is_empty(),
        "{out:?}"
    );
    // Nor before the pager quits, as tmux never answered.
    assert!(
        deleted_ids(&before_quitting(&terminal)).is_empty(),
        "{out:?}"
    );
    assert_eq!(
        sorted(deleted_ids(&out)),
        sorted(vec![red, blue]),
        "{out:?}"
    );
    // Outside tmux it goes in that update, before the new one comes.
    let (out, terminal, [red, blue]) = recoloured(false, &[], &[]);
    assert_eq!(
        deleted_ids(&update_sending(&terminal, blue)),
        [red],
        "{out:?}"
    );
}

#[test]
fn under_tmux_a_changed_image_is_deleted_once_tmux_has_taken_in_the_new_cells() {
    // tmux answers where the cursor is, whichever pane is active; kitty is
    // not waited for. The answer may come with a key that ends the layout.
    let report = b"\x1b[6;1R".as_slice();
    for key in [b"".as_slice(), b"W", b"q"] {
        let keys = [key, report].concat();
        let (out, terminal, [red, blue]) = recoloured(true, &[&keys], &[]);
        // Read after the `r`, then the answer, and then the end of the keys.
        let marks: Vec<usize> = terminal.marks.iter().map(|(at, _)| *at).collect();
        assert!(!out[..marks[1]].contains("\x1b_Ga=d,d=I"), "{out:?}");
        assert!(!out.contains(CHECK), "{out:?}");
        if key == b"q" {
            assert_eq!(marks.len(), 2, "the answer is not waited for");
            assert_eq!(sorted(deleted_ids(&out)), sorted(vec![red, blue]));
            continue;
        }
        let answered = &out[marks[1]..marks[2]];
        assert_eq!(deleted_ids(answered), [red], "{key:?}: {answered:?}");
        // Before the new layout that the `W` starts, which would delete it too.
        let drawn = answered.find("\x1b[?2026h").unwrap_or(answered.len());
        assert_eq!(deleted_ids(&answered[..drawn]), [red], "{key:?}");
        // Not in a frame of its own: the cells are not drawn again for it.
        if key.is_empty() {
            assert!(!answered.contains("\x1b[?2026h"), "{answered:?}");
        }
    }
}

#[test]
fn under_tmux_a_changed_image_without_an_answer_goes_when_the_screen_is_drawn_anew() {
    const FOCUS_OUT: &[u8] = b"\x1b[O";
    const FOCUS_IN: &[u8] = b"\x1b[I";
    /// What happens, the keys, and the window sizes after each read.
    type Case<'a> = (&'a str, &'a [&'a [u8]], &'a [WindowSize]);
    let wider = [window(60, 6), window(70, 6)];
    let cases: [Case; 3] = [
        (
            "the pane hidden and shown",
            &[FOCUS_OUT, b"", FOCUS_IN],
            &[],
        ),
        ("Ctrl-L", &[b"\x0c"], &[]),
        ("a resize", &[b""], &wider),
    ];
    for (name, keys, sizes) in cases {
        let (out, terminal, [red, blue]) = recoloured(true, keys, sizes);
        // In the first update after the one that sent the blue image, not
        // in that one.
        let updates = terminal.updates();
        let sending = (updates.iter())
            .position(|update| sent_ids(update).contains(&blue))
            .unwrap();
        assert!(deleted_ids(&updates[sending]).is_empty(), "{name}: {out:?}");
        let next = updates.get(sending + 1).expect("a frame after");
        assert_eq!(deleted_ids(next), [red], "{name}: {out:?}");
    }
}

#[test]
fn under_tmux_an_image_kitty_lost_is_sent_again_without_a_frame() {
    let lost = checked(false);
    let keys = [&rested(&[&lost]), &RESTED[..]].concat();
    let (out, frames) = pictured_with(true, &keys);
    // Checked once the reader has rested after the frame that sent it, and
    // again after it was sent again.
    assert_eq!(frames.len(), 1, "{out:?}");
    let sent = sent_ids(&out);
    let id = picture_id();
    assert_eq!(sent, [id, id], "{out:?}");
    assert_eq!(ids_after(&out, CHECK), [id, id], "{out:?}");
    let (frame, after) = until_quit(&out);
    assert_eq!(transmits(frame), 1, "{out:?}");
    let again = after.find("\x1b_Ga=T,").unwrap();
    assert!(after[again..].contains(CHECK), "{out:?}");
    assert!(
        !after.contains(crate::present::kitty::graphics::PLACEHOLDER),
        "{out:?}"
    );
}

#[test]
fn under_tmux_four_answers_that_kitty_lacks_the_image_give_three_sends_again() {
    let lost = checked(false);
    let (out, _) = pictured_with(true, &[&lost, &lost, &lost, &lost]);
    // The first send, and three tries.
    assert_eq!(transmits(&out), 4, "{out:?}");
}

#[test]
fn an_answer_behind_a_key_that_ends_the_layout_in_the_same_read_is_not_waited_for() {
    let held = checked(true);
    let behind = |key: &[u8]| [key, &held].concat();
    let (quit, relaid) = (behind(b"q"), behind(b"W"));
    for keys in [rested(&[&quit]), rested(&[&relaid, b"q"])] {
        let (document, mut inputs) = pictured([255, 0, 0, 255]);
        inputs.caps.carrier = crate::typeset::caps::Carrier::tmux();
        let mut terminal = Fake::new(60, 6, &keys);
        let out = written(&document, inputs, &mut terminal, None);
        assert!(out.contains(CHECK), "{out:?}");
        // No read after the quit, for an answer that has come.
        assert_eq!(terminal.waits.len(), keys.len(), "{keys:?}");
    }
}

#[test]
fn an_answer_that_kitty_holds_the_image_starts_its_tries_anew() {
    let (lost, held) = (checked(false), checked(true));
    let (out, _) = pictured_with(
        true,
        &[&lost, &lost, &held, &lost, &lost, &lost, &lost, &lost],
    );
    // The first send, two tries, and then three more after the success:
    // the cap is three failures in a row.
    assert_eq!(transmits(&out), 6, "{out:?}");
}

#[test]
fn an_image_kitty_holds_is_not_sent_again() {
    let held = checked(true);
    let (out, _) = pictured_with(true, &rested(&[&held]));
    assert_eq!(transmits(&out), 1, "{out:?}");
    assert_eq!(ids_after(&out, CHECK), [picture_id()], "{out:?}");
}

#[test]
fn without_tmux_the_pager_checks_nothing() {
    let (out, _) = pictured_with(false, &[b""]);
    assert!(!out.contains(CHECK), "{out:?}");
}

#[test]
fn kittys_answers_leave_the_help_open() {
    let (held, lost) = (checked(true), checked(false));
    let (out, frames) = pictured_with(true, &[b"?", &held, &lost]);
    assert!(frames.last().unwrap().contains(" Help "), "{out:?}");
    assert_eq!(transmits(&out), 2, "{out:?}");
}

#[test]
fn the_pane_coming_back_sends_nothing_when_nothing_was_sent_meanwhile() {
    // kitty confirmed the image, and kept it when the pane was hidden.
    let held = checked(true);
    let keys = rested(&[&held, b"\x1b[O", b"", b"\x1b[I"]);
    let (out, frames) = pictured_with(true, &keys);
    assert_eq!(frames.len(), 1, "{out:?}");
    assert_eq!(transmits(&out), 1, "{out:?}");
}

#[test]
fn the_pane_coming_back_writes_nothing_when_nothing_was_sent_while_it_was_away() {
    // kitty confirmed the image before the pane went, and nothing was sent
    // after: the read that brings the focus back is answered by no byte.
    let held = checked(true);
    let (document, mut inputs) = pictured([255, 0, 0, 255]);
    inputs.caps.carrier = crate::typeset::caps::Carrier::tmux();
    let keys = rested(&[&held, b"\x1b[O", b"", b"\x1b[I"]);
    let mut terminal = Fake::new(60, 6, &keys);
    let out = written(&document, inputs, &mut terminal, None);
    let marks: Vec<usize> = terminal.marks.iter().map(|(at, _)| *at).collect();
    // The last read but one gave the focus-in; the last is the quit.
    let [.., back, quit] = marks[..] else {
        panic!("{marks:?}")
    };
    assert_eq!(out[back..quit], *"", "{out:?}");
    assert_eq!(transmits(&out), 1, "{out:?}");
}

#[test]
fn the_pane_coming_back_sends_again_what_kitty_had_not_confirmed_when_it_went() {
    // The image went out in the last frame before the focus-out, which
    // tmux may have cut: kitty had not said it held it.
    let (out, frames) = pictured_with(true, &[b"\x1b[O", b"", b"\x1b[I"]);
    assert_eq!(frames.len(), 2, "{out:?}");
    let sent = sent_ids(&out);
    assert_eq!(sent, [picture_id(), picture_id()], "{out:?}");
}

#[test]
fn an_image_kitty_confirmed_after_the_focus_went_is_not_sent_again() {
    // The answer came in the same read as the focus-out, after it: the
    // image was not cut.
    let held = checked(true);
    let keys = [b"\x1b[O".as_slice(), &held].concat();
    let (out, _) = pictured_with(true, &rested(&[&keys, b"", b"\x1b[I"]));
    assert_eq!(transmits(&out), 1, "{out:?}");
}

#[test]
fn the_pane_coming_back_sends_again_what_was_sent_while_it_was_away() {
    let (out, sent) = repainted_while_away(&[b"\x1b[O", b"r", b"\x1b[I"]);
    // Red and green, blue while away, and blue again on coming back.
    assert_eq!(sent.len(), 4, "{out:?}");
    assert_eq!(sent[2], sent[3], "{out:?}");
    assert!(!sent[..2].contains(&sent[2]), "{out:?}");
}

#[test]
fn a_second_focus_out_keeps_what_was_sent_while_away() {
    // kitty losing focus, and then tmux hiding the pane, say so twice.
    let (out, sent) = repainted_while_away(&[b"\x1b[O", b"r", b"\x1b[O", b"\x1b[I"]);
    assert_eq!(sent.len(), 4, "{out:?}");
    assert_eq!(sent[2], sent[3], "{out:?}");
}

#[test]
fn an_id_kitty_never_answers_does_not_make_every_later_focus_change_redraw() {
    // The red image is shown anew in blue while away, so its first id is
    // never sent again, and kitty never answers for it.
    let (first, sent) = repainted_with(&[b"\x1b[O", b"r", b"\x1b[I"]);
    // kitty holds all but that first one.
    let held: Vec<u8> = sent[1..].iter().flat_map(|&id| answer(id, true)).collect();
    let away: [&[u8]; 3] = [b"\x1b[O", b"r", b"\x1b[I"];
    let keys = [&away[..], &rested(&[&held, b"\x1b[O", b"", b"\x1b[I"])].concat();
    let (out, _) = repainted_with(&keys);
    let clears = |text: &str| text.matches("\x1b[2J").count();
    assert_eq!(clears(&out), clears(&first), "{out:?}");
}

/// The output of the pager under tmux, given `keys`, and the ids of the
/// images it sent: a red and a green image, where `r` shows the red one
/// anew in blue.
fn repainted_while_away(keys: &[&[u8]]) -> (String, Vec<u32>) {
    // kitty has said it holds the red and the green image before the focus
    // goes: only what is sent after is for tmux to have dropped.
    let (_, first) = repainted_with(&[b""]);
    let held: Vec<u8> = first.iter().flat_map(|&id| answer(id, true)).collect();
    repainted_with(&rested(&[&[&held[..]], keys].concat()))
}

/// [`repainted_while_away`] with the keys exactly as given.
fn repainted_with(keys: &[&[u8]]) -> (String, Vec<u32>) {
    let red = [255, 0, 0, 255];
    let document = crate::typeset::parse::parse("![a](square.png)\n\n![b](other.png)\n");
    let (_, mut inputs) = pictured(red);
    inputs.caps.carrier = crate::typeset::caps::Carrier::tmux();
    inputs
        .images
        .insert("other.png", Ok(square([0, 255, 0, 255])));
    // `r` while away shows `square.png` anew, in blue.
    let mut repaint = Repaint::new(&document, Rc::new(Cell::new([0, 0, 255, 255])));
    let reload: &mut dyn SourceFiles = &mut repaint;
    let mut terminal = Fake::new(60, 6, keys);
    run_document(
        &document,
        &mut inputs,
        Options {
            files: Some(reload),
            ..Options::new(SearchCase::Smart)
        },
        &mut terminal,
    );
    let out = String::from_utf8(terminal.out).unwrap();
    let sent = sent_ids(&out);
    (out, sent)
}

#[test]
fn an_answer_cut_by_a_reload_is_not_taken_for_keys() {
    // The rest of the answer has `d`, `e`, `f` and `g` in it.
    let answer = b"\x1b_Gi=5,p=1263096393;ENOENT:Put command refers to non-existent image\x1b\\";
    let (cut, rest) = answer.split_at(30);
    let first = [&b"r"[..], cut].concat();
    let document = numbers(30);
    // As many as the `r`s it has would ask for.
    let mut then = Then::new((0..3).map(|_| Reloaded::Document(document.clone())));
    let mut inputs = Inputs::new(Capabilities::ansi(80));
    let mut terminal = Fake::new(60, 6, &[&first, rest]);
    run_document(
        &document,
        &mut inputs,
        Options {
            files: Some(&mut then),
            ..Options::new(SearchCase::Smart)
        },
        &mut terminal,
    );
    let screens = terminal.screens();
    assert_eq!(
        top_row_of(screens.last().unwrap()),
        "Line 1",
        "{screens:#?}"
    );
    assert_eq!(then.asked, 1);
}

/// A planner that wants the heading images of the document shown, drawn as
/// `headings` says for the cells of the terminal it is asked for.
fn heading_planner<'a>(
    headings: crate::typeset::inputs::Headings,
    theme: crate::typeset::theme::Theme,
    settings: &'a crate::config::Settings,
    env: &'a crate::config::Environment,
) -> crate::pager::Planner<'a> {
    Box::new(move |planned, caps, _, _| {
        let Content::Document(document) = planned.content else {
            return Vec::new();
        };
        let part = crate::images::Part {
            document,
            number: 0,
            base: std::path::Path::new(""),
            by_line: true,
            inline_images: false,
        };
        let loading = crate::images::Loading {
            env,
            settings,
            diagrams: settings.diagrams,
            max_file_size: crate::images::DEFAULT_MAX_FILE_SIZE,
            theme: crate::typeset::theme::Paper::Light,
            formula: crate::diagrams::FormulaColors::default(),
            largest: None,
            playback: crate::typeset::caps::Playback::Terminal,
            fonts: std::sync::Arc::new(crate::typeset::fonts::Fonts::none()),
            pdf: None,
            headings: crate::typeset::inputs::heading_look(headings, false, &theme, caps, None),
        };
        crate::images::jobs(&[part], &loading)
    })
}

/// The key of the heading "Kiri" drawn for cells of `cell` pixels, as the
/// layout of a window of kitty with those cells and `headings` looks it up.
fn kiri_heading(
    cell: (u16, u16),
    headings: crate::typeset::inputs::Headings,
) -> crate::images::ImageKey {
    let inputs = Inputs {
        headings,
        ..Inputs::new(Capabilities {
            text_sizing: false,
            cell_pixels: Some(cell),
            ..Capabilities::kitty(60)
        })
    };
    inputs.drawn(crate::images::ImageKey::heading(1, "Kiri", cell))
}

#[test]
fn a_search_jump_to_an_image_sends_it_at_most_twice_whatever_the_fade() {
    let document = crate::typeset::parse::parse("Text ![zebra](square.png) more.\n");
    let mut caps = known_colours();
    caps.graphics = crate::typeset::caps::Graphics::kitty();
    caps.playback = crate::typeset::caps::Playback::Terminal;
    caps.cell_pixels = Some((10, 20));
    caps.palette[7] = Some(Color::Rgb(220, 220, 220));
    let mut inputs = Inputs::new(caps);
    inputs
        .images
        .insert("square.png", Ok(square([255, 0, 0, 255])));
    // The alt text alone is behind the picture, which no search finds; the
    // words before it and it together are a match that marks the picture.
    let mut reads: Vec<&[u8]> = vec![b"/Text zebra\r"];
    reads.extend(std::iter::repeat_n(b"".as_slice(), 30));
    let mut terminal = Fake::new(60, 6, &reads);
    let out = written(&document, inputs, &mut terminal, None);
    assert!(out.contains("\u{10EEEE}"), "the image is drawn");
    // One plain, and one framed once the search has marked it, whatever
    // the 750 ms of the mark's fade is made of.
    assert!(transmits(&out) <= 2, "{} images sent", transmits(&out));
    assert!(
        transmits(&out) >= 2,
        "the mark has a frame: {}",
        transmits(&out)
    );
}

#[test]
fn rows_of_a_tall_image_on_screen_are_marked_when_its_text_row_is_below_the_screen() {
    // The current match is the first words; the image's match is the one
    // below, whose text row is the image's last, off the five rows shown.
    // A match marks the picture when it covers the text around it too.
    let source = "Text zebra word\n\nText ![zebra](tall.png) end.\n";
    let document = crate::typeset::parse::parse(source);
    let mut caps = known_colours();
    caps.graphics = crate::typeset::caps::Graphics::kitty();
    caps.playback = crate::typeset::caps::Playback::Terminal;
    caps.cell_pixels = Some((10, 20));
    caps.palette[7] = Some(Color::Rgb(220, 220, 220));
    let mut inputs = Inputs::new(caps);
    let tall = image::RgbaImage::from_pixel(40, 90, image::Rgba([255, 0, 0, 255]));
    inputs.images.insert(
        "tall.png",
        Ok(crate::typeset::images::Source::Raster((tall).into())),
    );
    let mut reads: Vec<&[u8]> = vec![b"/Text zebra\r"];
    reads.extend(std::iter::repeat_n(b"".as_slice(), 30));
    let mut terminal = Fake::new(60, 6, &reads);
    let out = written(&document, inputs, &mut terminal, None);
    // Sent plain at first, and framed once the search has marked it.
    // The rows in view are on the mark's background, palette 7.
    let screens = terminal.screens();
    let last = screens.last().expect("a frame");
    let row = (last.iter())
        .find(|row| row.contains('\u{10EEEE}'))
        .expect("the image is on the screen");
    let at = row.find('\u{10EEEE}').unwrap();
    assert!(row[..at].contains(";47m"), "{last:?}");
    assert_eq!(transmits(&out), 2, "{out:?}");
}

#[test]
fn rows_of_a_formula_on_screen_are_marked_when_its_text_row_is_scrolled_above_the_screen() {
    // A formula without text sizing takes three rows, the text on the
    // middle one. Scrolled two lines, the screen starts on its last row.
    let source = "A $x$ b.\n\nmore\n\nlines\n\nbelow\n\nthe\n\nformula\n";
    let document = crate::typeset::parse::parse(source);
    let mut caps = known_colours();
    caps.graphics = crate::typeset::caps::Graphics::kitty();
    caps.playback = crate::typeset::caps::Playback::Terminal;
    caps.text_sizing = false;
    caps.cell_pixels = Some((10, 20));
    caps.palette[7] = Some(Color::Rgb(220, 220, 220));
    let mut inputs = Inputs::new(caps);
    let look = crate::typeset::images::diagram_look_for(&inputs.theme, &inputs.caps, true);
    let key = crate::typeset::images::ImageKey::diagram(
        crate::typeset::diagrams::request::INLINE_FORMULA,
        "x\n",
        look,
        0,
    );
    let formula = image::RgbaImage::from_pixel(40, 32, image::Rgba([255, 0, 0, 255]));
    inputs.images.insert(
        key,
        Ok(crate::typeset::images::Source::Raster((formula).into())),
    );
    let mut reads: Vec<&[u8]> = vec![b"/A x b\r"];
    reads.extend(std::iter::repeat_n(b"".as_slice(), 30));
    reads.push(b"jj");
    reads.extend(std::iter::repeat_n(b"".as_slice(), 3));
    let mut terminal = Fake::new(60, 6, &reads);
    let out = written(&document, inputs, &mut terminal, None);
    let frames = terminal.frames();
    let last = frames.last().expect("a frame");
    let before = &last[..last.find('\u{10EEEE}').expect("the image is on the screen")];
    let from = before.rfind(";1H").expect("the row's start");
    assert!(before[from..].contains(";47m"), "{last:?}");
    assert_eq!(transmits(&out), 2, "{out:?}");
}

/// A document with a picture on top, a long stretch of text, and another
/// picture at the end, and kitty's inputs for it: red on top, blue below.
fn two_pictures() -> (Document, Inputs) {
    let mut source = String::from("![top](red.png)\n\n");
    for n in 0..30 {
        source.push_str(&format!("Line {n}\n\n"));
    }
    source.push_str("![bottom](blue.png)\n\nEnd\n");
    let mut inputs = Inputs::new(Capabilities::kitty(80));
    inputs
        .images
        .insert("red.png", Ok(square([255, 0, 0, 255])));
    inputs
        .images
        .insert("blue.png", Ok(square([0, 0, 255, 255])));
    (crate::typeset::parse::parse(&source), inputs)
}

/// What the pager writes for the two pictures when the terminal gives
/// `keys`, one a read, on kitty (behind tmux if `tmux`).
fn two_pictures_with(tmux: bool, keys: &[&[u8]]) -> String {
    let (document, mut inputs) = two_pictures();
    inputs.caps.carrier = crate::typeset::caps::Carrier::tmux_if(tmux);
    let mut terminal = Fake::new(60, 6, keys);
    written(&document, inputs, &mut terminal, None)
}

#[test]
fn after_the_rest_time_the_images_in_view_are_checked_and_no_others() {
    // The red picture was sent and is held, but is out of view at the end.
    let out = two_pictures_with(false, &[b"G", b"", b"", b"", b""]);
    let sent = sent_ids(&out);
    assert_eq!(sent.len(), 2, "{out:?}");
    assert_eq!(ids_after(&out, CHECK), [sent[1]], "{out:?}");
}

#[test]
fn the_check_at_rest_is_written_once_for_a_stop() {
    let out = two_pictures_with(false, &[b"", b"", b"", b"", b"", b"", b"", b""]);
    let red = sent_ids(&out)[0];
    assert_eq!(ids_after(&out, CHECK), [red], "{out:?}");
}

#[test]
fn no_check_is_written_while_keys_come() {
    // A key every other read: the rest time never comes.
    let keys: [&[u8]; 12] = [
        b"j", b"", b"k", b"", b"j", b"", b"k", b"", b"j", b"", b"k", b"",
    ];
    let out = two_pictures_with(false, &keys);
    assert!(!out.contains(CHECK), "{out:?}");
}

#[test]
fn an_image_that_kitty_lacks_at_rest_is_sent_again() {
    let red = {
        let out = two_pictures_with(false, &[b""]);
        sent_ids(&out)[0]
    };
    let lost = answer(red, false);
    let (document, inputs) = two_pictures();
    let mut terminal = Fake::new(60, 6, &[b"", b"", b"", b"", &lost]);
    let out = written(&document, inputs, &mut terminal, None);
    assert_eq!(sent_ids(&out), [red, red], "{out:?}");
    // Outside tmux nothing asks again, so nothing loops.
    assert_eq!(ids_after(&out, CHECK), [red], "{out:?}");
    // The image is sent under its placeholders already on the screen: a
    // transmission only, in no frame of its own. kitty shows it only after
    // more output, so a cursor move follows the transmission.
    let (_, after) = until_quit(&out);
    let again = after.rfind("\x1b_Ga=T,").unwrap();
    let end = after[again..].find("\x1b\\").unwrap();
    let nudge = crate::present::kitty::graphics::NUDGE;
    let nudged = out
        .rfind(nudge)
        .unwrap_or_else(|| panic!("a cursor move: {out:?}"));
    assert!(nudged > out.len() - after.len() + again + end, "{out:?}");
    // In a write of its own, a read after the transmission: kitty does not
    // show the image when the move follows it at once.
    let sent_at = out.len() - after.len() + again + end;
    let reads = terminal.marks.iter().map(|(at, _)| *at);
    assert!(
        reads.clone().any(|at| at > sent_at && at <= nudged),
        "{out:?}"
    );
    assert!(
        !after.contains(crate::present::kitty::graphics::PLACEHOLDER),
        "{out:?}"
    );
}

#[test]
fn an_image_that_kitty_holds_at_rest_is_not_sent_again() {
    let red = sent_ids(&two_pictures_with(false, &[b""]))[0];
    let held = answer(red, true);
    let out = two_pictures_with(false, &[b"", b"", b"", b"", &held]);
    assert_eq!(sent_ids(&out), [red], "{out:?}");
}

#[test]
fn on_sixel_nothing_is_checked_at_rest() {
    let (document, mut inputs) = two_pictures();
    inputs.caps = Capabilities::sixel(80);
    let mut terminal = Fake::new(60, 6, &[b"", b"", b"", b"", b""]);
    let out = written(&document, inputs, &mut terminal, None);
    assert!(!out.contains(CHECK), "{out:?}");
}

#[test]
fn under_tmux_the_images_sent_and_those_in_view_are_asked_about_once_at_rest() {
    // Both pictures were sent and only the blue one is in view: one question
    // about each, and none before the reader has rested.
    let keys = [&[b"G".as_slice(), b"", b"", b""], &RESTED[..]].concat();
    let out = two_pictures_with(true, &keys);
    let sent = sent_ids(&out);
    assert_eq!(sent.len(), 2, "{out:?}");
    assert_eq!(ids_after(&out, CHECK), sent, "{out:?}");
    assert!(!two_pictures_with(true, &[b"G", b"", b""]).contains(CHECK));
}
