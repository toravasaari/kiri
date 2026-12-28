use proptest::prelude::*;

use super::*;
use crate::session::search::moves::Move;
use crate::session::search::{InView, Match, Moved, finds};
use crate::session::settings::SearchCase;
use crate::testing::props_config;
use crate::typeset::block::BlockInfo;
use crate::typeset::caps::Capabilities;
use crate::typeset::driver::{Content, content};
use crate::typeset::inputs::{Inputs, NearPages};
use crate::typeset::laid::Laid;
use crate::typeset::model::{Block, Document, File, PdfPage};
use crate::typeset::parse::parse;
use crate::typeset::text::DocumentText;

/// The size of every page in points: 800 by 400 pixels at 100 %, 21 rows with
/// the strip.
const POINTS: (f64, f64) = (600.0, 300.0);

/// The row a place `top` points down a page is on at 100 %.
fn row(top: u16) -> usize {
    usize::from(top) * 400 / 300 / 20
}

/// The files of a test: a PDF by the tops of the lines of each of its pages,
/// in the order of the text, or a text.
#[derive(Debug, Clone)]
enum Source {
    /// Each line is "a needle".
    Pdf(Vec<Vec<u16>>),
    Text(&'static str),
}

/// Files with their pages' texts, laid out and searched.
struct World {
    files: Vec<File>,
    texts: Vec<(PageAt, PageText)>,
}

/// A page whose lines are `lines`, each with its top in points, 12 points
/// tall and with characters 6 points wide.
fn page_of(lines: &[(&str, u16)]) -> PageText {
    let mut page = PageText::default();
    for &(line, top) in lines {
        page.lines.push((f32::from(top), f32::from(top) + 12.0));
        for (column, c) in line.chars().chain(['\n']).enumerate() {
            page.text.push(c);
            page.edges.push(60.0 + 6.0 * column as f32);
        }
    }
    page
}

fn inputs(near: Option<NearPages>) -> Inputs {
    Inputs {
        near_pages: near,
        ..Inputs::new(Capabilities {
            cell_pixels: Some((10, 20)),
            ..Capabilities::kitty(80)
        })
    }
}

impl World {
    fn new(sources: &[Source]) -> Self {
        let mut texts = Vec::new();
        let document = |(file, source): (usize, &Source)| match source {
            Source::Text(text) => parse(text),
            Source::Pdf(pages) => {
                for (page, tops) in pages.iter().enumerate() {
                    let lines: Vec<_> = tops.iter().map(|&top| ("a needle", top)).collect();
                    texts.push((PageAt { file, page }, page_of(&lines)));
                }
                let page =
                    |number| Block::PdfPage(PdfPage::new(number, POINTS.0 as f32, POINTS.1 as f32));
                Document::new((1..=pages.len()).map(page).collect())
            }
        };
        let documents: Vec<Document> = sources.iter().enumerate().map(document).collect();
        let files = documents.into_iter().map(|document| File {
            name: "f".to_owned(),
            document: document.into(),
        });
        Self {
            files: files.collect(),
            texts,
        }
    }

    /// A PDF alone, of one page with the lines `lines`.
    fn page(lines: &[(&str, u16)]) -> Self {
        let mut world = Self::new(&[Source::Pdf(vec![vec![]])]);
        world.texts[0].1 = page_of(lines);
        world
    }

    fn content(&self) -> Content<'_> {
        match &self.files[..] {
            [file] => Content::Document(&file.document),
            files => Content::Files(files),
        }
    }

    fn laid(&self, near: Option<NearPages>) -> Laid {
        Laid::from(content(self.content(), &inputs(near)))
    }

    fn text(&self) -> DocumentText {
        DocumentText::new(crate::session::edition::documents(self.content()))
    }

    /// A search for `term` over `laid` that has read no page.
    fn unread(&self, laid: &Laid, term: &str) -> Search {
        let shown = (laid.map(), laid.lines());
        let room = Some(inputs(None).page_room());
        let case = (SearchCase::Smart, 0);
        let mut search = Search::new(shown, &self.text(), term, case, room);
        for (file, document) in self.files.iter().enumerate() {
            if document.document.is_pages() {
                search.expect(file, Some(document.document.blocks.len()));
            }
        }
        search
    }

    fn read(&self, search: &mut Search, at: PageAt, laid: &Laid) {
        let (_, text) = self.texts.iter().find(|(page, _)| *page == at).unwrap();
        read(search, at, text, laid);
    }

