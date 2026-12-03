use std::rc::Rc;

use super::*;
use crate::present::adapter::Inset;
use crate::typeset::caps::Carrier;
use crate::typeset::caps::KittyGraphics;
use crate::typeset::images::size::{Placement, Shows, Size};
use crate::typeset::images::{ImageKey, Images};

const IMAGE: Identity = Identity::new(0x0712_3456);
const OTHER: Identity = Identity::new(0x0965_4321);

fn cells(columns: u16, rows: u16) -> Cells {
    Cells { columns, rows }
}

fn placement(columns: u16, rows: u16) -> Placement {
    let size = Size {
        width: u32::from(columns) * 10,
        height: u32::from(rows) * 20,
        columns,
        rows,
    };
    Placement::block(ImageKey::from("a.png"), size, Shows::Image)
}

/// The capabilities of a terminal that names itself `terminal`.
fn named(terminal: &str) -> Capabilities {
    Capabilities {
        graphics: Graphics::Kitty(KittyGraphics {
            terminal: Some(terminal.to_owned()),
            ..match Graphics::kitty() {
                Graphics::Kitty(kitty) => kitty,
                _ => unreachable!("kitty's graphics"),
            }
        }),
        ..Capabilities::kitty(80)
    }
}

fn link(columns: Range<u16>) -> RowLink {
    RowLink {
        columns,
        url: Rc::from("https://l.example/"),
        link: (0, 0),
    }
}

/// What `write` writes to a buffer of its own.
fn bytes(write: impl FnOnce(&mut Vec<u8>) -> io::Result<()>) -> Vec<u8> {
    let mut out = Vec::new();
    write(&mut out).unwrap();
    out
}

fn outgoing(pixels: &RgbaImage, kind: Kind) -> Outgoing<'_> {
    Outgoing {
        image: IMAGE,
        pixels,
        kind,
        effort: Effort::new(1),
    }
}

#[test]
fn kitty_holds_images_answers_checks_places_and_has_a_placeholder_for_each_cell() {
    let mut kitty = Kitty::new(&Capabilities::kitty(80));
    let facts = kitty.facts();
    assert_eq!(facts.model, Model::Held);
    assert_eq!(facts.signal, FrameSignal::Answer);
    assert_eq!(facts.playback, Playback::Terminal);
    assert_eq!(facts.max_cells, Some(graphics::DIACRITICS.len() as u16));
    assert!(facts.places);
    assert!(kitty.holds_images() && kitty.held().is_some());
    // Its placeholders are characters, which tell kitty to draw the image
    // under them; nothing of sixel's ways is kitty's.
    assert_eq!(facts.drawing, Drawing::Characters);
    assert!(!facts.scrolls_on_last_row && !facts.draws_by_row && !facts.redraws_on_focus);
}

#[test]
fn each_kind_is_sent_as_graphics_sends_it() {
    let red = RgbaImage::from_pixel(20, 20, image::Rgba([255, 0, 0, 255]));
    let sent = pixels(&red);
    let effort = Effort::new(1);
    let mut kitty = Kitty::default();
    let mut send = |kind| bytes(|out| kitty.send(&outgoing(&red, kind), out));
    assert_eq!(
        send(Kind::Image(cells(2, 1))),
        bytes(|out| graphics::transmit(out, IMAGE, &sent, cells(2, 1), effort))
    );
    assert_eq!(
        send(Kind::Bare),
        bytes(|out| graphics::transmit_only(out, IMAGE, &sent, effort))
    );
}

