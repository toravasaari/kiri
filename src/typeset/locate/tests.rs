use super::*;
use crate::typeset::caps::Capabilities;
use crate::typeset::driver::{Content, Stream, content};
use crate::typeset::inputs::{FrontMatterStyle, Inputs};
use crate::typeset::locate::page::PageRecord;
use crate::typeset::model::Block;
use crate::typeset::model::Document;
use crate::typeset::parse::parse;
use crate::typeset::position::Within;
use crate::typeset::reading::engine::Reading;
use crate::typeset::reading::page::Wide;
use crate::typeset::style::{Origin, Span};
use crate::typeset::text::DocumentText;
use std::path::PathBuf;
use std::rc::Rc;

/// Which engine and how wide a window.
#[derive(Debug, Clone, Copy)]
enum Engine {
    Text(u16),
    Reading(u16, Wide),
}

fn inputs(engine: Engine, front_matter: FrontMatterStyle) -> Inputs {
    match engine {
        Engine::Text(width) => Inputs {
            front_matter,
            ..Inputs::new(Capabilities::kitty(width))
        },
        Engine::Reading(width, wide) => Inputs {
            reading: Some(Reading {
                pictures: Default::default(),
                glyphs: Default::default(),
                fonts: Rc::new(crate::typeset::reading::Fonts::fixture()),
                wide,
                snap: false,
            }),
            front_matter,
            ..Inputs::new(Capabilities {
                cell_pixels: Some((10, 20)),
                ..Capabilities::kitty(width)
            })
        },
    }
}

const ENGINES: [Engine; 5] = [
    Engine::Text(200),
    Engine::Text(40),
    Engine::Reading(200, Wide::Scroll),
    Engine::Reading(60, Wide::Scroll),
    Engine::Reading(60, Wide::Wrap),
];

const STYLES: [FrontMatterStyle; 3] = [
    FrontMatterStyle::Table,
    FrontMatterStyle::Hide,
    FrontMatterStyle::Code,
];

/// Every fixture and example in every engine and with each way of
/// showing front matter: the name, the document, its layout and map.
fn each_layout(
    documents: &[PathBuf],
    mut check: impl FnMut(&str, &Document, &Stream, &Map, Engine),
) {
    for path in documents {
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        let source = std::fs::read_to_string(path).unwrap();
        let document = parse(&source);
        for engine in ENGINES {
            for style in STYLES {
                let stream = content(Content::Document(&document), &inputs(engine, style));
                let map = Map::new(&stream.lines, &stream.blocks);
                check(
                    &format!("{name} {engine:?} {style:?}"),
                    &document,
                    &stream,
                    &map,
                    engine,
                );
            }
        }
    }
}

#[test]
#[ignore = "slow"]
fn the_map_of_a_code_block_of_20000_lines_is_made_in_time() {
    // A code block shows a stretch of text for each of its lines, and
    // the map asks the rows of every one: it must not walk the lines of
    // the whole block each time, which took a minute in a debug build.
    // The bound is far above what the map takes and far below the walk's.
    let source = format!("```\n{}```\n", "let x = 1;\n".repeat(20_000));
    let document = parse(&source);
    let engine = Engine::Reading(100, Wide::Scroll);
    let stream = content(
        Content::Document(&document),
        &inputs(engine, FrontMatterStyle::Hide),
    );
    let mut map = None;
    let took = crate::testing::cpu_of(|| map = Some(Map::new(&stream.lines, &stream.blocks)));
    assert!(stream.lines.len() > 10_000, "{} lines", stream.lines.len());
    drop(map);
    assert!(took < std::time::Duration::from_secs(10), "{took:?}");
    assert!(
        crate::testing::timing_off() || took >= std::time::Duration::from_millis(1),
        "{took:?}"
    );
}

/// `Map::line_of` as it was before it stopped at the first candidate:
/// every stretch after the place is asked, and the smallest line wins.
fn line_of_by_scan(map: &Map, pos: &Pos) -> Option<usize> {
    let from = map.texts.partition_point(|shown| shown.hi < *pos);
    let from_point = map.points.partition_point(|(at, _)| at < pos);
    let mut best = (map.points[from_point..].iter())
        .map(|(_, line)| *line)
        .min();
    let texts = map.texts[from..]
        .iter()
        .filter(|shown| shown.hi > *pos || (shown.lo == shown.hi && shown.lo >= *pos))
        .filter(|shown| !shown.rows.is_empty());
    for shown in texts {
        let line = match &shown.at {
            At::Measured(measured) => {
                Map::measured_rows(shown, measured, &(pos.clone()..shown.hi.clone())).start
            }
            At::Item { page, item } if !shown.origin.picture => {
                let bytes = Map::shown_bytes(shown, &(pos.clone()..shown.hi.clone()));
                let page = &map.pages[*page];
                (page.parts.rows_of(*item, bytes)).map_or(shown.rows.start, |found| {
                    (page.rows.start + found.rows.start).clamp(shown.rows.start, page.rows.end)
                })
            }
            _ => shown.rows.start,
        };
        best = Some(best.map_or(line, |best| best.min(line)));
    }
    best
}

/// `line_of` is the smallest line of all the stretches at or after a
/// place, as the scan of all of them says, for a sample of the ends of
/// the stretches and the points the map has (every twentieth) and of the
/// the midpoint of each stretch inside one text (every fourth), in each
/// layout of each fixture; a stretch from one text to another has none. The scan is slow, so all of them would take over a minute.
#[test]
fn line_of_is_the_smallest_line_of_the_stretches_after_the_place__sampled() {
    let (documents, complete) = crate::testing::sampled_documents();
    let mut asked = 0;
    each_layout(&documents, |name, _, _, map, _| {
        let (mut places, mut inside): (Vec<Pos>, Vec<Pos>) = (Vec::new(), Vec::new());
        for shown in &map.texts {
            places.extend([shown.lo.clone(), shown.hi.clone()]);
            // A place inside the stretch, where the rows of a measured
            // stretch and of a text of a page are of their own.
            if let (
                Within::Text { text, offset: from },
                Within::Text {
                    text: same,
                    offset: to,
                },
            ) = (&shown.lo.within, &shown.hi.within)
                && text == same
                && to > &(from + 1)
            {
                let mut middle = shown.lo.clone();
                middle.within = Within::Text {
                    text: *text,
                    offset: (from + to) / 2,
                };
                inside.push(middle);
            }
        }
        places.extend(map.points.iter().map(|(at, _)| at.clone()));
        let sampled = (places.iter().step_by(20)).chain(inside.iter().step_by(4));
        for pos in sampled {
            assert_eq!(
                map.line_of(pos),
                line_of_by_scan(map, pos),
                "{name}: {pos:?}"
            );
            asked += 1;
        }
    });
    assert!(!complete || asked > 300, "{asked}");
}

/// The first line of each piece is where [`Map::start`] says.
#[test]
fn a_piece_starts_at_its_first_line__sampled() {
    let documents = crate::testing::sampled_documents().0;
    each_layout(&documents, |name, _, stream, map, _| {
        let places = stream.blocks.places(&stream.lines);
        let mut checked = 0;
        for (line, place) in places.iter().enumerate() {
            let Some(piece) = place else { continue };
            let first = places
                .iter()
                .position(|other| other.as_ref() == Some(piece));
            assert_eq!(map.start(piece), first, "{name}: line {line}");
            checked += 1;
        }
        assert!(checked > 0 || stream.lines.is_empty(), "{name}");
    });
}

#[test]
fn a_range_of_a_text_is_shown_on_the_lines_that_show_it() {
    let document = parse("First paragraph.\n\nSecond paragraph.\n");
    let text = DocumentText::new([&document]);
    for engine in [Engine::Text(80), Engine::Reading(80, Wide::Scroll)] {
        let stream = content(
            Content::Document(&document),
            &inputs(engine, FrontMatterStyle::Table),
        );
        let map = Map::new(&stream.lines, &stream.blocks);
        let found = text.find("Second", false);
        assert_eq!(found.len(), 1);
        let parts = map.locate(&stream.lines, &found[0]).unwrap();
        assert_eq!(parts.len(), 1, "{engine:?}: {parts:?}");
        assert_eq!(parts[0].piece.path(), [1], "{engine:?}");
        let line = map.start(&parts[0].piece).unwrap() + parts[0].rows.start;
        assert!(stream.lines[line].inner.is_some(), "{engine:?}");
    }
}

/// The place of the byte `byte` of the text that `origin` is of, in the
/// block of line `line`.
fn place(stream: &Stream, line: &Line, origin: &Origin, byte: usize) -> Pos {
    let info = stream.blocks.get(line.inner.expect("a line with texts"));
    let at = origin
        .at(u32::try_from(byte).unwrap())
        .expect("a byte of it");
    Pos::text(info.file(), info.path(), origin.text as usize, at as usize)
}

/// The columns of the graphemes of a span of the cell layout, as the
/// span's size draws them: where each starts, from the span's start.
fn graphemes(span: &Span) -> Vec<(usize, usize)> {
    let size = span.style.size;
    if span.embed.is_some() {
        return vec![(0, 0)];
    }
    if size.fraction().is_some() {
        let mut column = 0;
        return (size.groups(&span.text).into_iter())
            .map(|group| {
                let found = (group.at, column);
                column += usize::from(size.scale()) * usize::from(group.cells);
                found
            })
            .collect();
    }
    (span.text.grapheme_indices(true))
        .map(|(at, _)| (at, size.width(&span.text[..at])))
        .collect()
}

/// Whether `c` is a direction control or a zero-width space, which takes no
/// cell where it is written as it is, so that there is no place of its own for
/// it.
fn takes_no_cell(c: char) -> bool {
    matches!(
        c,
        '\u{200B}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}'
    )
}

/// The characters of the document text that the stretch of the text of
/// `pos` that starts a grapheme shows, as a range: one character on, or
/// the whole of a whole piece.
fn stretch(texts: &DocumentText, origin: &Origin, pos: &Pos) -> Range<Pos> {
    let Within::Text { text, offset } = pos.within else {
        panic!("a place in a text")
    };
    let pieces = texts.texts(pos.file, &pos.path);
    let doc = &pieces
        .get(text)
        .unwrap_or_else(|| panic!("{pos:?} is in text {text}, which the model does not have"))
        .text;
    let end = match origin.exact {
        true => doc[offset..]
            .chars()
            .next()
            .map_or(offset, |c| offset + c.len_utf8()),
        false => origin.doc.end as usize,
    };
    pos.clone()..Pos::text(pos.file, &pos.path, text, end.max(offset))
}

/// Whether the parts have line `line`.
fn has(map: &Map, lines: &[Line], parts: &[Part], line: usize) -> bool {
    let _ = lines;
    parts.iter().any(|part| {
        let start = map.start(&part.piece).unwrap();
        (start + part.rows.start..start + part.rows.end).contains(&line)
    })
}

