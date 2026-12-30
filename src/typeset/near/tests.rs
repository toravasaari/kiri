use super::*;
use crate::typeset::caps::Capabilities;
use crate::typeset::driver;
use crate::typeset::laid::Laid;
use crate::typeset::parse::parse;
use crate::typeset::reading::Fonts;
use crate::typeset::reading::engine::Reading;
use crate::typeset::reading::page::Wide;
use crate::typeset::reading::text::boxes_run;
use crate::typeset::style::Measured;
use std::rc::Rc;

/// Reading mode's inputs, or the cell layout's.
fn inputs(reading: bool) -> Inputs {
    let mut inputs = Inputs::new(Capabilities::kitty_with_cells(60));
    if reading {
        inputs.reading = Some(Reading {
            pictures: Default::default(),
            glyphs: Default::default(),
            fonts: Rc::new(Fonts::fixture()),
            wide: Wide::Wrap,
            snap: false,
        });
    }
    inputs
}

/// More rows than a page takes: reading mode cuts the document in pages.
fn long() -> crate::typeset::model::Document {
    let text: String = (0..2600)
        .map(|n| format!("Paragraph {n} of a long document, with words to wrap.\n\n"))
        .collect();
    parse(&text)
}

/// The checkpoints at which a page of reading mode starts: the pen holds
/// blocks it has not laid out.
fn page_starts(progress: &Progress) -> Vec<Checkpoint> {
    let saved = &progress.run.saved;
    (saved.iter())
        .filter(|saved| saved.pen.held.is_some())
        .cloned()
        .collect()
}

#[test]
fn the_pen_a_part_is_laid_with_is_the_pen_of_the_layouts_engine() {
    let document = long();
    for reading in [true, false] {
        let inputs = inputs(reading);
        let content = Content::Document(&document);
        let mut laid = driver::laid(content, &inputs);
        let (lines, blocks, progress) = laid.stepping().unwrap();
        // The pen of the first checkpoint at which reading mode holds
        // pieces; the cell layout holds none, and the first checkpoint is
        // the start of the file.
        let from = page_starts(progress)
            .into_iter()
            .next()
            .unwrap_or_else(|| progress.run.saved[0].clone());
        let end = lines.len();
        progress.run.parts.push(Part {
            lines: from.lines..end,
            from: from.clone(),
            last: true,
            laid: true,
            kind: Kind::Page {
                rows: end - from.lines,
                window: 0,
                record: None,
            },
        });
        let mut parts = Parts {
            progress,
            content,
            inputs: &inputs,
            blocks,
            lines,
        };
        let holds = parts.with_pen(0, &from.pen, |pen, _| Some(pen.pending()));
        assert_eq!(
            holds,
            Some(reading),
            "reading {reading}: the pen holds pieces"
        );
    }
}

/// The first page of `laid`'s reading layout as a part laid out by `cut`: its
/// lines are the lines from the checkpoint before it to the one before the
/// next page. Its range and its lines as they are.
fn first_page(laid: &mut Laid) -> (std::ops::Range<usize>, Vec<Line>) {
    let (lines, _, progress) = laid.stepping().unwrap();
    let starts = page_starts(progress);
    let first = starts.first().expect("a checkpoint before a page");
    let next = starts.iter().find(|next| next.lines > first.lines);
    let range = first.lines..next.expect("a second page").lines;
    let rows = (lines[range.clone()].iter())
        .filter(|line| {
            line.image
                .as_ref()
                .is_some_and(|image| image.page.is_some())
        })
        .count();
    progress.run.parts.push(Part {
        lines: range.clone(),
        from: first.clone(),
        last: false,
        laid: true,
        kind: Kind::Page {
            rows,
            window: 0,
            record: None,
        },
    });
    let page = lines[range.clone()].to_vec();
    (range, page)
}

#[test]
#[ignore = "slow"]
fn a_part_that_cut_laid_is_laid_again_from_its_saved_to_the_same_lines() {
    let document = long();
    let inputs = inputs(true);
    let content = Content::Document(&document);
    let mut laid = driver::laid(content, &inputs);
    let (range, page) = first_page(&mut laid);
    assert!(page.len() > 1000, "{} rows of a page", page.len());
    let (lines, blocks, progress) = laid.stepping().unwrap();
    for line in &mut lines[range.clone()] {
        *line = Line::blank();
    }
    progress.run.parts[0].laid = false;
    let mut parts = Parts {
        progress,
        content,
        inputs: &inputs,
        blocks,
        lines,
    };
    parts.lay(0, Basis::True);
    assert!(parts.progress.run.parts[0].laid);
    assert!(parts.lines[range] == page[..], "the page's own lines");
}