    /// [`World::unread`] with every page read and moved to the first match from
    /// line `top`.
    fn search(&self, laid: &Laid, term: &str, top: usize) -> Search {
        let mut search = self.unread(laid, term);
        for (at, _) in &self.texts {
            self.read(&mut search, *at, laid);
        }
        search.start(&view(laid, top));
        search
    }
}

fn read(search: &mut Search, at: PageAt, text: &PageText, laid: &Laid) {
    assert!(text.holds());
    let read = PageRead {
        text,
        folded: &text.folded(),
        points: POINTS,
    };
    search.page_read(at, Some(read), (laid.map(), laid.lines()));
}

/// A window of 30 lines with `top` at its top.
fn view(laid: &Laid, top: usize) -> InView<'_> {
    InView {
        map: laid.map(),
        lines: top..top + 30,
    }
}

fn again(search: &Search, world: &World, laid: &Laid, room: PageRoom) -> Search {
    let shown = (laid.map(), laid.lines());
    let case = (SearchCase::Smart, 0);
    (search.clone()).again(shown, &world.text(), case, None, Some(room))
}

fn ranges(search: &Search) -> Vec<Range<Pos>> {
    let matches = search.matches().into_iter();
    matches.map(|found| found.range).collect()
}

/// The matches of the pages: the file, the page and the row of each.
fn rows_of(matches: &[Match]) -> Vec<(usize, usize, usize)> {
    (matches.iter())
        .filter_map(|found| {
            let at = PageAt::of(&found.range.start)?;
            Some((at.file, at.page, usize::from(found.row?)))
        })
        .collect()
}

const TO: Moved = Moved::To { around: false };
const AROUND: Moved = Moved::To { around: true };

#[test]
fn a_match_on_a_page_has_its_bytes_its_row_and_a_box_on_each_of_its_lines() {
    let world = World::page(&[("the nee-", 30), ("dle and", 45), ("needle", 150)]);
    let laid = world.laid(None);
    let mut search = world.search(&laid, "needle", 0);
    let matches = search.matches();
    let text = |start, end| Pos::text(0, &[0], 0, start)..Pos::text(0, &[0], 0, end);
    assert_eq!(ranges(&search), [text(4, 12), text(17, 23)]);
    assert_eq!(rows_of(&matches), [(0, 0, 2), (0, 0, 10)]);
    let lines: Vec<_> = matches.iter().map(|found| found.line).collect();
    assert_eq!(lines, [Some(2), Some(10)]);
    let piece = |left, top, right| Piece {
        left,
        top,
        right,
        bottom: top + 12.0,
    };
    let marks = |search: &Search| -> Vec<(Vec<Piece>, bool)> {
        (search.page_marks(PageAt::lone(0)))
            .map(|(boxes, current)| (boxes.to_vec(), current))
            .collect()
    };
    let first = vec![piece(84.0, 30.0, 108.0), piece(60.0, 45.0, 78.0)];
    let second = vec![piece(60.0, 150.0, 96.0)];
    assert_eq!(
        marks(&search),
        [(first.clone(), true), (second.clone(), false)]
    );
    assert_eq!(search.forward(&view(&laid, 0)), TO);
    assert_eq!(marks(&search), [(first, false), (second, true)]);
    assert_eq!(search.page_marks(PageAt::lone(1)).count(), 0);
}

#[test]
fn a_page_read_before_any_other_layout_has_its_matches_on_their_rows() {
    // The room is the one of the search's own layout: at 50 %, 150 points
    // are 100 pixels, 5 rows.
    let world = World::new(&[Source::Pdf(vec![vec![150]])]);
    let half = Inputs {
        zoom: 50,
        ..inputs(None)
    };
    let laid = Laid::from(content(world.content(), &half));
    let shown = (laid.map(), laid.lines());
    let case = (SearchCase::Smart, 0);
    let room = Some(half.page_room());
    let mut search = Search::new(shown, &world.text(), "needle", case, room);
    search.expect(0, Some(1));
    world.read(&mut search, PageAt::lone(0), &laid);
    assert_eq!(rows_of(&search.matches()), [(0, 0, 5)]);
}

