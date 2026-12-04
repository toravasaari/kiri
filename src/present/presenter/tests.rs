use super::*;
use crate::present::adapter::Sending;
use crate::present::encoder::Encoder;
use crate::present::output::Page;
use crate::present::scene::Area;
use crate::typeset::caps::{Capabilities, Carrier};
use crate::typeset::color::Color;
use crate::typeset::images::Images;
use crate::typeset::style::{Band, Line, Loading, Span, Style};

fn text(text: &str) -> Line {
    Line::new(vec![Span::new(text, Style::default())])
}

fn banded() -> Line {
    Line {
        loading: Some(Box::new(Loading {
            key: "a.png".into(),
            above: 1,
            band: Some(Band {
                columns: 4,
                indent: 0,
                low: false,
            }),
        })),
        ..Line::blank()
    }
}

/// What presenting each of `frames` writes, one after the other, on a
/// terminal with `caps`, in a window of 20 columns and as many rows as
/// the most lines of a frame.
fn presented(caps: &Capabilities, frames: &[&[Line]]) -> Vec<String> {
    presented_by(Presenter::default(), caps, frames)
}

/// As [`presented`], by `presenter`.
fn presented_by(mut presenter: Presenter, caps: &Capabilities, frames: &[&[Line]]) -> Vec<String> {
    let images = Images::new();
    let mut encoder = Encoder::with(Sending::default(), caps);
    let mut writer = Writer::new(&images, caps, Page::default(), &mut encoder);
    let rows = frames.iter().map(|lines| lines.len()).max().unwrap_or(0);
    frames
        .iter()
        .map(|lines| {
            let scene = Scene {
                window: (20, rows as u16),
                surfaces: vec![Surface::Lines {
                    area: Area::window((20, rows as u16)),
                    lines,
                    dim: false,
                }],
            };
            let mut out = Vec::new();
            presenter.present(&scene, &mut writer, &mut out).unwrap();
            String::from_utf8(out).unwrap()
        })
        .collect()
}

fn with_cells(caps: Capabilities) -> Capabilities {
    Capabilities {
        cell_pixels: Some((10, 20)),
        ..caps
    }
}

#[test]
fn a_line_with_a_band_redraws_the_screen_in_each_frame() {
    let lines = [banded(), text("below")];
    let kitty = with_cells(Capabilities::kitty(20));
    let frames = presented(&kitty, &[&lines, &lines]);
    assert!(frames[1].contains("\x1b[2J"), "{:?}", frames[1]);
}

#[test]
fn on_sixel_each_dirty_row_is_erased_and_written_before_the_next() {
    let (before, after) = ([text("a1"), text("b1")], [text("a2"), text("b2")]);
    let frames = presented(&Capabilities::sixel(20), &[&before, &after]);
    let expected = "\x1b[?2026h\x1b[1;1H\x1b[2K\x1b[1;1Ha2\x1b[2;1H\x1b[2K\x1b[2;1Hb2\x1b[?2026l";
    assert_eq!(frames[1], expected);
    // As before for kitty: every dirty row is erased first.
    let kitty = with_cells(Capabilities::kitty(20));
    let frames = presented(&kitty, &[&before, &after]);
    let expected = "\x1b[?2026h\x1b[1;1H\x1b[2K\x1b[2;1H\x1b[2K\x1b[1;1Ha2\x1b[2;1Hb2\x1b[?2026l";
    assert_eq!(frames[1], expected);
}

/// What presenting `frames` of image lines on kitty writes, one after
/// the other: each frame has the lines given, and `images` of two image
/// rows each are loaded.
fn sent_frames(frames: &[Vec<Option<usize>>]) -> Vec<String> {
    sent_frames_with(false, frames)
}

fn sent_frames_scrolling(frames: &[Vec<Option<usize>>]) -> Vec<String> {
    sent_frames_with(true, frames)
}

fn sent_frames_with(scroll: bool, frames: &[Vec<Option<usize>>]) -> Vec<String> {
    use crate::typeset::caps::Graphics;
    use crate::typeset::images::size::{Placement, Shows, Size};
    use crate::typeset::images::{ImageKey, Source};
    let mut images = Images::new();
    let mut placements = Vec::new();
    for n in 0..3u8 {
        let size = Size {
            width: 40,
            height: 20,
            columns: 4,
            rows: 1,
        };
        let url = format!("{n}.png");
        let pixels = image::RgbaImage::from_pixel(40, 20, image::Rgba([n, 9, 9, 255]));
        images.insert(url.as_str(), Ok(Source::Raster(pixels)));
        let key = ImageKey::from(url.as_str());
        placements.push(std::rc::Rc::new(Placement::block(key, size, Shows::Image)));
    }
    let mut caps = with_cells(Capabilities::kitty(20));
    if let Graphics::Kitty(kitty) = &mut caps.graphics {
        kitty.terminal = Some("kitty(0.48.2)".into());
    }
    let mut encoder = Encoder::with(Sending::default(), &caps);
    let mut writer = Writer::new(&images, &caps, Page::default(), &mut encoder);
    let mut presenter = Presenter::scrolling(scroll);
    let rows = frames.iter().map(|lines| lines.len()).max().unwrap_or(0);
    frames
        .iter()
        .map(|shown| {
            let lines: Vec<Line> = (shown.iter())
                .map(|line| match line {
                    Some(n) => Line::image(std::rc::Rc::clone(&placements[*n]), 0),
                    None => text("text"),
                })
                .collect();
            let scene = Scene {
                window: (20, rows as u16),
                surfaces: vec![Surface::Lines {
                    area: Area::window((20, rows as u16)),
                    lines: &lines,
                    dim: false,
                }],
            };
            let mut out = Vec::new();
            presenter.present(&scene, &mut writer, &mut out).unwrap();
            String::from_utf8(out).unwrap()
        })
        .collect()
}

/// Where each of the `needles` is first in `out`.
fn at(out: &str, needle: &str) -> usize {
    out.find(needle)
        .unwrap_or_else(|| panic!("{needle:?} is not in {out:?}"))
}