#[test]
fn what_is_at_the_start_of_each_grapheme_of_a_line_is_its_place_and_locate_finds_the_line__sampled()
{
    let (mut exact, mut whole) = (0, 0);
    let (documents, complete) = crate::testing::sampled_documents();
    for path in documents {
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        let document = parse(&std::fs::read_to_string(&path).unwrap());
        let texts = DocumentText::new([&document]);
        for width in [200, 40] {
            for style in STYLES {
                let stream = content(
                    Content::Document(&document),
                    &inputs(Engine::Text(width), style),
                );
                let map = Map::new(&stream.lines, &stream.blocks);
                for (index, line) in stream.lines.iter().enumerate() {
                    let mut column = wrap::width(&line.lead);
                    for span in &line.spans {
                        for (at, cells) in graphemes(span) {
                            // A click lands on what is drawn after it.
                            if span.text[at..].starts_with(takes_no_cell) {
                                continue;
                            }
                            let Some(origin) = span.origins.of(at) else {
                                continue;
                            };
                            let at_place = place(&stream, line, origin, at);
                            let found = map.hit(&stream.lines, index, column + cells);
                            let label = format!(
                                "{name} {width} {style:?}: line {index}, {:?} at {at}",
                                span.text
                            );
                            assert_eq!(found, Some(at_place.clone()), "{label}");
                            let range = stretch(&texts, origin, &at_place);
                            if origin.picture || range.start == range.end {
                                continue;
                            }
                            let parts = map.locate(&stream.lines, &range);
                            assert!(
                                has(&map, &stream.lines, &parts.expect(&label), index),
                                "{label}: {range:?}"
                            );
                            match origin.exact {
                                true => exact += 1,
                                false => whole += 1,
                            }
                        }
                        column += wrap::width(std::slice::from_ref(span));
                    }
                }
            }
        }
    }
    assert!(!complete || (exact > 5000 && whole > 20), "{exact} {whole}");
}

/// The pieces of the parts of a result, or why there are none.
fn pieces(found: Result<Vec<Part>, Hidden>) -> Result<Vec<Vec<usize>>, Hidden> {
    found.map(|parts| {
        let mut pieces: Vec<Vec<usize>> = parts
            .iter()
            .map(|part| part.piece.path().to_vec())
            .collect();
        pieces.dedup();
        pieces
    })
}

#[test]
fn an_image_file_is_a_block_without_text_whose_place_is_the_block() {
    use crate::typeset::images::{ImageKey, Source};
    use crate::typeset::model::Block;
    let document = Document::new(vec![
        Block::ImageFile("a.png".to_owned()),
        Block::Paragraph(vec![crate::typeset::model::Inline::Text(
            "after".to_owned(),
        )]),
    ]);
    let mut inputs = inputs(Engine::Text(60), FrontMatterStyle::Table);
    inputs.caps.cell_pixels = Some((10, 20));
    let key = inputs.drawn(ImageKey::from("a.png"));
    inputs.images.insert(
        key,
        Ok(Source::Raster((::image::RgbaImage::new(40, 40)).into())),
    );
    let stream = content(Content::Document(&document), &inputs);
    let map = Map::new(&stream.lines, &stream.blocks);
    let rows: Vec<usize> = (0..stream.lines.len())
        .filter(|&line| stream.lines[line].image.is_some())
        .collect();
    assert!(!rows.is_empty(), "the image is drawn");
    let block = Pos::block(0, &[0]);
    for &row in &rows {
        assert_eq!(map.hit(&stream.lines, row, 0), Some(block.clone()));
    }
    let parts = map
        .locate(&stream.lines, &(block..Pos::end(0, &[0])))
        .unwrap();
    let start = map.start(&parts[0].piece).unwrap();
    assert_eq!(parts[0].piece.path(), [0]);
    assert_eq!(
        start + parts[0].rows.start..start + parts[0].rows.end,
        rows[0]..rows[0] + rows.len()
    );
}

#[test]
fn white_space_only_front_matter_shows_no_text_in_any_style() {
    // A fast, focused copy of the fixture-wide check in `layout/inlines.rs`
    // (`front-matter-blank.md` is one of its documents), for three sources.
    // The parser strips spaces and tabs from the ends of the lines, so a
    // no-break space is the white space that stays in the source.
    for source in ["---\n---\n", "---\n   \n---\n", "---\n\u{a0}\n---\n"] {
        let document = parse(&format!("{source}Body\n"));
        let texts = DocumentText::new([&document]);
        for style in STYLES {
            let stream = content(
                Content::Document(&document),
                &inputs(Engine::Text(60), style),
            );
            for line in &stream.lines {
                let Some(inner) = line.inner else { continue };
                let info = stream.blocks.get(inner);
                let pieces = texts.texts(info.file(), info.path());
                for origin in line.spans.iter().flat_map(|span| span.origins.iter()) {
                    assert!(
                        pieces.get(origin.text as usize).is_some(),
                        "{source:?} {style:?}: {:?} shows text {}, which the model does not have",
                        info.path(),
                        origin.text,
                    );
                }
            }
        }
    }
}

#[test]
fn a_picture_hides_its_text_and_is_found_at_the_start_of_it() {
    use crate::typeset::images::{ImageKey, Source};
    let document = parse("before ![the alt](p.png) after\n\n![lone alt](p.png)\n");
    let texts = DocumentText::new([&document]);
    for engine in [Engine::Text(60), Engine::Reading(60, Wide::Wrap)] {
        let mut with = inputs(engine, FrontMatterStyle::Table);
        let key = with.drawn(ImageKey::from("p.png"));
        with.images.insert(
            key,
            Ok(Source::Raster((::image::RgbaImage::new(20, 20)).into())),
        );
        let stream = content(Content::Document(&document), &with);
        let map = Map::new(&stream.lines, &stream.blocks);
        // The alt text of an image that is drawn is not found.
        for term in ["the alt", "lone alt"] {
            let found = texts.find(term, false);
            assert_eq!(found.len(), 1);
            assert_eq!(
                map.locate(&stream.lines, &found[0]).map(|_| ()),
                Err(Hidden::Picture),
                "{engine:?} {term}"
            );
        }
        // The text around it is.
        let found = texts.find("after", false);
        assert!(
            map.locate(&stream.lines, &found[0])
                .is_ok_and(|p| !p.is_empty())
        );
        // A range of both has the visible part.
        let both = Pos::text(0, &[0], 0, 0)..Pos::text(0, &[0], 0, 30);
        assert_eq!(pieces(map.locate(&stream.lines, &both)), Ok(vec![vec![0]]));
    }
    // Where the same image is not drawn, its text is.
    for engine in [Engine::Text(60), Engine::Reading(60, Wide::Wrap)] {
        let stream = content(
            Content::Document(&document),
            &inputs(engine, FrontMatterStyle::Table),
        );
        let map = Map::new(&stream.lines, &stream.blocks);
        for term in ["the alt", "lone alt"] {
            let found = texts.find(term, false);
            assert!(
                map.locate(&stream.lines, &found[0])
                    .is_ok_and(|p| !p.is_empty()),
                "{engine:?} {term}"
            );
        }
    }
    // A picture is at the start of its text.
    let mut with = inputs(Engine::Text(60), FrontMatterStyle::Table);
    let key = with.drawn(ImageKey::from("p.png"));
    with.images.insert(
        key,
        Ok(Source::Raster((::image::RgbaImage::new(20, 20)).into())),
    );
    let stream = content(Content::Document(&document), &with);
    let map = Map::new(&stream.lines, &stream.blocks);
    let (line, span) = (stream.lines.iter().enumerate())
        .find_map(|(line, laid)| {
            let span = laid.spans.iter().position(|span| span.embed.is_some())?;
            Some((line, span))
        })
        .expect("an embedded image");
    let laid = &stream.lines[line];
    let before = wrap::width(&laid.lead) + wrap::width(&laid.spans[..span]);
    assert_eq!(
        map.hit(&stream.lines, line, before + 1),
        Some(Pos::text(0, &[0], 0, 7))
    );
}

const FRONT_MATTER: &str = "---\ntitle: Secret\nauthor: Someone\n---\n\nBody text.\n";

#[test]
fn front_matter_that_is_hidden_or_shown_as_its_source_is_not_shown() {
    let document = parse(FRONT_MATTER);
    let texts = DocumentText::new([&document]);
    let key = texts.find("Secret", false);
    let body = texts.find("Body", false);
    assert_eq!((key.len(), body.len()), (1, 1));
    for engine in ENGINES {
        for style in STYLES {
            let stream = content(Content::Document(&document), &inputs(engine, style));
            let map = Map::new(&stream.lines, &stream.blocks);
            let label = format!("{engine:?} {style:?}");
            let found = map.locate(&stream.lines, &key[0]);
            match style {
                FrontMatterStyle::Table => {
                    assert!(
                        found.as_ref().is_ok_and(|p| !p.is_empty()),
                        "{label}: {found:?}"
                    )
                }
                _ => assert_eq!(found.map(|_| ()), Err(Hidden::FrontMatter), "{label}"),
            }
            let shown = map.locate(&stream.lines, &body[0]);
            assert!(
                shown.as_ref().is_ok_and(|p| !p.is_empty()),
                "{label}: {shown:?} {:?}",
                body[0]
            );
            // A range across the hidden and the visible has the visible.
            let across = key[0].start.clone()..body[0].end.clone();
            let pieces = pieces(map.locate(&stream.lines, &across));
            let last = vec![1];
            assert_eq!(pieces.map(|p| p.last().cloned()), Ok(Some(last)), "{label}");
        }
    }
}

/// Three ranges in each text of the document: its first character, the
/// one in the middle and the last.
fn samples(texts: &DocumentText) -> Vec<Range<Pos>> {
    let mut found = Vec::new();
    for pos in texts.positions() {
        let Within::Text { text, offset: 0 } = pos.within else {
            continue;
        };
        let pieces = texts.texts(pos.file, &pos.path);
        let doc = &pieces
            .get(text)
            .unwrap_or_else(|| panic!("{pos:?} is in text {text}, which the model does not have"))
            .text;
        let chars: Vec<usize> = doc.char_indices().map(|(at, _)| at).collect();
        for number in [0, chars.len() / 2, chars.len().saturating_sub(1)] {
            let Some(&from) = chars.get(number) else {
                continue;
            };
            let to = from + doc[from..].chars().next().map_or(0, char::len_utf8);
            let at = |offset| Pos::text(pos.file, &pos.path, text, offset);
            found.push(at(from)..at(to));
        }
    }
    found
}

/// Whether a difference between the engines is one that is known: a space
/// or a line break where the cell layout starts a new line is shown by no
/// cell, as the break between two lines of code is, and reading mode shows
/// it as a character.
fn known(
    said: &str,
    text: &Result<Vec<Vec<usize>>, Hidden>,
    page: &Result<Vec<Vec<usize>>, Hidden>,
) -> bool {
    said.trim().is_empty()
        && text == &Ok(Vec::new())
        && page.as_ref().is_ok_and(|pieces| !pieces.is_empty())
}

/// Texts whose range is in other pieces in reading mode than in the cell
/// layout, each as the file and the path of its block, with why. A text
/// here that differs no more is no known difference, and fails the test.
const PIECES_DIFFER: &[(&str, &[usize], &str)] = &[(
    "definition-lists.md",
    &[7],
    "the paragraph starts 8 px below a definition list, which is less than half of a row \
     of 20 px, so the first row it touches is one that the list's last block has taken; \
     the gap after a definition list is the maintainer's to fine-tune",
)];

