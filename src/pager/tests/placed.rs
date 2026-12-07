//! The pager on a terminal that places each row of an image over blank
//! cells, as zellij under kitty or Ghostty: whatever the document shows of
//! images, reading mode's parts, formulas, diagrams, headings drawn as
//! images and pictures in a line, each frame leaves exactly the pieces its
//! scene shows on a screen that keeps placements as zellij does
//! (`frontend::sim::screen`), each cell under one piece and none stuck.

use std::rc::Rc;

use super::animations::{animated, clip, idle};
use super::*;
use crate::frontend::sim::screen::Screen;
use crate::present::kitty::graphics::PIECE_Z;
use crate::typeset::caps::{Graphics, Playback};
use crate::typeset::images::animation::Plays;
use crate::typeset::images::{ImageKey, Source};
use crate::typeset::reading::Fonts;
use crate::typeset::reading::engine::Reading;
use crate::typeset::reading::page::Wide;

/// What zellij under kitty gets: kitty's graphics, placed, with kiri
/// redrawing the frames and without the terminal's own scroll, as
/// `with_probe` sets them.
pub(super) fn caps(columns: u16) -> Capabilities {
    Capabilities {
        graphics: Graphics::kitty_placed(),
        playback: Playback::Redraw,
        scroll: false,
        cell_pixels: Some((10, 20)),
        ..Capabilities::kitty(columns)
    }
}

/// The cells, as (row, column) from 1, that `seen` shows an image on: the
/// marker's cell and the cells after it that have no text of their own.
/// The loading band is no piece.
fn image_cells(seen: &Seen) -> Vec<(usize, usize)> {
    let mut cells = Vec::new();
    for (at, row) in seen.rows.iter().enumerate() {
        let mut inside = false;
        for (column, cell) in row.cells.iter().enumerate() {
            if cell.text.starts_with('⟦') {
                inside = !cell.text.starts_with("⟦loading");
            } else if !cell.text.is_empty() {
                inside = false;
            }
            if inside {
                cells.push((at + 1, column + 1));
            }
        }
    }
    cells
}

/// The cells the pieces on `screen` cover, one entry for each time a cell
/// is covered.
fn covered(screen: &Screen) -> Vec<(usize, usize)> {
    let mut cells = Vec::new();
    for piece in screen.placements().iter().filter(|p| p.z == PIECE_Z) {
        for column in 0..piece.columns as usize {
            cells.push((piece.row, piece.column + column));
        }
    }
    cells.sort_unstable();
    cells
}

/// What the frames `terminal` drew leave on a screen as zellij keeps it:
/// after each, the cells under a piece are the cells of images the frame's
/// scene shows, each once, with none stuck and none placed at another depth
/// than the pieces'. The most cells any frame showed an image on, or the
/// first frame that fails as the error.
pub(super) fn agree(terminal: &Fake) -> Result<usize, String> {
    let mut screen = Screen::new();
    let mut most = 0;
    for (n, (frame, seen)) in terminal.frames().iter().zip(terminal.seen()).enumerate() {
        // What comes after the update is for what the frame left to do, as
        // the pager's quitting deletes the images.
        let (update, after) = match frame.split_once("\x1b[?2026l") {
            Some((update, after)) => (format!("{update}\x1b[?2026l"), after),
            None => (frame.clone(), ""),
        };
        screen.feed(&update);
        let mut shown = image_cells(seen);
        shown.sort_unstable();
        let placed = covered(&screen);
        if placed != shown {
            return Err(format!(
                "frame {n}: the scene shows images on {shown:?}, the pieces cover {placed:?}\n{}\n{frame:?}",
                seen.text()
            ));
        }
        if !screen.stuck().is_empty() {
            return Err(format!("frame {n}: stuck {:?}", screen.stuck()));
        }
        most = most.max(shown.len());
        screen.feed(after);
    }
    Ok(most)
}