#[test]
#[ignore = "slow"]
fn a_part_that_cut_laid_is_let_go_far_from_the_view_and_laid_again_near_it() {
    let document = long();
    let inputs = inputs(true);
    let content = Content::Document(&document);
    let mut laid = driver::laid(content, &inputs);
    let (range, page) = first_page(&mut laid);
    let (lines, blocks, progress) = laid.stepping().unwrap();
    let end = lines.len();
    // A view at the end of the document, farther from the page than a laid
    // part is kept.
    assert!(
        end - 10 - KEPT_NEAR > range.end,
        "{end} lines, a page to {}",
        range.end
    );
    let changed = show(progress, content, &inputs, blocks, lines, end - 10..end);
    assert_eq!(changed, vec![range.clone()], "the page is let go");
    assert!(!progress.run.parts[0].laid);
    // Its rows give way to lines that stand in their place, as many.
    let stand_ins = &lines[range.clone()];
    assert!(
        stand_ins
            .iter()
            .all(|line| matches!(line.measured.as_deref(), Some(Measured::Page(_)))),
        "the lines stand in for the page"
    );
    // The view comes back to it: it is laid out again.
    let changed = show(progress, content, &inputs, blocks, lines, range.clone());
    assert_eq!(changed, vec![range.clone()]);
    assert!(progress.run.parts[0].laid);
    assert!(lines[range] == page[..], "the page's own lines");
}

/// A reading layout of `document` that measures, and so lets pages go, laid out
/// in steps of `step` lines, with its map made after the first step.
fn letting_go(document: &crate::typeset::model::Document, inputs: &Inputs, step: usize) -> Laid {
    let content = Content::Document(document);
    let mut laid = Laid::begin_measured(content, 0, inputs);
    laid.extend(content, inputs, step);
    laid.map();
    while !laid.extend(content, inputs, laid.len().saturating_add(step)) {}
    laid
}

/// Whether `line` stands in for a row of a page that is let go.
fn stands_in(line: &Line) -> bool {
    matches!(line.measured.as_deref(), Some(Measured::Page(_)))
}

/// More pages than `long` has.
fn longer() -> crate::typeset::model::Document {
    let text: String = (0..6000)
        .map(|n| format!("Paragraph {n} of a long document, with words to wrap.\n\n"))
        .collect();
    parse(&text)
}

#[test]
#[ignore = "slow"]
fn a_layout_that_lets_pages_go_keeps_the_newest_and_the_others_stand_in_as_many() {
    let document = longer();
    let inputs = inputs(true);
    let whole = driver::laid(Content::Document(&document), &inputs);
    let laid = letting_go(&document, &inputs, 1);
    let pages = engine::pages(whole.lines());
    assert!(pages.len() >= 3, "{} pages", pages.len());
    assert_eq!(laid.len(), whole.len(), "as many lines");
    let (last, before) = pages.split_last().unwrap();
    for page in before {
        let rows = &laid.lines()[page.lines.clone()];
        assert!(rows.iter().all(stands_in), "{:?} is let go", page.lines);
        let own = &whole.lines()[page.lines.clone()];
        let blocks = |lines: &[Line]| -> Vec<_> {
            lines.iter().map(|line| (line.block, line.inner)).collect()
        };
        assert_eq!(blocks(rows), blocks(own), "{:?}", page.lines);
    }
    assert!(
        laid.lines()[last.lines.clone()] == whole.lines()[last.lines.clone()],
        "the newest page is laid out"
    );
    // The lines of the pages let go are only measured, page by page, and
    // the map was made of them as they came, page by page.
    let measured = laid.measured();
    assert_eq!(measured.len(), before.len());
    for (lines, page) in measured.iter().zip(before) {
        assert_eq!(lines.end, page.lines.end);
    }
    let fresh = crate::typeset::locate::Map::new(laid.lines(), laid.blocks());
    for line in 0..laid.len() {
        assert_eq!(
            laid.map().first_on(line),
            fresh.first_on(line),
            "line {line}"
        );
    }
}