#[test]
fn the_same_range_is_in_the_same_pieces_in_both_engines__sampled() {
    let (mut compared, mut breaks, mut differing): (usize, usize, Vec<String>) = (0, 0, Vec::new());
    let mut known_pieces = vec![false; PIECES_DIFFER.len()];
    let (documents, complete) = crate::testing::sampled_documents();
    for path in documents {
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        let document = parse(&std::fs::read_to_string(&path).unwrap());
        let texts = DocumentText::new([&document]);
        for style in STYLES {
            let layout = |engine| {
                let stream = content(Content::Document(&document), &inputs(engine, style));
                let map = Map::new(&stream.lines, &stream.blocks);
                (stream, map)
            };
            let (text, text_map) = layout(Engine::Text(200));
            let (page, page_map) = layout(Engine::Reading(200, Wide::Scroll));
            for range in samples(&texts) {
                let one = pieces(text_map.locate(&text.lines, &range));
                let other = pieces(page_map.locate(&page.lines, &range));
                compared += 1;
                let said = texts.text(&range);
                let listed = PIECES_DIFFER
                    .iter()
                    .position(|(file, at, _)| *file == name && *at == range.start.path);
                if one != other && known(&said, &one, &other) {
                    breaks += 1;
                } else if let Some(listed) = listed.filter(|_| one != other) {
                    known_pieces[listed] = true;
                } else if one != other {
                    differing.push(format!(
                        "{name} {style:?} {:?} {said:?}: {one:?} and {other:?}",
                        range.start
                    ));
                }
            }
        }
    }
    assert!(!complete || compared > 5000, "{compared}");
    assert!(
        differing.is_empty(),
        "{} differ:\n{}",
        differing.len(),
        differing.join("\n")
    );
    // A known difference that no text shows any more is not known.
    assert!(
        !complete || breaks > 0,
        "the spaces at line breaks differ no more"
    );
    assert!(
        !complete || known_pieces.iter().all(|&seen| seen),
        "{known_pieces:?}"
    );
}

#[test]
fn what_is_at_a_cell_of_a_page_is_a_place_that_is_shown_on_that_row__sampled() {
    let (mut cells, mut files) = (0, 0);
    let (documents, complete) = crate::testing::sampled_documents();
    for path in documents {
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        let document = parse(&std::fs::read_to_string(&path).unwrap());
        let texts = DocumentText::new([&document]);
        for engine in [
            Engine::Reading(200, Wide::Scroll),
            Engine::Reading(60, Wide::Wrap),
        ] {
            for style in STYLES {
                let stream = content(Content::Document(&document), &inputs(engine, style));
                let map = Map::new(&stream.lines, &stream.blocks);
                for (index, line) in stream.lines.iter().enumerate() {
                    if line.image.as_ref().is_none_or(|image| image.page.is_none()) {
                        continue;
                    }
                    for column in 0..usize::from(Capabilities::kitty(200).width) {
                        let Some(pos) = map.hit(&stream.lines, index, column) else {
                            continue;
                        };
                        let Within::Text { text, offset } = pos.within else {
                            files += 1;
                            continue;
                        };
                        let pieces = texts.texts(pos.file, &pos.path);
                        let doc = &pieces
                            .get(text)
                            .unwrap_or_else(|| {
                                panic!("{pos:?} is in text {text}, which the model does not have")
                            })
                            .text;
                        let end = doc[offset..]
                            .chars()
                            .next()
                            .map_or(offset, |c| offset + c.len_utf8());
                        let range = pos.clone()..Pos::text(pos.file, &pos.path, text, end);
                        let found = map.locate(&stream.lines, &range);
                        let label = format!(
                            "{name} {engine:?} {style:?}: line {index} column {column} {range:?}"
                        );
                        match found {
                            Ok(parts) => {
                                assert!(has(&map, &stream.lines, &parts, index), "{label}")
                            }
                            Err(why) => assert_eq!(why, Hidden::Picture, "{label}"),
                        }
                        cells += 1;
                    }
                }
            }
        }
    }
    assert!(!complete || cells > 5000, "{cells} {files}");
}

#[test]
fn a_range_in_a_band_tells_the_pixels_across_it_and_each_band_has_its_own_part() {
    let long = "a".repeat(200);
    let source = format!(
        "> ```\n> {long}\n> ```\n>\n> text\n>\n> ```\n> {long} needle\n> ```\n\n```\n{long} other needle\n```\n"
    );
    let document = parse(&source);
    let texts = DocumentText::new([&document]);
    let stream = content(
        Content::Document(&document),
        &inputs(Engine::Reading(80, Wide::Scroll), FrontMatterStyle::Table),
    );
    let map = Map::new(&stream.lines, &stream.blocks);
    let bands: Vec<_> = (engine::bands(&stream.lines).into_iter())
        .map(|band| band.lines)
        .collect();
    assert_eq!(bands.len(), 3);
    let found = texts.find("needle", false);
    assert_eq!(found.len(), 2);
    for (found, lines) in found.iter().zip(&bands[1..]) {
        let parts = map.locate(&stream.lines, found).unwrap();
        let [part] = &parts[..] else {
            panic!("{parts:?}")
        };
        let across = part.band.as_ref().expect("in a band");
        assert!(
            across.pixels.start > 1000 && across.pixels.end > across.pixels.start,
            "{across:?}"
        );
        let start = map.start(&part.piece).unwrap();
        assert!(
            lines.contains(&(start + part.rows.start)),
            "{lines:?} {part:?}"
        );
    }
    // Text that is in no band says none.
    let text = texts.find("text", false);
    let parts = map.locate(&stream.lines, &text[0]).unwrap();
    assert!(parts.iter().all(|part| part.band.is_none()));
}

#[test]
fn what_the_layout_makes_up_is_no_place() {
    let document = parse("- item\n\n1. one\n\n> quoted\n\n```rust\nlet a = 1;\n```\n");
    let stream = content(
        Content::Document(&document),
        &inputs(Engine::Text(60), FrontMatterStyle::Table),
    );
    let map = Map::new(&stream.lines, &stream.blocks);
    let line_of = |text: &str| {
        stream
            .lines
            .iter()
            .position(|line| crate::typeset::style::text(&line.spans).contains(text))
            .unwrap()
    };
    // The marker and the number are not in the document.
    let item = line_of("item");
    let marker = wrap::width(&stream.lines[item].lead);
    assert_eq!(map.hit(&stream.lines, item, marker), None);
    assert!(
        map.hit(&stream.lines, item, marker + 3).is_some()
            || map.hit(&stream.lines, item, marker + 2).is_some()
    );
    let one = line_of("one");
    assert_eq!(map.hit(&stream.lines, one, 0), None);
    // Nor is the name of the language of a code block.
    let language = line_of("rust");
    let found = (0..60).filter_map(|column| map.hit(&stream.lines, language, column));
    assert_eq!(found.count(), 0);
}

#[test]
fn a_drawn_formula_and_diagram_are_found_at_the_start_of_their_source() {
    use crate::typeset::images::{ImageKey, Source};
    let code = "flowchart LR\n  a --> b\n";
    let document = parse(&format!("$$x$$\n\n```mermaid\n{code}```\n"));
    for engine in [Engine::Text(60), Engine::Reading(60, Wide::Wrap)] {
        let mut with = inputs(engine, FrontMatterStyle::Table);
        for key in [
            ImageKey::rendered("math", "x\n"),
            ImageKey::rendered("mermaid", code),
        ] {
            let key = with.drawn(key);
            with.images.insert(
                key,
                Ok(Source::Raster((::image::RgbaImage::new(40, 40)).into())),
            );
        }
        let stream = content(Content::Document(&document), &with);
        let map = Map::new(&stream.lines, &stream.blocks);
        for (path, source) in [([0], 0..1), ([1], 0..22)] {
            let block = Pos::block(0, &path);
            let whole = block..Pos::end(0, &path);
            let rows: Vec<usize> = (0..stream.lines.len())
                .filter(|&line| {
                    let row = stream.lines[line]
                        .inner
                        .map(|id| stream.blocks.get(id).path());
                    row == Some(&path[..]) && stream.lines[line].image.is_some()
                })
                .collect();
            assert!(!rows.is_empty(), "{engine:?} {path:?} is drawn");
            let middle = rows[rows.len() / 2];
            let shown = (0..40).find_map(|column| map.hit(&stream.lines, middle, column));
            let start = Pos::text(0, &path, 0, source.start);
            assert_eq!(shown, Some(start), "{engine:?} {path:?}");
            // The text behind the picture is not shown, and the block is.
            let text = Pos::text(0, &path, 0, 0)..Pos::text(0, &path, 0, source.end);
            assert_eq!(
                map.locate(&stream.lines, &text).map(|_| ()),
                Err(Hidden::Picture)
            );
            assert!(
                map.locate(&stream.lines, &whole)
                    .is_ok_and(|parts| !parts.is_empty())
            );
        }
    }
}

#[test]
fn a_row_of_front_matter_shown_as_its_source_is_at_the_block() {
    let document = parse(FRONT_MATTER);
    for engine in ENGINES {
        let stream = content(
            Content::Document(&document),
            &inputs(engine, FrontMatterStyle::Code),
        );
        let map = Map::new(&stream.lines, &stream.blocks);
        let block = Pos::block(0, &[0]);
        let rows: Vec<usize> = (0..stream.lines.len())
            .filter(|&line| {
                let inner = stream.lines[line].inner;
                inner.is_some_and(|id| stream.blocks.get(id).path() == [0])
            })
            .collect();
        assert!(!rows.is_empty(), "{engine:?}: the source is shown");
        let columns = usize::from(Capabilities::kitty(200).width);
        for &row in &rows {
            let found: Vec<Pos> = (0..columns)
                .filter_map(|column| map.hit(&stream.lines, row, column))
                .collect();
            let lead = wrap::width(&stream.lines[row].lead);
            for column in 0..lead {
                assert_eq!(
                    map.hit(&stream.lines, row, column),
                    None,
                    "{engine:?}: column {column} of row {row} is in the lead"
                );
            }
            assert!(!found.is_empty(), "{engine:?}: row {row} is at no place");
            assert!(
                found.iter().all(|pos| *pos == block),
                "{engine:?}: {found:?}"
            );
        }
        // The body below it is still at its text.
        let body = stream.lines.iter().position(|line| {
            line.inner
                .is_some_and(|id| stream.blocks.get(id).path() == [1])
        });
        let body = body.expect("the body is shown");
        let found = (0..columns).find_map(|column| map.hit(&stream.lines, body, column));
        assert!(
            matches!(
                found,
                Some(Pos {
                    within: Within::Text { .. },
                    ..
                })
            ),
            "{engine:?}"
        );
    }
}

/// The lines the parts are on, in order.
fn lines_of(map: &Map, parts: &[Part]) -> Vec<usize> {
    let mut lines = Vec::new();
    for part in parts {
        let start = map.start(&part.piece).unwrap();
        lines.extend(start + part.rows.start..start + part.rows.end);
    }
    lines
}

/// `p.png`, drawn 20 × 20 pixels, in `with`.
fn with_picture(with: &mut Inputs) {
    use crate::typeset::images::{ImageKey, Source};
    let key = with.drawn(ImageKey::from("p.png"));
    with.images.insert(
        key,
        Ok(Source::Raster((::image::RgbaImage::new(20, 20)).into())),
    );
}

#[test]
fn a_range_whose_picture_is_drawn_is_shown_on_the_lines_of_the_picture() {
    let document = parse("before ![the alt](p.png) after\n\n![lone alt](p.png)\n");
    let texts = DocumentText::new([&document]);
    for engine in [Engine::Text(60), Engine::Reading(60, Wide::Wrap)] {
        let mut with = inputs(engine, FrontMatterStyle::Table);
        with_picture(&mut with);
        let stream = content(Content::Document(&document), &with);
        let map = Map::new(&stream.lines, &stream.blocks);
        for (term, path) in [("the alt", [0]), ("lone alt", [1])] {
            let found = &texts.find(term, false)[0];
            // `locate` says it is hidden, and `drawn` where the picture is.
            assert_eq!(
                map.locate(&stream.lines, found).map(|_| ()),
                Err(Hidden::Picture),
                "{engine:?} {term}"
            );
            let parts = map.drawn(&stream.lines, found).expect("shown");
            assert_eq!(parts.len(), 1, "{engine:?} {term}: {parts:?}");
            assert_eq!(parts[0].piece.path(), path, "{engine:?} {term}");
            let lines = lines_of(&map, &parts);
            assert!(!lines.is_empty(), "{engine:?} {term}");
            for line in lines {
                let laid = &stream.lines[line];
                let picture = laid.image.is_some() || laid.spans.iter().any(|s| s.embed.is_some());
                assert!(picture, "{engine:?} {term}: line {line} is no picture's");
            }
        }
    }
}