/// The terminal after the pager showed `document` with `inputs`, in a window
/// of `columns` × `rows`, when it gives `keys`.
fn shown_placed(
    document: &Document,
    inputs: &mut Inputs,
    size: (u16, u16),
    keys: &[&[u8]],
) -> Fake {
    let mut terminal = Fake::new(size.0, size.1, keys);
    run_document(
        document,
        inputs,
        Options::new(SearchCase::Smart),
        &mut terminal,
    );
    terminal
}

/// Inputs for reading mode on the placed terminal, with `wide` for blocks
/// too wide for the page.
fn reading_inputs(wide: Wide) -> Inputs {
    Inputs {
        reading: Some(Reading {
            pictures: Default::default(),
            glyphs: Default::default(),
            fonts: Rc::new(Fonts::fixture()),
            wide,
            snap: false,
            zoom: 100,
        }),
        ..Inputs::new(caps(80))
    }
}

/// A raster image of `width` × `height` pixels.
fn raster(width: u32, height: u32) -> Source {
    Source::Raster(image::RgbaImage::from_pixel(
        width,
        height,
        image::Rgba([200, 30, 30, 255]),
    ))
}

/// The key of a diagram of `kind` with `source`, as the layout asks for it
/// on `inputs`.
fn diagram_key(inputs: &Inputs, kind: &str, source: &str) -> ImageKey {
    let look = crate::typeset::images::diagram_look_for(&inputs.theme, &inputs.caps, true);
    ImageKey::diagram(kind, source, look, 0)
}

#[test]
fn a_block_image_is_placed_by_the_row_and_goes_with_the_scroll() {
    let mut inputs = Inputs::new(caps(60));
    inputs.images.insert("square.png", Ok(raster(40, 100)));
    let document = crate::typeset::parse::parse("Above\n\n![a square](square.png)\n\nBelow\n");
    let terminal = shown_placed(&document, &mut inputs, (60, 6), &[b"j", b"j", b"j", b"k"]);
    let most = agree(&terminal).unwrap_or_else(|error| panic!("{error}"));
    assert!(most > 0, "the test shows no image");
}

#[test]
fn reading_mode_parts_are_placed_a_row_at_a_time() {
    // 25 paragraphs make two parts of 30 and 20 rows, scrolled through and
    // back.
    let source = "A paragraph of filler.\n\n".repeat(25);
    let document = crate::typeset::parse::parse(&source);
    let mut inputs = reading_inputs(Wide::Wrap);
    let keys: [&[u8]; 6] = [b"", b"\x04", b"\x04", b"G", b"g", b"\x15"];
    let terminal = shown_placed(&document, &mut inputs, (80, 12), &keys);
    let most = agree(&terminal).unwrap_or_else(|error| panic!("{error}"));
    assert!(most >= 11 * 10, "{most} cells of images");
    // No part goes out as placeholders.
    let out = String::from_utf8(terminal.out.clone()).unwrap();
    assert!(!out.contains(crate::present::kitty::graphics::PLACEHOLDER));
}

#[test]
fn a_search_in_reading_mode_places_the_marked_part() {
    let filler = "A paragraph of filler.\n\n".repeat(30);
    let document = crate::typeset::parse::parse(&format!("{filler}Then the needle is here.\n"));
    let mut inputs = reading_inputs(Wide::Wrap);
    let terminal = shown_placed(
        &document,
        &mut inputs,
        (80, 10),
        &[b"/needle\r", b"n", b"N"],
    );
    let most = agree(&terminal).unwrap_or_else(|error| panic!("{error}"));
    assert!(most > 0, "the test shows no image");
    let told = terminal.seen().last().unwrap().text();
    assert!(told.contains("1/1"), "{told:?}");
}