#[test]
#[ignore = "slow"]
fn a_page_that_is_let_go_has_its_rows_found_once_for_the_map_and_its_record() {
    let document = longer();
    let inputs = inputs(true);
    let whole = driver::laid(Content::Document(&document), &inputs);
    // What the map of all the pages laid out finds, each page once.
    let before = boxes_run();
    crate::typeset::locate::Map::new(whole.lines(), whole.blocks());
    let once = boxes_run() - before;
    assert!(once > 100, "{once}");
    // The layout that lets each page go as the next comes makes the map of
    // it and the record of the page that is let go.
    let before = boxes_run();
    let laid = letting_go(&document, &inputs, 1);
    assert!(laid.lines().iter().filter(|line| stands_in(line)).count() > 100);
    assert_eq!(
        boxes_run() - before,
        once,
        "each page's rows are found once"
    );
}

#[test]
#[ignore = "slow"]
fn a_page_let_go_is_laid_out_again_near_the_view_as_the_whole_layout_has_it() {
    let document = longer();
    let inputs = inputs(true);
    let content = Content::Document(&document);
    let whole = driver::laid(content, &inputs);
    let mut laid = letting_go(&document, &inputs, usize::MAX);
    let pages = engine::pages(whole.lines());
    let second = pages[1].lines.clone();
    let near = second.start + 10..second.start + 60;
    let changed = laid.show(content, &inputs, near.clone());
    assert_eq!(changed.len(), 1, "{changed:?}");
    assert_eq!(changed[0].end, second.end);
    assert!(
        laid.lines()[second.clone()] == whole.lines()[second.clone()],
        "the page's own rows"
    );
    let id = |lines: &[Line]| {
        lines[0]
            .image
            .as_ref()
            .and_then(|image| image.page.clone())
            .map(|parts| parts.id)
    };
    assert_eq!(
        id(&laid.lines()[second.clone()]),
        id(&whole.lines()[second.clone()])
    );
    // Far from the view again, it is let go, and the newest page is not.
    let end = laid.len();
    let changed = laid.show(content, &inputs, end - 10..end);
    assert_eq!(changed.len(), 1, "{changed:?}");
    assert!(laid.lines()[second].iter().all(stands_in));
    let last = pages.last().unwrap().lines.clone();
    assert!(
        laid.lines()[last.clone()] == whole.lines()[last],
        "the newest page"
    );
}

#[test]
#[ignore = "slow"]
fn a_reading_layout_that_measures_lets_go_of_its_pages_but_the_newest() {
    let document = longer();
    let inputs = inputs(true);
    let content = Content::Document(&document);
    let whole = driver::laid(content, &inputs);
    let laid = driver::laid_measured(content, 0, &inputs);
    let pages = engine::pages(whole.lines());
    let (last, before) = pages.split_last().unwrap();
    let let_go = |page: &engine::PageRows| laid.lines()[page.lines.clone()].iter().all(stands_in);
    assert!(
        before.iter().all(let_go),
        "every page but the newest is let go"
    );
    assert!(!let_go(last), "the newest is laid out");
}

#[test]
#[ignore = "slow"]
fn a_reading_layout_gone_on_with_a_near_range_keeps_the_page_that_holds_it_laid() {
    let document = longer();
    let inputs = inputs(true);
    let content = Content::Document(&document);
    let whole = driver::laid(content, &inputs);
    let pages = engine::pages(whole.lines());
    // A view in the last rows of the first page: its near lines reach into
    // the second.
    let first = pages[0].lines.clone();
    let near = first.end - 100..first.end + 200;
    let gone_to_the_second = |near: Option<std::ops::Range<usize>>| {
        let mut laid = Laid::begin_measured(content, 0, &inputs);
        if let Some(near) = near {
            laid.keeps_near(near);
        }
        laid.extend(content, &inputs, first.end + 1);
        assert!(!laid.is_whole(), "more pages are to come");
        laid
    };
    let without = gone_to_the_second(None);
    assert!(
        without.lines()[first.clone()].iter().all(stands_in),
        "the first page is let go when the second is made"
    );
    let with = gone_to_the_second(Some(near));
    assert!(
        !with.lines()[first.clone()].iter().any(stands_in),
        "the first page stays laid out: the view is near its end"
    );
    // The pages far from the view are let go as they are made.
    let mut laid = Laid::begin_measured(content, 0, &inputs);
    laid.keeps_near(0..100);
    laid.extend(content, &inputs, pages[2].lines.end);
    let second = pages[1].lines.clone();
    assert!(
        laid.lines()[second].iter().all(stands_in),
        "far from 0..100"
    );
}