#[test]
fn a_range_that_is_shown_as_text_is_where_locate_says_it_is_for_drawn_too() {
    let document = parse("before ![the alt](p.png) after\n\n![lone alt](p.png)\n");
    let texts = DocumentText::new([&document]);
    for engine in [Engine::Text(60), Engine::Reading(60, Wide::Wrap)] {
        // The picture is drawn: the text around it is text.
        let mut with = inputs(engine, FrontMatterStyle::Table);
        with_picture(&mut with);
        let stream = content(Content::Document(&document), &with);
        let map = Map::new(&stream.lines, &stream.blocks);
        let found = &texts.find("after", false)[0];
        let said = map.locate(&stream.lines, found);
        assert!(said.as_ref().is_ok_and(|p| !p.is_empty()), "{engine:?}");
        assert_eq!(map.drawn(&stream.lines, found), said, "{engine:?}");
        // The picture is not drawn: its alt text is text.
        let stream = content(
            Content::Document(&document),
            &inputs(engine, FrontMatterStyle::Table),
        );
        let map = Map::new(&stream.lines, &stream.blocks);
        for term in ["the alt", "lone alt"] {
            let found = &texts.find(term, false)[0];
            let said = map.locate(&stream.lines, found);
            assert!(said.as_ref().is_ok_and(|p| !p.is_empty()), "{engine:?}");
            assert_eq!(map.drawn(&stream.lines, found), said, "{engine:?} {term}");
        }
    }
}

/// The key of the picture or the image rows of the first line of
/// `piece` that has one.
fn key_on(stream: &Stream, lines: &[usize]) -> Option<crate::typeset::images::ImageKey> {
    lines.iter().find_map(|&line| {
        let laid = &stream.lines[line];
        let embed = laid.spans.iter().find_map(|span| span.embed.as_ref());
        let key = laid.image.as_ref().map(|image| &image.placement.key);
        (key.or(embed.map(|embed| &embed.placement.key)))
            .and_then(|key| key.image())
            .cloned()
    })
}

#[test]
fn the_picture_in_the_place_of_a_text_is_the_key_of_what_is_drawn_there() {
    use crate::typeset::images::{ImageKey, Source};
    let code = "flowchart LR\n  a --> b\n";
    let document = parse(&format!(
        "before ![the alt](p.png) after\n\n![lone alt](p.png)\n\n$$x$$\n\n```mermaid\n{code}```\n"
    ));
    let texts = DocumentText::new([&document]);
    let mut with = inputs(Engine::Text(60), FrontMatterStyle::Table);
    with_picture(&mut with);
    for key in [
        ImageKey::rendered("math", "x\n"),
        ImageKey::rendered("mermaid", code),
    ] {
        let key = with.drawn(key);
        with.images.insert(
            key,
            Ok(Source::Raster((::image::RgbaImage::new(40, 40)).into())),
        );
    }
    let stream = content(Content::Document(&document), &with);
    let map = Map::new(&stream.lines, &stream.blocks);
    let ranges = [
        texts.find("the alt", false)[0].clone(),
        texts.find("lone alt", false)[0].clone(),
        Pos::text(0, &[2], 0, 0)..Pos::text(0, &[2], 0, 1),
        Pos::text(0, &[3], 0, 0)..Pos::text(0, &[3], 0, 22),
    ];
    let mut keys = Vec::new();
    for range in &ranges {
        let parts = map.drawn(&stream.lines, range).expect("drawn");
        let on = key_on(&stream, &lines_of(&map, &parts)).expect("a picture on its lines");
        assert_eq!(
            map.picture(&stream.lines, range, &[]),
            Some(on.clone()),
            "{range:?}"
        );
        keys.push(on);
    }
    assert_eq!(keys.len(), 4);
    // Text that is no picture's has none, and neither has text that is
    // not drawn.
    let after = &texts.find("after", false)[0];
    assert_eq!(map.picture(&stream.lines, after, &[]), None);
    let bare = content(
        Content::Document(&document),
        &inputs(Engine::Text(60), FrontMatterStyle::Table),
    );
    let map = Map::new(&bare.lines, &bare.blocks);
    assert_eq!(map.picture(&bare.lines, &ranges[0], &[]), None);
}

#[test]
fn the_picture_of_an_image_file_is_the_key_of_its_rows() {
    use crate::typeset::images::{ImageKey, Source};
    use crate::typeset::model::Block;
    let document = Document::new(vec![Block::ImageFile("a.png".to_owned())]);
    let mut inputs = inputs(Engine::Text(60), FrontMatterStyle::Table);
    inputs.caps.cell_pixels = Some((10, 20));
    let key = inputs.drawn(ImageKey::from("a.png"));
    inputs.images.insert(
        key,
        Ok(Source::Raster((::image::RgbaImage::new(40, 40)).into())),
    );
    let stream = content(Content::Document(&document), &inputs);
    let map = Map::new(&stream.lines, &stream.blocks);
    let whole = Pos::block(0, &[0])..Pos::end(0, &[0]);
    let parts = map.drawn(&stream.lines, &whole).expect("drawn");
    let on = key_on(&stream, &lines_of(&map, &parts)).expect("rows of an image");
    assert_eq!(map.picture(&stream.lines, &whole, &[]), Some(on));
}

#[test]
fn a_picture_of_a_page_is_told_among_the_candidates_by_its_pixels() {
    use crate::typeset::images::animation::{Animation, Frame, Plays};
    use crate::typeset::images::{ImageKey, Source};
    let frame = Frame {
        image: ::image::RgbaImage::from_pixel(20, 20, ::image::Rgba([255, 0, 0, 255])),
        gap: std::time::Duration::from_millis(100),
    };
    let animation = Animation {
        frames: vec![frame; 2],
        plays: Plays::Forever,
        over_budget: false,
    };
    // An animation in a line of text stays on its first frame in reading
    // mode, so its hole does not carry its mark and it is not told.
    for (markdown, told) in [
        ("![the alt](a.gif)\n", true),
        ("text ![the alt](a.gif) text\n", false),
    ] {
        let document = parse(markdown);
        let texts = DocumentText::new([&document]);
        let mut with = inputs(Engine::Reading(60, Wide::Wrap), FrontMatterStyle::Table);
        with.images.insert(
            "a.gif",
            Ok(Source::Animated(std::sync::Arc::new(animation.clone()))),
        );
        let stream = content(Content::Document(&document), &with);
        let map = Map::new(&stream.lines, &stream.blocks);
        let alt = &texts.find("the alt", false)[0];
        let key = ImageKey::from("a.gif");
        let other = ImageKey::from("b.gif");
        assert_eq!(
            map.picture(&stream.lines, alt, &[other.clone(), key.clone()]),
            told.then_some(key),
            "{markdown}"
        );
        assert_eq!(
            map.picture(&stream.lines, alt, &[other]),
            None,
            "{markdown}"
        );
        assert_eq!(map.picture(&stream.lines, alt, &[]), None, "{markdown}");
        // And the lines of the picture are there to be shown.
        let parts = map.drawn(&stream.lines, alt).expect("drawn");
        assert!(!lines_of(&map, &parts).is_empty(), "{markdown}");
    }
}

#[test]
fn the_map_is_the_same_after_every_band_is_scrolled_and_selected__sampled() {
    // The pager makes the map before it shows the bands as scrolled, and
    // keeps it while the lines stay the same.
    let mut scrolled = 0;
    let (documents, complete) = crate::testing::sampled_documents();
    for path in documents {
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        let document = parse(&std::fs::read_to_string(&path).unwrap());
        for setting in [
            Engine::Reading(200, Wide::Scroll),
            Engine::Reading(60, Wide::Scroll),
        ] {
            for style in STYLES {
                let mut stream = content(Content::Document(&document), &inputs(setting, style));
                let map = Map::new(&stream.lines, &stream.blocks);
                let before = format!("{map:?}");
                let rows: Vec<_> = map.bands().iter().map(|band| band.lines.clone()).collect();
                let found = engine::bands(&stream.lines).into_iter();
                let found: Vec<_> = found.map(|band| band.lines).collect();
                assert_eq!(rows, found, "{name}");
                for band in map.bands() {
                    let offset = band.most() / 2 + 1;
                    engine::set_band(&mut stream.lines[band.lines.clone()], offset, true);
                    assert_eq!(band.scrolled(&stream.lines), (offset, true), "{name}");
                    scrolled += 1;
                }
                let after = format!("{:?}", Map::new(&stream.lines, &stream.blocks));
                assert_eq!(before, after, "{name} {setting:?} {style:?}");
            }
        }
    }
    assert!(!complete || scrolled > 50, "{scrolled} bands scrolled");
}

#[test]
fn the_first_place_on_a_line_and_the_first_line_of_a_place_agree__sampled() {
    let (mut checked, mut empty) = (0, 0);
    let (documents, complete) = crate::testing::sampled_documents();
    each_layout(&documents, |name, document, stream, map, _| {
        for line in 0..stream.lines.len() {
            let Some(first) = map.first_on(line) else {
                empty += 1;
                continue;
            };
            let found = map.line_of(first);
            assert!(
                found.is_some_and(|at| at <= line),
                "{name}: line {line} is first at {first:?}, which is at {found:?}"
            );
            checked += 1;
        }
        // A place that is shown is first on the line that shows it or an
        // earlier one, and that line starts at no later place.
        let texts = DocumentText::new([document]);
        for range in samples(&texts) {
            let Ok(parts) = map.locate(&stream.lines, &range) else {
                continue;
            };
            let Some(first) = lines_of(map, &parts).first().copied() else {
                continue;
            };
            let at = map.line_of(&range.start);
            assert!(
                at.is_some_and(|at| at <= first),
                "{name}: {range:?} at {at:?}, shown at {first}"
            );
            let first_there = map.first_on(at.unwrap());
            assert!(
                first_there.is_some_and(|there| *there <= range.start),
                "{name}: {range:?} is on line {at:?}, which starts at {first_there:?}"
            );
        }
    });
    assert!(
        !complete || checked > 1_000,
        "{checked} lines checked, {empty} without a place"
    );
}

#[test]
fn a_line_that_shows_nothing_of_the_document_has_no_first_place_and_the_end_has_no_line() {
    let document = parse("a\n\nb\n");
    let texts = DocumentText::new([&document]);
    for engine in [Engine::Text(60), Engine::Reading(60, Wide::Wrap)] {
        let stream = content(
            Content::Document(&document),
            &inputs(engine, FrontMatterStyle::Table),
        );
        let map = Map::new(&stream.lines, &stream.blocks);
        // The blank line between the two blocks, and a line past the end.
        let blank = (0..stream.lines.len())
            .find(|&line| stream.lines[line].inner.is_none())
            .expect("a blank line");
        // In reading mode a text's pixels may touch the row of the gap
        // below it, and then the row shows its start, as a search does.
        if matches!(engine, Engine::Text(_)) {
            assert_eq!(map.first_on(blank), None, "{engine:?}");
        }
        assert_eq!(map.first_on(stream.lines.len() + 5), None, "{engine:?}");
        let last = texts.positions().last().unwrap();
        assert_eq!(map.line_of(&last), None, "{engine:?}");
        let start = Pos::block(0, &[]);
        let first = map.line_of(&start).expect("a first line");
        let text = Pos::text(0, &[0], 0, 0);
        assert_eq!(map.first_on(first), Some(&text), "{engine:?}");
    }
}