#[test]
fn a_full_frame_sends_every_image_before_it_clears_the_screen() {
    let frames = sent_frames(&[vec![Some(0), None, Some(1), Some(2)]]);
    let out = &frames[0];
    let clear = at(out, "\x1b[2J");
    assert_eq!(out.matches("a=T").count(), 3, "{out:?}");
    let last = out
        .rmatches("a=T")
        .next()
        .map(|_| out.rfind("a=T").unwrap());
    assert!(last.unwrap() < clear, "{out:?}");
    // The cells come after the clear and hold no data.
    let after = &out[clear..];
    assert!(!after.contains("\x1b_G"), "{after:?}");
    assert!(after.contains(crate::present::kitty::graphics::PLACEHOLDER));
    assert!(out.starts_with("\x1b[?2026h"), "{out:?}");
}

#[test]
fn a_frame_that_changes_rows_sends_every_image_before_the_first_erase() {
    let frames = sent_frames(&[
        vec![None, None, None, None],
        vec![Some(0), None, Some(1), Some(2)],
    ]);
    let out = &frames[1];
    assert!(!out.contains("\x1b[2J"), "{out:?}");
    assert_eq!(out.matches("a=T").count(), 3, "{out:?}");
    let erase = at(out, "\x1b[2K");
    assert!(out.rfind("a=T").unwrap() < erase, "{out:?}");
    assert!(!out[erase..].contains("\x1b_G"), "{out:?}");
}

#[test]
fn the_images_of_a_frame_are_one_run_of_sends() {
    // Nothing but graphics between the first send and the last, so a
    // wrapper that shares a passthrough shares one for all.
    let frames = sent_frames(&[vec![Some(0), None, Some(1), Some(2)]]);
    let out = &frames[0];
    let (first, last) = (at(out, "\x1b_G"), out.rfind("\x1b\\").unwrap());
    let run = &out[first..last + 2];
    assert_eq!(run.matches("\x1b_G").count(), run.matches("\x1b\\").count());
    assert!(
        !run.replace("\x1b_G", "")
            .replace("\x1b\\", "")
            .contains('\x1b')
    );
    assert!(
        !run.contains(crate::present::kitty::graphics::PLACEHOLDER),
        "{run:?}"
    );
}

#[test]
fn a_loading_band_is_sent_after_the_clear_among_the_cells() {
    let lines = [banded(), text("below")];
    let kitty = with_cells(Capabilities::kitty(20));
    let frames = presented(&kitty, &[&lines]);
    let out = &frames[0];
    assert!(at(out, "\x1b_G") > at(out, "\x1b[2J"), "{out:?}");
}

/// What presenting an image of two rows on kitty writes in frame after
/// frame, with a bar over the middle of the second row in each frame
/// that `bars` says, as a panel is drawn.
fn image_frames(bars: &[bool]) -> Vec<String> {
    use crate::typeset::caps::Graphics;
    use crate::typeset::images::size::{Placement, Shows, Size};
    use crate::typeset::images::{ImageKey, Source};
    let size = Size {
        width: 40,
        height: 40,
        columns: 4,
        rows: 2,
    };
    let pixels = image::RgbaImage::from_pixel(40, 40, image::Rgba([9, 9, 9, 255]));
    let mut images = Images::new();
    images.insert("i.png", Ok(Source::Raster(pixels)));
    let placement = std::rc::Rc::new(Placement::block(
        ImageKey::from("i.png"),
        size,
        Shows::Image,
    ));
    let lines = [
        Line::image(std::rc::Rc::clone(&placement), 0),
        Line::image(placement, 1),
    ];
    let mut caps = with_cells(Capabilities::kitty(20));
    if let Graphics::Kitty(kitty) = &mut caps.graphics {
        kitty.terminal = Some("kitty(0.48.2)".into());
    }
    let mut encoder = Encoder::with(Sending::default(), &caps);
    let mut writer = Writer::new(&images, &caps, Page::default(), &mut encoder);
    let mut presenter = Presenter::default();
    let spans = [Span::new("x", Style::default())];
    (bars.iter())
        .map(|&bar| {
            let mut surfaces = vec![Surface::Lines {
                area: Area::window((20, 2)),
                lines: &lines,
                dim: false,
            }];
            if bar {
                surfaces.push(Surface::Bar {
                    row: 2,
                    column: 2,
                    spans: &spans,
                });
            }
            let scene = Scene {
                window: (20, 2),
                surfaces,
            };
            let mut out = Vec::new();
            presenter.present(&scene, &mut writer, &mut out).unwrap();
            String::from_utf8(out).unwrap()
        })
        .collect()
}

/// The cells of image row `row` in `out` that name their position.
fn named(out: &str, row: usize) -> usize {
    use crate::present::kitty::graphics::{DIACRITICS, PLACEHOLDER};
    out.matches(&format!("{PLACEHOLDER}{}", DIACRITICS[row]))
        .count()
}

#[test]
fn an_image_row_under_a_bar_has_its_placeholders_whole() {
    let frames = image_frames(&[true]);
    // The first row in short, the one under the bar whole.
    assert_eq!(named(&frames[0], 0), 1, "{frames:?}");
    assert_eq!(named(&frames[0], 1), 4, "{frames:?}");
}

#[test]
fn a_row_a_bar_comes_over_and_leaves_is_written_again_each_time() {
    let frames = image_frames(&[false, true, false]);
    // Short, then whole under the bar, then short again; the first row
    // stays as it was and the bar's frame does not write it again.
    assert_eq!(named(&frames[0], 1), 1, "{frames:?}");
    assert_eq!(named(&frames[1], 1), 4, "{frames:?}");
    assert_eq!(named(&frames[1], 0), 0, "{frames:?}");
    assert_eq!(named(&frames[2], 1), 1, "{frames:?}");
}