#[test]
#[ignore = "slow"]
fn a_page_laid_again_is_one_call_to_the_layout_of_pages() {
    use crate::typeset::reading::pen::calls;
    let document = longer();
    let inputs = inputs(true);
    let content = Content::Document(&document);
    let pages = engine::pages(driver::laid(content, &inputs).lines());
    let mut laid = driver::laid_measured(content, 0, &inputs);
    let first = pages[0].lines.clone();
    assert!(laid.lines()[first.clone()].iter().all(stands_in));
    let before = calls();
    let changed = laid.show(content, &inputs, 0..10);
    assert_eq!(
        changed,
        std::slice::from_ref(&first),
        "the first page is laid out again"
    );
    assert_eq!(calls() - before, 1, "a window that holds the page, at once");
    // A page that took a window as large as the one before it, as the pages
    // after the first do, is laid again in one call as well.
    let second = pages[1].lines.clone();
    let before = calls();
    laid.show(content, &inputs, second.start..second.start + 10);
    assert_eq!(calls() - before, 1);
}

#[test]
#[ignore = "slow"]
fn a_reading_layout_that_measures_is_as_tall_as_the_whole_one() {
    // What the paging decision and the pager's first layout read of it.
    let document = longer();
    let inputs = inputs(true);
    let content = Content::Document(&document);
    let whole = driver::laid(content, &inputs);
    let laid = driver::laid_measured(content, 0, &inputs);
    assert_eq!(laid.len(), whole.len());
    assert_eq!(laid.height(&inputs.caps), whole.height(&inputs.caps));
}

/// Sections over several pages of reading mode, each with a heading, a
/// paragraph, a code block too wide for the area, which is a band, a
/// picture drawn and one still loading: the document, and inputs that lay
/// it out, wide blocks in bands.
fn sections() -> (crate::typeset::model::Document, Inputs) {
    use crate::typeset::images::{ImageKey, Placeholder, Source};
    let source: String = (0..800)
        .map(|n| {
            format!(
                "## Section {n}\n\nA paragraph of section {n}, long enough to wrap over two \
                 lines of the page.\n\n```\nlet wide = \"{}\"; // needle {n}\n```\n\n\
                 ![picture {n}](p.png)\n\n![loading {n}](q.png)\n\n",
                "x".repeat(90)
            )
        })
        .collect();
    let mut inputs = inputs(true);
    if let Some(reading) = &mut inputs.reading {
        reading.wide = Wide::Scroll;
    }
    let pixels = || Source::Raster((::image::RgbaImage::new(20, 20)).into());
    let key = inputs.drawn(ImageKey::from("p.png"));
    inputs.images.insert(key, Ok(pixels()));
    let key = inputs.drawn(ImageKey::from("q.png"));
    inputs.images.wait(key, Placeholder::Old(pixels()));
    (parse(&source), inputs)
}

/// The id of the page that the first of `lines` is a row of.
fn page_id(lines: &[Line]) -> Option<u64> {
    let image = lines.iter().find_map(|line| line.image.as_ref())?;
    image.page.as_ref().map(|parts| parts.id)
}

/// What the map of `laid` answers of the headings of `document`, the
/// starts of its pieces, and the line of each block, which is a point for
/// the rows of a block that show no text, as a picture's.
fn map_answers(laid: &Laid, document: &crate::typeset::model::Document) -> Vec<String> {
    let targets = crate::typeset::targets::targets([document]);
    let mut said: Vec<String> = (targets.named.iter())
        .map(|named| {
            format!(
                "{:?}: {:?}",
                named.range,
                laid.map().line_of(&named.range.start)
            )
        })
        .collect();
    let blocks = laid.blocks();
    for info in blocks.ids().map(|id| blocks.get(id).clone()) {
        let at = crate::typeset::position::Pos::block(info.file(), info.path());
        said.push(format!(
            "{info:?}: {:?} {:?}",
            laid.start(&info),
            laid.line_of(&at)
        ));
    }
    said
}