#[test]
fn a_centred_wrapper_is_found_by_its_own_path_in_both_engines() {
    let source =
        "Before\n\n<div align=\"center\">\n\n# Title\n\nText in the wrapper.\n\n</div>\n\nAfter\n";
    let document = parse(source);
    let targets = crate::typeset::targets::targets([&document]);
    let mut tables = Vec::new();
    for engine in [Engine::Text(80), Engine::Reading(80, Wide::Scroll)] {
        let inputs = inputs(engine, FrontMatterStyle::Table);
        let stream = content(Content::Document(&document), &inputs);
        let map = Map::new(&stream.lines, &stream.blocks);
        let table: Vec<Vec<usize>> = (stream.blocks.ids())
            .map(|id| stream.blocks.path(id).to_vec())
            .collect();
        tables.push(table);
        let wrapper = Pos::block(0, &[1])..Pos::end(0, &[1]);
        let line = |pos: &Pos| map.line_of(pos);
        // It starts where its first block does and ends where the next
        // block starts, as a jump, a saved place or a selection takes it.
        assert_eq!(
            line(&wrapper.start),
            line(&Pos::block(0, &[1, 0])),
            "{engine:?}"
        );
        assert_eq!(line(&wrapper.end), line(&Pos::block(0, &[2])), "{engine:?}");
        let title = targets.named(0, "title").expect("the heading's place");
        assert_eq!(line(&title.range.start), line(&wrapper.start), "{engine:?}");
        // Its range, as a search hit or a selection over it, is laid out
        // and found on the lines of its blocks.
        assert!(!map.not_laid_out(&wrapper), "{engine:?}");
        let parts = map.locate(&stream.lines, &wrapper).expect("laid out");
        assert!(!parts.is_empty(), "{engine:?}");
        assert!(
            parts.iter().all(|part| part.piece.path().starts_with(&[1])),
            "{engine:?}: {parts:?}"
        );
    }
    assert_eq!(tables[0], tables[1]);
    assert!(tables[0].contains(&vec![1]), "{:?}", tables[0]);
}

/// `lines` with every page of reading mode let go: its rows are the lines
/// that stand in their place.
fn pages_let_go(lines: &[Line]) -> Vec<Line> {
    let mut gone = lines.to_vec();
    for page in engine::pages(lines) {
        let rows = &lines[page.lines.clone()];
        let record = Rc::new(PageRecord::of(rows).expect("a page"));
        gone.splice(page.lines, PageRecord::stand_ins(record, rows));
    }
    gone
}

/// The parts of `found` without where they are in a band, which a page
/// that is let go does not say.
fn unbanded(found: Result<Vec<Part>, Hidden>) -> Result<Vec<Part>, Hidden> {
    found.map(|parts| {
        (parts.into_iter())
            .map(|part| Part { band: None, ..part })
            .collect()
    })
}

/// A band as the session reads it: its lines, its block, the three numbers
/// it scrolls by, and how it is scrolled.
fn band_of(
    band: &Band,
    lines: &[Line],
) -> (Range<usize>, Option<BlockInfo>, [u32; 3], (u32, bool)) {
    let numbers = [band.most(), band.visible(), band.step()];
    let block = band.block().cloned();
    (band.lines.clone(), block, numbers, band.scrolled(lines))
}

#[test]
fn a_map_over_the_lines_that_stand_in_for_pages_answers_as_over_the_pages__sampled() {
    let (mut pages, mut ranges, mut headings) = (0, 0, 0);
    let (documents, complete) = crate::testing::sampled_documents();
    for path in documents {
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        let document = parse(&std::fs::read_to_string(&path).unwrap());
        let texts = DocumentText::new([&document]);
        let targets = crate::typeset::targets::targets([&document]);
        let contents = crate::typeset::contents::contents([(None, &document)], &targets);
        for engine in [
            Engine::Reading(200, Wide::Scroll),
            Engine::Reading(60, Wide::Scroll),
            Engine::Reading(60, Wide::Wrap),
        ] {
            for style in STYLES {
                let what = format!("{name} {engine:?} {style:?}");
                let stream = content(Content::Document(&document), &inputs(engine, style));
                let map = Map::new(&stream.lines, &stream.blocks);
                let gone = pages_let_go(&stream.lines);
                pages += engine::pages(&stream.lines).len();
                let kept = Map::new(&gone, &stream.blocks);
                assert_eq!(kept.starts, map.starts, "{what}: the starts");
                let mut points = (map.points.clone(), kept.points.clone());
                points.0.sort();
                points.1.sort();
                assert_eq!(points.1, points.0, "{what}: the points");
                let bands = |map: &Map, lines: &[Line]| -> Vec<_> {
                    (map.bands().iter())
                        .map(|band| band_of(band, lines))
                        .collect()
                };
                let own = bands(&map, &stream.lines);
                assert_eq!(bands(&kept, &gone), own, "{what}: the bands");
                for range in samples(&texts) {
                    let at = format!("{what}: {range:?}");
                    let locate = (
                        map.locate(&stream.lines, &range),
                        kept.locate(&gone, &range),
                    );
                    assert_eq!(locate.1, unbanded(locate.0), "{at}: locate");
                    let drawn = (map.drawn(&stream.lines, &range), kept.drawn(&gone, &range));
                    assert_eq!(drawn.1, unbanded(drawn.0), "{at}: drawn");
                    for pos in [&range.start, &range.end] {
                        assert_eq!(kept.line_of(pos), map.line_of(pos), "{at}: line of {pos:?}");
                    }
                    ranges += 1;
                }
                // A jump to a heading, by the contents bar or an `#anchor`,
                // and the heading the reader is in.
                for named in &targets.named {
                    let at = format!("{what}: {:?}", named.range);
                    let rows = |map: &Map, lines: &[Line]| {
                        map.drawn_rows(lines, &named.range)
                            .map(|(parts, rows)| (unbanded(Ok(parts)), rows))
                    };
                    assert_eq!(rows(&kept, &gone), rows(&map, &stream.lines), "{at}");
                    let line = map.line_of(&named.range.start);
                    assert_eq!(kept.line_of(&named.range.start), line, "{at}");
                    headings += 1;
                }
                for top in 0..stream.lines.len() {
                    let current = contents.current(&map, top);
                    assert_eq!(contents.current(&kept, top), current, "{what}: top {top}");
                }
            }
        }
    }
    assert!(
        !complete || (pages > 100 && ranges > 10_000 && headings > 500),
        "{pages} {ranges} {headings}"
    );
}

/// Sections over several pages of reading mode, each with a heading, a
/// paragraph, a code block too wide for the area, which is a band, and an
/// image; laid out with `p.png` drawn.
fn sections() -> (Document, Stream) {
    let source: String = (0..800)
        .map(|n| {
            format!(
                "## Section {n}\n\nA paragraph of section {n}, long enough to wrap over two \
                 lines of the page.\n\n```\nlet wide = \"{}\"; // needle {n}\n```\n\n\
                 ![picture {n}](p.png)\n\n",
                "x".repeat(90)
            )
        })
        .collect();
    let document = parse(&source);
    let mut with = inputs(Engine::Reading(60, Wide::Scroll), FrontMatterStyle::Table);
    with_picture(&mut with);
    let stream = content(Content::Document(&document), &with);
    (document, stream)
}

/// What `map` answers over `lines`, as text to compare: the starts, the
/// points, the bands, the measured stretches, the first place of each line,
/// where each sample of `texts` is and the line of its ends, and the places
/// of windows of lines.
fn answers(map: &Map, lines: &[Line], texts: &DocumentText) -> Vec<String> {
    let mut points = map.points.clone();
    points.sort();
    let bands: Vec<_> = (map.bands().iter())
        .map(|band| band_of(band, lines))
        .collect();
    let measured: Vec<_> = (map.measured.iter())
        .map(|kept| (kept.rows.clone(), kept.lo.clone(), kept.hi.clone()))
        .collect();
    let mut said = vec![
        format!("{:?}", map.starts),
        format!("{points:?}"),
        format!("{bands:?}"),
        format!("{measured:?}"),
    ];
    said.extend((0..lines.len()).map(|line| format!("{line}: {:?}", map.first_on(line))));
    for range in samples(texts) {
        let (start, end) = (map.line_of(&range.start), map.line_of(&range.end));
        let (found, drawn) = (map.locate(lines, &range), map.drawn(lines, &range));
        said.push(format!("{range:?}: {found:?} {drawn:?} {start:?} {end:?}"));
    }
    for top in (0..lines.len()).step_by(40) {
        said.push(format!("{top}: {:?}", map.span_of(top..top + 50)));
    }
    said
}

/// The numbers of the bands of `map`, and of the bands of each page laid
/// out, by its first row.
fn band_ids(map: &Map) -> (Vec<usize>, Vec<(usize, Vec<usize>)>) {
    let bands = map.bands().iter().map(|band| band.id).collect();
    let pages = (map.pages.iter())
        .map(|page| (page.rows.start, page.ids.clone()))
        .collect();
    (bands, pages)
}

#[test]
#[ignore = "slow"]
fn a_page_let_go_and_laid_out_again_gives_the_map_its_answers_and_band_numbers_back() {
    let (document, stream) = sections();
    let texts = DocumentText::new([&document]);
    let pages = engine::pages(&stream.lines);
    assert!(pages.len() >= 3, "{} pages", pages.len());
    let mut map = Map::new(&stream.lines, &stream.blocks);
    let (before, ids) = (answers(&map, &stream.lines, &texts), band_ids(&map));
    assert!(ids.0.len() > 300, "{} bands", ids.0.len());
    let mut gone = stream.lines.clone();
    for page in [&pages[1], &pages[0], &pages[pages.len() - 1]] {
        let rows = &stream.lines[page.lines.clone()];
        let record = Rc::new(PageRecord::of(rows).expect("a page"));
        gone.splice(page.lines.clone(), PageRecord::stand_ins(record, rows));
        map.relay_page(&gone, page.lines.clone());
        // The map is the one made of the lines as they are now, and no two
        // bands have one number.
        let fresh = Map::new(&gone, &stream.blocks);
        let what = format!("page at {:?} let go", page.lines);
        assert!(
            answers(&map, &gone, &texts) == answers(&fresh, &gone, &texts),
            "{what}"
        );
        let mut numbers = band_ids(&map).0;
        numbers.sort_unstable();
        numbers.dedup();
        assert_eq!(numbers.len(), map.bands().len(), "{what}");
        assert!(
            !map.pages.iter().any(|kept| kept.rows == page.lines),
            "{what}"
        );
    }
    // Laid out again, one at a time, the pages give back what they had.
    for page in &pages {
        gone.splice(
            page.lines.clone(),
            stream.lines[page.lines.clone()].to_vec(),
        );
        map.relay_page(&gone, page.lines.clone());
    }
    assert!(gone == stream.lines);
    assert!(
        answers(&map, &stream.lines, &texts) == before,
        "the answers"
    );
    assert_eq!(band_ids(&map), ids, "the band numbers");
}

