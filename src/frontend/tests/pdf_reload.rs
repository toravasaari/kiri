//! A PDF read again: `r` ends the handle's worker and opens the file once
//! more through the handle, the pager goes on with the document it has until
//! the open answers, and then shows the pages of the new version. The fake
//! worker answers its first open as three pages and each later one as its
//! script says.

use std::time::Duration;

use super::pdf::{drawn_in, drawn_width, drawn_width_in};
use super::pdf_resize::{REST, ROWS};
use super::{on_kitty, paged};
use crate::frontend::sim::{NO_OUTLINE, Sim, drawing, pages_answer, plain, requests};
use crate::images::{ImageError, Source};
use crate::present::seen::Seen;
use crate::session::settings::{Follow, FollowJump, InitialLoad};
use crate::testing::Scratch;
use crate::typeset::images::ImageKey;

const THREE_PAGES: &[u8] = include_bytes!("../../../tests/fixtures/pdf/three-pages.pdf");

/// The sizes of the first open: the pages of the fixture.
const FIRST: [(f32, f32); 3] = [(595.0, 842.0), (842.0, 595.0), (300.0, 1200.0)];

/// A fake worker whose first open answers `FIRST` and each later open
/// does `later`, a shell command that answers.
fn reopening(dir: &Scratch, later: &str) -> String {
    let counter = format!("{}/opens", dir.display());
    format!(
        "n=$(cat '{counter}' 2>/dev/null || echo 0); echo $((n + 1)) > '{counter}'; \
         if [ $n = 0 ]; then {first}; else {later}; fi; {requests}",
        requests = requests(NO_OUTLINE, ":"),
        first = pages_answer(&FIRST),
    )
}

/// The PDF on a window of 40 columns, which the first open's three pages
/// are drawn in, and which `r` reads again after the file was written.
fn shown_twice(worker: &str) -> Sim {
    shown_twice_slowly(worker, [Duration::ZERO; 3])
}

/// [`shown_twice`], the pages of the first open coming `after` they started.
fn shown_twice_slowly(worker: &str, after: [Duration; 3]) -> Sim {
    let mut sim = paged(on_kitty(40), InitialLoad::Wait)
        .file_of("three-pages.pdf", THREE_PAGES)
        .worker(worker)
        .write(50, "three-pages.pdf", "%PDF-1.4 written again");
    for (at, size) in FIRST.into_iter().enumerate() {
        let width = drawn_width(size);
        let pixel = image::Rgba([0, 0, 255, 255]);
        let picture = Source::Raster((image::RgbaImage::from_pixel(width, 8, pixel)).into());
        sim = sim.loads_page(at + 1, width, after[at], Ok(picture));
    }
    sim
}

#[test]
fn a_pdf_read_again_shows_the_pages_of_the_new_version() {
    let dir = Scratch::new("pdf-reload");
    // The new version has one page, which fails to draw, so that the page's
    // place tells that it was asked for again and not kept from the old one.
    let worker = reopening(&dir, &pages_answer(&[(200.0, 20.0)]));
    let width = drawn_width((200.0, 20.0));
    let error = ImageError::Page("new version".into());
    let ran = shown_twice(&worker)
        .loads_page(1, width, Duration::ZERO, Err(error))
        .keys(100, "r")
        .keys(1000, "q")
        .kiri(&["three-pages.pdf"]);
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    // The page that failed is told once the pager closes.
    assert_eq!(ran.err, "kiri: page 1: new version\n");
    let screens: Vec<String> = ran.shown().iter().map(|seen| seen.text()).collect();
    let last = screens.last().expect("a frame");
    assert!(last.contains("page 1: new version"), "{screens:?}");
    assert!(last.contains("reloaded"), "{screens:?}");
    // Only one page: the second of the old version is gone.
    assert!(!last.contains("page 2"), "{screens:?}");
}

#[test]
fn a_pdf_that_cannot_be_opened_when_read_again_keeps_the_pages_and_says_why() {
    let dir = Scratch::new("pdf-reload-failed");
    let later = "printf 'ERROR 18\\nthe PDF is damaged'";
    let ran = shown_twice(&reopening(&dir, later))
        .keys(100, "r")
        .keys(1000, "q")
        .kiri(&["three-pages.pdf"])
        .quiet();
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    let screens: Vec<String> = ran.shown().iter().map(|seen| seen.text()).collect();
    let last = screens.last().expect("a frame");
    assert!(last.contains("the PDF is damaged"), "{screens:?}");
    // The pictures of the old version are still there: the two pages in view
    // were sent, and no page was asked for again.
    assert_eq!(ran.out.matches("\x1b_Ga=T,").count(), 2, "{:?}", ran.out);
}