/// The rows of the page `rows` of `laid` with the matches of `term` in
/// `document` over them, as a search shows them.
fn marked(
    laid: &Laid,
    rows: std::ops::Range<usize>,
    document: &crate::typeset::model::Document,
    term: &str,
) -> Vec<Line> {
    use crate::typeset::layers::{Highlight, Paint};
    let texts = crate::typeset::text::DocumentText::new([document]);
    let highlights: Vec<Highlight> = (texts.find(term, false).into_iter())
        .map(|range| Highlight {
            range,
            paint: Paint::Match {
                current: false,
                fade: None,
            },
            z: 2,
        })
        .collect();
    let highlights: Vec<&Highlight> = highlights.iter().collect();
    let mut lines = laid.lines()[rows].to_vec();
    crate::typeset::reading::layers::paint(&mut lines, laid.map(), &highlights);
    lines
}

#[test]
#[ignore = "slow"]
fn a_page_laid_let_go_and_laid_again_is_the_same_page_with_its_band_and_its_marks() {
    let (document, inputs) = sections();
    let content = Content::Document(&document);
    let whole = driver::laid(content, &inputs);
    let mut laid = driver::laid_measured(content, 0, &inputs);
    let pages = engine::pages(whole.lines());
    assert!(pages.len() >= 3, "{} pages", pages.len());
    let page = pages[1].lines.clone();
    let near = page.start + 100..page.start + 150;
    let loading =
        |lines: &[Line]| -> Vec<_> { lines.iter().map(|line| line.loading.clone()).collect() };
    // Let go at first: the lines stand in for its rows, with the bands of
    // the pictures loading settled where the page had them.
    assert!(laid.lines()[page.clone()].iter().all(stands_in));
    assert_eq!(
        loading(&laid.lines()[page.clone()]),
        loading(&whole.lines()[page.clone()])
    );
    assert!(
        loading(&whole.lines()[page.clone()])
            .iter()
            .any(Option::is_some),
        "bands of pictures loading"
    );
    // Laid out near the view: its own rows and its id, which the terminal
    // keeps its images under.
    laid.show(content, &inputs, near.clone());
    assert!(
        laid.lines()[page.clone()] == whole.lines()[page.clone()],
        "its rows"
    );
    assert_eq!(
        page_id(&laid.lines()[page.clone()]),
        page_id(&whole.lines()[page.clone()])
    );
    // A band on it scrolled and selected, as the pager does it.
    let band = (laid.bands().iter())
        .find(|band| page.contains(&band.lines.start))
        .expect("a band on the page")
        .clone();
    let step = band.step();
    {
        let (lines, _) = laid.parts_mut();
        engine::set_band(&mut lines[band.lines.clone()], step, true);
    }
    let rows = laid.lines()[page.clone()].to_vec();
    let answers = map_answers(&laid, &document);
    let marks = marked(&laid, page.clone(), &document, "needle");
    assert!(marks != rows, "the search marks the page");
    // Let go far from the view: the map answers as it did, and the band is
    // scrolled and selected as it was.
    let end = laid.len();
    laid.show(content, &inputs, end - 10..end);
    assert!(laid.lines()[page.clone()].iter().all(stands_in), "let go");
    assert_eq!(
        map_answers(&laid, &document),
        answers,
        "the map, the page let go"
    );
    let kept = laid
        .bands()
        .iter()
        .find(|kept| kept.lines == band.lines)
        .expect("its band");
    assert_eq!(kept.scrolled(laid.lines()), (step, true));
    assert_eq!(
        (kept.most(), kept.visible(), kept.step()),
        (band.most(), band.visible(), step)
    );
    // Laid out again: the same rows, its band as it was, the same answers
    // and the search's marks back.
    laid.show(content, &inputs, near);
    assert!(
        laid.lines()[page.clone()] == rows[..],
        "the same rows, the band scrolled"
    );
    assert_eq!(page_id(&laid.lines()[page.clone()]), page_id(&rows));
    assert_eq!(
        map_answers(&laid, &document),
        answers,
        "the map, laid out again"
    );
    assert!(
        marked(&laid, page, &document, "needle") == marks,
        "the marks"
    );
}