/// A map of no lines, with the points at `lines` of blocks `blocks`.
fn map_of_points(old: &[usize], new: &[usize]) -> Map {
    let mut map = Map::new(&[], &Blocks::default());
    let point = |(line, block): (usize, &usize)| (Pos::block(0, &[*block]), line);
    map.points = old.iter().enumerate().map(point).collect();
    let at = map.points.len();
    map.points.extend(
        new.iter()
            .enumerate()
            .map(|(line, block)| point((line + at, block))),
    );
    map
}

fn blocks_of(map: &Map) -> Vec<usize> {
    map.points.iter().map(|(pos, _)| pos.path[0]).collect()
}

#[test]
fn new_points_that_start_in_order_and_hold_a_smaller_one_later_are_sorted() {
    let mut map = map_of_points(&[1, 3, 5], &[6, 7, 2, 8]);
    map.sort_points(3);
    assert_eq!(blocks_of(&map), [1, 2, 3, 5, 6, 7, 8]);
}

#[test]
fn new_points_below_the_last_old_one_are_sorted_with_it_and_equal_ones_keep_their_order() {
    let mut map = map_of_points(&[1, 3, 5], &[3, 0, 5]);
    map.sort_points(3);
    assert_eq!(blocks_of(&map), [0, 1, 3, 3, 5, 5]);
    // Equal places stay in the order they were added in: the old line first.
    let lines: Vec<usize> = map.points.iter().map(|(_, line)| *line).collect();
    assert_eq!(lines, [4, 0, 1, 3, 2, 5]);
}

#[test]
fn new_points_in_order_after_the_old_ones_are_not_sorted_whole() {
    let mut map = map_of_points(&[1, 3, 5], &[5, 6]);
    let before = whole_point_sorts();
    map.sort_points(3);
    assert_eq!(whole_point_sorts(), before);
    assert_eq!(blocks_of(&map), [1, 3, 5, 5, 6]);
}

#[test]
fn a_place_is_past_what_is_laid_out_only_after_laid_to() {
    let mut map = Map::new(&[], &Blocks::default());
    let at = |offset| Pos::text(0, &[0], 0, offset);
    assert!(
        !map.past_laid(&at(5)),
        "nothing is past a layout that is whole"
    );
    map.laid_to(Some(at(10)));
    assert!(!map.past_laid(&at(9)), "before laid_to is laid out");
    assert!(!map.past_laid(&at(10)), "laid_to itself is not past it");
    assert!(map.past_laid(&at(11)), "after laid_to is past it");
    assert!(!map.not_laid_out(&(at(0)..at(10))));
    assert!(map.not_laid_out(&(at(0)..at(11))));
}

/// Sources whose code has empty lines: a file of text with `\n` and `\r\n`,
/// a fenced block, and a file long enough to be laid out in stretches.
fn with_empty_lines() -> Vec<(&'static str, Document)> {
    use crate::typeset::parse::file;
    let long = format!("{}two\n\n\nthree\n", "word\n\n".repeat(300));
    vec![
        ("a file", file("one\n\ntwo\n\n\nthree\n", None)),
        (
            "a file with returns",
            file("one\r\n\r\ntwo\r\n\r\nthree\r\n", None),
        ),
        ("a fenced block", parse("```\none\n\ntwo\n\n\nthree\n```\n")),
        ("a long file", file(&long, None)),
    ]
}

#[test]
fn what_search_finds_and_a_copy_gives_around_empty_lines_of_code() {
    for (what, document) in with_empty_lines() {
        for engine in [Engine::Text(40), Engine::Reading(60, Wide::Wrap)] {
            let stream = content(
                Content::Document(&document),
                &inputs(engine, FrontMatterStyle::Hide),
            );
            let map = Map::new(&stream.lines, &stream.blocks);
            let texts = DocumentText::new([&document]);
            let found = |term: &str| texts.find(term, false).pop().expect("found");
            let (two, three) = (found("two"), found("three"));
            let rows = |range: &Range<Pos>| map.drawn_rows(&stream.lines, range).expect("shown").1;
            let (two_rows, three_rows) = (rows(&two), rows(&three));
            // The match is on a row of its own, below the empty lines.
            assert!(two_rows.start < three_rows.start, "{what} {engine:?}");
            for (range, rows) in [(&two, two_rows), (&three, three_rows)] {
                let parts = map.locate(&stream.lines, range).expect("located");
                assert!(!parts.is_empty(), "{what} {engine:?}: {rows:?}");
            }
            let copy = texts.text(&(two.start.clone()..three.end.clone()));
            let want = match what {
                "a file with returns" => "two\r\n\r\nthree",
                _ => "two\n\n\nthree",
            };
            assert_eq!(copy, want, "{what} {engine:?}");
        }
    }
}

#[test]
fn a_search_finds_a_marked_character_by_the_character_it_is() {
    use crate::typeset::inputs::{Bidi, HiddenCharacters};
    let source = "```\none\nab\u{200B}cd\u{202E}ef\u{202C}\n```\n";
    let document = parse(source);
    let texts = DocumentText::new([&document]);
    for engine in [Engine::Text(40), Engine::Reading(60, Wide::Wrap)] {
        let columns = |settings: (HiddenCharacters, Bidi), term: &str| {
            let inputs = Inputs {
                hidden_characters: settings.0,
                bidi: settings.1,
                ..inputs(engine, FrontMatterStyle::Hide)
            };
            let stream = content(Content::Document(&document), &inputs);
            let map = Map::new(&stream.lines, &stream.blocks);
            let found = texts.find(term, false);
            assert_eq!(found.len(), 1, "{term:?}");
            // What is copied is the document's, not the marks.
            assert_eq!(texts.text(&found[0]), term);
            map.locate(&stream.lines, &found[0])
        };
        let marked = (HiddenCharacters::Mark, Bidi::Off);
        for term in ["\u{200B}", "\u{202E}", "b\u{200B}c", "cd\u{202E}ef"] {
            let parts = columns(marked, term).unwrap_or_default();
            assert!(!parts.is_empty(), "{engine:?}: {term:?}");
        }
        // Text round a control that is left out is found as well.
        let left_out = (HiddenCharacters::Keep, Bidi::Off);
        let parts = columns(left_out, "cd\u{202E}ef").unwrap_or_default();
        assert!(!parts.is_empty(), "{engine:?}");
    }
}

/// A direction control that is written as it is has no width, so no box is
/// drawn for it. A page that is laid out and one that is let go still give it
/// the row of the line it is in, or what a search finds would depend on which
/// pages are drawn.
#[test]
fn a_lone_control_of_no_width_is_on_its_line_on_a_page_drawn_or_let_go() {
    use crate::typeset::inputs::{Bidi, HiddenCharacters};
    let words = "some words that go on over the end of the line ".repeat(3);
    let sources = [
        (
            "inside",
            format!("One.\n\n{words}ab\u{202E}cd\u{202C} ef\n"),
        ),
        (
            "at the end",
            format!("One.\n\n{words}ab\u{202E}cd\u{202C}\n"),
        ),
        ("in code", "```\none\nab\u{202E}cd\u{202C}\n```\n".into()),
    ];
    for (what, source) in &sources {
        let document = parse(source);
        let texts = DocumentText::new([&document]);
        for wide in [Wide::Wrap, Wide::Scroll] {
            let inputs = Inputs {
                hidden_characters: HiddenCharacters::Keep,
                bidi: Bidi::On,
                ..inputs(Engine::Reading(60, wide), FrontMatterStyle::Hide)
            };
            let stream = content(Content::Document(&document), &inputs);
            let map = Map::new(&stream.lines, &stream.blocks);
            let gone = pages_let_go(&stream.lines);
            let kept = Map::new(&gone, &stream.blocks);
            let line = map.locate(&stream.lines, &texts.find("ab", false)[0]);
            let line = unbanded(line);
            for term in ["\u{202E}", "\u{202C}"] {
                let at = format!("{what} {wide:?} {term:?}");
                let found = texts.find(term, false);
                assert_eq!(found.len(), 1, "{at}");
                for pos in [&found[0].start, &found[0].end] {
                    let line = map.line_of(pos);
                    assert_eq!(line, kept.line_of(pos), "{at}: line of {pos:?}");
                }
                let drawn = unbanded(map.locate(&stream.lines, &found[0]));
                let let_go = kept.locate(&gone, &found[0]);
                assert_eq!(let_go, line, "{at}: let go");
                assert_eq!(drawn, line, "{at}: drawn");
            }
        }
    }
}

#[test]
fn a_search_finds_a_marked_character_of_running_text() {
    use crate::typeset::inputs::Bidi;
    let source = "# He\u{E0041}ad\n\n- one *tw\u{202E}o* `th\u{200B}ree`\n\n\
                  <h2 title=\"open>f\u{2067}our</h2>\n";
    let document = parse(source);
    let texts = DocumentText::new([&document]);
    for engine in [Engine::Text(40), Engine::Reading(60, Wide::Wrap)] {
        let inputs = Inputs {
            bidi: Bidi::Off,
            ..inputs(engine, FrontMatterStyle::Hide)
        };
        let stream = content(Content::Document(&document), &inputs);
        let map = Map::new(&stream.lines, &stream.blocks);
        for term in [
            "\u{E0041}",
            "\u{202E}",
            "\u{200B}",
            "\u{2067}",
            "one tw\u{202E}o th\u{200B}r",
        ] {
            let found = texts.find(term, false);
            assert_eq!(found.len(), 1, "{term:?}");
            assert_eq!(texts.text(&found[0]), term);
            let parts = map.locate(&stream.lines, &found[0]).unwrap_or_default();
            assert!(!parts.is_empty(), "{engine:?}: {term:?}");
        }
    }
}

#[test]
fn a_search_finds_a_marked_character_in_a_cell_of_a_table() {
    use crate::typeset::inputs::Bidi;
    use crate::typeset::parse::csv::{self, Separator};
    let markdown = "| a\u{E0041}b | c |\n|---|---|\n| one tw\u{202E}o | `th\u{200B}ree` |\n";
    let csv_source = "a\u{E0041}b,c\none tw\u{202E}o,th\u{200B}ree\n";
    let html = "<table><tr><th>a\u{E0041}b</th></tr><tr><td>one tw\u{202E}o</td></tr>\
                <tr><td>th\u{200B}ree</td></tr></table>\n";
    let documents = [
        ("markdown", parse(markdown)),
        ("csv", csv::parse(csv_source, Separator::Comma).unwrap()),
        ("html", parse(html)),
    ];
    for (what, document) in &documents {
        let texts = DocumentText::new([document]);
        // In a box, and stacked.
        let engines = [
            Engine::Text(40),
            Engine::Text(12),
            Engine::Reading(60, Wide::Wrap),
        ];
        for engine in engines {
            let inputs = Inputs {
                bidi: Bidi::Off,
                ..inputs(engine, FrontMatterStyle::Hide)
            };
            let stream = content(Content::Document(document), &inputs);
            let map = Map::new(&stream.lines, &stream.blocks);
            for term in [
                "\u{E0041}",
                "\u{202E}",
                "a\u{E0041}b",
                "tw\u{202E}o",
                "h\u{200B}r",
            ] {
                let found = texts.find(term, false);
                assert_eq!(found.len(), 1, "{what}: {term:?}");
                assert_eq!(texts.text(&found[0]), term);
                let parts = map.locate(&stream.lines, &found[0]).unwrap_or_default();
                assert!(!parts.is_empty(), "{what} {engine:?}: {term:?}");
                // A blank of no width is marked in inline code only.
                let marked = *what == "markdown" || !term.contains('\u{200B}');
                if let Engine::Text(_) = engine
                    && marked
                {
                    let line =
                        &stream.lines[map.start(&parts[0].piece).unwrap() + parts[0].rows.start];
                    let shown = crate::typeset::style::text(&line.spans);
                    assert!(
                        shown.contains('▯'),
                        "{what} {engine:?}: {term:?}: {shown:?}"
                    );
                }
            }
        }
    }
}