#[test]
fn a_page_that_loads_when_the_reopen_fails_is_asked_for_again_and_tells_why() {
    let dir = Scratch::new("pdf-reload-failed-loading");
    let later = "printf 'ERROR 18\\nthe PDF is damaged'";
    // Page 2 is still loading when `r` reads the file again, and the worker
    // that draws it is ended by the reload: its load must not stay under
    // way, or its box never gets its picture or its error.
    let after = [Duration::ZERO, Duration::from_secs(10), Duration::ZERO];
    let width = drawn_width(FIRST[1]);
    let error = ImageError::Page("damaged now".into());
    let ran = shown_twice_slowly(&reopening(&dir, later), after)
        .loads_page(2, width, Duration::ZERO, Err(error))
        .keys(100, "r")
        .keys(1000, "q")
        .kiri(&["three-pages.pdf"]);
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    let screens: Vec<String> = ran.shown().iter().map(|seen| seen.text()).collect();
    let last = screens.last().expect("a frame");
    assert!(last.contains("the PDF is damaged"), "{screens:?}");
    assert!(last.contains("page 2: damaged now"), "{screens:?}");
}

#[test]
fn a_followed_pdf_that_is_still_written_is_read_only_once_it_stays_the_same() {
    let dir = Scratch::new("pdf-reload-written");
    let worker = reopening(&dir, &pages_answer(&FIRST));
    let mut sim = shown_twice(&worker).follow(Follow::On, FollowJump::First);
    // Written every 100 ms for two seconds: longer than a document that is
    // being written is left unread.
    for at in 1..=20 {
        let written = format!("%PDF-1.4 {}", "x".repeat(at));
        sim = sim.write(at as u64 * 100, "three-pages.pdf", &written);
    }
    let ran = sim.keys(4000, "q").kiri(&["three-pages.pdf"]).quiet();
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    let opens = std::fs::read_to_string(format!("{}/opens", dir.display())).unwrap();
    assert_eq!(opens.trim(), "2", "the first open and one reload");
}

#[test]
fn a_pdf_from_standard_input_has_nothing_to_reload() {
    let ran = paged(on_kitty(40), InitialLoad::Wait)
        .stdin_bytes(THREE_PAGES)
        .keys(100, "r")
        .keys(1000, "q")
        .kiri(&["-"])
        .quiet();
    let last = ran
        .shown()
        .last()
        .map(|seen| seen.text())
        .unwrap_or_default();
    assert!(last.contains("nothing to reload"), "{last}");
}

#[test]
fn a_pdf_read_again_while_the_pages_wait_for_the_window_to_rest_leaves_the_end_where_it_was() {
    let dir = Scratch::new("pdf-reload-settling");
    // The new version is the same three pages. The window narrows at 100 ms
    // and the file is read again at 250 ms, before the pages were asked for.
    // The reload neither lengthens nor shortens the hold, which ends `REST`
    // after the resize: the pages are asked for then, or in the first turn
    // after it that no other end of the layout takes.
    let worker = reopening(&dir, &pages_answer(&FIRST));
    let sim = drawn_in(shown_twice(&worker), 30, [Duration::ZERO; 3]);
    let ran = sim
        .resize(100, 30, ROWS)
        .keys(250, "r")
        .keys(2000, "q")
        .kiri(&["three-pages.pdf"])
        .quiet();
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    // Not the three pages at the width they were first drawn at.
    let first: Vec<u32> = FIRST.into_iter().map(drawn_width).collect();
    let asked = (ran.requested.iter())
        .filter(|(key, _)| matches!(key, ImageKey::Page { width, .. } if !first.contains(width)));
    let times: Vec<_> = asked.map(|(_, at)| *at).collect();
    assert!(!times.is_empty(), "{:?}", ran.requested);
    let rest = Duration::from_millis(100) + REST;
    let late = rest + Duration::from_millis(100);
    assert!(
        times.iter().all(|at| *at >= rest && *at < late),
        "{times:?}, rest at {rest:?}"
    );
}