#[test]
#[ignore = "slow"]
fn a_page_let_go_leaves_its_pictures_in_the_cache_as_spares_and_laid_again_finds_them() {
    let text: String = (0..6000)
        .map(|n| format!("Paragraph {n} of a long document, with words to wrap.\n\n"))
        .collect();
    let document = parse(&format!("![a](a.png)\n\n{text}"));
    let mut inputs = inputs(true);
    inputs.images.insert(
        "a.png",
        Ok(crate::images::Source::Raster(
            (image::RgbaImage::from_pixel(40, 20, image::Rgba([255, 0, 0, 255]))).into(),
        )),
    );
    let content = Content::Document(&document);
    let cache = Rc::clone(&inputs.reading.as_ref().unwrap().pictures);
    let first = engine::pages(driver::laid(content, &inputs).lines())[0]
        .lines
        .clone();
    *cache.borrow_mut() = Default::default();
    let mut laid = letting_go(&document, &inputs, usize::MAX);
    assert!(
        stands_in(&laid.lines()[first.start]),
        "the first page is let go"
    );
    assert_eq!(cache.borrow().len(), 1, "its picture stays, spare");
    assert_eq!(cache.borrow().scaled(), 1);
    // Near the view it is laid out again, and finds its picture.
    laid.show(content, &inputs, first.start..first.start + 10);
    assert_eq!(cache.borrow().len(), 1);
    assert_eq!(cache.borrow().scaled(), 1, "not scaled again");
    // Far from the view, it is let go once more, the picture staying.
    let end = laid.len();
    laid.show(content, &inputs, end - 10..end);
    assert!(stands_in(&laid.lines()[first.start]));
    assert_eq!(cache.borrow().len(), 1);
}

/// A code block of many more lines than a page takes, between two
/// paragraphs: reading mode lays it out a stretch at a time. It has no
/// language, so that the test does not wait for the highlighting, which the
/// pen's tests take care of.
fn block_of_stretches() -> (crate::typeset::model::Document, Inputs) {
    let code: String = (0..9_000)
        .map(|n| match n {
            // A line wider than the area, which makes the block a band.
            4_321 => format!("// {} needle\n", "wide ".repeat(40)),
            _ => format!("let v{n} = \"text {n}\"; /* a comment {n} */\n"),
        })
        .collect();
    let source = format!("# Before\n\nA paragraph.\n\n```\n{code}```\n\nAfter it.\n");
    let mut inputs = inputs(true);
    if let Some(reading) = &mut inputs.reading {
        reading.wide = Wide::Scroll;
    }
    (parse(&source), inputs)
}

#[test]
#[ignore = "slow"]
fn a_stretch_of_a_long_block_laid_let_go_and_laid_again_is_the_same_page() {
    let (document, inputs) = block_of_stretches();
    let content = Content::Document(&document);
    let whole = driver::laid(content, &inputs);
    let mut laid = driver::laid_measured(content, 0, &inputs);
    let pages = engine::pages(whole.lines());
    assert!(
        pages.len() >= 3,
        "{:?}",
        pages
            .iter()
            .map(|page| page.lines.clone())
            .collect::<Vec<_>>()
    );
    let page = pages[1].lines.clone();
    assert!(
        page.len() < 3200,
        "a page of one stretch: {} rows",
        page.len()
    );
    assert!(laid.lines()[page.clone()].iter().all(stands_in));
    let near = page.start + 100..page.start + 150;
    laid.show(content, &inputs, near.clone());
    assert!(
        laid.lines()[page.clone()] == whole.lines()[page.clone()],
        "its rows"
    );
    assert_eq!(
        page_id(&laid.lines()[page.clone()]),
        page_id(&whole.lines()[page.clone()])
    );
    // Every stretch has an id of its own: the terminal keeps its images
    // under it.
    let ids: Vec<_> = pages
        .iter()
        .map(|page| page_id(&whole.lines()[page.lines.clone()]))
        .collect();
    let mut different = ids.clone();
    different.sort();
    different.dedup();
    assert_eq!(different.len(), ids.len(), "{ids:?}");
    // A band on each stretch, which goes on from the one before it, as one
    // band of the block; the bar of the block is drawn on the last.
    let bands = whole.bands();
    assert!(bands.len() >= 3, "{} bands", bands.len());
    let continuing: Vec<bool> = bands.iter().map(|band| band.continues()).collect();
    assert!(
        !continuing[0] && continuing[1..].iter().all(|c| *c),
        "{continuing:?}"
    );
    let widths: Vec<_> = bands.iter().map(|band| band.most()).collect();
    assert!(
        widths.windows(2).all(|w| w[0] == w[1]),
        "one width: {widths:?}"
    );
    let rows = laid.lines()[page.clone()].to_vec();
    let answers = map_answers(&laid, &document);
    let end = laid.len();
    laid.show(content, &inputs, end - 10..end);
    assert!(laid.lines()[page.clone()].iter().all(stands_in), "let go");
    assert_eq!(map_answers(&laid, &document), answers, "the map, let go");
    laid.show(content, &inputs, near);
    assert!(laid.lines()[page.clone()] == rows[..], "the same rows");
    assert_eq!(page_id(&laid.lines()[page]), page_id(&rows));
    assert_eq!(
        map_answers(&laid, &document),
        answers,
        "the map, laid again"
    );
    assert_eq!(
        map_answers(&whole, &document),
        answers,
        "the map of the layout that lets none go"
    );
}