#[test]
fn a_match_with_no_width_has_no_box_and_is_on_the_row_of_its_line() {
    let world = World::page(&[("one", 30), ("two", 150), ("three", 200)]);
    let laid = world.laid(None);
    let search = world.search(&laid, " ", 0);
    // The line breaks after "one", "two" and "three".
    assert_eq!(rows_of(&search.matches())[..2], [(0, 0, 2), (0, 0, 10)]);
    let boxes = search.page_marks(PageAt::lone(0)).map(|(boxes, _)| boxes);
    assert!(boxes.into_iter().all(<[Piece]>::is_empty));
}

#[test]
fn the_first_match_on_a_page_of_two_columns_is_the_first_of_the_text_below_the_top() {
    // The left column and then the right: rows 2, 8 and 14, and 0, 6 and 12.
    let world = World::new(&[Source::Pdf(vec![vec![30, 120, 210, 0, 90, 180], vec![0]])]);
    let laid = world.laid(None);
    let row_at = |search: &Search| search.current().and_then(|found| found.line);
    // From row 5 the matches below are the 2nd and 3rd, the 5th and 6th.
    let mut search = world.search(&laid, "needle", 5);
    assert_eq!(search.count(), Some((2, 7)));
    // `n` goes on in the order of the text, also up to the other column.
    let mut seen = vec![row_at(&search)];
    for _ in 0..5 {
        assert_eq!(search.forward(&view(&laid, 0)), TO);
        seen.push(row_at(&search));
    }
    assert_eq!(seen, [8, 14, 0, 6, 12, 21].map(Some));
    assert_eq!(search.forward(&view(&laid, 0)), AROUND);
    // `N` out of view goes to the last of the text above the top: the 4th, on
    // row 0, and not the 1st, on row 2, which is nearer.
    search.drop_current();
    assert_eq!(search.backward(&view(&laid, 5)), TO);
    assert_eq!(search.count(), Some((4, 7)));
}

#[test]
fn the_matches_of_a_pdf_are_where_its_file_is_among_the_others() {
    let world = World::new(&[
        Source::Text("a needle\n\nneedle\n"),
        Source::Pdf(vec![vec![0], vec![], vec![30, 0]]),
        Source::Text("needle\n"),
        Source::Pdf(vec![vec![60]]),
    ]);
    let laid = world.laid(None);
    let mut search = world.search(&laid, "needle", 0);
    let files = |search: &Search| -> Vec<(usize, usize)> {
        let at = |range: Range<Pos>| (range.start.file, range.start.path[0]);
        ranges(search).into_iter().map(at).collect()
    };
    let all = [(0, 0), (0, 1), (1, 0), (1, 2), (1, 2), (2, 0), (3, 0)];
    assert_eq!(files(&search), all);
    // The count of each, and the way back from it.
    let whole = view(&laid, 0);
    let whole = InView {
        lines: 0..laid.len(),
        ..whole
    };
    for number in 1..=7 {
        assert_eq!(search.count(), Some((number, 7)));
        let moved = if number < 7 { TO } else { AROUND };
        assert_eq!(search.forward(&whole), moved);
    }
    assert_eq!(search.backward(&whole), AROUND);
    assert_eq!(search.count(), Some((7, 7)));
    assert_eq!(search.backward(&whole), TO);
    assert_eq!(search.count(), Some((6, 7)));
}

#[test]
fn a_page_keeps_its_matches_when_the_zoom_changes() {
    let world = World::new(&[Source::Pdf(vec![vec![150], vec![270, 30]])]);
    let laid = world.laid(None);
    let mut search = world.search(&laid, "needle", 0);
    search.forward(&view(&laid, 0));
    let searched = page_finds();
    let half = Inputs {
        zoom: 50,
        ..inputs(None)
    };
    let small = Laid::from(content(world.content(), &half));
    let zoomed = again(&search, &world, &small, half.page_room());
    assert_eq!(page_finds(), searched);
    assert_eq!(ranges(&zoomed), ranges(&search));
    assert_eq!(zoomed.count(), Some((2, 3)));
    // Half as far down: the rows were 10, 18 and 2.
    let rows = rows_of(&zoomed.matches());
    assert_eq!(rows, [(0, 0, 5), (0, 1, 9), (0, 1, 1)]);
}