#[test]
fn a_row_that_is_the_same_is_left_alone_on_sixel() {
    let (before, after) = ([text("a"), text("b1")], [text("a"), text("b2")]);
    let frames = presented(&Capabilities::sixel(20), &[&before, &after]);
    assert!(!frames[1].contains('a'), "{:?}", frames[1]);
    assert!(frames[1].contains("b2"), "{:?}", frames[1]);
}

/// What presenting `frames` writes on a terminal with `caps`, in a
/// window of 20 × 6, when each frame has these `shades` over three
/// lines.
fn shaded(caps: &Capabilities, window: (u16, u16), frames: &[&[Area]]) -> Vec<String> {
    let images = Images::new();
    let mut encoder = Encoder::with(Sending::default(), caps);
    let mut writer = Writer::new(&images, caps, Page::default(), &mut encoder);
    let mut presenter = Presenter::default();
    let lines = [text("one"), text("two"), text("three")];
    frames
        .iter()
        .map(|areas| {
            let mut surfaces = vec![Surface::Lines {
                area: Area::window(window),
                lines: &lines,
                dim: false,
            }];
            if !areas.is_empty() {
                surfaces.push(Surface::Shade { areas });
            }
            let scene = Scene { window, surfaces };
            let mut out = Vec::new();
            presenter.present(&scene, &mut writer, &mut out).unwrap();
            String::from_utf8(out).unwrap()
        })
        .collect()
}

const AREAS: [Area; 2] = [
    Area {
        column: 1,
        row: 1,
        columns: 20,
        rows: 1,
    },
    Area {
        column: 14,
        row: 2,
        columns: 7,
        rows: 3,
    },
];

/// The id of the shade image and what places it as placement `number`.
fn shade_id() -> u32 {
    crate::present::kitty::graphics::SHADE_ID
}

fn placed_at(row: usize, column: usize, number: u32, size: (usize, usize)) -> String {
    format!(
        "\x1b[{row};{column}H\x1b_Ga=p,q=2,i={},p={number},c={},r={},",
        shade_id(),
        size.0,
        size.1
    )
}

#[test]
fn the_shade_is_sent_once_and_placed_over_each_area() {
    let kitty = with_cells(Capabilities::kitty(20));
    let frames = shaded(&kitty, (20, 6), &[&AREAS]);
    let out = &frames[0];
    let sent = format!("a=t,q=2,f=32,o=z,s=128,v=128,i={};", shade_id());
    assert_eq!(out.matches(&sent).count(), 1, "{out:?}");
    assert!(out.contains(&placed_at(1, 1, 1, (20, 1))), "{out:?}");
    assert!(out.contains(&placed_at(2, 14, 2, (7, 3))), "{out:?}");
    assert_eq!(out.matches("a=p,").count(), 2, "{out:?}");
    // The image and the placements come after the screen is cleared.
    assert!(at(out, "\x1b[2J") < at(out, &sent), "{out:?}");
}

#[test]
fn the_same_shade_in_the_next_frame_is_not_sent_again() {
    let kitty = with_cells(Capabilities::kitty(20));
    let frames = shaded(&kitty, (20, 6), &[&AREAS, &AREAS]);
    assert!(!frames[1].contains("\x1b_G"), "{:?}", frames[1]);
}

#[test]
fn a_shade_that_changes_is_taken_away_and_placed_again() {
    let kitty = with_cells(Capabilities::kitty(20));
    let frames = shaded(&kitty, (20, 6), &[&AREAS, &AREAS[..1]]);
    let out = &frames[1];
    let delete = format!("a=d,d=I,i={},q=2", shade_id());
    assert!(at(out, &delete) < at(out, "a=t,"), "{out:?}");
    assert_eq!(out.matches("a=p,").count(), 1, "{out:?}");
}

#[test]
fn a_shade_that_goes_is_deleted_and_nothing_is_placed() {
    let kitty = with_cells(Capabilities::kitty(20));
    let frames = shaded(&kitty, (20, 6), &[&AREAS, &[], &[]]);
    let delete = format!("a=d,d=I,i={},q=2", shade_id());
    assert!(frames[1].contains(&delete), "{:?}", frames[1]);
    assert!(!frames[1].contains("a=p,") && !frames[1].contains("a=t,"));
    assert!(!frames[2].contains(&delete), "{:?}", frames[2]);
}

#[test]
fn a_shade_that_goes_in_a_frame_that_clears_the_screen_is_deleted_too() {
    let kitty = with_cells(Capabilities::kitty(20));
    let images = Images::new();
    let mut encoder = Encoder::with(Sending::default(), &kitty);
    let mut writer = Writer::new(&images, &kitty, Page::default(), &mut encoder);
    let mut presenter = Presenter::default();
    let lines = [text("one")];
    let mut present = |window, areas: &[Area]| {
        let mut surfaces = vec![Surface::Lines {
            area: Area::window(window),
            lines: &lines,
            dim: false,
        }];
        if !areas.is_empty() {
            surfaces.push(Surface::Shade { areas });
        }
        let mut out = Vec::new();
        let scene = Scene { window, surfaces };
        presenter.present(&scene, &mut writer, &mut out).unwrap();
        String::from_utf8(out).unwrap()
    };
    present((20, 6), &AREAS);
    let out = present((24, 6), &[]);
    let delete = format!("a=d,d=I,i={},q=2", shade_id());
    assert!(out.contains("\x1b[2J") && out.contains(&delete), "{out:?}");
}

#[test]
fn closing_the_presenter_deletes_a_shade_that_was_sent_and_only_then() {
    let kitty = with_cells(Capabilities::kitty(20));
    let images = Images::new();
    let mut encoder = Encoder::with(Sending::default(), &kitty);
    let mut presenter = Presenter::default();
    let delete = format!("a=d,d=I,i={},q=2", shade_id());
    let mut none = Vec::new();
    presenter.close(&mut encoder, &mut none).unwrap();
    assert!(none.is_empty(), "nothing was sent");
    let lines = [text("one")];
    let scene = Scene {
        window: (20, 6),
        surfaces: vec![
            Surface::Lines {
                area: Area::window((20, 6)),
                lines: &lines,
                dim: false,
            },
            Surface::Shade { areas: &AREAS },
        ],
    };
    let mut writer = Writer::new(&images, &kitty, Page::default(), &mut encoder);
    presenter
        .present(&scene, &mut writer, &mut Vec::new())
        .unwrap();
    let mut out = Vec::new();
    presenter.close(&mut encoder, &mut out).unwrap();
    assert_eq!(String::from_utf8(out).unwrap().matches(&delete).count(), 1);
    let mut again = Vec::new();
    presenter.close(&mut encoder, &mut again).unwrap();
    assert!(again.is_empty());
}