#[test]
fn a_pdf_read_again_while_the_reader_scrolls_in_the_hold_is_asked_for_at_its_end() {
    let dir = Scratch::new("pdf-reload-scrolling");
    // The window narrows at 100 ms, the reader scrolls a line every 100 ms
    // for a second, and the file is read again at 250 ms: the pages are
    // asked for `REST` after the resize, at the width of the window, and
    // not when the scrolling stops.
    let worker = reopening(&dir, &pages_answer(&FIRST));
    let mut sim = drawn_in(shown_twice(&worker), 30, [Duration::ZERO; 3]);
    for at in (150..=1150).step_by(100) {
        sim = sim.keys(at, "j");
    }
    let ran = sim
        .resize(100, 30, ROWS)
        .keys(250, "r")
        .keys(2000, "q")
        .kiri(&["three-pages.pdf"])
        .quiet();
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    let width = drawn_width_in(FIRST[0], 30);
    let asked = (ran.requested.iter())
        .find(|(key, _)| matches!(key, ImageKey::Page { number: 1, width: w, .. } if *w == width));
    let (_, at) = asked.unwrap_or_else(|| panic!("{:?}", ran.requested));
    let rest = Duration::from_millis(100) + REST;
    assert!(
        *at >= rest && *at < rest + Duration::from_millis(100),
        "{at:?}, rest at {rest:?}"
    );
}

#[test]
fn a_pdf_read_again_shows_no_picture_for_a_page_while_the_new_one_is_drawn() {
    let dir = Scratch::new("pdf-reload-stand-in");
    // The new version is the same three pages, which take 5 s to draw. A page
    // of the old version is not kept in the new one's place, dimmed or
    // plain: no picture is sent after the first two (the pages in view), so
    // a reload has no stand-in picture, unlike a new width.
    let worker = reopening(&dir, &pages_answer(&FIRST));
    let sim = drawn_in(shown_twice(&worker), 40, [Duration::from_secs(5); 3]);
    let ran = sim
        .keys(100, "r")
        .keys(2000, "q")
        .kiri(&["three-pages.pdf"])
        .quiet();
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    let last = ran
        .shown()
        .last()
        .map(|seen| seen.text())
        .unwrap_or_default();
    assert!(last.contains("reloaded"), "{last}");
    assert_eq!(ran.out.matches("\x1b_Ga=T,").count(), 2, "{:?}", ran.out);
}

#[test]
fn a_page_that_loads_when_the_pdf_is_read_again_is_asked_for_once_after_it() {
    let dir = Scratch::new("pdf-reload-asked-once");
    // Page 2 is still loading at `r`, which stops it. Asked for again before
    // the open has answered, it would be drawn for nothing: the answer asks
    // for every page of the new version.
    let worker = reopening(&dir, &pages_answer(&FIRST));
    let after = [Duration::ZERO, Duration::from_secs(10), Duration::ZERO];
    let ran = shown_twice_slowly(&worker, after)
        .keys(100, "r")
        .keys(1000, "q")
        .kiri(&["three-pages.pdf"])
        .quiet();
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    let asked = |page: usize| {
        let of_page = (ran.requested.iter()).filter(|(key, at)| {
            matches!(key, ImageKey::Page { number, .. } if *number == page)
                && *at >= Duration::from_millis(100)
        });
        of_page.count()
    };
    assert_eq!((asked(1), asked(2)), (1, 1), "{:?}", ran.requested);
}