#[test]
fn a_page_that_is_not_laid_out_has_its_matches_and_gets_their_lines() {
    let world = World::new(&[Source::Pdf(vec![vec![0]; 40])]);
    let whole = world.laid(None);
    let inputs = inputs(None);
    let mut laid = Laid::begin(world.content(), 0, &inputs);
    laid.extend(world.content(), &inputs, 1);
    let mut search = world.search(&laid, "needle", 0);
    let want = world.search(&whole, "needle", 0);
    let searched = page_finds();
    assert_eq!(ranges(&search), ranges(&want));
    let with_line = |search: &Search| {
        let matches = search.matches();
        matches.iter().filter(|found| found.line.is_some()).count()
    };
    assert!(with_line(&search) < 40, "{}", with_line(&search));
    while !laid.is_whole() {
        laid.extend(world.content(), &inputs, laid.len() + 1);
        search.extend((laid.map(), laid.lines()));
    }
    assert_eq!(search, want);
    assert_eq!(with_line(&search), 40);
    assert_eq!(page_finds(), searched);
}

#[test]
fn a_page_is_searched_once_and_not_as_a_document() {
    let world = World::new(&[Source::Pdf(vec![vec![0], vec![0]])]);
    let laid = world.laid(None);
    let mut search = world.unread(&laid, "needle");
    let (documents, pages) = (finds(), page_finds());
    let first = PageAt::lone(0);
    assert!(search.wants(first));
    world.read(&mut search, first, &laid);
    world.read(&mut search, first, &laid);
    assert!(!search.wants(first) && search.wants(PageAt::lone(1)));
    assert_eq!(search.total(), 1);
    // One that cannot be read, and one there is not.
    let shown = (laid.map(), laid.lines());
    search.page_read(PageAt::lone(1), None, shown);
    search.page_read(PageAt::lone(2), None, shown);
    assert!(!search.has_more() && !search.is_reading());
    assert_eq!((finds(), page_finds()), (documents, pages + 1));
}

#[test]
fn a_move_waits_for_the_unread_pages_before_the_match_and_not_for_those_after() {
    let world = World::new(&[Source::Pdf(vec![vec![0], vec![], vec![0], vec![0]])]);
    let laid = world.laid(None);
    let mut search = world.unread(&laid, "needle");
    let top = view(&laid, 0);
    assert_eq!(search.start(&top), Moved::Waits);
    world.read(&mut search, PageAt::lone(2), &laid);
    assert_eq!(search.go_on(&top), Some(Moved::Waits));
    assert_eq!((search.count(), search.total()), (None, 1));
    assert!(search.has_more());
    world.read(&mut search, PageAt::lone(0), &laid);
    assert_eq!(search.go_on(&top), Some(TO));
    assert_eq!((search.count(), search.waits()), (Some((1, 2)), None));
    assert_eq!(search.go_on(&top), None);
    // The next match is known, but the page before it is not read.
    assert_eq!(search.forward(&top), Moved::Waits);
    assert_eq!(search.waits(), Some(Move::Next));
    assert_eq!(search.count(), Some((1, 2)), "the match stays the one");
    world.read(&mut search, PageAt::lone(1), &laid);
    assert_eq!(search.go_on(&top), Some(TO));
    assert_eq!(search.count(), Some((2, 2)));
    // Back round the start is past page 4.
    search.backward(&InView {
        lines: 0..laid.len(),
        ..top.clone()
    });
    assert_eq!(search.count(), Some((1, 2)));
    assert_eq!(search.backward(&top), Moved::Waits);
    search.stay();
    assert_eq!(search.go_on(&top), None);
    // When the reading stops, the moves go round what there is.
    search.set_reading(false);
    assert_eq!(search.backward(&top), AROUND);
    assert_eq!(search.count(), Some((2, 2)));
    assert!(search.has_more() && !search.is_reading());
}