#[test]
fn the_first_frame_s_gap_goes_after_the_last_frame() {
    let red = RgbaImage::from_pixel(20, 20, image::Rgba([255, 0, 0, 255]));
    let sent = pixels(&red);
    let effort = Effort::new(1);
    let (first, gap) = (Duration::from_millis(100), Duration::from_millis(200));
    let mut kitty = Kitty::default();
    let mut out = Vec::new();
    let root = Kind::Animated {
        cells: cells(2, 1),
        first_gap: first,
    };
    for kind in [
        root,
        Kind::Frame { gap, last: false },
        Kind::Frame { gap, last: true },
    ] {
        kitty.send(&outgoing(&red, kind), &mut out).unwrap();
    }
    let expected = bytes(|out| {
        graphics::transmit_rgba(out, IMAGE, &sent, cells(2, 1), effort)?;
        graphics::transmit_frame(out, IMAGE, &sent, gap, effort)?;
        graphics::transmit_frame(out, IMAGE, &sent, gap, effort)?;
        graphics::first_frame_gap(out, IMAGE, first)
    });
    assert_eq!(out, expected);
    // The gap is sent once: a later frame has no root before it.
    let again = bytes(|out| kitty.send(&outgoing(&red, Kind::Frame { gap, last: true }), out));
    assert_eq!(
        again,
        bytes(|out| graphics::transmit_frame(out, IMAGE, &sent, gap, effort))
    );
}

#[test]
fn placeholders_are_short_where_the_terminal_infers_positions_unless_the_row_is_whole() {
    let block = placement(3, 1);
    let images = Images::new();
    let row = |whole| Row {
        image: IMAGE,
        placement: &block,
        images: &images,
        row: 0,
        columns: 0..3,
        frame: None,
        background: None,
        links: &[],
        inset: None,
        whole,
        last: false,
        cell: (10, 20),
        pixels: None,
    };
    let written =
        |caps: &Capabilities, whole| bytes(|out| Kitty::new(caps).write_row(&row(whole), out));
    let form = |form| bytes(|out| graphics::write_row(out, IMAGE, 0, 0..3, form));
    let kitty = named("kitty(0.47.1)");
    assert_eq!(written(&kitty, false), form(Form::Short));
    assert_eq!(written(&kitty, true), form(Form::Whole));
    // A terminal that names nothing gets every cell's place.
    assert_eq!(written(&Capabilities::kitty(80), false), form(Form::Whole));
}

#[test]
fn a_row_with_an_inset_is_the_part_the_inset_and_the_part_each_with_its_links() {
    let part = placement(6, 2);
    let images = Images::new();
    let inset = Inset {
        image: OTHER,
        columns: 2..4,
        rows: 1..2,
    };
    let links = [link(1..3)];
    let row = |at| Row {
        image: IMAGE,
        placement: &part,
        images: &images,
        row: at,
        columns: 0..6,
        frame: None,
        background: None,
        links: &links,
        inset: Some(&inset),
        whole: true,
        last: false,
        cell: (10, 20),
        pixels: None,
    };
    let mut kitty = Kitty::default();
    // The inset is not on the first row: the part alone, with its link.
    let run = |columns: Range<u16>| graphics::LinkRun {
        columns,
        url: "https://l.example/",
    };
    assert_eq!(
        bytes(|out| kitty.write_row(&row(0), out)),
        bytes(|out| graphics::write_row_linked(out, IMAGE, 0, 0..6, &[run(1..3)], Form::Whole))
    );
    // On the second, the inset's first row over its columns.
    let expected = bytes(|out| {
        graphics::write_row_linked(out, IMAGE, 1, 0..2, &[run(1..2)], Form::Whole)?;
        graphics::write_row_linked(out, OTHER, 0, 0..2, &[run(0..1)], Form::Whole)?;
        graphics::write_row_linked(out, IMAGE, 1, 4..6, &[], Form::Whole)
    });
    assert_eq!(bytes(|out| kitty.write_row(&row(1), out)), expected);
}

#[test]
fn through_tmux_a_replaced_image_goes_once_the_check_is_answered() {
    let red = RgbaImage::from_pixel(20, 20, image::Rgba([255, 0, 0, 255]));
    let new = outgoing(&red, Kind::Image(cells(2, 1)));
    let sent = bytes(|out| Kitty::default().send(&new, out));
    let mut direct = Kitty::new(&Capabilities::kitty(80));
    let mut out = Vec::new();
    assert_eq!(
        direct.replace(OTHER, &new, &mut out).unwrap(),
        Replaced::Gone
    );
    let deleted = bytes(|out| graphics::delete(out, OTHER));
    assert_eq!(out, [deleted, sent.clone()].concat());
    let tmux = Capabilities {
        carrier: Carrier::tmux(),
        ..Capabilities::kitty(80)
    };
    let mut through = Kitty::new(&tmux);
    let mut out = Vec::new();
    let replaced = through.replace(OTHER, &new, &mut out).unwrap();
    assert_eq!(replaced, Replaced::OnceAnswered);
    assert_eq!(out, sent);
}