#[test]
fn a_window_that_changes_has_its_shade_placed_again() {
    let kitty = with_cells(Capabilities::kitty(20));
    let images = Images::new();
    let mut encoder = Encoder::with(Sending::default(), &kitty);
    let mut writer = Writer::new(&images, &kitty, Page::default(), &mut encoder);
    let mut presenter = Presenter::default();
    let lines = [text("one")];
    let mut present = |window| {
        let surfaces = vec![
            Surface::Lines {
                area: Area::window(window),
                lines: &lines,
                dim: false,
            },
            Surface::Shade { areas: &AREAS },
        ];
        let mut out = Vec::new();
        let scene = Scene { window, surfaces };
        presenter.present(&scene, &mut writer, &mut out).unwrap();
        String::from_utf8(out).unwrap()
    };
    present((20, 6));
    let out = present((24, 6));
    assert!(out.contains("\x1b[2J"), "{out:?}");
    assert_eq!(out.matches("a=p,").count(), 2, "{out:?}");
}

#[test]
fn no_shade_under_tmux_with_sixel_or_without_graphics() {
    let tmux = Capabilities {
        carrier: Carrier::tmux(),
        ..with_cells(Capabilities::kitty(20))
    };
    for caps in [tmux, Capabilities::sixel(20), Capabilities::ansi(20)] {
        let frames = shaded(&caps, (20, 6), &[&AREAS, &[]]);
        for out in &frames {
            assert!(!out.contains("a=p,") && !out.contains("a=t,"), "{out:?}");
            assert!(!out.contains("a=d,d=I"), "{out:?}");
        }
    }
}

/// What `presented` takes for a scrolling test: the document's lines, a
/// status line when there is one (on the row below them), whether a
/// shade is in the scene, and the shift the pager hints at.
struct Shot<'a> {
    lines: &'a [Line],
    status: Option<&'a str>,
    shade: bool,
    hint: Option<isize>,
}

fn shot(lines: &[Line]) -> Shot<'_> {
    Shot {
        lines,
        status: None,
        shade: false,
        hint: None,
    }
}