#[test]
fn a_move_that_waits_starts_where_it_was_asked_for_also_in_another_view() {
    // Rows 0, 10 and 18 of page 1, nothing on page 2 and a match on page 3.
    let pages = vec![vec![0, 150, 270], vec![], vec![0]];
    let world = World::new(&[Source::Pdf(pages)]);
    let laid = world.laid(None);
    let mut search = world.unread(&laid, "needle");
    world.read(&mut search, PageAt::lone(0), &laid);
    let whole = view(&laid, 0);
    let small = InView {
        lines: 0..5,
        ..whole.clone()
    };
    let room = inputs(None).page_room();
    assert_eq!(search.start(&whole), TO);
    assert_eq!(search.forward(&whole), TO);
    assert_eq!(search.forward(&whole), TO);
    assert_eq!(search.count(), Some((3, 3)));
    // `n` from match 3, and the window shrinks so that it is out of view.
    assert_eq!(search.forward(&whole), Moved::Waits);
    let mut search = again(&search, &world, &laid, room);
    assert_eq!(search.go_on(&small), Some(Moved::Waits));
    assert_eq!(search.count(), Some((3, 3)));
    world.read(&mut search, PageAt::lone(1), &laid);
    world.read(&mut search, PageAt::lone(2), &laid);
    assert_eq!(search.go_on(&small), Some(TO));
    assert_eq!(search.count(), Some((4, 4)), "the one after match 3");

    // `n` from the top of the view, with match 1 out of it, and the window
    // grows so that match 1 is in view: the move is from the top still.
    let mut search = world.unread(&laid, "needle");
    world.read(&mut search, PageAt::lone(0), &laid);
    assert_eq!(search.start(&whole), TO);
    let below = view(&laid, 21);
    assert_eq!(search.forward(&below), Moved::Waits);
    world.read(&mut search, PageAt::lone(1), &laid);
    world.read(&mut search, PageAt::lone(2), &laid);
    let grown = InView {
        lines: 0..laid.len(),
        ..whole.clone()
    };
    assert_eq!(search.go_on(&grown), Some(TO));
    assert_eq!(search.count(), Some((1, 4)), "the first from the top");
}

#[test]
fn a_move_that_waits_starts_from_the_top_when_the_match_it_was_asked_for_at_is_gone() {
    let pdf = || Source::Pdf(vec![vec![0]]);
    let world = World::new(&[Source::Text("needle\n\na needle\n"), pdf()]);
    let laid = world.laid(None);
    let mut search = world.unread(&laid, "needle");
    assert_eq!(search.start(&view(&laid, 0)), TO);
    assert_eq!(search.forward(&view(&laid, 0)), TO);
    assert_eq!(search.forward(&view(&laid, 0)), Moved::Waits);
    // The text is read again without the match the reader is at.
    let world = World::new(&[Source::Text("needle\n\nnothing\n"), pdf()]);
    let laid = world.laid(None);
    let mut search = again(&search, &world, &laid, inputs(None).page_room());
    world.read(&mut search, PageAt { file: 1, page: 0 }, &laid);
    assert_eq!(search.go_on(&view(&laid, 0)), Some(TO));
    assert_eq!(search.count(), Some((1, 2)));
}

#[test]
fn a_first_jump_waits_for_a_pdf_that_still_opens_before_the_match() {
    let text = Source::Text("needle\n");
    let world = World::new(&[Source::Text("a\n"), Source::Pdf(vec![vec![]]), text]);
    let laid = world.laid(None);
    let mut search = world.unread(&laid, "needle");
    search.expect(1, None);
    let top = view(&laid, 0);
    assert_eq!(search.start(&top), Moved::Waits);
    search.expect(1, Some(1));
    assert_eq!(search.go_on(&top), Some(Moved::Waits));
    // From below the PDF, or once it is read, nothing is between.
    let below = laid.start(&BlockInfo::new(2, vec![0])).unwrap();
    assert_eq!(search.clone().start(&view(&laid, below)), TO);
    world.read(&mut search, PageAt { file: 1, page: 0 }, &laid);
    assert_eq!(search.go_on(&top), Some(TO));
}

#[test]
fn a_search_finds_nothing_only_when_all_is_read() {
    let world = World::new(&[Source::Pdf(vec![vec![], vec![]])]);
    let laid = world.laid(None);
    let mut search = world.unread(&laid, "needle");
    let top = view(&laid, 0);
    assert_eq!(search.start(&top), Moved::Waits);
    world.read(&mut search, PageAt::lone(0), &laid);
    assert_eq!(search.go_on(&top), Some(Moved::Waits));
    world.read(&mut search, PageAt::lone(1), &laid);
    assert_eq!(search.go_on(&top), Some(Moved::Nowhere));
}