/// The last screen of [`frames_by`].
fn drawn_by(name: &str, workers: &[String; 2], keys: &[&'static str]) -> String {
    let frames = frames_by(name, workers, keys);
    frames.last().expect("a frame").text()
}

/// The screens of the PDF whose pages the workers draw, the first one
/// started doing `first` and each later one `later`, as `keys` are typed,
/// half a second apart.
fn frames_by(name: &str, [first, later]: &[String; 2], keys: &[&'static str]) -> Vec<Seen> {
    let dir = Scratch::new(name);
    let counter = format!("{}/runs", dir.display());
    let worker = format!(
        "n=$(cat '{counter}' 2>/dev/null || echo 0); echo $((n + 1)) > '{counter}'\n\
         if [ $n = 0 ]; then {first}\nelse {later}\nfi"
    );
    let mut sim = paged(Sim::new(100, 20), InitialLoad::Wait)
        .caps(crate::typeset::caps::Capabilities::kitty(100))
        .file_of("three-pages.pdf", THREE_PAGES)
        .worker(&worker)
        .pages_from_the_worker()
        .write(50, "three-pages.pdf", "%PDF-1.4 written again");
    let times = (1u64..).map(|at| 500 * at);
    for (at, &key) in times.zip(keys.iter().chain(&["q"])) {
        sim = sim.keys(at, key);
    }
    let ran = sim.kiri(&["three-pages.pdf"]);
    assert!(matches!(ran.result, Some(Ok(()))), "{:?}", ran.result);
    ran.shown().to_vec()
}

/// Three pages small enough that all are drawn at once.
const SMALL: [(f32, f32); 3] = [(600.0, 60.0); 3];

/// What a page says of a file that is not the one listed.
const CHANGED: &str = "the file changed, reload";

#[test]
fn a_page_drawn_after_a_new_version_of_no_pages_was_refused_says_the_file_changed() {
    // The zoom asks for the pages again, of a worker that has the new file.
    let workers = [drawing(&SMALL, ""), drawing(&[], "")];
    let screen = drawn_by("pdf-reload-empty", &workers, &["r"]);
    assert!(screen.contains("the PDF has no pages"), "{screen}");
    let screen = drawn_by("pdf-reload-empty-zoom", &workers, &["r", "z"]);
    assert!(screen.contains(&format!("page 1: {CHANGED}")), "{screen}");
}

#[test]
fn the_pages_of_a_new_version_that_is_shown_are_drawn() {
    let workers = [drawing(&SMALL, ""), drawing(&SMALL[..2], "")];
    let screen = drawn_by("pdf-reload-drawn", &workers, &["r", "z"]);
    assert!(screen.contains("1/2"), "{screen}");
    assert!(!screen.contains(CHANGED), "{screen}");
}

#[test]
fn a_new_version_with_no_link_on_a_page_shows_none_of_the_old_ones() {
    // The first version has a link over the whole of page 1.
    let line = "- 1 0 0 600 60 address https://kiri.example/";
    let linked = format!(
        "if [ $number = 1 ]; then printf 'LINKS {} 1\\n{line}\\n'; fi",
        line.len() + 1
    );
    let workers = [drawing(&SMALL, &linked), drawing(&SMALL, "")];
    let frames = frames_by("pdf-reload-links", &workers, &["r"]);
    let has_link = |seen: &Seen| {
        let mut cells = seen.rows.iter().flat_map(|row| &row.cells);
        cells.any(|cell| cell.style.link.is_some())
    };
    assert!(frames.iter().any(has_link), "the old version has its link");
    // From the frame that shows the new version on, also before its pages
    // have come.
    let reloaded = (frames.iter())
        .position(|seen| seen.text().contains("reloaded"))
        .expect("a reload");
    assert!(!frames[reloaded..].iter().any(has_link));
}

/// What kiri shows of the files `names`, the last of them the PDF, whose
/// pages the workers draw: the second page ends the first worker, and the next
/// one finds two pages. In the pager, or printed when `printed`.
fn changed_since(name: &str, names: &[&str], printed: bool) -> String {
    let dir = Scratch::new(name);
    let counter = format!("{}/runs", dir.display());
    let first = drawing(&SMALL, "if [ $number = 2 ]; then kill -SEGV $$; fi");
    let later = drawing(&SMALL[..2], "");
    let worker = format!(
        "n=$(cat '{counter}' 2>/dev/null || echo 0); echo $((n + 1)) > '{counter}'\n\
         if [ $n = 0 ]; then {first}\nelse {later}\nfi"
    );
    let sim = paged(Sim::new(100, 40), InitialLoad::Wait)
        .caps(crate::typeset::caps::Capabilities::kitty(100))
        .file("a.md", "alpha\n")
        .file_of("three-pages.pdf", THREE_PAGES)
        .worker(&worker)
        .pages_from_the_worker();
    let sim = match printed {
        true => sim.settings(|settings| settings.paging = crate::session::settings::Paging::Never),
        false => sim.keys(1000, "q"),
    };
    let ran = sim.kiri(names);
    match printed {
        true => plain(&ran.out),
        false => ran.shown().last().expect("a frame").text(),
    }
}

#[test]
fn a_changed_page_among_files_offers_no_reload_and_one_alone_does() {
    let among = ["a.md", "three-pages.pdf"];
    let alone = ["three-pages.pdf"];
    for printed in [false, true] {
        let text = changed_since("pdf-changed-among", &among, printed);
        assert!(
            text.contains("page 3: the file changed"),
            "{printed}: {text}"
        );
        assert!(!text.contains("reload"), "{printed}: {text}");
        let text = changed_since("pdf-changed-alone", &alone, printed);
        assert!(
            text.contains(&format!("page 3: {CHANGED}")),
            "{printed}: {text}"
        );
    }
}

#[test]
fn a_page_of_a_file_that_changed_since_it_was_opened_says_so() {
    // Page 2 ends the first worker; the next one finds two pages.
    let first = drawing(&SMALL, "if [ $number = 2 ]; then kill -SEGV $$; fi");
    let workers = [first, drawing(&SMALL[..2], "")];
    let screen = drawn_by("pdf-changed-since", &workers, &[]);
    assert!(screen.contains(&format!("page 3: {CHANGED}")), "{screen}");
}