/// What each of `shots` writes on a presenter that scrolls or not, on
/// sixel, where a dirty row is erased and written on its own.
fn scrolled(scroll: bool, shots: &[Shot<'_>]) -> Vec<String> {
    scrolled_on(Page::default(), scroll, shots)
}

/// As [`scrolled`], on a page of `page`'s colours.
fn scrolled_on(page: Page, scroll: bool, shots: &[Shot<'_>]) -> Vec<String> {
    let caps = Capabilities::sixel(20);
    let images = Images::new();
    let mut encoder = Encoder::with(Sending::default(), &caps);
    let mut writer = Writer::new(&images, &caps, page, &mut encoder);
    let mut presenter = Presenter::scrolling(scroll);
    let rows = shots.iter().map(|s| s.lines.len()).max().unwrap_or(0);
    let areas = [Area {
        column: 1,
        row: 1,
        columns: 2,
        rows: 2,
    }];
    shots
        .iter()
        .map(|shot| {
            let status = shot
                .status
                .map(|text| vec![Span::new(text, Style::default())]);
            let mut surfaces = vec![Surface::Lines {
                area: Area::window((20, (rows + usize::from(status.is_some())) as u16)),
                lines: shot.lines,
                dim: false,
            }];
            if let Some(spans) = &status {
                surfaces.push(Surface::Bar {
                    row: rows + 1,
                    column: 1,
                    spans,
                });
            }
            if shot.shade {
                surfaces.push(Surface::Shade { areas: &areas });
            }
            let scene = Scene {
                window: (20, (rows + usize::from(status.is_some())) as u16),
                surfaces,
            };
            if let Some(rows) = shot.hint {
                presenter.hint(rows);
            }
            let mut out = Vec::new();
            presenter.present(&scene, &mut writer, &mut out).unwrap();
            String::from_utf8(out).unwrap()
        })
        .collect()
}

fn numbered(range: std::ops::Range<usize>) -> Vec<Line> {
    range.map(|n| text(&format!("row {n}"))).collect()
}

/// The frame that writes row `r` (from 0) anew on sixel.
fn row_written(r: usize, content: &str) -> String {
    let at = r + 1;
    format!("\x1b[{at};1H\x1b[2K\x1b[{at};1H{content}")
}

#[test]
fn a_frame_shifted_by_the_pager_writes_the_scroll_and_the_new_rows() {
    // (rows moved up, the scroll sequence), the same frames the other way.
    for (first, then, scroll) in [(0, 1, "1S"), (0, 3, "3S"), (3, 0, "3T"), (1, 0, "1T")] {
        let (old, new) = (numbered(first..first + 8), numbered(then..then + 8));
        let frames = scrolled(true, &[shot(&old), shot(&new)]);
        let mut expected = format!("\x1b[?2026h\x1b[0m\x1b[{scroll}");
        // The rows that are new: the bottom ones going up, the top ones
        // going down.
        let n = first.abs_diff(then);
        let fresh: Vec<usize> = match then > first {
            true => (8 - n..8).collect(),
            false => (0..n).collect(),
        };
        for r in fresh {
            expected.push_str(&row_written(r, &format!("row {}", then + r)));
        }
        expected.push_str("\x1b[?2026l");
        assert_eq!(frames[1], expected, "from {first} to {then}");
    }
}

/// The background a terminal that fills erased cells with it has in
/// effect after `bytes`, as the colour parameters of SGR sequences
/// leave it: `None` for the default.
fn background_after(bytes: &str) -> Option<String> {
    let mut background = None;
    let mut rest = bytes;
    while let Some(at) = rest.find("\x1b[") {
        rest = &rest[at + 2..];
        let end = rest.find(|c: char| !(c.is_ascii_digit() || c == ';'));
        let Some(end) = end.filter(|end| rest[*end..].starts_with('m')) else {
            continue;
        };
        let mut parameters = rest[..end].split(';').peekable();
        while let Some(code) = parameters.next() {
            match code {
                "" | "0" | "49" => background = None,
                "48" if parameters.peek() == Some(&"2") => {
                    let color: Vec<_> = parameters.by_ref().take(4).collect();
                    background = Some(color.join(";"));
                }
                _ => {}
            }
        }
    }
    background
}

#[test]
fn the_rows_that_come_into_view_have_the_page_background() {
    // A terminal fills the rows a scroll brings in with the background
    // in effect when it scrolls, and a row that stays blank is not
    // written again to give it the colour.
    let page = Page {
        background: Some(Color::Rgb(1, 2, 3)),
        foreground: None,
    };
    let (old, new) = (numbered(0..6), numbered(1..7));
    let frames = scrolled_on(page, true, &[shot(&old), shot(&new)]);
    let out = &frames[1];
    let at = out
        .find("\x1b[1S")
        .unwrap_or_else(|| panic!("no scroll: {out:?}"));
    assert_eq!(
        background_after(&out[..at]).as_deref(),
        Some("2;1;2;3"),
        "{out:?}"
    );
    // The colours are put back after it, so that the rows written
    // next are not painted by accident.
    assert_eq!(background_after(&out[..at + 4]).as_deref(), Some("2;1;2;3"));
    assert_eq!(background_after(&out[at + 4..][..8]), None, "{out:?}");
}

#[test]
fn without_a_page_background_the_scroll_starts_from_the_default_colours() {
    let (old, new) = (numbered(0..6), numbered(1..7));
    let frames = scrolled(true, &[shot(&old), shot(&new)]);
    assert!(
        frames[1].starts_with("\x1b[?2026h\x1b[0m\x1b[1S"),
        "{:?}",
        frames[1]
    );
}

#[test]
fn a_scroll_leaves_the_status_line_to_be_written_again() {
    let (old, new) = (numbered(0..6), numbered(1..7));
    let frames = scrolled(
        true,
        &[
            Shot {
                status: Some("at 0"),
                ..shot(&old)
            },
            Shot {
                status: Some("at 1"),
                ..shot(&new)
            },
        ],
    );
    let out = &frames[1];
    assert!(out.starts_with("\x1b[?2026h\x1b[0m\x1b[1S"), "{out:?}");
    assert!(out.contains(&row_written(5, "row 6")), "{out:?}");
    assert!(out.contains("\x1b[7;1H"), "the status line: {out:?}");
    assert!(out.contains("at 1"), "{out:?}");
    // Neither a row that moved nor the status line's old place is
    // written but where the new frame differs.
    assert!(!out.contains("row 1"), "{out:?}");
}

#[test]
fn a_panel_over_the_document_is_written_after_a_scroll() {
    // The same bar on the same rows in both frames, over lines that
    // moved: its rows do not match what moved there.
    let (old, new) = (numbered(0..8), numbered(1..9));
    let caps = Capabilities::sixel(20);
    let images = Images::new();
    let mut encoder = Encoder::with(Sending::default(), &caps);
    let mut writer = Writer::new(&images, &caps, Page::default(), &mut encoder);
    let mut presenter = Presenter::scrolling(true);
    let panel = [Span::new("panel", Style::default())];
    let outs: Vec<String> = [&old, &new]
        .iter()
        .map(|lines| {
            let scene = Scene {
                window: (20, 8),
                surfaces: vec![
                    Surface::Lines {
                        area: Area::window((20, 8)),
                        lines,
                        dim: false,
                    },
                    Surface::Bar {
                        row: 3,
                        column: 5,
                        spans: &panel,
                    },
                ],
            };
            let mut out = Vec::new();
            presenter.present(&scene, &mut writer, &mut out).unwrap();
            String::from_utf8(out).unwrap()
        })
        .collect();
    assert!(
        outs[1].starts_with("\x1b[?2026h\x1b[0m\x1b[1S"),
        "{:?}",
        outs[1]
    );
    assert!(outs[1].contains("\x1b[3;5H"), "{:?}", outs[1]);
    assert!(outs[1].contains("row 3\x1b[3;5Hpanel"), "{:?}", outs[1]);
}

#[test]
fn a_frame_drawn_whole_does_not_scroll() {
    let kitty = with_cells(Capabilities::kitty(20));
    let images = Images::new();
    let mut encoder = Encoder::with(Sending::default(), &kitty);
    let mut writer = Writer::new(&images, &kitty, Page::default(), &mut encoder);
    let mut presenter = Presenter::scrolling(true);
    let (old, new) = (numbered(0..8), numbered(1..9));
    let with_band: Vec<Line> = [banded()].into_iter().chain(numbered(2..9)).collect();
    // A band, then the window's size changing: each frame is shifted
    // from the one before and is drawn whole.
    let frames = [(&old, 8), (&with_band, 8), (&new, 8), (&numbered(2..9), 7)];
    for (lines, rows) in frames {
        let scene = Scene {
            window: (20, rows),
            surfaces: vec![Surface::Lines {
                area: Area::window((20, rows)),
                lines,
                dim: false,
            }],
        };
        let mut out = Vec::new();
        presenter.present(&scene, &mut writer, &mut out).unwrap();
        let out = String::from_utf8(out).unwrap();
        assert!(!out.contains("\x1b[1S"), "{out:?}");
    }
}

#[test]
fn a_frame_beside_a_contents_bar_does_not_scroll_the_terminal() {
    // The same shift that scrolls when the document is the whole
    // window: with a bar beside it, the terminal would move the bar too.
    let caps = Capabilities::sixel(20);
    let (old, new) = (numbered(0..8), numbered(1..9));
    let bar: Vec<Line> = (0..8).map(|n| text(&format!("h{n}"))).collect();
    let frames = |side: bool| {
        let images = Images::new();
        let mut encoder = Encoder::with(Sending::default(), &caps);
        let mut writer = Writer::new(&images, &caps, Page::default(), &mut encoder);
        let mut presenter = Presenter::scrolling(true);
        let areas = match side {
            true => vec![(1, 6, &bar), (7, 14, &old)],
            false => vec![(1, 20, &old)],
        };
        let mut outs = Vec::new();
        for lines in [&old, &new] {
            let surfaces = (areas.iter().enumerate())
                .map(|(at, &(column, columns, shown))| Surface::Lines {
                    area: Area {
                        column,
                        row: 1,
                        columns,
                        rows: 8,
                    },
                    lines: if side && at == 1 || !side {
                        lines
                    } else {
                        shown
                    },
                    dim: false,
                })
                .collect();
            let scene = Scene {
                window: (20, 8),
                surfaces,
            };
            presenter.hint(1);
            let mut out = Vec::new();
            presenter.present(&scene, &mut writer, &mut out).unwrap();
            outs.push(String::from_utf8(out).unwrap());
        }
        outs
    };
    let whole = frames(false);
    assert!(whole[1].contains("\x1b[1S"), "{:?}", whole[1]);
    let beside = frames(true);
    assert!(!beside[1].contains("\x1b[1S"), "{:?}", beside[1]);
    assert!(!beside[1].contains("\x1b[1T"), "{:?}", beside[1]);
    // Each row of the document is written anew, in its own columns.
    assert!(beside[1].contains("\x1b[1;7H"), "{:?}", beside[1]);
}

#[test]
fn a_frame_with_a_shade_does_not_scroll() {
    let (old, new) = (numbered(0..8), numbered(1..9));
    let shaded = Shot {
        shade: true,
        ..shot(&new)
    };
    let frames = scrolled(true, &[shot(&old), shaded]);
    assert!(!frames[1].contains("\x1b[1S"), "{:?}", frames[1]);
    // Nor the frame after it, while the shade is still placed.
    let after = numbered(2..10);
    let frames = scrolled(
        true,
        &[
            shot(&old),
            Shot {
                shade: true,
                ..shot(&new)
            },
            Shot {
                shade: true,
                ..shot(&after)
            },
        ],
    );
    assert!(!frames[2].contains("\x1b[1S"), "{:?}", frames[2]);
}

#[test]
fn with_the_switch_off_a_shifted_frame_is_written_as_before() {
    let (old, new) = (numbered(0..8), numbered(1..9));
    let off = scrolled(false, &[shot(&old), shot(&new)]);
    let default = presented(&Capabilities::sixel(20), &[&old, &new]);
    assert_eq!(off, default);
    assert!(!off[1].contains("\x1b[1S"), "{:?}", off[1]);
    assert!(off[1].contains("row 8"), "{:?}", off[1]);
}

#[test]
fn frames_that_are_not_shifted_are_not_scrolled() {
    // Nothing moved: the changed row is written alone.
    let old = numbered(0..8);
    let mut new = old.clone();
    new[4] = text("changed");
    let frames = scrolled(true, &[shot(&old), shot(&new)]);
    assert_eq!(
        frames[1],
        format!("\x1b[?2026h{}\x1b[?2026l", row_written(4, "changed"))
    );
    // Another document: too few rows match to pay.
    let other = numbered(20..28);
    let frames = scrolled(true, &[shot(&old), shot(&other)]);
    assert!(!frames[1].contains("\x1b[1S"), "{:?}", frames[1]);
    assert!(!frames[1].contains('T'), "{:?}", frames[1]);
    // Half match, not more than half.
    let half: Vec<Line> = numbered(2..6).into_iter().chain(numbered(40..44)).collect();
    let frames = scrolled(true, &[shot(&old), shot(&half)]);
    assert!(!frames[1].contains("\x1b[2S"), "{:?}", frames[1]);
}

#[test]
fn a_row_that_scrolls_in_is_erased_in_the_page_background() {
    // 3cd38434 sets the background for the scroll, which a terminal
    // that fills erased cells with it follows; this does not depend
    // on that: the last row is blank in both frames and is still
    // written, so what it holds is what kiri says.
    let page = Page {
        background: Some(Color::Rgb(1, 2, 3)),
        foreground: None,
    };
    let (old, new) = (numbered(0..8), numbered(1..8));
    let frames = scrolled_on(page, true, &[shot(&old), shot(&new)]);
    let erase = "\x1b[8;1H\x1b[0;48;2;1;2;3m\x1b[2K\x1b[0m";
    assert!(frames[1].contains("\x1b[1S"), "{:?}", frames[1]);
    assert!(frames[1].contains(erase), "{:?}", frames[1]);
}

#[test]
fn a_slot_that_the_scroll_cuts_at_the_top_is_written_again() {
    use crate::typeset::size::TextSize;
    let heading = Line::new(vec![Span::new(
        "H",
        Style {
            size: TextSize::new(2).unwrap(),
            ..Style::default()
        },
    )]);
    let mut old = vec![heading];
    old.extend(["a", "b", "c", "d", "e", "f"].map(text));
    let mut new = vec![Line::blank()];
    new.extend(["a", "b", "c", "d", "e", "f", "g"].map(text));
    let kitty = with_cells(Capabilities::kitty(20));
    let frames = presented_by(Presenter::scrolling(true), &kitty, &[&old, &new]);
    let out = &frames[1];
    assert!(out.contains("\x1b[0m\x1b[1S"), "{out:?}");
    // The lower row of the heading that is left on the first row is
    // not a blank row: it is erased.
    assert!(out.contains("\x1b[1;1H\x1b[2K"), "{out:?}");
}

#[test]
fn blank_rows_do_not_count_as_matches() {
    // Shifted up by 3, two of the five rows of text match, which is
    // not more than half; the three blank rows at the bottom match the
    // blank rows of the old frame too. Counting those would make 5 of
    // 5, and scroll.
    let blank = Line::blank;
    let old = [
        text("x"),
        text("y"),
        blank(),
        blank(),
        blank(),
        text("u"),
        text("v"),
        text("w"),
    ];
    let new = [
        text("p"),
        text("q"),
        text("r"),
        text("x"),
        text("y"),
        blank(),
        blank(),
        blank(),
    ];
    let frames = scrolled(true, &[shot(&old), shot(&new)]);
    assert!(
        !frames[1].contains('S') && !frames[1].contains('T'),
        "{:?}",
        frames[1]
    );
}

#[test]
fn a_shift_that_matches_no_more_rows_than_none_is_not_a_scroll() {
    // Rows that repeat: shifted by one, seven rows match, and so they do
    // where they are. The changed row is written alone.
    let old: Vec<Line> = (0..8).map(|_| text("a")).collect();
    let mut new = old.clone();
    new[7] = text("b");
    let frames = scrolled(true, &[shot(&old), shot(&new)]);
    assert_eq!(
        frames[1],
        format!("\x1b[?2026h{}\x1b[?2026l", row_written(7, "b"))
    );
}

#[test]
fn a_hint_that_matches_every_row_it_reaches_is_taken_without_looking_further() {
    // Rows that repeat, a b a b...; the frame is the old one moved up by
    // 3 rows and then three rows more of the pattern: shift 1 matches
    // 7 rows, the pager's 3 matches the 5 it can reach, all of them.
    let row = |n: usize| text(if n.is_multiple_of(2) { "a" } else { "b" });
    let old: Vec<Line> = (0..8).map(row).collect();
    let new: Vec<Line> = (3..8)
        .map(row)
        .chain([text("a"), text("b"), text("x")])
        .collect();
    let hinted = scrolled(
        true,
        &[
            shot(&old),
            Shot {
                hint: Some(3),
                ..shot(&new)
            },
        ],
    );
    assert!(
        hinted[1].starts_with("\x1b[?2026h\x1b[0m\x1b[3S"),
        "{:?}",
        hinted[1]
    );
}

#[test]
fn the_shift_the_pager_hints_at_is_tried_first() {
    // Rows that repeat: a shift of 1 and one of 3 match as many.
    let row = |n: usize| text(if n.is_multiple_of(2) { "a" } else { "b" });
    let old: Vec<Line> = (0..8).map(row).collect();
    let new: Vec<Line> = (3..8)
        .map(row)
        .chain([text("x"), text("y"), text("z")])
        .collect();
    let none = scrolled(true, &[shot(&old), shot(&new)]);
    assert!(
        none[1].starts_with("\x1b[?2026h\x1b[0m\x1b[1S"),
        "{:?}",
        none[1]
    );
    let hinted = scrolled(
        true,
        &[
            shot(&old),
            Shot {
                hint: Some(3),
                ..shot(&new)
            },
        ],
    );
    assert!(
        hinted[1].starts_with("\x1b[?2026h\x1b[0m\x1b[3S"),
        "{:?}",
        hinted[1]
    );
}

#[test]
fn a_scroll_on_kitty_moves_image_rows_and_sends_only_the_new_ones() {
    let frames = sent_frames_scrolling(&[
        vec![Some(0), None, Some(1), None],
        vec![None, Some(1), None, Some(2)],
    ]);
    assert!(
        frames[1].starts_with("\x1b[?2026h") && frames[1].contains("\x1b[1S"),
        "{:?}",
        frames[1]
    );
    // The image that scrolled in is sent; the image 1 that moved is not.
    assert_eq!(frames[1].matches("a=T").count(), 1, "{:?}", frames[1]);
}

/// `out` with each escape sequence on a line of its own, its ESC shown
/// as `ESC`, and other control and placeholder characters escaped.
fn escaped(out: &str) -> String {
    (out.split('\x1b'))
        .filter(|piece| !piece.is_empty())
        .map(|piece| format!("ESC{}", piece.escape_debug()))
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn the_bytes_of_a_shade_placed_changed_and_taken_away() {
    let kitty = with_cells(Capabilities::kitty(20));
    let frames = shaded(&kitty, (20, 6), &[&AREAS, &AREAS[..1], &[]]);
    insta::assert_snapshot!(escaped(&frames.join("\n---\n")));
}

/// The wrapped opening of a synchronized update that tmux before 3.7 passes
/// on to the terminal outside it.
const CARRIED_OPEN: &str = "\x1bPtmux;\x1b\x1b[?2026h\x1b\\";

/// The end of a frame with that opening: the plain close, the reset of the
/// scroll region that makes tmux 3.6 send the cells it collected, and the
/// wrapped close.
const CARRIED_CLOSE: &str = "\x1b[?2026l\x1b[r\x1bPtmux;\x1b\x1b[?2026l\x1b\\";

/// What presenting a line of text and an animated picture writes, a frame
/// for each of `indexes`, the frame of the picture shown, with the picture
/// in `state`, on a terminal with `caps`.
fn picture_frames(
    caps: &Capabilities,
    state: crate::typeset::images::marks::State,
    indexes: &[usize],
) -> Vec<String> {
    use crate::typeset::images::animation::{Animation, Frame, Plays};
    use crate::typeset::images::size::{Placement, Shows, Size};
    use crate::typeset::images::{ImageKey, Source};
    use crate::typeset::style::Embed;
    use std::collections::HashMap;
    use std::rc::Rc;
    use std::time::Duration;
    let size = Size {
        width: 20,
        height: 20,
        columns: 2,
        rows: 1,
    };
    let placement = Placement::block(ImageKey::from("a.gif"), size, Shows::Image);
    let line = Line::new(vec![
        Span::new("ab", Style::default()),
        Span::embed(
            "alt",
            Style::default(),
            Embed::new(Rc::new(placement), 0, 1),
        ),
    ]);
    let frames = [[255u8, 0, 0], [0, 255, 0]].map(|rgb| Frame {
        image: image::RgbaImage::from_pixel(20, 20, image::Rgba([rgb[0], rgb[1], rgb[2], 255])),
        gap: Duration::from_millis(100),
    });
    let mut images = Images::new();
    let animation = Animation {
        frames: frames.to_vec(),
        plays: Plays::Forever,
        over_budget: false,
    };
    images.insert(
        "a.gif",
        Ok(Source::Animated(std::sync::Arc::new(animation))),
    );
    let mut encoder = Encoder::with(Sending::default(), caps);
    let mut presenter = Presenter::default();
    let lines = [line];
    let mut written = Vec::new();
    for &index in indexes {
        encoder.show_marks(HashMap::from([(ImageKey::from("a.gif"), state)]));
        encoder.show_frames(HashMap::from([(ImageKey::from("a.gif"), index)]));
        let mut writer = Writer::new(&images, caps, Page::default(), &mut encoder);
        let scene = Scene {
            window: (20, 1),
            surfaces: vec![Surface::Lines {
                area: Area::window((20, 1)),
                lines: &lines,
                dim: false,
            }],
        };
        let mut out = Vec::new();
        presenter.present(&scene, &mut writer, &mut out).unwrap();
        written.push(String::from_utf8(out).unwrap());
    }
    written
}

/// A Ghostty that kiri plays animations for, behind `carrier`.
fn redrawing_behind(carrier: Carrier) -> Capabilities {
    Capabilities {
        playback: crate::typeset::caps::Playback::Redraw,
        carrier,
        ..with_cells(Capabilities::kitty(20))
    }
}

/// tmux 3.6, which drops an application's synchronized update.
fn tmux_3_6() -> Carrier {
    Carrier {
        passes_synchronized_output: Some(false),
        ..Carrier::tmux()
    }
}

#[test]
fn behind_tmux_3_6_a_frame_that_writes_a_redrawn_picture_is_bracketed_through_tmux_too() {
    use crate::present::kitty::graphics::PLACEHOLDER;
    use crate::typeset::images::marks::State;
    let caps = redrawing_behind(tmux_3_6());
    // A whole draw, a draw that leaves the picture alone, a new frame.
    let frames = picture_frames(&caps, State::Playing, &[0, 0, 1]);
    for at in [0, 2] {
        let frame = &frames[at];
        assert_eq!(frame.matches(CARRIED_OPEN).count(), 1, "{at}: {frame:?}");
        // The plain opening first, the wrapped one before what is sent and
        // before the first cell.
        assert!(frame.starts_with("\x1b[?2026h"), "{at}: {frame:?}");
        let open = frame.find(CARRIED_OPEN).unwrap();
        let sent = frame.find("\x1b_G").unwrap_or(frame.len());
        let cell = frame.find(PLACEHOLDER).expect("the picture's cells");
        assert!(open < sent && open < cell, "{at}: {frame:?}");
        // The three closers after the last cell, in their order, and
        // nothing after them.
        assert!(frame.ends_with(CARRIED_CLOSE), "{at}: {frame:?}");
        assert_eq!(frame.matches("\x1b[?2026l").count(), 2, "{at}: {frame:?}");
    }
    assert!(!frames[1].contains("\x1bPtmux;"), "{:?}", frames[1]);
    assert!(!frames[1].contains("\x1b[r"), "{:?}", frames[1]);
}

#[test]
fn no_frame_is_bracketed_through_a_carrier_that_buffers_none_or_where_none_is_redrawn() {
    use crate::typeset::caps::Playback;
    use crate::typeset::images::marks::State;
    let terminal_plays = Capabilities {
        playback: Playback::Terminal,
        ..redrawing_behind(tmux_3_6())
    };
    let cases = [
        (
            "tmux 3.8",
            redrawing_behind(Carrier::tmux()),
            State::Playing,
        ),
        ("no tmux", redrawing_behind(Carrier::none()), State::Playing),
        ("kitty plays it", terminal_plays, State::Playing),
        ("stopped", redrawing_behind(tmux_3_6()), State::Stopped),
    ];
    for (name, caps, state) in cases {
        for frame in picture_frames(&caps, state, &[0, 1, 0]) {
            assert!(!frame.contains("\x1bPtmux;"), "{name}: {frame:?}");
            assert!(!frame.contains("\x1b[r"), "{name}: {frame:?}");
        }
    }
    // A frame of text alone behind tmux 3.6.
    let caps = redrawing_behind(tmux_3_6());
    let frames = presented(&caps, &[&[text("a")], &[text("b")]]);
    for frame in frames {
        assert!(!frame.contains("\x1bPtmux;"), "{frame:?}");
    }
}

#[test]
fn after_a_bracket_through_tmux_each_frame_places_its_first_cell_itself() {
    use crate::typeset::images::marks::State;
    // The reset of the scroll region in the close homes tmux's cursor: what
    // comes next must not rely on where the cursor was left.
    let caps = redrawing_behind(tmux_3_6());
    let frames = picture_frames(&caps, State::Playing, &[0, 1, 0, 0]);
    for (at, frame) in frames.iter().enumerate().skip(1) {
        let rest = frame
            .trim_start_matches("\x1b[?2026h")
            .trim_start_matches(CARRIED_OPEN);
        // What is sent to the terminal's store comes first; the cells
        // after it start with an absolute move or the update is empty.
        let mut rest = rest;
        while let Some(after) = rest.strip_prefix("\x1b_G") {
            rest = &after[after.find("\x1b\\").expect("the end of a sequence") + 2..];
        }
        let placed = rest.starts_with("\x1b[?2026l") || {
            let csi = rest.strip_prefix("\x1b[").unwrap_or("");
            let end = csi.find(|c: char| !c.is_ascii_digit() && c != ';');
            end.is_some_and(|end| csi[end..].starts_with('H'))
        };
        assert!(placed, "{at}: {frame:?}");
    }
}