#[test]
fn a_link_in_a_reading_mode_page_is_a_hyperlink_over_blank_cells() {
    let document = crate::typeset::parse::parse("Go [here](https://e.example/) now.\n");
    let mut inputs = reading_inputs(Wide::Wrap);
    let terminal = shown_placed(&document, &mut inputs, (80, 10), &[b"\t", b"\t"]);
    agree(&terminal).unwrap_or_else(|error| panic!("{error}"));
    let out = String::from_utf8(terminal.out.clone()).unwrap();
    assert!(out.contains("\x1b]8;;https://e.example/"), "{out:?}");
}

#[test]
fn a_band_of_reading_mode_scrolled_sideways_is_placed_again_by_its_rows() {
    let long = "a".repeat(200);
    let document = crate::typeset::parse::parse(&format!("Text.\n\n```\n{long}\n```\n"));
    let mut inputs = reading_inputs(Wide::Scroll);
    let keys: [&[u8]; 3] = [b"\x1b[C", b"\x1b[C", b"\x1b[D"];
    let terminal = shown_placed(&document, &mut inputs, (80, 10), &keys);
    let most = agree(&terminal).unwrap_or_else(|error| panic!("{error}"));
    assert!(most > 0, "the test shows no image");
}

#[test]
fn a_heading_drawn_as_an_image_is_placed_and_follows_the_scroll() {
    let mut inputs = Inputs {
        headings: crate::typeset::inputs::Headings::Auto,
        ..Inputs::new(Capabilities {
            text_sizing: false,
            ..caps(60)
        })
    };
    let key = inputs.drawn(ImageKey::heading(1, "Kiri", (10, 20)));
    let text = Source::Text {
        image: image::RgbaImage::from_pixel(100, 40, image::Rgba([200, 30, 30, 255])),
        breaks: Vec::new(),
        ends: vec![10],
    };
    inputs.images.insert(key, Ok(text));
    let document = crate::typeset::parse::parse("# Kiri\n\nText\n\nmore\n\nlines\n\nbelow\n");
    let terminal = shown_placed(&document, &mut inputs, (60, 6), &[b"j", b"j", b"k"]);
    let most = agree(&terminal).unwrap_or_else(|error| panic!("{error}"));
    assert!(most > 0, "the heading is not an image");
}

#[test]
fn a_formula_in_a_line_is_placed_like_any_image() {
    let mut inputs = Inputs::new(Capabilities {
        text_sizing: false,
        ..caps(60)
    });
    let display = diagram_key(
        &inputs,
        crate::typeset::diagrams::request::INLINE_FORMULA,
        "x\n",
    );
    inputs.images.insert(display, Ok(raster(40, 32)));
    let document =
        crate::typeset::parse::parse("A $x$ b.\n\nmore\n\nlines\n\nbelow\n\nthe\n\nformula\n");
    let terminal = shown_placed(&document, &mut inputs, (60, 6), &[b"j", b"j", b"j", b"k"]);
    let most = agree(&terminal).unwrap_or_else(|error| panic!("{error}"));
    assert!(most > 0, "the formula is not an image");
}

#[test]
fn a_picture_in_a_line_is_placed_at_its_column() {
    let mut inputs = Inputs::new(caps(60));
    inputs.images.insert("p.png", Ok(raster(16, 16)));
    let document = crate::typeset::parse::parse("Text ![p](p.png) and more text.\n");
    let terminal = shown_placed(&document, &mut inputs, (60, 4), &[b"j"]);
    let most = agree(&terminal).unwrap_or_else(|error| panic!("{error}"));
    assert!(most > 0, "the picture is not in the line");
    // Its piece is at its column in the line, not at the left edge. Only
    // the update is fed: what follows it takes the piece away again.
    let frame = &terminal.frames()[0];
    let update = match frame.split_once("\x1b[?2026l") {
        Some((update, _)) => format!("{update}\x1b[?2026l"),
        None => frame.clone(),
    };
    let mut screen = Screen::new();
    screen.feed(&update);
    let pieces: Vec<_> = (screen.placements().iter())
        .map(|piece| (piece.row, piece.column))
        .collect();
    assert_eq!(pieces, [(1, 8)]);
}