#[test]
fn a_new_layout_keeps_a_move_that_waits_and_picks_no_match() {
    let world = World::new(&[Source::Pdf(vec![vec![], vec![0]]), Source::Text("needle\n")]);
    let laid = world.laid(None);
    let mut search = world.unread(&laid, "needle");
    assert_eq!(search.start(&view(&laid, 0)), Moved::Waits);
    world.read(&mut search, PageAt { file: 0, page: 1 }, &laid);
    let room = inputs(None).page_room();
    let mut search = again(&search, &world, &laid, room);
    assert_eq!(search.current(), None);
    assert_eq!(search.waits(), Some(Move::First));
    world.read(&mut search, PageAt { file: 0, page: 0 }, &laid);
    assert_eq!(search.go_on(&view(&laid, 0)), Some(TO));
    assert_eq!(search.count(), Some((1, 2)));
}

#[test]
fn a_pdf_read_again_has_no_matches_and_the_reader_is_at_none_of_them() {
    let world = World::new(&[
        Source::Pdf(vec![vec![0], vec![0]]),
        Source::Pdf(vec![vec![0]]),
    ]);
    let laid = world.laid(None);
    let search = world.search(&laid, "needle", 0);
    let mut other = search.clone();
    other.expect(1, Some(1));
    assert_eq!(other.count(), Some((1, 2)), "a match in another file stays");
    let mut own = search;
    own.expect(0, Some(2));
    assert_eq!((own.current(), own.total()), (None, 1));
    assert!(own.wants(PageAt { file: 0, page: 0 }));
    // A layout does not pick another.
    let room = inputs(None).page_room();
    assert_eq!(again(&own, &world, &laid, room).current(), None);
}

#[test]
fn the_pages_are_read_anew_when_case_is_no_longer_ignored() {
    let world = World::new(&[Source::Pdf(vec![vec![0]])]);
    let laid = world.laid(None);
    let search = world.search(&laid, "needle", 0);
    let shown = (laid.map(), laid.lines());
    let room = Some(inputs(None).page_room());
    let search = search.again(shown, &world.text(), (SearchCase::Literal, 0), None, room);
    assert_eq!((search.current(), search.total()), (None, 0));
    assert!(search.wants(PageAt::lone(0)));
}

#[test]
fn a_search_keeps_a_hundred_thousand_matches_on_pages_and_knows_there_are_more() {
    let world = World::new(&[Source::Pdf(vec![vec![]; 3]), Source::Pdf(vec![vec![]])]);
    let laid = world.laid(None);
    let letters = "e".repeat(60_000);
    let text = page_of(&[(&letters, 0)]);
    let mut search = world.unread(&laid, "e");
    read(&mut search, PageAt::lone(0), &text, &laid);
    assert_eq!(search.total(), 60_000);
    read(&mut search, PageAt::lone(1), &text, &laid);
    assert_eq!(search.total(), MOST_MATCHES);
    assert_eq!(MOST_MATCHES, 100_000);
    assert!(search.has_more() && !search.is_reading());
    // No page is taken in after it, and none is waited for.
    assert!(!search.wants(PageAt::lone(2)));
    let searched = page_finds();
    read(&mut search, PageAt::lone(2), &text, &laid);
    assert_eq!((search.total(), page_finds()), (MOST_MATCHES, searched));
    assert_eq!(search.start(&view(&laid, 0)), TO);
    assert_eq!(search.backward(&view(&laid, 0)), AROUND);
    assert_eq!(search.count(), Some((MOST_MATCHES, MOST_MATCHES)));
}

#[test]
fn a_pdf_with_matches_read_again_makes_room_for_the_page_that_was_cut() {
    let world = World::new(&[Source::Pdf(vec![vec![]; 2]), Source::Pdf(vec![vec![]])]);
    let laid = world.laid(None);
    let text = page_of(&[(&"e".repeat(40_000), 0)]);
    let mut search = world.unread(&laid, "e");
    let other = PageAt { file: 1, page: 0 };
    for at in [other, PageAt::lone(0), PageAt::lone(1)] {
        read(&mut search, at, &text, &laid);
    }
    assert_eq!(search.total(), MOST_MATCHES);
    search.expect(1, Some(1));
    assert_eq!(search.total(), 40_000);
    assert!(search.wants(PageAt::lone(1)) && search.is_reading());
}