#[test]
fn an_empty_line_of_code_has_rows_of_its_own() {
    use crate::typeset::parse::file;
    let mut cases = with_empty_lines();
    cases.push(("an empty last line", file("one\ntwo\n\n", None)));
    cases.push(("an empty last line with returns", file("one\r\n\r\n", None)));
    cases.push(("only an empty line", file("\n", None)));
    for (what, document) in cases {
        let Block::CodeBlock { code, .. } = &document.blocks[0] else {
            panic!("{what}: code");
        };
        for engine in [Engine::Text(40), Engine::Reading(60, Wide::Wrap)] {
            let stream = content(
                Content::Document(&document),
                &inputs(engine, FrontMatterStyle::Hide),
            );
            let map = Map::new(&stream.lines, &stream.blocks);
            let (mut at, mut before) = (0, None);
            for (number, raw) in code.split_inclusive('\n').enumerate() {
                let range = Pos::text(0, &[0], 0, at)..Pos::text(0, &[0], 0, at + raw.len());
                at += raw.len();
                let (_, rows) = map.drawn_rows(&stream.lines, &range).expect("shown");
                let line = number + 1;
                assert!(
                    !rows.is_empty(),
                    "{what} {engine:?}: line {line} at {rows:?}"
                );
                // A row of reading mode can hold parts of two lines.
                match engine {
                    Engine::Text(_) => assert!(Some(rows.start) > before, "{what}: {line}"),
                    Engine::Reading(..) => assert!(Some(rows.start) >= before, "{what}: {line}"),
                }
                before = Some(rows.start);
            }
        }
    }
}

/// The path of the first code block among `blocks`, inside them too.
fn code_path(blocks: &[Block]) -> Option<Vec<usize>> {
    fn within(block: &Block) -> Option<Vec<usize>> {
        if matches!(block, Block::CodeBlock { .. }) {
            return Some(Vec::new());
        }
        block.children().find_map(|(steps, child)| {
            let mut path = match steps {
                crate::typeset::model::Steps::One(a) => vec![a],
                crate::typeset::model::Steps::Two(a, b) => vec![a, b],
            };
            path.extend(within(child)?);
            Some(path)
        })
    }
    (blocks.iter().enumerate()).find_map(|(number, block)| {
        let mut path = vec![number];
        path.extend(within(block)?);
        Some(path)
    })
}

/// A line of the cell layout as it is drawn: its lead and its spans.
fn drawn_text(line: &Line) -> String {
    let spans = line.lead.iter().chain(&line.spans);
    spans.map(|span| span.text.as_str()).collect()
}

/// The lines of a layout of `document` with `inputs`, its map, and the place
/// of its first code block, or of the block at `path`.
fn with_code(document: &Document, inputs: &Inputs, path: Option<Vec<usize>>) -> (Stream, Map, Pos) {
    let stream = content(Content::Document(document), inputs);
    let map = Map::new(&stream.lines, &stream.blocks);
    let path = path.or_else(|| code_path(&document.blocks)).unwrap();
    (stream, map, Pos::block(0, &path))
}

/// Whether `code_at` finds the block `at` at column `column` of line `line`.
fn over(map: &Map, lines: &[Line], at: &Pos, line: usize, column: usize) -> bool {
    let found = map.code_at(lines, line, column);
    assert!(found.is_none() || found.as_ref() == Some(at), "{found:?}");
    found.is_some()
}

/// The two queries give the rows `rows`, the block over the columns
/// `columns` of each of them, and nothing beside the box.
fn box_is(
    map: &Map,
    lines: &[Line],
    at: &Pos,
    rows: Range<usize>,
    columns: Range<usize>,
    what: &str,
) {
    assert_eq!(map.code_box(lines, at), Some(rows.clone()), "{what}");
    for row in rows.clone() {
        for column in [columns.start, columns.end - 1] {
            assert!(over(map, lines, at, row, column), "{what}: {row} {column}");
        }
        if let Some(left) = columns.start.checked_sub(1) {
            assert!(!over(map, lines, at, row, left), "{what}: {row} left");
        }
        assert!(
            !over(map, lines, at, row, columns.end),
            "{what}: {row} right"
        );
    }
    for row in [rows.start.checked_sub(1), Some(rows.end)]
        .into_iter()
        .flatten()
    {
        if row < lines.len() {
            assert!(
                !over(map, lines, at, row, columns.start),
                "{what}: {row} outside"
            );
        }
    }
}

/// The boxed looks of the cell layout: the highlighting's coloured box, a
/// frame of rules without colours, and none with `-M`.
#[derive(Debug, Clone, Copy, PartialEq)]
enum CodeLooks {
    Coloured,
    Frame,
    Unpadded,
}

fn looked(looks: CodeLooks) -> Inputs {
    let mut with = inputs(Engine::Text(40), FrontMatterStyle::Table);
    match looks {
        CodeLooks::Coloured => {}
        CodeLooks::Frame => with.caps.color = false,
        CodeLooks::Unpadded => with.theme = with.theme.without_margins(),
    }
    with
}

/// The box of the block of `alpha` and `omega` of `source` in the cell
/// layout, from the lines as they are drawn: the top row is the one above
/// `alpha` and the bottom row the one below `omega`, a box's sides are at
/// its padding, and without a box its rows are as wide as the text column.
fn box_in_cells(source: &str, looks: CodeLooks) {
    let document = parse(source);
    let (stream, map, at) = with_code(&document, &looked(looks), None);
    let lines = &stream.lines;
    let drawn: Vec<String> = lines.iter().map(drawn_text).collect();
    let row_of = |word: &str| drawn.iter().position(|line| line.contains(word)).unwrap();
    let (first, last) = (row_of("alpha"), row_of("omega"));
    let code_at_column =
        unicode_width::UnicodeWidthStr::width(&drawn[first][..drawn[first].find("alpha").unwrap()]);
    let width = |row: usize| unicode_width::UnicodeWidthStr::width(drawn[row].as_str());
    let (rows, columns) = match looks {
        CodeLooks::Coloured => (first - 1..last + 2, code_at_column - 1..width(first)),
        CodeLooks::Frame => (first - 1..last + 2, code_at_column - 2..width(first)),
        CodeLooks::Unpadded => (first..last + 1, code_at_column..40),
    };
    box_is(
        &map,
        lines,
        &at,
        rows,
        columns,
        &format!("{looks:?} {source:?}"),
    );
}

/// A code block in a centred wrapper.
const CENTRED: &str = "<div align=\"center\">\n\n```\nalpha\nomega\n```\n\n</div>\n\nAfter.\n";

/// Where code blocks are: at the top, in a list, a quote, an alert and a
/// centred wrapper, and with a notice below.
const BOXED: [&str; 6] = [
    "Before.\n\n```sh\nalpha\n\nomega\n```\n\nAfter.\n",
    "- item\n\n  ```\n  alpha\n  omega\n  ```\n\n- next\n",
    "> quoted\n>\n> ```\n> alpha\n> omega\n> ```\n",
    "> [!NOTE]\n> ```\n> alpha\n> omega\n> ```\n",
    CENTRED,
    "```\nalpha \u{202e}x\nomega\n```\n\nAfter.\n",
];

#[test]
fn the_box_of_a_code_block_is_its_top_row_to_its_bottom_row() {
    assert!(matches!(parse(CENTRED).blocks[0], Block::Centered(_)));
    for source in BOXED {
        for looks in [CodeLooks::Coloured, CodeLooks::Frame, CodeLooks::Unpadded] {
            box_in_cells(source, looks);
        }
    }
    // With a diagram's error below, which is not of the box.
    let code = "alpha\nomega\n";
    let source = format!("```mermaid\n{code}```\n\nAfter.\n");
    for looks in [CodeLooks::Coloured, CodeLooks::Frame, CodeLooks::Unpadded] {
        let mut with = looked(looks);
        with.render_errors = crate::typeset::inputs::RenderErrors::Inline;
        let key = with.drawn(crate::typeset::images::ImageKey::rendered("mermaid", code));
        let error = crate::typeset::images::ImageError::Diagram {
            name: "diagram".into(),
            reason: "no program".into(),
        };
        with.images.insert(key, Err(error));
        let document = parse(&source);
        let (stream, map, at) = with_code(&document, &with, None);
        let drawn: Vec<String> = stream.lines.iter().map(drawn_text).collect();
        assert!(
            drawn.iter().any(|line| line.contains("could not")),
            "{drawn:?}"
        );
        let row_of = |word: &str| drawn.iter().position(|line| line.contains(word)).unwrap();
        let (first, last) = (row_of("alpha"), row_of("omega"));
        let pad = usize::from(looks != CodeLooks::Unpadded);
        let rows = first - pad..last + 1 + pad;
        assert_eq!(map.code_box(&stream.lines, &at), Some(rows), "{looks:?}");
    }
    // Blank lines at both ends of the block are rows of its box, also in a
    // list, where without a box an empty row has no indent.
    for source in [
        "```\n\n\nalpha\nomega\n\n\n```\n\nAfter.\n",
        "- ```\n\n\n  alpha\n  omega\n\n\n  ```\n\n- next\n",
    ] {
        for looks in [CodeLooks::Coloured, CodeLooks::Frame, CodeLooks::Unpadded] {
            let document = parse(source);
            let (stream, map, at) = with_code(&document, &looked(looks), None);
            let drawn: Vec<String> = stream.lines.iter().map(drawn_text).collect();
            let row_of = |word: &str| drawn.iter().position(|line| line.contains(word)).unwrap();
            let (first, last) = (row_of("alpha"), row_of("omega"));
            let around = 2 + usize::from(looks != CodeLooks::Unpadded);
            let rows = first - around..last + 1 + around;
            let what = format!("{looks:?} {source:?} {drawn:?}");
            assert_eq!(
                map.code_box(&stream.lines, &at),
                Some(rows.clone()),
                "{what}"
            );
            let column = 10;
            for row in rows {
                assert!(over(&map, &stream.lines, &at, row, column), "{what}: {row}");
            }
        }
    }
    // A block cut in stretches.
    let code: String = (0..300).map(|n| format!("line {n}\n")).collect();
    let document = parse(&format!("```\n{code}```\n\nAfter.\n"));
    let (stream, map, at) = with_code(&document, &looked(CodeLooks::Coloured), None);
    box_is(&map, &stream.lines, &at, 0..302, 2..38, "cut in stretches");
}

/// The blocks that have no box to copy.
#[test]
fn only_a_block_that_can_be_copied_has_a_box() {
    let whole = Document::new(vec![Block::CodeBlock {
        language: Some("rust".into()),
        code: "alpha\n".into(),
        whole_file: true,
    }]);
    let cases = [
        ("a whole file", whole, FrontMatterStyle::Table, vec![0]),
        (
            "blank lines",
            parse("```\n\n  \n```\n"),
            FrontMatterStyle::Table,
            vec![0],
        ),
        (
            "front matter as source",
            parse("---\na: 1\n---\n"),
            FrontMatterStyle::Code,
            vec![0],
        ),
        (
            "a paragraph",
            parse("Alpha.\n"),
            FrontMatterStyle::Table,
            vec![0],
        ),
    ];
    for (name, document, front_matter, path) in cases {
        for engine in [Engine::Text(40), Engine::Reading(60, Wide::Scroll)] {
            let with = inputs(engine, front_matter);
            let (stream, map, at) = with_code(&document, &with, Some(path.clone()));
            let what = format!("{name} {engine:?}");
            assert_eq!(map.code_box(&stream.lines, &at), None, "{what}");
            for line in 0..stream.lines.len() {
                for column in 0..60 {
                    assert_eq!(map.code_at(&stream.lines, line, column), None, "{what}");
                }
            }
        }
    }
}