/// A document of a mermaid diagram and a formula of their own, with the
/// pictures that stand for them, in `inputs`.
fn with_a_diagram_and_a_formula(inputs: &mut Inputs) -> Document {
    for (kind, source, size) in [
        ("mermaid", "graph LR\n  A --> B\n", (200, 100)),
        ("math", "x^2\n", (80, 40)),
    ] {
        let key = diagram_key(inputs, kind, source);
        inputs.images.insert(key, Ok(raster(size.0, size.1)));
    }
    crate::typeset::parse::parse(
        "Above.\n\n```mermaid\ngraph LR\n  A --> B\n```\n\nBetween.\n\n$$\nx^2\n$$\n\nBelow.\n",
    )
}

#[test]
fn a_diagram_and_a_formula_of_their_own_are_placed_by_their_rows() {
    let mut inputs = Inputs::new(caps(60));
    let document = with_a_diagram_and_a_formula(&mut inputs);
    let terminal = shown_placed(&document, &mut inputs, (60, 8), &[b"j", b"j", b"j", b"k"]);
    let most = agree(&terminal).unwrap_or_else(|error| panic!("{error}"));
    assert!(most >= 100, "{most} cells of images");
}

#[test]
fn a_diagram_and_a_formula_in_a_reading_mode_page_are_placed_with_its_rows() {
    let mut inputs = reading_inputs(Wide::Wrap);
    let document = with_a_diagram_and_a_formula(&mut inputs);
    let terminal = shown_placed(&document, &mut inputs, (80, 12), &[b"j", b"j", b"k"]);
    let most = agree(&terminal).unwrap_or_else(|error| panic!("{error}"));
    assert!(most >= 400, "{most} cells of images");
}

#[test]
fn the_check_fails_where_images_are_not_placed() {
    // The same document on a terminal with placeholders has no piece to
    // find, so the check says so: it does not pass for want of anything to
    // look at.
    let mut inputs = Inputs::new(Capabilities {
        cell_pixels: Some((10, 20)),
        ..Capabilities::kitty(60)
    });
    inputs.images.insert("square.png", Ok(raster(40, 100)));
    let document = crate::typeset::parse::parse("Above\n\n![a square](square.png)\n\nBelow\n");
    let terminal = shown_placed(&document, &mut inputs, (60, 6), &[]);
    let error = agree(&terminal).expect_err("placeholders are no pieces");
    assert!(error.contains("the pieces cover []"), "{error}");
}

#[test]
fn the_help_shade_lies_over_the_pieces_and_goes_with_the_help() {
    use crate::present::kitty::graphics::{SHADE_ID, SHADE_Z};
    let mut inputs = Inputs::new(caps(60));
    inputs.images.insert("square.png", Ok(raster(40, 100)));
    let document = crate::typeset::parse::parse("Above\n\n![a square](square.png)\n\nBelow\n");
    let terminal = shown_placed(&document, &mut inputs, (60, 24), &[b"?", b"j", b"?"]);
    // Every frame's pieces are the scene's: the help over the image cuts
    // them, and closing it brings them back whole.
    let most = agree(&terminal).unwrap_or_else(|error| panic!("{error}"));
    assert!(most > 0, "the test shows no image");
    let frames = terminal.frames();
    let mut screen = Screen::new();
    let mut shades = Vec::new();
    for frame in &frames {
        let (update, after) = frame
            .split_once("\x1b[?2026l")
            .unwrap_or((frame.as_str(), ""));
        screen.feed(update);
        let shade: Vec<_> = (screen.placements().iter())
            .filter(|placement| placement.image == SHADE_ID)
            .map(|placement| placement.z)
            .collect();
        let highest = (screen.placements().iter())
            .filter(|placement| placement.image != SHADE_ID)
            .map(|placement| placement.z)
            .max();
        // The shade is over every piece and the pieces are not on top of it.
        if let Some(highest) = highest.filter(|_| !shade.is_empty()) {
            assert!(shade.iter().all(|z| *z > highest), "{shade:?} {highest}");
        }
        shades.push(shade);
        screen.feed(&format!("\x1b[?2026l{after}"));
    }
    assert!(shades[0].is_empty(), "{shades:?}");
    assert!(!shades[1].is_empty(), "{shades:?}");
    assert!(shades[1].iter().all(|z| *z == SHADE_Z), "{shades:?}");
    assert!(shades[3].is_empty(), "{shades:?}");
}

