use super::*;
use crate::typeset::block::Blocks;
use crate::typeset::caps::Capabilities;
use crate::typeset::driver::{Content, Stream, content};
use crate::typeset::images::{ImageKey, Source};
use crate::typeset::inputs::Inputs;
use crate::typeset::locate::{At, Map};
use crate::typeset::parse::parse;
use crate::typeset::position::Pos;
use crate::typeset::reading::Fonts;
use crate::typeset::reading::engine::Reading;
use crate::typeset::reading::page::Wide;
use crate::typeset::reading::text::boxes_run;

/// Reading mode's inputs in a window 60 cells wide, wide blocks in bands,
/// with `p.png` drawn 20 × 20 pixels.
fn inputs() -> Inputs {
    let mut inputs = Inputs {
        reading: Some(Reading {
            pictures: Default::default(),
            glyphs: Default::default(),
            fonts: Rc::new(Fonts::fixture()),
            wide: Wide::Scroll,
            snap: false,
        }),
        ..Inputs::new(Capabilities {
            cell_pixels: Some((10, 20)),
            ..Capabilities::kitty(60)
        })
    };
    let key = inputs.drawn(ImageKey::from("p.png"));
    inputs.images.insert(
        key,
        Ok(Source::Raster((::image::RgbaImage::new(20, 20)).into())),
    );
    inputs
}

/// A page of several blocks: headings, paragraphs that wrap, a list, a
/// code block too wide for the area, in a band, and an image.
const PAGE: &str = "# A title\n\nA paragraph long enough to wrap over more than one line of the \
                    page, with a [link](https://example.com) in it.\n\n- one\n- two with \
                    more words in it\n\n## Code\n\n```rust\nlet wide = \"a line of code that \
                    is much wider than the area of the page, so that it scrolls\";\nlet b = \
                    2;\n```\n\n![the alt](p.png)\n\nThe end.\n";

/// The page of `PAGE`, laid out alone.
fn laid() -> Stream {
    let document = parse(PAGE);
    let stream = content(Content::Document(&document), &inputs());
    assert_eq!(engine::pages(&stream.lines).len(), 1, "one page");
    stream
}

/// What `map` shows of texts, each with its places, its rows and whether it
/// is on a page's text, in order.
fn texts_of(map: &Map) -> Vec<(Pos, Pos, Range<usize>, bool)> {
    let mut texts: Vec<_> = (map.texts.iter())
        .map(|shown| {
            let text = matches!(shown.at, At::Item { .. });
            (shown.lo.clone(), shown.hi.clone(), shown.rows.clone(), text)
        })
        .collect();
    texts.sort_by(|a, b| (&a.0, &a.1, a.2.start).cmp(&(&b.0, &b.1, b.2.start)));
    texts
}

/// What `record` says of texts, as `texts_of` has a map's, with the blocks of
/// `blocks`.
fn texts_said(record: &PageRecord, blocks: &Blocks) -> Vec<(Pos, Pos, Range<usize>, bool)> {
    let mut texts: Vec<_> = (record.texts.iter())
        .map(|text| {
            let info = blocks.get(text.block);
            let at = |byte: u32| {
                Pos::text(
                    info.file(),
                    info.path(),
                    text.origin.text as usize,
                    byte as usize,
                )
            };
            let rows = text
                .rows
                .clone()
                .map_or(0..0, |rows| rows.start..rows.end.min(record.rows));
            let lo = at(text.origin.doc.start);
            (lo, at(text.origin.doc.end), rows, text.lines.is_some())
        })
        .collect();
    texts.sort_by(|a, b| (&a.0, &a.1, a.2.start).cmp(&(&b.0, &b.1, b.2.start)));
    texts
}

#[test]
fn the_record_of_a_page_says_what_the_pages_own_map_does() {
    let stream = laid();
    let map = Map::new(&stream.lines, &stream.blocks);
    let record = PageRecord::of(&stream.lines).expect("one page");
    assert_eq!(record.rows(), stream.lines.len());
    // Its texts, pictures among them, are the map's, on the same rows.
    let said = texts_said(&record, &stream.blocks);
    assert!(said.iter().any(|(.., text)| !text), "a picture: {said:?}");
    assert!(said.len() > 5, "{said:?}");
    assert_eq!(said, texts_of(&map));
    // The rows that show no text are the map's points.
    let points: Vec<(Pos, usize)> = (record.points.iter())
        .map(|(block, row)| {
            let info = stream.blocks.get(*block);
            (Pos::block(info.file(), info.path()), *row)
        })
        .collect();
    let mut own = map.points.clone();
    own.sort_by_key(|(_, row)| *row);
    assert_eq!(points, own);
    // Its band is the map's, with what the map reads of the page.
    let [band] = record.bands() else {
        panic!("one band: {:?}", record.bands())
    };
    let [own] = map.bands() else {
        panic!("one band in the map")
    };
    assert_eq!(band.rows, own.lines);
    assert_eq!(
        band.block.map(|block| stream.blocks.get(block).clone()),
        own.block().cloned()
    );
    let numbers = (band.most, band.visible, band.step);
    assert_eq!(numbers, (own.most(), own.visible(), own.step()));
    assert!(band.most > 0, "{band:?}");
    assert_eq!((band.offset, band.selected), own.scrolled(&stream.lines));
}