#[test]
fn the_held_calls_write_what_graphics_writes() {
    let mut kitty = Kitty::default();
    let placing = Placing {
        image: IMAGE,
        down: 3,
    };
    let pairs: [(Vec<u8>, Vec<u8>); 9] = [
        (
            bytes(|out| kitty.delete(IMAGE, out)),
            bytes(|out| graphics::delete(out, IMAGE)),
        ),
        (
            bytes(|out| kitty.check(IMAGE, cells(4, 2), out)),
            bytes(|out| graphics::check(out, IMAGE, cells(4, 2))),
        ),
        (
            bytes(|out| kitty.nudge(out)),
            graphics::NUDGE.as_bytes().to_vec(),
        ),
        (
            bytes(|out| kitty.control(IMAGE, Play::Show(1), out)),
            bytes(|out| graphics::control(out, IMAGE, Play::Show(1))),
        ),
        (
            bytes(|out| kitty.place(placing, out)),
            bytes(|out| graphics::place(out, IMAGE, 3)),
        ),
        (
            bytes(|out| kitty.send_shade(185, Effort::new(1), out)),
            bytes(|out| graphics::send_shade(out, 185, Effort::new(1))),
        ),
        (
            bytes(|out| kitty.place_shade(2, (7, 3), out)),
            bytes(|out| graphics::place_shade(out, 2, (7, 3))),
        ),
        (
            bytes(|out| kitty.delete_shade(out)),
            bytes(graphics::delete_shade),
        ),
        (
            bytes(|out| kitty.control(IMAGE, Play::Replay(None), out)),
            bytes(|out| graphics::control(out, IMAGE, Play::Replay(None))),
        ),
    ];
    for (at, (written, expected)) in pairs.into_iter().enumerate() {
        assert_eq!(written, expected, "call {at}");
    }
}

#[test]
fn the_answer_to_a_check_is_read_as_graphics_reads_it() {
    let kitty = Kitty::default();
    let answer = |id: u32, message: &str| format!("\x1b_Gi={id},p=1263096393;{message}\x1b\\");
    let held = Answer {
        image: IMAGE,
        held: true,
    };
    let lost = Answer {
        image: IMAGE,
        held: false,
    };
    let id = IMAGE.value();
    assert_eq!(kitty.read_answer(answer(id, "OK").as_bytes()), Some(held));
    let missing = answer(id, "ENOENT:no such image");
    assert_eq!(kitty.read_answer(missing.as_bytes()), Some(lost));
    assert_eq!(kitty.read_answer(b"\x1b_Gi=1;OK\x1b\\"), None);
}

#[test]
fn an_opaque_still_is_kept_at_three_bytes_a_pixel_and_anything_else_at_four() {
    let kitty = Kitty::default();
    let opaque = RgbaImage::from_pixel(5, 4, image::Rgba([1, 2, 3, 255]));
    let mut translucent = opaque.clone();
    translucent.put_pixel(2, 2, image::Rgba([1, 2, 3, 254]));
    let still = Kind::Image(cells(1, 1));
    let root = Kind::Animated {
        cells: cells(1, 1),
        first_gap: Duration::ZERO,
    };
    assert_eq!(kitty.kept_bytes(&outgoing(&opaque, still)), 5 * 4 * 3);
    assert_eq!(kitty.kept_bytes(&outgoing(&translucent, still)), 5 * 4 * 4);
    assert_eq!(kitty.kept_bytes(&outgoing(&opaque, root)), 5 * 4 * 4);
    let frame = Kind::Frame {
        gap: Duration::ZERO,
        last: true,
    };
    assert_eq!(kitty.kept_bytes(&outgoing(&opaque, frame)), 5 * 4 * 4);
}