#[test]
fn a_link_to_another_document_in_reading_mode_leaves_every_piece_placed() {
    use super::loading::{Background, loading_for};
    // Both documents have a picture and more rows than the window; the
    // link opens the second over the first, and its picture comes after
    // its first frame, which draws every part of the page anew.
    let filler = "A paragraph of filler.\n\n".repeat(20);
    let base = crate::typeset::parse::parse(&format!(
        "[go](other.md) to the other.\n\n![a square](square.png)\n\n{filler}"
    ));
    let other =
        crate::typeset::parse::parse(&format!("{filler}![a square](late.png)\n\nThe end.\n"));
    let mut inputs = reading_inputs(Wide::Wrap);
    inputs.caps = caps(60);
    inputs.images.insert("square.png", Ok(raster(40, 100)));
    let mut linked = Background::linked(other, "late.png", raster(40, 100));
    let keys: [&[u8]; 5] = [b"\t", b"\r", b"", b"", b""];
    let terminal = loading_for(
        &mut inputs,
        12,
        &base,
        &mut linked,
        (&keys, &[3]),
        crate::session::settings::Follow::Off,
    );
    let most = agree(&terminal).unwrap_or_else(|error| panic!("{error}"));
    assert!(most >= 11 * 10, "{most} cells of images");
}

#[test]
fn in_zellij_p_plays_an_animation_and_each_tick_shows_the_next_frame_of_its_rows() {
    // zellij under kitty plays by kiri's redraws: `caps` has playback
    // `Redraw`, as detection gives it.
    let (document, mut inputs) = animated(0, Plays::Forever);
    inputs.caps = caps(80);
    inputs.images.insert(
        "anim.gif",
        Ok(clip(Duration::from_millis(130), Plays::Forever)),
    );
    let mut reads: Vec<&[u8]> = vec![b"p"];
    reads.extend(idle(40));
    reads.push(b"q");
    let mut terminal = Fake::new(80, 6, &reads);
    run_document(
        &document,
        &mut inputs,
        Options::new(SearchCase::Smart),
        &mut terminal,
    );
    let most = agree(&terminal).unwrap_or_else(|error| panic!("{error}"));
    assert!(most > 0, "the animation shows no image");
    // A held image's frames keep kiri's timer, as Ghostty's do: no row is
    // a frame's traffic, so the writer asks for no cursor position.
    let written = String::from_utf8_lossy(&terminal.out);
    assert!(!written.contains("\x1b[6n"), "a cursor query was written");
    // Each tick's pieces, as the screen keeps them: the set of images
    // placed on the picture's rows, which changes with each frame.
    let mut screen = Screen::new();
    let mut sets: Vec<Vec<u32>> = Vec::new();
    for frame in terminal.frames() {
        let update = match frame.split_once("\x1b[?2026l") {
            Some((update, _)) => format!("{update}\x1b[?2026l"),
            None => frame.clone(),
        };
        screen.feed(&update);
        let mut ids: Vec<u32> = (screen.placements().iter())
            .filter(|piece| piece.z == PIECE_Z)
            .map(|piece| piece.image)
            .collect();
        ids.sort_unstable();
        ids.dedup();
        if !ids.is_empty() && sets.last() != Some(&ids) {
            sets.push(ids);
        }
    }
    let distinct: std::collections::BTreeSet<&Vec<u32>> = sets.iter().collect();
    assert!(
        distinct.len() >= 3 && sets.len() >= 4,
        "the picture showed {} sets of frames: {sets:?}",
        distinct.len()
    );
}