#[test]
#[ignore = "slow"]
fn the_width_a_long_block_is_given_is_the_width_of_the_same_lines_laid_out_whole() {
    // The width is counted, not shaped. It is the shaped one for what the
    // monospace font sets with its own advance: letters, tabs and accents.
    // A character it has no glyph for, as the fixture font has none for
    // Chinese or an emoji, is counted as the two columns that a wide one
    // takes, and the band is a little wider than its lines, never narrower.
    let wide = |line: &str| format!("{line} {}", "x".repeat(110));
    let lines = [
        wide("a plain line"),
        wide("\tone tab,\ttwo\t\ttabs"),
        wide("漢字 and 日本語 text"),
        wide("emoji 🎉 and 🎈 here"),
        wide("family 👨‍👩‍👧 here"),
        wide("é and e\u{301} accents"),
        format!("{}\t{}", "y".repeat(100), "tab after a long run"),
    ];
    for line in lines {
        let most = |filler: usize| {
            let code = format!("short\n{line}\n{}", "short\n".repeat(filler));
            let source = format!("```\n{code}```\n");
            let document = parse(&source);
            let mut inputs = inputs(true);
            if let Some(reading) = &mut inputs.reading {
                reading.wide = Wide::Scroll;
            }
            let laid = driver::laid(Content::Document(&document), &inputs);
            let bands = laid.bands();
            assert!(!bands.is_empty(), "a band for {line:?}");
            (bands.len(), bands[0].most(), bands[0].visible())
        };
        let (whole_bands, whole_most, whole_visible) = most(10);
        let (stretched_bands, long_most, long_visible) = most(4000);
        assert_eq!(whole_bands, 1);
        assert!(stretched_bands > 1, "{line:?} is cut");
        assert_eq!(whole_visible, long_visible, "{line:?}");
        let error = (i64::from(whole_most) - i64::from(long_most)).abs();
        assert!(
            error <= 2 || (!line.is_ascii() && !line.contains('\u{301}') && long_most > whole_most),
            "{line:?}: {whole_most} laid out whole, {long_most} estimated"
        );
    }
}

/// Two code blocks of 4,000 lines with a paragraph between them, in which
/// line `wide_at` of the second is `wide` columns wide.
fn two_blocks(wide_at: Option<usize>) -> crate::typeset::model::Document {
    let block = |wide_at: Option<usize>| -> String {
        let code: String = (0..4_000)
            .map(|n| match wide_at {
                Some(at) if at == n => format!("// {} needle\n", "wide ".repeat(40)),
                _ => format!("let v{n} = \"text {n}\";\n"),
            })
            .collect();
        format!("```\n{code}```\n")
    };
    parse(&format!(
        "{}\nA paragraph between them.\n\n{}",
        block(None),
        block(wide_at)
    ))
}

#[test]
fn pages_with_one_id_have_the_same_rows_whatever_changed_far_down_in_a_block_they_end_in() {
    let mut inputs = inputs(true);
    if let Some(reading) = &mut inputs.reading {
        reading.wide = Wide::Scroll;
    }
    let plain = two_blocks(None);
    let wide = two_blocks(Some(3_500));
    let (plain, wide) = (
        driver::laid(Content::Document(&plain), &inputs),
        driver::laid(Content::Document(&wide), &inputs),
    );
    let (before, after) = (engine::pages(plain.lines()), engine::pages(wide.lines()));
    assert_eq!(before.len(), after.len(), "as many pages");
    let mut same = 0;
    for (one, other) in before.iter().zip(&after) {
        let (a, b) = (
            &plain.lines()[one.lines.clone()],
            &wide.lines()[other.lines.clone()],
        );
        if page_id(a) == page_id(b) {
            same += 1;
            assert!(
                a == b,
                "{:?} has the same id and not the same rows",
                one.lines
            );
        }
    }
    assert!(same >= 1, "the first page does not depend on the wide line");
}