#[test]
fn a_pdf_without_matches_that_opens_leaves_the_page_that_was_cut_as_it_is() {
    let world = World::new(&[Source::Pdf(vec![vec![]; 2]), Source::Pdf(vec![vec![]])]);
    let laid = world.laid(None);
    let text = page_of(&[(&"e".repeat(60_000), 0)]);
    let mut search = world.unread(&laid, "e");
    search.expect(1, None);
    read(&mut search, PageAt::lone(0), &text, &laid);
    read(&mut search, PageAt::lone(1), &text, &laid);
    search.start(&view(&laid, 0));
    assert_eq!(search.backward(&view(&laid, 0)), AROUND);
    let last = Some((MOST_MATCHES, MOST_MATCHES));
    assert_eq!(search.count(), last);
    // It opens, and is read again: there is no more room than there was.
    for pages in [Some(1), None] {
        search.expect(1, pages);
        assert_eq!(search.count(), last, "{pages:?}");
        assert!(search.has_more() && !search.is_reading());
    }
    // The file with the page that was cut has none of it when it is read again.
    search.expect(0, Some(2));
    assert_eq!((search.count(), search.total()), (None, 0));
    assert!(search.wants(PageAt::lone(1)));
}

#[test]
fn as_many_matches_as_may_be_kept_are_all_when_no_page_has_more() {
    let world = World::new(&[Source::Pdf(vec![vec![]; 3])]);
    let laid = world.laid(None);
    let half = page_of(&[(&"e".repeat(MOST_MATCHES / 2), 0)]);
    let mut search = world.unread(&laid, "e");
    read(&mut search, PageAt::lone(0), &half, &laid);
    read(&mut search, PageAt::lone(1), &half, &laid);
    let mut one_more = search.clone();
    read(&mut search, PageAt::lone(2), &page_of(&[("x", 0)]), &laid);
    assert_eq!(search.total(), MOST_MATCHES);
    assert!(!search.has_more());
    read(&mut one_more, PageAt::lone(2), &page_of(&[("e", 0)]), &laid);
    assert_eq!(one_more.total(), MOST_MATCHES);
    assert!(one_more.has_more());
}

/// The tops of the lines of a page, in any order, as those of columns are.
fn tops() -> impl Strategy<Value = Vec<u16>> {
    prop::collection::vec(0..288_u16, 0..6)
}

/// The files of a stream: PDFs and texts with and without the term.
fn sources() -> impl Strategy<Value = Vec<Source>> {
    let text = prop::sample::select(vec!["needle\n\na needle\n", "nothing\n"]);
    let pdf = prop::collection::vec(tops(), 1..5);
    let source = prop_oneof![
        2 => pdf.prop_map(Source::Pdf),
        1 => text.prop_map(Source::Text),
    ];
    prop::collection::vec(source, 1..5)
}

/// The matches in the order they must have: the line each starts on in a layout
/// where every page is its rows.
fn expected(world: &World, laid: &Laid, sources: &[Source]) -> Vec<usize> {
    let text = world.text().find("needle", true);
    let start = |file, block| laid.start(&BlockInfo::new(file, vec![block])).unwrap();
    let mut lines = Vec::new();
    for (file, source) in sources.iter().enumerate() {
        match source {
            Source::Text(_) => lines.extend(
                (text.iter().map(|range| &range.start))
                    .filter(|at| at.file == file)
                    .map(|at| start(file, at.path[0])),
            ),
            Source::Pdf(pages) => {
                for (page, tops) in pages.iter().enumerate() {
                    lines.extend(tops.iter().map(|&top| start(file, page) + row(top)));
                }
            }
        }
    }
    lines
}

