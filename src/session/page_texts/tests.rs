use super::*;
use crate::session::step::harness::Harness;
use crate::typeset::caps::Capabilities;
use crate::typeset::images::page_text::testing::page_of;
use crate::typeset::model::{Block, File, PdfPage};

fn read(line: &str) -> Arc<ReadText> {
    Arc::new(ReadText::new(page_of(&[(line, 30)])))
}

fn at(file: usize, page: usize) -> PageAt {
    PageAt { file, page }
}

fn is_kept(texts: &PageTexts, at: PageAt) -> bool {
    matches!(texts.known(at), Known::Kept(_))
}

#[test]
fn the_texts_farthest_from_the_view_go_first() {
    let mut texts = PageTexts::default();
    texts.expect(0, 4);
    texts.expect(2, 4);
    let text = read("a needle");
    for at in [0, 2]
        .iter()
        .flat_map(|&file| (0..4).map(move |page| at(file, page)))
    {
        texts.keep(at, Known::of(Some(Arc::clone(&text))));
    }
    assert_eq!(texts.bytes, 8 * text.bytes());
    texts.trim(at(2, 1), 8 * text.bytes());
    assert_eq!(texts.bytes, 8 * text.bytes(), "nothing is over");
    // The pages are six in a row up to the view: 0 to 3 of the first file and
    // then 0 and 1 of the other.
    texts.trim(at(2, 1), 3 * text.bytes());
    let kept: Vec<_> = (0..4)
        .map(|page| (is_kept(&texts, at(0, page)), is_kept(&texts, at(2, page))))
        .collect();
    assert_eq!(
        kept,
        [(false, true), (false, true), (false, true), (false, false)]
    );
    assert_eq!(texts.bytes, 3 * text.bytes());
}

#[test]
fn a_file_that_is_another_keeps_no_text_and_the_others_do() {
    let mut texts = PageTexts::default();
    texts.expect(0, 1);
    texts.expect(1, 1);
    let text = read("a needle");
    texts.keep(at(0, 0), Known::of(Some(Arc::clone(&text))));
    texts.keep(at(1, 0), Known::of(Some(Arc::clone(&text))));
    texts.expect(0, 3);
    assert!(!is_kept(&texts, at(0, 0)) && is_kept(&texts, at(1, 0)));
    assert_eq!(texts.bytes, text.bytes());
    // A page that the file does not have is nobody's.
    texts.keep(at(0, 3), Known::of(Some(text)));
    assert!(!is_kept(&texts, at(0, 3)));
}

#[test]
fn the_pages_asked_for_are_a_run_from_the_first_wanted() {
    let run = |pages: &[(usize, usize)], back| {
        let pages: Vec<_> = pages.iter().map(|&(file, page)| at(file, page)).collect();
        next_texts(&pages, back).map(|texts| (texts.file, texts.from, texts.most))
    };
    assert_eq!(run(&[], false), None);
    assert_eq!(
        run(&[(0, 4), (0, 5), (0, 7), (0, 8)], false),
        Some((0, 4, 2))
    );
    assert_eq!(run(&[(0, 4), (1, 5)], false), Some((0, 4, 1)));
    // Backwards the run ends at the first wanted.
    assert_eq!(
        run(&[(0, 4), (0, 3), (0, 2), (0, 0)], true),
        Some((0, 2, 3))
    );
    assert_eq!(run(&[(1, 0), (0, 9)], true), Some((1, 0, 1)));
    let on: Vec<_> = (0..3000).map(|page| (0, page)).collect();
    assert_eq!(run(&on, false), Some((0, 0, MOST_ASKED)));
    let back: Vec<_> = (0..3000).rev().map(|page| (0, page)).collect();
    assert_eq!(run(&back, true), Some((0, 3000 - MOST_BACK, MOST_BACK)));
}

#[test]
#[ignore = "slow"]
fn a_term_goes_over_the_kept_texts_a_slice_at_a_time_and_keys_come_between() {
    // Each page is a quarter of a slice.
    const PAGES: usize = 20;
    let line = "a needle ".repeat(SLICE / 4 / 9);
    let text = read(&line);
    let page = |number| Block::PdfPage(PdfPage::new(number, 600.0, 300.0));
    let document = Document::new((1..=PAGES).map(page).collect());
    let mut harness = Harness::new("", (80, 24))
        .caps(Capabilities::kitty_with_cells(80))
        .document(document)
        .texts(Box::new(move |texts| {
            let read = (0..texts.most).map(|_| Some(Arc::clone(&text))).collect();
            Some(TextsCame {
                from: texts.from,
                read: Ok(read),
            })
        }));
    let progress = |harness: &mut Harness| {
        let search = harness.state().base.search.as_ref().expect("a search");
        search.progress().0
    };
    let wait = |harness: &mut Harness| harness.state().texts_wait();
    harness.keys(b"/absent\r");
    assert_eq!(
        (progress(&mut harness), wait(&mut harness)),
        (0, Some(UNDER_WAY))
    );
    harness.idle();
    let first = progress(&mut harness);
    assert!((1..PAGES / 2).contains(&first), "{first} pages in a slice");
    assert_eq!(wait(&mut harness), Some(BETWEEN_SLICES));
    // A key between two slices is answered.
    harness.keys(b"j");
    assert_eq!(harness.view().top(), 1);
    let second = progress(&mut harness);
    assert!(second > first && second < PAGES, "{second}");
    while progress(&mut harness) < PAGES {
        harness.idle();
    }
    assert_eq!(wait(&mut harness), None);
    // A long term takes more time for each byte, so its slices are shorter: a
    // page in that of the key and one in that of the poll after it.
    let long = format!("/{}\r", "x".repeat(640));
    harness.keys(long.as_bytes());
    assert_eq!(progress(&mut harness), 2);
}

#[test]
fn a_pdf_that_still_opens_does_not_shorten_the_wait() {
    let page = |number| Block::PdfPage(PdfPage::new(number, 600.0, 300.0));
    let mut opening = Document::new(Vec::new());
    opening.opening = true;
    let file = |name: &str, document: Document| File {
        name: name.to_owned(),
        document: document.into(),
    };
    let files = vec![
        file("a.pdf", Document::new(vec![page(1)])),
        file("b.pdf", opening),
    ];
    let mut harness = Harness::new("", (80, 24))
        .caps(Capabilities::kitty_with_cells(80))
        .stream(files)
        .texts(Box::new(|texts| {
            Some(TextsCame {
                from: texts.from,
                read: Ok(vec![Some(read("a needle"))]),
            })
        }));
    harness.keys(b"/absent\r");
    // A page of the first file is on its way.
    assert_eq!(harness.state().texts_wait(), Some(UNDER_WAY));
    harness.idle();
    let search = harness.state().base.search.as_ref().expect("a search");
    assert!(search.is_reading(), "the second file is waited for");
    assert_eq!(harness.state().texts_wait(), None);
}