/// The lines of a reading page whose innermost block is at `at`: the block's
/// pixels, which are its box and what is below it.
fn rows_of_block(stream: &Stream, at: &Pos) -> Range<usize> {
    let of_block = |line: &Line| {
        line.inner
            .is_some_and(|id| stream.blocks.get(id).path() == at.path)
    };
    let first = stream.lines.iter().position(of_block).unwrap();
    let last = stream.lines.iter().rposition(of_block).unwrap();
    first..last + 1
}

/// The rows of the page that show the code of the block at `at`.
fn code_rows_on_page(stream: &Stream, map: &Map, at: &Pos) -> Range<usize> {
    let from = Pos::text(0, &at.path, 0, 0);
    let to = Pos::text(0, &at.path, 0, usize::MAX);
    let lines = lines_of(map, &map.locate(&stream.lines, &(from..to)).unwrap());
    lines[0]..lines[lines.len() - 1] + 1
}

/// Reading mode's inputs in a window 60 cells wide.
fn reading(wide: Wide) -> Inputs {
    inputs(Engine::Reading(60, wide), FrontMatterStyle::Table)
}

#[test]
fn the_box_of_a_code_block_on_a_page_is_the_rows_of_its_rectangle() {
    for source in BOXED {
        for unpadded in [false, true] {
            let mut with = reading(Wide::Scroll);
            if unpadded {
                with.theme = with.theme.without_margins();
            }
            let document = parse(source);
            let (stream, map, at) = with_code(&document, &with, None);
            let what = format!("{unpadded} {source:?}");
            let rows = map
                .code_box(&stream.lines, &at)
                .unwrap_or_else(|| panic!("{what}"));
            let text = code_rows_on_page(&stream, &map, &at);
            let block = rows_of_block(&stream, &at);
            assert_eq!(rows.start, block.start, "{what}");
            assert!(
                rows.start <= text.start && text.end <= rows.end,
                "{what}: {rows:?} {text:?}"
            );
            // A notice is below the box, and the rest of the block is not.
            match source.contains('\u{202e}') {
                true => assert!(rows.end < block.end, "{what}: {rows:?} {block:?}"),
                false => assert_eq!(rows.end, block.end, "{what}"),
            }
            let lead = |row: usize| wrap::width(&stream.lines[row].lead);
            let inside = |row: usize| {
                (0..60)
                    .filter(|&column| over(&map, &stream.lines, &at, row, column))
                    .collect::<Vec<_>>()
            };
            let columns = inside(text.start);
            assert!(
                columns.first() >= Some(&lead(text.start)),
                "{what}: {columns:?}"
            );
            assert!(!columns.is_empty(), "{what}");
            for row in 0..stream.lines.len() {
                let expected = if rows.contains(&row) {
                    columns.clone()
                } else {
                    Vec::new()
                };
                assert_eq!(inside(row), expected, "{what}: row {row}");
            }
        }
    }
    // With a diagram's error below, which is not of the box.
    let code = "alpha\nomega\n";
    let document = parse(&format!("```mermaid\n{code}```\n\nAfter.\n"));
    let mut with = reading(Wide::Scroll);
    with.render_errors = crate::typeset::inputs::RenderErrors::Inline;
    let key = with.drawn(crate::typeset::images::ImageKey::rendered("mermaid", code));
    let error = crate::typeset::images::ImageError::Diagram {
        name: "diagram".into(),
        reason: "no program".into(),
    };
    with.images.insert(key, Err(error));
    let (stream, map, at) = with_code(&document, &with, None);
    let rows = map.code_box(&stream.lines, &at).unwrap();
    assert!(rows.end < rows_of_block(&stream, &at).end, "{rows:?}");
}

/// In a band, in a list too, the box is as wide as the band shows, and the
/// scroll bar below is not of it.
#[test]
fn the_box_of_a_code_block_in_a_band_is_as_wide_as_the_band_shows() {
    let wide = "x".repeat(200);
    let source = format!("```\n{wide}\n```\n\n- item\n\n  ```\n  {wide}\n  ```\n");
    let document = parse(&source);
    let mut ends = Vec::new();
    for path in [vec![0], vec![1, 0, 1]] {
        let (stream, map, at) = with_code(&document, &reading(Wide::Scroll), Some(path));
        let rows = map.code_box(&stream.lines, &at).unwrap();
        let band = (map.bands().iter())
            .find(|band| band.block().is_some_and(|block| block.path() == at.path))
            .unwrap();
        assert_eq!(rows.start, band.lines.start, "{at:?}");
        assert!(
            rows.end < band.lines.end,
            "{at:?}: {rows:?} {:?}",
            band.lines
        );
        let visible = band.visible() / 10;
        let inside: Vec<usize> = (0..60)
            .filter(|&column| over(&map, &stream.lines, &at, rows.start, column))
            .collect();
        assert!(
            inside.len().abs_diff(visible as usize) <= 1,
            "{at:?}: {inside:?} {visible}"
        );
        ends.push(inside.last().copied());
    }
    // Both bands show up to the area's edge.
    assert_eq!(ends[0], ends[1]);
}

/// A block cut in stretches over pages has one box; where its page is let go
/// the rows are those of its text.
#[test]
#[ignore = "slow"]
fn the_box_of_a_code_block_over_pages_is_one_and_let_go_is_its_text() {
    let code: String = (0..9_000).map(|n| format!("line {n}\n")).collect();
    let document = parse(&format!("Before.\n\n```\n{code}```\n\nAfter.\n"));
    let (stream, map, at) = with_code(&document, &reading(Wide::Wrap), None);
    assert!(engine::pages(&stream.lines).len() >= 3);
    let rows = map.code_box(&stream.lines, &at).unwrap();
    assert_eq!(rows, rows_of_block(&stream, &at));
    for row in (rows.start..rows.end).step_by(97).chain([rows.end - 1]) {
        assert!(over(&map, &stream.lines, &at, row, 10), "{row}");
    }
    assert!(!over(&map, &stream.lines, &at, rows.end, 10));
    let gone = pages_let_go(&stream.lines);
    let kept = Map::new(&gone, &stream.blocks);
    let text = code_rows_on_page(&stream, &map, &at);
    // Blank lines at an end of a block over pages are rows of its box too.
    let blanks = "\n".repeat(7_000);
    for code in [format!("{blanks}alpha\n"), format!("alpha\n{blanks}")] {
        let document = parse(&format!("Before.\n\n```\n{code}```\n\nAfter.\n"));
        let (stream, map, at) = with_code(&document, &reading(Wide::Wrap), Some(vec![1]));
        assert!(engine::pages(&stream.lines).len() >= 3);
        let found = map.code_box(&stream.lines, &at);
        assert_eq!(found, Some(rows_of_block(&stream, &at)));
    }
    assert_eq!(kept.code_box(&gone, &at), Some(text.clone()));
    assert!(over(&kept, &gone, &at, text.start + 100, 10));
}

#[test]
fn the_box_of_a_large_block_reaches_over_its_measured_rows() {
    let code: String = (0..900).map(|n| format!("line {n}\n")).collect();
    let document = parse(&format!("```\n{code}```\n\nAfter.\n"));
    let with = looked(CodeLooks::Coloured);
    let content = Content::Document(&document);
    let mut laid = crate::typeset::driver::laid_measured(content, 0, &with);
    let measured = laid.measured();
    assert!(!measured.is_empty(), "a middle stretch is only measured");
    let at = Pos::block(0, &[0]);
    let lines = laid.lines().to_vec();
    let map = Map::new(&lines, laid.blocks());
    let below = measured[0].end + 1;
    assert!(
        over(&map, &lines, &at, below, 10),
        "below the first measured stretch"
    );
    box_is(&map, &lines, &at, 0..902, 2..38, "measured");
    // Laid out around a view in the middle, and let go again, the box is the
    // same.
    let middle = measured[0].start..measured[0].start + 10;
    laid.show(content, &with, middle);
    box_is(laid.map(), laid.lines(), &at, 0..902, 2..38, "shown");
    // Blank lines at an end of the block: its text is then on the rows of one
    // end alone, and the box reaches past the text over the measured rows.
    let blanks = "\n".repeat(600);
    for (name, code) in [
        ("blank first", format!("{blanks}alpha\n")),
        ("blank last", format!("alpha\n{blanks}")),
    ] {
        for whole_file in [false, true] {
            let document = Document::new(vec![Block::CodeBlock {
                language: None,
                code: code.as_str().into(),
                whole_file,
            }]);
            let content = Content::Document(&document);
            let laid = crate::typeset::driver::laid_measured(content, 0, &with);
            assert!(!laid.measured().is_empty(), "{name}");
            let found = laid.map().code_box(laid.lines(), &at);
            // The top and bottom rows of the box, and none for a whole file.
            let expected = (!whole_file).then_some(0..laid.len());
            assert_eq!(found, expected, "{name} {whole_file}");
        }
    }
}

/// The queries of a box are asked at every frame: they look at a few rows of
/// it, however many rows of blank lines an end of the block has.
#[test]
fn the_box_of_a_block_is_found_without_walking_its_rows() {
    let blanks = "\n".repeat(2_000);
    let text: String = (0..2_000).map(|n| format!("line {n}\n")).collect();
    for (name, code) in [
        ("text", text),
        ("blank first", format!("{blanks}alpha\n")),
        ("blank last", format!("alpha\n{blanks}")),
        ("blank at both ends", format!("{blanks}alpha\n{blanks}")),
    ] {
        let document = parse(&format!("```\n{code}```\n"));
        for looks in [CodeLooks::Coloured, CodeLooks::Frame, CodeLooks::Unpadded] {
            let with = looked(looks);
            let content_of = Content::Document(&document);
            let whole = content(content_of, &with);
            let measured = crate::typeset::driver::laid_measured(content_of, 0, &with);
            assert!(!measured.measured().is_empty(), "{name}");
            for (how, lines, blocks) in [
                ("whole", &whole.lines[..], &whole.blocks),
                ("measured", measured.lines(), measured.blocks()),
            ] {
                let what = format!("{name} {looks:?} {how}");
                let map = Map::new(lines, blocks);
                let at = Pos::block(0, &[0]);
                BOX_ROWS.with(|seen| seen.set(0));
                // The top and bottom rows of the box are the first and last
                // lines of the layout.
                assert_eq!(map.code_box(lines, &at), Some(0..lines.len()), "{what}");
                let seen = BOX_ROWS.with(Counter::get);
                assert!(seen <= 4, "{what}: {seen} rows for the box");
                // A click on the first row, and on one in the middle.
                for row in [0, lines.len() / 2] {
                    BOX_ROWS.with(|seen| seen.set(0));
                    assert!(map.code_at(lines, row, 10).is_some(), "{what}: {row}");
                    let seen = BOX_ROWS.with(Counter::get);
                    assert!(seen <= 8, "{what}: {seen} rows at {row}");
                }
            }
        }
    }
}