proptest! {
    #![proptest_config(props_config())]

    /// The first match is the first in the order of the matches that is not
    /// above the top, and `N` from no match goes to the last that is.
    #[test]
    fn the_first_match_and_the_one_before_are_told_by_the_top_of_the_view(
        sources in sources(),
        at in 0.0..1.0_f64,
    ) {
        let world = World::new(&sources);
        let laid = world.laid(None);
        let lines = expected(&world, &laid, &sources);
        let top = (at * laid.len() as f64) as usize;
        let mut search = world.search(&laid, "needle", top);
        let found: Vec<_> = search.matches().iter().filter_map(|found| found.line).collect();
        prop_assert_eq!(&found, &lines);
        let first = lines.iter().position(|&line| line >= top);
        let first = first.or((!lines.is_empty()).then_some(0));
        let count = |at: Option<usize>| at.map(|at| (at + 1, lines.len()));
        prop_assert_eq!(search.count(), count(first));
        search.drop_current();
        let moved = search.backward(&view(&laid, top));
        let above = lines.iter().rposition(|&line| line < top);
        prop_assert_eq!(moved, match (above, lines.len()) {
            (Some(_), _) => TO,
            (None, 0) => Moved::Nowhere,
            (None, _) => AROUND,
        });
        prop_assert_eq!(search.count(), count(above.or(lines.len().checked_sub(1))));
    }

    /// The matches and their order do not depend on which pages are their rows
    /// and which stand in, and each match is on the line that has its row.
    #[test]
    fn the_matches_are_the_same_whichever_pages_stand_in(
        sources in sources(),
        mixes in prop::collection::vec(((0..5_usize, 0..6_usize), (0..5_usize, 0..6_usize), 1..60_u8), 1..4),
        steps in 0..8_usize,
    ) {
        let world = World::new(&sources);
        let rows = world.laid(None);
        let mut search = world.search(&rows, "needle", 0);
        let everything = InView { map: rows.map(), lines: 0..rows.len() };
        for _ in 0..steps {
            search.forward(&everything);
        }
        let want = expected(&world, &rows, &sources);
        let searched = page_finds();
        for (from, to, height) in mixes {
            let near = NearPages { pages: from..=to, rows: height };
            let laid = world.laid(Some(near));
            // Also a search that was made in this layout is the same.
            let own = world.search(&laid, "needle", 0);
            prop_assert_eq!(ranges(&own), ranges(&search));
            let before = page_finds();
            search = again(&search, &world, &laid, inputs(None).page_room());
            prop_assert_eq!(page_finds(), before, "a layout searches no page");
            prop_assert_eq!(ranges(&search), ranges(&own));
            // The rows before each line of this layout.
            let mut top = 0;
            let tops: Vec<Range<usize>> = laid.lines().iter().map(|line| {
                let rows = usize::from(line.stand_in.max(1));
                top += rows;
                top - rows..top
            }).collect();
            prop_assert_eq!(top, rows.len());
            for (found, want) in search.matches().iter().zip(&want) {
                let line = found.line.unwrap();
                prop_assert!(tops[line].contains(want), "{:?} {:?} {}", found, tops[line], want);
            }
        }
        prop_assert!(page_finds() >= searched);
        let at = match want.len() {
            0 => None,
            total => Some((steps % total + 1, total)),
        };
        prop_assert_eq!(search.count(), at, "the reader is at the same match");
    }

    /// In whichever order the pages are read, a move goes where it would with
    /// all of them read, and in the end the matches are the same.
    #[test]
    fn a_move_goes_where_it_would_with_everything_read(
        sources in sources(),
        order in any::<prop::sample::Index>(),
        shuffle in Just(()).prop_perturb(|(), mut rng| rng.next_u64()),
        at in 0.0..1.0_f64,
        moves in prop::collection::vec(prop::sample::select(vec![Move::Next, Move::Previous]), 0..4),
    ) {
        let world = World::new(&sources);
        let laid = world.laid(None);
        let top = view(&laid, (at * laid.len() as f64) as usize);
        let step = |search: &mut Search, to: Move| match to {
            Move::First => search.start(&top),
            Move::Next => search.forward(&top),
            Move::Previous => search.backward(&top),
        };
        let mut whole = world.search(&laid, "needle", top.lines.start);
        let mut left = world.texts.iter().map(|(at, _)| *at).collect::<Vec<_>>();
        left.sort_by_key(|at| (shuffle ^ (at.file * 7 + at.page) as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15));
        if !left.is_empty() {
            let first = order.index(left.len());
            left.rotate_left(first);
        }
        let mut left = left.into_iter();
        let mut search = world.unread(&laid, "needle");
        let mut moved = search.start(&top);
        for to in moves.into_iter().map(Some).chain([None]) {
            while moved == Moved::Waits {
                let page = left.next();
                prop_assert!(page.is_some(), "a move waits with all read");
                world.read(&mut search, page.unwrap(), &laid);
                moved = search.go_on(&top).unwrap();
            }
            let range = |search: &Search| search.current().map(|found| found.range);
            prop_assert_eq!(range(&search), range(&whole));
            if let Some(to) = to {
                moved = step(&mut search, to);
                step(&mut whole, to);
            }
        }
        for page in left {
            world.read(&mut search, page, &laid);
        }
        prop_assert_eq!(&search, &whole);
    }
}