#[test]
fn the_record_says_the_rows_of_each_line_of_a_text_as_its_page_does() {
    let stream = laid();
    let record = PageRecord::of(&stream.lines).expect("one page");
    let [page] = &engine::pages(&stream.lines)[..] else {
        panic!("one page")
    };
    let seen = page.parts.seen();
    let mut asked = 0;
    for (number, (text, seen)) in record.texts.iter().zip(&seen).enumerate() {
        let (Some(lines), Some(item)) = (&text.lines, seen.item) else {
            continue;
        };
        // Each line, its first character and its last, and the bytes from
        // the first line's start to each line's end.
        for (bytes, _) in lines.iter() {
            let (start, end) = (bytes.start as usize, bytes.end as usize);
            let first = lines[0].0.start as usize;
            for asked_for in [start..end, start..start + 1, end - 1..end, first..end] {
                let own = page.parts.rows_of(item, asked_for.clone());
                let said = record.text_rows(number, asked_for.clone());
                assert_eq!(
                    said,
                    own.map(|found| found.rows),
                    "text {number} {asked_for:?}"
                );
                asked += 1;
            }
        }
    }
    assert!(asked > 20, "{asked}");
}

#[test]
fn the_record_of_a_page_finds_no_rows_the_map_of_it_has_found() {
    let stream = laid();
    let before = boxes_run();
    let map = Map::new(&stream.lines, &stream.blocks);
    let map_found = boxes_run() - before;
    assert!(
        map_found > 5,
        "the map asks for the rows of texts: {map_found}"
    );
    let record = PageRecord::of(&stream.lines).expect("one page");
    assert_eq!(
        boxes_run() - before,
        map_found,
        "the record asked again for the rows the map had"
    );
    assert_eq!(
        texts_said(&record, &stream.blocks),
        texts_of(&map),
        "and says what the map does"
    );
}

#[test]
fn the_lines_that_stand_in_a_pages_place_are_as_many_blank_and_of_its_blocks() {
    let stream = laid();
    let record = Rc::new(PageRecord::of(&stream.lines).expect("one page"));
    let stand_ins = PageRecord::stand_ins(Rc::clone(&record), &stream.lines);
    assert_eq!(stand_ins.len(), stream.lines.len());
    for (stand_in, line) in stand_ins.iter().zip(&stream.lines) {
        assert!(stand_in.is_blank());
        assert_eq!((stand_in.block, stand_in.inner), (line.block, line.inner));
        let Some(Measured::Page(of)) = stand_in.measured.as_deref() else {
            panic!("a stand-in is measured")
        };
        assert!(Rc::ptr_eq(of, &record));
    }
    // A stand-in is not a page, so it has no record of its own.
    assert_eq!(PageRecord::of(&stand_ins), None);
}

#[test]
fn a_page_that_is_let_go_still_shows_the_break_of_an_empty_last_line() {
    let document = parse("```\none\n\n```\n");
    let stream = content(Content::Document(&document), &inputs());
    let mut map = Map::new(&stream.lines, &stream.blocks);
    // The code is `one` and an empty line, whose break is its second byte
    // after `one`.
    let range = Pos::text(0, &[0], 0, 4)..Pos::text(0, &[0], 0, 5);
    let shown = map.drawn_rows(&stream.lines, &range).expect("shown").1;
    assert!(!shown.is_empty(), "{shown:?}");
    let record = Rc::new(PageRecord::of(&stream.lines).expect("one page"));
    let stand_ins = PageRecord::stand_ins(record, &stream.lines);
    map.relay_page(&stand_ins, 0..stand_ins.len());
    let kept = map.drawn_rows(&stand_ins, &range).expect("shown").1;
    assert_eq!(kept, shown);
}
