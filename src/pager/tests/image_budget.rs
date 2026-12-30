//! The budget of decoded pictures: a document of large photos, scrolled
//! through, jumped about in or covered by a second one, holds no more of
//! them than the budget, or than the pictures in view when those alone are
//! more, and the photos come again near the view.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use super::opening::{BACKSPACE, opens};
use super::*;
use crate::images::Job;
use crate::load::testing::{Arrival, Expecting};
use crate::present::ledger::MEGABYTE;
use crate::session::eviction::Copies;
use crate::typeset::reading::engine::{PictureCache, Weight};

/// A photo of a phone's camera: 57.8 MB decoded, so that 24 of them take
/// about 1.39 GB.
const PHOTO: (u32, u32) = (4845, 2980);

/// A smaller photo, 6.4 MB decoded: two fit a budget of 16 MB.
const SMALL: (u32, u32) = (1600, 1000);

/// The budget of decoded pictures when nothing sets it, in bytes.
const BUDGET: u64 = 256 * MEGABYTE as u64;

/// A document of `count` photos, `p01.png` on, each after a line of text,
/// with a link to `link` at its top when it is given.
fn photos(count: usize, link: Option<&str>) -> Document {
    let mut source = link.map_or(String::new(), |link| format!("[more]({link})\n\n"));
    for n in 1..=count {
        source.push_str(&format!("Photo {n}\n\n![photo {n}](p{n:02}.png)\n\n"));
    }
    crate::typeset::parse::parse(&source)
}

/// The loads of a run: each load that started comes at a read that
/// `brings` says, as a photo of `size` pixels, or its size for a measure;
/// each start is counted with the read it was seen at, the decodes apart
/// from the measures, and each load stopped before it came.
#[derive(Clone)]
struct Camera {
    size: (u32, u32),
    runner: Expecting,
    brings: Rc<dyn Fn(usize) -> bool>,
    starts: Rc<RefCell<Vec<(usize, ImageKey)>>>,
    measures: Rc<RefCell<Vec<(usize, ImageKey)>>>,
    stopped: Rc<RefCell<Vec<(usize, ImageKey)>>>,
    /// Whether the first photo comes as an animation of three frames.
    clip: Cell<bool>,
    /// A photo, by the name of its file, whose decode comes no earlier than
    /// the read numbered so.
    late: RefCell<Option<(String, usize)>>,
    /// The loads started and not come.
    running: Rc<RefCell<Vec<(ImageKey, Arrival)>>>,
}

impl Camera {
    fn new(size: (u32, u32), brings: impl Fn(usize) -> bool + 'static) -> Self {
        Camera {
            size,
            runner: Expecting::default(),
            brings: Rc::new(brings),
            starts: Rc::default(),
            measures: Rc::default(),
            stopped: Rc::default(),
            running: Rc::default(),
            clip: Cell::new(false),
            late: RefCell::default(),
        }
    }

    /// At the read numbered `read`: notes the loads that started and those
    /// that were stopped, and brings those running when it is to.
    fn develop(&self, read: usize) {
        let mut running = self.running.borrow_mut();
        for (key, arrival) in self.runner.0.borrow_mut().drain(..) {
            let starts = match arrival.measures() {
                true => &self.measures,
                false => &self.starts,
            };
            starts.borrow_mut().push((read, key.clone()));
            running.push((key, arrival));
        }
        let (stopped, going): (Vec<_>, Vec<_>) =
            (running.drain(..)).partition(|(_, a)| a.stopped());
        let stopped = stopped.into_iter().map(|(key, _)| (read, key));
        self.stopped.borrow_mut().extend(stopped);
        if !(self.brings)(read) {
            *running = going;
            return;
        }
        for (key, arrival) in going {
            let late = self.late.borrow();
            let early = |(name, at): &(String, usize)| key.to_string() == *name && read < *at;
            if !arrival.measures() && late.as_ref().is_some_and(early) {
                running.push((key, arrival));
                continue;
            }
            let (width, height) = self.size;
            let pixels = image::RgbaImage::from_pixel(width, height, image::Rgba([90; 4]));
            if self.clip.get() && key.to_string() == "p01.png" {
                let frame = crate::typeset::images::animation::Frame {
                    image: pixels,
                    gap: std::time::Duration::from_millis(100),
                };
                let clip = crate::typeset::images::animation::Animation {
                    frames: vec![frame; 3],
                    plays: crate::typeset::images::animation::Plays::Forever,
                    over_budget: false,
                };
                arrival.come(Ok(crate::images::Source::Animated(std::sync::Arc::new(
                    clip,
                ))));
                continue;
            }
            arrival.come(Ok(crate::images::Source::Raster((pixels).into())));
        }
    }
}

/// The planner of a run: the photos each document shows, as files to
/// decode, keyed with the number of the document.
fn planner<'a>() -> Planner<'a> {
    Box::new(|planned, _, _, _| match planned.content {
        Content::Document(document) => (crate::typeset::images::plan::shown_urls(document)
            .into_iter())
        .map(|url| Job {
            key: ImageKey::from(url).in_document(planned.first),
            ..Job::image(url, Path::new("/photos"))
        })
        .collect(),
        Content::Files(_) => Vec::new(),
    })
}

/// A run of a document of photos.
struct Photos<'a> {
    base: Document,
    size: (u32, u32),
    /// The bytes of decoded pictures to keep, when not the default.
    budget: Option<u64>,
    keys: Vec<&'a [u8]>,
    /// The window's sizes after the reads, one a read, as `Fake` has them.
    sizes: Vec<WindowSize>,
    reading: bool,
    /// Whether the terminal draws sixels, not kitty's placements.
    sixel: bool,
    /// What a link opens.
    opens: Option<Document>,
    /// Whether every photo was decoded before the pager opened, as kiri's
    /// wait for a document's images leaves them.
    held: bool,
    /// Whether the first photo is an animation.
    clip: bool,
    /// A photo whose decode comes no earlier than a read, as `Camera` has it.
    late: Option<(String, usize)>,
}

impl<'a> Photos<'a> {
    fn new(base: Document, size: (u32, u32), keys: Vec<&'a [u8]>) -> Self {
        Photos {
            base,
            size,
            budget: None,
            keys,
            sizes: Vec::new(),
            reading: false,
            sixel: false,
            opens: None,
            held: false,
            clip: false,
            late: None,
        }
    }

    /// Runs it in a window of 80 × 24 cells of 10 × 20 pixels on kitty,
    /// with the loads that start coming at the reads that `brings` says.
    fn run(self, brings: impl Fn(usize) -> bool + 'static) -> Run {
        let camera = Camera::new(self.size, brings);
        camera.clip.set(self.clip);
        *camera.late.borrow_mut() = self.late;
        let mut terminal = Fake::new(80, 24, &self.keys);
        terminal.sizes.extend(self.sizes);
        let developing = camera.clone();
        let scaled: Rc<RefCell<Vec<usize>>> = Rc::default();
        let begun: Rc<RefCell<Vec<usize>>> = Rc::default();
        let counting = ((scaled.clone(), begun.clone()), self.reading);
        // The pictures scaled and the layouts begun so far, as reading mode's
        // cache has counted them, at each read; the cache is made below.
        let cache: Rc<RefCell<Option<Rc<RefCell<PictureCache>>>>> = Rc::default();
        let looking = cache.clone();
        terminal.hook = Some(Box::new(move |read| {
            developing.develop(read);
            if let ((scaled, begun), true) = &counting {
                let looking = looking.borrow();
                let count = |of: fn(&PictureCache) -> usize| {
                    (looking.as_ref()).map_or(0, |cache| of(&cache.borrow()))
                };
                scaled.borrow_mut().push(count(PictureCache::scaled));
                begun.borrow_mut().push(count(PictureCache::begun));
            }
        }));
        let mut inputs = Inputs::new(Capabilities {
            cell_pixels: Some((10, 20)),
            ..Capabilities::kitty(80)
        });
        if self.sixel {
            inputs.caps = Capabilities {
                cell_pixels: Some((10, 20)),
                hyperlinks: true,
                background: Some(crate::typeset::color::Color::Rgb(16, 16, 16)),
                ..Capabilities::sixel(80)
            };
        }
        if self.reading {
            let reading = crate::typeset::reading::engine::Reading::fixture();
            *cache.borrow_mut() = Some(reading.pictures.clone());
            inputs.reading = Some(reading);
        }
        // Each photo counts three rows until it starts loading, as the
        // frontend has it.
        for url in crate::typeset::images::plan::shown_urls(&self.base) {
            let rows = crate::images::Placeholder::Rows(3);
            inputs.images.wait(ImageKey::from(url), rows);
            if self.held {
                let (width, height) = self.size;
                let pixels = image::RgbaImage::from_pixel(width, height, image::Rgba([90; 4]));
                let source = crate::images::Source::Raster((pixels).into());
                inputs.images.insert(ImageKey::from(url), Ok(source));
            }
        }
        let mut then = opens(self.opens);
        let options = Options {
            files: Some(&mut then),
            planner: Some(planner()),
            ..Options::new(SearchCase::Smart)
        };
        let options = match self.budget {
            Some(budget) => Options {
                image_budget: usize::try_from(budget).expect("a budget in memory"),
                ..options
            },
            None => options,
        };
        let mut loads = Loads::with(Box::new(camera.runner.clone()));
        let session = session_for(&options);
        let mut driver = Driver::new(
            Content::Document(&self.base),
            None,
            session,
            &mut inputs,
            options,
            &mut loads,
            &mut terminal,
        );
        while driver.round().unwrap() {}
        drop(driver);
        loads.halt();
        Run {
            seen: terminal.seen().to_vec(),
            held: terminal.held.iter().map(|(_, held)| *held).collect(),
            reads: terminal.held.iter().map(|(reads, _)| *reads).collect(),
            starts: camera.starts.borrow().clone(),
            measures: camera.measures.borrow().clone(),
            stopped: camera.stopped.borrow().clone(),
            out: String::from_utf8_lossy(&terminal.out).into_owned(),
            updates: terminal.updates(),
            scaled: scaled.borrow().clone(),
            begun: begun.borrow().clone(),
            copies: terminal.copied.clone(),
        }
    }
}

/// Every read brings the loads that started.
fn always(_: usize) -> bool {
    true
}

/// What a run shows and holds: the screen and the bytes of pictures held
/// after each frame, and the loads started and stopped, with the reads they
/// were seen at.
struct Run {
    seen: Vec<Seen>,
    held: Vec<u64>,
    /// How many reads there had been before each frame.
    reads: Vec<usize>,
    /// The decodes started.
    starts: Vec<(usize, ImageKey)>,
    /// The measures started.
    measures: Vec<(usize, ImageKey)>,
    stopped: Vec<(usize, ImageKey)>,
    /// All that was written.
    out: String,
    /// The synchronized update of each frame.
    updates: Vec<String>,
    /// In reading mode, how many pictures its cache had scaled at each read.
    scaled: Vec<usize>,
    /// In reading mode, how many layouts had begun at each read.
    begun: Vec<usize>,
    /// Reading mode's copies after each frame.
    copies: Vec<Copies>,
}

impl Run {
    /// The loads seen started at the reads `reads`, with their documents.
    fn started_in(&self, reads: Range<usize>) -> Vec<(usize, String)> {
        (self.starts.iter())
            .filter(|(at, _)| reads.contains(at))
            .map(|(_, key)| (key.document(), key.to_string()))
            .collect()
    }
}

/// Asserts that each of the `count` photos of `run` was measured once and
/// decoded at least once.
fn measured_once_and_all_decoded(run: &Run, count: usize) {
    let measured: std::collections::HashSet<_> = run.measures.iter().map(|(_, key)| key).collect();
    assert_eq!(
        (run.measures.len(), measured.len()),
        (count, count),
        "{:?}",
        run.measures
    );
    let decoded: std::collections::HashSet<_> = run.starts.iter().map(|(_, key)| key).collect();
    assert_eq!(decoded.len(), count, "{:?}", run.starts);
}

/// The photos `seen` shows, each once, by the stem of their file, with
/// whether each is drawn or a box stands in for it.
fn shown(seen: &Seen) -> Vec<(String, bool)> {
    let text = seen.text();
    let mut found: Vec<(String, bool)> = (text.split('⟦').skip(1))
        .filter_map(|marker| {
            let marker = marker.split('⟧').next()?;
            let name = marker.split(' ').next()?;
            name.starts_with('p')
                .then(|| (name.to_owned(), !marker.ends_with("dimmed")))
        })
        .collect();
    found.sort();
    found.dedup_by(|one, other| one.0 == other.0);
    found
}

/// The photos `seen` shows, each once.
fn in_view(seen: &Seen) -> Vec<String> {
    shown(seen).into_iter().map(|(name, _)| name).collect()
}

/// Asserts that after each frame of `run` the store held at most `budget`
/// bytes, or the bytes of the photos of `photo` bytes in view when those
/// alone are more.
fn within(run: &Run, budget: u64, photo: u64) {
    assert_eq!(run.held.len(), run.seen.len(), "a reading a frame");
    assert!(!run.held.is_empty(), "frames were drawn");
    for (frame, (held, seen)) in run.held.iter().zip(&run.seen).enumerate() {
        let shown = in_view(seen).len() as u64 * photo;
        assert!(
            *held <= budget.max(shown),
            "frame {frame}: {held} bytes held, over the budget of {budget} and the {shown} \
             of the photos in view {:?}",
            in_view(seen)
        );
    }
}

/// The bytes of a photo of `size` pixels.
fn bytes_of((width, height): (u32, u32)) -> u64 {
    u64::from(width) * u64::from(height) * 4
}

/// `step` `steps` times, with two reads after each for the loads to come,
/// after two reads at the start, and then `q`.
fn stepping(step: &[u8], steps: usize) -> Vec<&[u8]> {
    let mut keys: Vec<&[u8]> = vec![b"", b""];
    for _ in 0..steps {
        keys.extend([step, b"", b""]);
    }
    keys.push(b"q");
    keys
}

#[test]
#[ignore = "slow"]
fn scrolling_through_24_large_photos_holds_no_more_than_the_budget() {
    let run = Photos::new(photos(24, None), PHOTO, stepping(b" ", 30)).run(always);
    within(&run, BUDGET, bytes_of(PHOTO));
    // Each photo is measured when the document opens, and decoded as the
    // view comes near it.
    measured_once_and_all_decoded(&run, 24);
}

#[test]
#[ignore = "slow"]
fn jumping_between_the_two_ends_of_24_large_photos_holds_no_more_than_the_budget() {
    let mut keys: Vec<&[u8]> = vec![b"", b""];
    for _ in 0..3 {
        keys.extend([b"G".as_slice(), b"", b"", b"g", b"", b""]);
    }
    keys.push(b"q");
    let run = Photos::new(photos(24, None), PHOTO, keys).run(always);
    within(&run, BUDGET, bytes_of(PHOTO));
    // Each end is drawn whole once its photos came.
    let last = run.seen.last().expect("a frame");
    assert!(
        shown(last).iter().all(|(_, drawn)| *drawn),
        "{:?}",
        shown(last)
    );
}

#[test]
#[ignore = "slow"]
fn a_second_document_of_photos_over_the_first_holds_no_more_than_the_budget() {
    let mut keys: Vec<&[u8]> = vec![b"", b"", b" ", b"", b"", b"g", b"\t", b"\r", b"", b""];
    keys.extend([b" ".as_slice(), b"", b"", b" ", b"", b""]);
    keys.extend([BACKSPACE, b"", b"", b" ", b"", b"", b"q"]);
    let mut photos = Photos::new(photos(24, Some("more.md")), PHOTO, keys);
    photos.opens = Some(self::photos(24, None));
    let run = photos.run(always);
    within(&run, BUDGET, bytes_of(PHOTO));
}

#[test]
#[ignore = "slow"]
fn a_view_that_closes_has_its_copies_forgotten() {
    // The second document's photos are scaled while it is on top; going back
    // closes it, and its copies go with it, though the budget has room.
    let mut keys: Vec<&[u8]> = vec![b"", b"", b" ", b"", b"", b"g", b"\t", b"\r", b"", b""];
    keys.extend([b" ".as_slice(), b"", b"", b" ", b"", b""]);
    keys.extend([BACKSPACE, b"", b"", b" ", b"", b"", b"q"]);
    let mut photos = Photos::new(photos(24, Some("more.md")), SMALL, keys);
    photos.opens = Some(self::photos(24, None));
    photos.reading = true;
    let run = photos.run(always);
    let of_second = |copies: &Copies| copies.weights.iter().any(|copy| copy.key.0.document() == 1);
    assert!(run.copies.iter().any(of_second), "the second one's copies");
    let last = run.copies.last().expect("a frame");
    assert!(!of_second(last), "{last:?}");
    assert!(!last.weights.is_empty(), "the first one's copies stay");
}

#[test]
#[ignore = "slow"]
fn with_a_small_budget_no_photo_loads_twice_while_the_view_stays_still() {
    let keys = stepping(b"d", 60);
    let mut photos = Photos::new(photos(24, None), SMALL, keys.clone());
    photos.budget = Some(16 * MEGABYTE as u64);
    let run = photos.run(always);
    within(&run, 16 * MEGABYTE as u64, bytes_of(SMALL));
    // The view moves at the reads that give a key, and stays still between
    // them: what starts while it is still starts once.
    let moves = |read: usize| keys[..read].iter().filter(|keys| !keys.is_empty()).count();
    let mut seen = std::collections::HashSet::new();
    for (read, key) in &run.starts {
        assert!(
            seen.insert((moves(*read), key.clone())),
            "{key} loaded twice while the view stayed still, at read {read}: {:?}",
            run.starts
        );
    }
    // The photos came on the way down, and the last is drawn.
    measured_once_and_all_decoded(&run, 24);
    let last = run.seen.last().expect("a frame");
    assert!(
        shown(last)
            .iter()
            .any(|(name, drawn)| name == "p24" && *drawn),
        "{:?}",
        shown(last)
    );
}

#[test]
#[ignore = "slow"]
fn photos_decoded_before_the_pager_opened_are_let_go_of_past_the_budget() {
    // Nothing arrives to end the first round: the reader only looks, and
    // then scrolls.
    let mut keys: Vec<&[u8]> = vec![b""; 4];
    keys.extend(stepping(b"d", 6));
    let mut photos = Photos::new(photos(24, None), SMALL, keys);
    photos.budget = Some(16 * MEGABYTE as u64);
    photos.held = true;
    let run = photos.run(always);
    // The first frame is drawn before a view has a note of its pictures,
    // so it holds them all; the frames after it keep to the budget.
    assert_eq!(run.held[0], 24 * bytes_of(SMALL));
    let after = Run {
        seen: run.seen[1..].to_vec(),
        held: run.held[1..].to_vec(),
        reads: run.reads[1..].to_vec(),
        starts: run.starts.clone(),
        measures: run.measures.clone(),
        stopped: run.stopped.clone(),
        out: String::new(),
        copies: Vec::new(),
        updates: Vec::new(),
        scaled: Vec::new(),
        begun: Vec::new(),
    };
    within(&after, 16 * MEGABYTE as u64, bytes_of(SMALL));
}

#[test]
#[ignore = "slow"]
fn the_loads_of_what_is_wanted_carry_on_until_they_come_and_stop_when_not_wanted() {
    // A budget of 16 MB holds two photos: those at the end, let go of when
    // the document opened, load again when the view jumps there.
    let keys: Vec<&[u8]> = vec![b"", b"", b"G", b"", b"", b"", b"g", b"", b"", b"q"];
    let mut photos = Photos::new(photos(24, None), SMALL, keys);
    photos.budget = Some(16 * MEGABYTE as u64);
    // The loads come at the second and third reads only, the measures and
    // then the decodes of the photos at the top: those started after them
    // run on.
    let run = photos.run(|read| read == 1 || read == 2);
    let jumped = run.started_in(3..4);
    assert!(!jumped.is_empty(), "the end loads again: {:?}", run.starts);
    assert!(
        jumped.iter().all(|(_, key)| key.as_str() >= "p20"),
        "{jumped:?}"
    );
    // While the view stays at the end the poll keeps them: none starts
    // again, and none stops.
    assert_eq!(run.started_in(4..7), [], "{:?}", run.starts);
    let stopped_early: Vec<_> = (run.stopped.iter()).filter(|(at, _)| *at < 7).collect();
    assert_eq!(stopped_early, [] as [&(usize, ImageKey); 0]);
    // Back at the top, they are no longer wanted, and stop.
    let stopped: Vec<String> = (run.stopped.iter())
        .filter(|(at, _)| *at >= 7)
        .map(|(_, key)| key.to_string())
        .collect();
    let mut wanted: Vec<String> = jumped.into_iter().map(|(_, key)| key).collect();
    wanted.sort();
    let mut stopped = stopped;
    stopped.sort();
    assert_eq!(stopped, wanted);
}

/// A run that opens a second document of photos over the first from its
/// fourth photo, pages down in it, and goes back, on kitty or `sixel`:
/// with `resize`, the window is narrower from the second page down on.
/// Gives the run, and the numbers of the reads that open and go back.
fn covered(sixel: bool, resize: bool) -> (Run, (usize, usize)) {
    let mut keys: Vec<&[u8]> = vec![b"", b""];
    // To the fourth photo, whose link is the one in view.
    keys.extend([b"/four\r".as_slice(), b"", b"", b"\t"]);
    let open = keys.len();
    keys.extend([b"\r".as_slice(), b"", b"", b" ", b"", b"", b" ", b"", b""]);
    let back = keys.len();
    // Down at once after going back, before any photo can come: the lines
    // there are those of the layout kept while the view was covered.
    keys.extend([BACKSPACE, b" ", b"", b"", b"q"]);
    let mut source = String::new();
    for n in 1..=12 {
        let link = if n == 4 { " [four](more.md)" } else { "" };
        source.push_str(&format!("Photo {n}{link}\n\n![photo {n}](p{n:02}.png)\n\n"));
    }
    let mut photos = Photos::new(crate::typeset::parse::parse(&source), PHOTO, keys);
    photos.opens = Some(self::photos(12, None));
    photos.sixel = sixel;
    if resize {
        photos.sizes = vec![window(80, 24); back - 3];
        photos.sizes.extend(vec![window(60, 24); 8]);
    }
    // Nothing comes once the view is back: what shows then was held.
    (photos.run(move |read| read < back), (open, back))
}

#[test]
#[ignore = "slow"]
fn going_back_draws_the_return_screen_without_a_load() {
    for (sixel, resize) in [(true, false), (false, true)] {
        let case = format!("sixel {sixel}, resize {resize}");
        let (run, (open, back)) = covered(sixel, resize);
        within(&run, BUDGET, bytes_of(PHOTO));
        // The second document's photos pushed the first's out but for the
        // screen it showed when the link was followed.
        let frame_after = |read: usize| {
            (run.reads.iter())
                .position(|reads| *reads > read)
                .expect("a frame after the read")
        };
        let left = &run.seen[frame_after(open) - 1];
        let returned = &run.seen[frame_after(back)];
        assert!(
            !in_view(left).is_empty(),
            "{case}: photos in view when leaving"
        );
        assert_eq!(in_view(returned), in_view(left), "{case}");
        assert!(
            shown(returned).iter().all(|(_, drawn)| *drawn),
            "{case}: {:?}",
            shown(returned)
        );
        // A photo let go of while the view was covered is a box when it
        // comes into view, as the layout kept meanwhile was let go of; the
        // terminal does not draw it from a copy it kept.
        let down = shown(&run.seen[frame_after(back + 1)]);
        let gone: Vec<_> = (down.iter())
            .filter(|(name, _)| !in_view(left).contains(name))
            .collect();
        assert!(!gone.is_empty(), "{case}: {down:?}");
        assert!(gone.iter().all(|(_, drawn)| !drawn), "{case}: {down:?}");
        let loaded_again: Vec<_> = (run.started_in(back..usize::MAX).into_iter())
            .filter(|(document, key)| {
                *document == 0
                    && in_view(left)
                        .iter()
                        .any(|name| key.starts_with(name.as_str()))
            })
            .collect();
        assert_eq!(loaded_again, [], "{case}");
        // The base's other photos were let go of meanwhile.
        let held = (run.reads.iter().zip(&run.held))
            .filter(|(reads, _)| **reads > open && **reads <= back)
            .map(|(_, held)| *held);
        assert!(
            held.max().is_some_and(|held| held > 3 * bytes_of(PHOTO)),
            "{case}"
        );
    }
}

#[test]
#[ignore = "slow"]
fn a_page_laid_out_again_in_the_round_loads_the_pictures_no_copy_holds() {
    // Reading mode lays out only the pages near the view: at the end, those
    // at the top are let go of, and laid out again in the same round when
    // the view comes back to them. The first photo, let go of, is drawn
    // from its copy; the third, never read, loads.
    let keys: Vec<&[u8]> = vec![b"", b"", b"G", b"", b"", b"g", b"", b"", b"q"];
    let mut photos = Photos::new(photos(24, None), SMALL, keys);
    photos.budget = Some(16 * MEGABYTE as u64);
    photos.reading = true;
    // Nothing comes after the jump to the end, so no round ends there: the
    // first photo loads again within the round.
    let run = photos.run(|read| read <= 3);
    let back: Vec<_> = run
        .started_in(6..9)
        .into_iter()
        .map(|(_, key)| key)
        .collect();
    assert!(back.contains(&"p03.png".to_owned()), "{:?}", run.starts);
    assert!(!back.contains(&"p01.png".to_owned()), "{:?}", run.starts);
}

#[test]
fn a_picture_that_comes_far_below_does_not_send_the_parts_in_view_again() {
    // In reading mode a picture that comes anywhere on a page gives the page
    // a new id. The parts in view look the same as before: the update that
    // follows neither deletes nor sends them.
    let mut source = String::from("Photo 1\n\n![photo 1](p01.png)\n\n");
    for n in 1..=80 {
        source.push_str(&format!("Paragraph {n}.\n\n"));
    }
    source.push_str("Photo 2\n\n![photo 2](p02.png)\n");
    let keys: Vec<&[u8]> = vec![b"", b"", b"", b"", b"", b"", b"q"];
    let mut photos = Photos::new(crate::typeset::parse::parse(&source), SMALL, keys);
    photos.reading = true;
    photos.late = Some(("p02.png".to_owned(), 4));
    let run = photos.run(always);
    // The second photo comes at the fourth read, after the first was drawn.
    let after: Vec<&String> = (run.reads.iter().zip(&run.updates))
        .filter(|(reads, _)| **reads >= 4)
        .map(|(_, update)| update)
        .collect();
    assert!(!after.is_empty(), "no frame after the second photo came");
    for update in after {
        assert!(!update.contains("a=d,d=I"), "{update:?}");
        assert!(!update.contains("\x1b_Ga=T,"), "{update:?}");
    }
    for (at, update) in run.updates.iter().enumerate() {
        let (deleted, sent) = deleted_and_sent(update);
        let again: Vec<_> = sent.iter().filter(|id| deleted.contains(id)).collect();
        assert!(again.is_empty(), "update {at} deletes and sends {again:?}");
    }
}

#[test]
#[ignore = "slow"]
fn in_reading_mode_the_photos_on_the_parts_in_view_are_held_past_a_small_budget() {
    // A part of a page is 30 rows, and every picture on a part in view is
    // protected (the ledger `protected-set-coarse`). With these photos four
    // fit on the parts in view, two more than the budget of 16 MB holds, and
    // no more than that are held after any frame, besides the copies a
    // layout holds, which the budget counts and cannot let go of, and the two
    // spare copies a scroll leaves; and the budget is kept to whenever fewer
    // are on them.
    let budget = 16 * MEGABYTE as u64;
    let mut photos = Photos::new(photos(24, None), SMALL, stepping(b"d", 60));
    photos.budget = Some(budget);
    photos.reading = true;
    let run = photos.run(always);
    let most = 4 * bytes_of(SMALL);
    assert_eq!(run.held.len(), run.copies.len(), "a reading a frame");
    for (held, copies) in run.held.iter().zip(&run.copies) {
        // What no layout holds besides the decoded pictures: the two spare
        // copies a scroll leaves, at most.
        let in_use = copies.weights.iter().filter(|copy| copy.in_use);
        let held_by_layouts: u64 = in_use.map(|copy| copy.bytes).sum();
        let largest = copies
            .weights
            .iter()
            .map(|copy| copy.bytes)
            .max()
            .unwrap_or(0);
        assert!(
            *held - held_by_layouts <= most + 2 * largest,
            "{:?}",
            run.held
        );
    }
    assert!(run.held.iter().any(|held| *held > budget), "{:?}", run.held);
    // The pictures come again and go again: the store is not simply full.
    assert!(
        run.held.iter().any(|held| *held <= budget),
        "{:?}",
        run.held
    );
    // The copies are weighed too. The document is laid out whole, so its
    // layout keeps a copy of every photo it has shown: the copies in use grow
    // to the 24 photos. Those no layout holds are let go of as the decoded
    // pictures are, so no more than two are ever spare.
    let spare = |copies: &Copies| copies.weights.iter().filter(|copy| !copy.in_use).count();
    let in_use = |copies: &Copies| copies.weights.iter().filter(|copy| copy.in_use).count();
    let grows = (run.copies.windows(2)).all(|pair| in_use(&pair[0]) <= in_use(&pair[1]));
    assert!(
        grows,
        "{:?}",
        run.copies.iter().map(in_use).collect::<Vec<_>>()
    );
    assert_eq!(run.copies.last().map(in_use), Some(24));
    assert!(run.copies.iter().all(|copies| spare(copies) <= 2));
    measured_once_and_all_decoded(&run, 24);
}

#[test]
#[ignore = "slow"]
fn reading_mode_off_and_back_within_the_budget_finds_the_copies_the_budget_kept() {
    // Turned off, no layout holds a copy, so all are spare; the budget has
    // room for them, and turned on again the layouts find them.
    let keys: Vec<&[u8]> = vec![b"", b"", b"d", b"", b"d", b"", b"M", b"", b"M", b"", b"q"];
    let mut photos = Photos::new(photos(24, None), SMALL, keys);
    photos.reading = true;
    let run = photos.run(always);
    let off = (run.copies.iter().position(|copies| !copies.drawn)).expect("a frame without it");
    let key_set = |copies: &Copies| -> Vec<String> {
        let mut keys: Vec<_> = copies
            .weights
            .iter()
            .map(|copy| format!("{:?}", copy.key))
            .collect();
        keys.sort();
        keys
    };
    let before = &run.copies[off - 1];
    assert!(
        before.weights.iter().any(|copy| copy.in_use),
        "copies were held"
    );
    let kept = &run.copies[off];
    assert!(kept.weights.iter().all(|copy| !copy.in_use), "{kept:?}");
    assert_eq!(key_set(kept), key_set(before), "the budget kept them");
    let back = run.copies.last().expect("a frame");
    assert!(back.drawn);
    assert_eq!(key_set(back), key_set(before), "found again, none made");
    assert!(back.weights.iter().any(|copy| copy.in_use));
    // Nothing was scaled again from the read that turned it off on.
    let turned_off = run.scaled[run.reads[off] - 1];
    assert!(turned_off > 0, "{:?}", run.scaled);
    assert_eq!(run.scaled.last(), Some(&turned_off), "{:?}", run.scaled);
}

#[test]
#[ignore = "slow"]
fn with_reading_mode_off_the_copies_go_before_the_decoded_pictures_over_a_small_budget() {
    // In cells mode nothing draws a copy: over the budget they go first, and
    // the pictures decoded stay.
    let keys: Vec<&[u8]> = vec![
        b"", b"", b"d", b"", b"d", b"", b"M", b"", b"d", b"", b"d", b"", b"q",
    ];
    let mut photos = Photos::new(photos(24, None), SMALL, keys);
    photos.budget = Some(20 * MEGABYTE as u64);
    photos.reading = true;
    let run = photos.run(always);
    let last = run.copies.last().expect("a frame");
    assert!(!last.drawn);
    assert!(last.weights.is_empty(), "the copies went: {last:?}");
    // The three photos held when it was turned off are held still.
    assert_eq!(*run.held.last().unwrap(), 3 * bytes_of(SMALL));
}

#[test]
#[ignore = "slow"]
fn a_photo_let_go_of_and_back_in_view_shows_from_its_scaled_copy_without_a_read() {
    // A budget that holds one photo: at the end the first photos are let go
    // of. Their scaled copies stay in reading mode's cache, so the view that
    // comes back shows them from there: no read, no scaling, no loading box.
    let keys: Vec<&[u8]> = vec![b"", b"", b"G", b"", b"", b"g", b"", b"", b"q"];
    let mut photos = Photos::new(photos(24, None), SMALL, keys);
    photos.budget = Some(8 * MEGABYTE as u64);
    photos.reading = true;
    let run = photos.run(always);
    // The jump back is the sixth read; what follows is the return.
    let back = 6;
    assert!(
        run.reads.iter().any(|reads| *reads >= back),
        "{:?}",
        run.reads
    );
    assert!(
        run.started_in(back..9).is_empty(),
        "read again: {:?}",
        run.starts
    );
    let (before, after) = (run.scaled[back - 1], *run.scaled.last().unwrap());
    assert_eq!(after, before, "scaled again after the return");
    assert!(first_ones_let_go_of(&run, 3..back), "{:?}", run.held);
    // The return sends nothing and shows no loading box.
    let returned = (run.reads.iter().zip(&run.updates)).filter(|(reads, _)| **reads >= back);
    for (_, update) in returned {
        assert!(!update.contains("\x1b_Ga=T,"), "{update:?}");
    }
    let boxed = boxes(&run, back..usize::MAX);
    assert!(
        !boxed.is_empty() && boxed.iter().all(|boxed| !boxed),
        "{boxed:?}"
    );
}

/// A run of the photos in reading mode with a budget that holds one: to the
/// end and back, so that the first photo is let go of and shown from its
/// copy; then the window narrows at the read `RESIZED`, and the copy is of
/// no use; then to the end and back again from the read `AGAIN` on.
fn resized_run() -> Run {
    let keys: Vec<&[u8]> = vec![
        b"", b"", b"G", b"", b"", b"g", b"", b"", b"", b"", b"", b"G", b"", b"", b"g", b"", b"",
        b"q",
    ];
    let mut photos = Photos::new(photos(24, None), SMALL, keys);
    photos.budget = Some(8 * MEGABYTE as u64);
    photos.reading = true;
    photos.sizes = vec![window(80, 24); RESIZED];
    photos.sizes.extend(vec![window(60, 24); 20]);
    photos.run(always)
}

const RESIZED: usize = 7;
const AGAIN: usize = 11;

/// The frames of `run` drawn after the reads `reads`, with whether they
/// show a loading box.
fn boxes(run: &Run, reads: Range<usize>) -> Vec<bool> {
    (run.reads.iter().zip(&run.seen))
        .filter(|(at, _)| reads.contains(*at))
        .map(|(_, seen)| seen.text().contains("⟦loading⟧"))
        .collect()
}

/// Whether the store of `run` held fewer than three photos' pixels after a
/// frame drawn after the reads `reads`: at the end, where two photos are in
/// view, the first ones were let go of.
fn first_ones_let_go_of(run: &Run, reads: Range<usize>) -> bool {
    (run.reads.iter().zip(&run.held))
        .filter(|(at, _)| reads.contains(*at))
        .any(|(_, held)| *held < 3 * bytes_of(SMALL))
}

#[test]
#[ignore = "slow"]
fn a_resize_with_a_photo_let_go_of_in_view_shows_its_box_reads_it_and_then_the_photo() {
    let run = resized_run();
    let read_again = |reads| run.started_in(reads).contains(&(0, "p01.png".to_owned()));
    assert!(
        !read_again(2..RESIZED),
        "shown from its copy: {:?}",
        run.starts
    );
    // Only copies are held when the window narrows.
    let before: Vec<u64> = (run.reads.iter().zip(&run.held))
        .filter(|(at, _)| **at == RESIZED)
        .map(|(_, held)| *held)
        .collect();
    assert!(!before.is_empty(), "a frame at the resize");
    assert!(
        before.iter().all(|held| *held < bytes_of(SMALL)),
        "{before:?}"
    );
    // The copy is of another size: a box, a read, and the photo.
    let after = boxes(&run, RESIZED + 1..AGAIN);
    assert_eq!(after.first(), Some(&true), "{after:?}");
    assert_eq!(after.last(), Some(&false), "{after:?}");
    assert!(read_again(RESIZED..AGAIN), "{:?}", run.starts);
}

#[test]
#[ignore = "slow"]
fn a_photo_missed_read_and_let_go_of_again_is_held_by_its_new_copy() {
    // The photo the resize read again is scaled at the new size; let go of
    // again, it is shown from that copy, and not read a third time.
    let run = resized_run();
    assert!(
        first_ones_let_go_of(&run, AGAIN + 1..AGAIN + 3),
        "{:?}",
        run.held
    );
    let back = AGAIN + 3;
    assert!(
        !(run.started_in(AGAIN..usize::MAX)).contains(&(0, "p01.png".to_owned())),
        "{:?}",
        run.starts
    );
    let returned = boxes(&run, back + 1..usize::MAX);
    assert!(!returned.is_empty() && returned.iter().all(|boxed| !boxed));
}

#[test]
#[ignore = "slow"]
fn with_reading_mode_off_a_photo_let_go_of_with_a_spare_copy_is_read_again() {
    // Cells mode draws no copy: the first photo, let go of at the end and
    // shown from its copy on the way back, is read again once `M` turns
    // reading mode off, though the copy is still there.
    let keys: Vec<&[u8]> = vec![b"", b"", b"G", b"", b"", b"g", b"", b"M", b"", b"", b"q"];
    let off = 8;
    let mut photos = Photos::new(photos(24, None), SMALL, keys);
    photos.budget = Some(8 * MEGABYTE as u64);
    photos.reading = true;
    let run = photos.run(always);
    let read_again = |reads| run.started_in(reads).contains(&(0, "p01.png".to_owned()));
    assert!(!read_again(2..off), "shown from its copy: {:?}", run.starts);
    let turned = (run.reads.iter().zip(&run.copies)).find(|(at, _)| **at == off);
    let (_, turned) = turned.expect("a frame after `M`");
    assert!(!turned.drawn);
    let spare = |copy: &&Weight| copy.key.0.to_string() == "p01.png" && !copy.in_use;
    assert!(turned.weights.iter().any(|copy| spare(&copy)), "{turned:?}");
    assert!(read_again(off..usize::MAX), "{:?}", run.starts);
}

#[test]
#[ignore = "slow"]
fn going_back_to_a_view_whose_photos_were_let_go_of_draws_them_from_its_kept_layout() {
    // The base's photos are let go of while the second document covers it,
    // but its kept layout holds their copies: going back lays nothing out,
    // reads nothing and scales nothing, and shows them with no box.
    let mut keys: Vec<&[u8]> = vec![b"", b"", b"\t", b"\r", b"", b"", b" ", b"", b""];
    let back = keys.len();
    keys.extend([BACKSPACE, b"", b"", b"q"]);
    let mut photos = Photos::new(photos(24, Some("more.md")), SMALL, keys);
    photos.opens = Some(self::photos(24, None));
    photos.budget = Some(8 * MEGABYTE as u64);
    photos.reading = true;
    let run = photos.run(always);
    let of_base =
        (run.started_in(back..usize::MAX).into_iter()).filter(|(document, _)| *document == 0);
    assert_eq!(of_base.count(), 0, "{:?}", run.starts);
    assert_eq!(run.begun.last(), Some(&run.begun[back]), "{:?}", run.begun);
    assert_eq!(
        run.scaled.last(),
        Some(&run.scaled[back]),
        "{:?}",
        run.scaled
    );
    // Less than a photo's pixels is held at the end: those in view are drawn
    // from their copies.
    assert!(
        run.held.last().is_some_and(|held| *held < bytes_of(SMALL)),
        "{:?}",
        run.held
    );
    let boxed = boxes(&run, back + 1..usize::MAX);
    assert!(
        !boxed.is_empty() && boxed.iter().all(|boxed| !boxed),
        "{boxed:?}"
    );
}

/// A run of the photos whose first is an animation of three frames of 6.4
/// MB, over the budget of 16 MB alone: started, scrolled away from to the
/// end, so that it is let go of, and back, where it is started again when
/// `again`.
fn clip_run(again: bool) -> Run {
    let start: [&[u8]; 2] = if again { [b"\t", b"p"] } else { [b"", b""] };
    let mut keys: Vec<&[u8]> = vec![b"", b"", b"\t", b"p", b"", b"", b"G", b"", b"", b"", b"g"];
    keys.extend([b"".as_slice(), b""]);
    keys.extend(start);
    keys.extend([b"".as_slice(), b"", b"q"]);
    let mut photos = Photos::new(photos(24, None), SMALL, keys);
    photos.budget = Some(16 * MEGABYTE as u64);
    photos.clip = true;
    photos.run(always)
}

#[test]
#[ignore = "slow"]
fn an_animation_let_go_of_is_read_again_and_plays_when_started() {
    // The encoder's `Frames` may hold the `Arc` of an animation that plays,
    // so the bytes of one let go of are not freed until it stops; the store
    // counts them gone all the same. Nothing panics, and the animation that
    // was let go of is read again and sends its frames again when started.
    let (still, started) = (clip_run(false), clip_run(true));
    for run in [&still, &started] {
        let loads = run
            .starts
            .iter()
            .filter(|(_, key)| key.to_string() == "p01.png");
        assert!(loads.count() >= 2, "it reads again: {:?}", run.starts);
    }
    let frames = |run: &Run| run.out.matches("a=f").count();
    assert!(
        frames(&started) > frames(&still),
        "{} frames sent with the second start, {} without",
        frames(&started),
        frames(&still)
    );
}

#[test]
#[ignore = "slow"]
fn the_status_line_counts_the_photos_rendering_and_not_the_measures() {
    // The measures come at the second read; the decodes after them never.
    let keys: Vec<&[u8]> = vec![b"", b"", b"", b"q"];
    let run = Photos::new(photos(24, None), SMALL, keys).run(|read| read == 1);
    let status = |seen: &Seen| (seen.text().lines().last().unwrap_or_default()).to_owned();
    // While only the measures run, nothing renders.
    let first = status(&run.seen[0]);
    assert!(!first.contains("[rendering"), "{first:?}");
    // Then the photos that fit the budget near the view decode.
    let decodes = run.starts.len();
    assert!(decodes > 0, "{:?}", run.starts);
    let last = status(run.seen.last().expect("a frame"));
    assert!(
        last.contains(&format!("[rendering: 0/{decodes}]")),
        "{last:?}"
    );
}

/// The photos decoded in `run`, each by its file stem, in the order of their
/// starts, with repeats.
fn decoded(run: &Run) -> Vec<String> {
    let name = |key: &ImageKey| key.to_string().trim_end_matches(".png").to_owned();
    run.starts.iter().map(|(_, key)| name(key)).collect()
}

#[test]
#[ignore = "slow"]
fn opening_24_large_photos_decodes_only_the_protected_ones() {
    for reading in [false, true] {
        let mut photos = Photos::new(photos(24, None), PHOTO, vec![b"", b"", b"", b"", b"q"]);
        photos.reading = reading;
        let run = photos.run(always);
        within(&run, BUDGET, bytes_of(PHOTO));
        // Every photo is measured, once; the budget holds four of them, and
        // the pictures in view and near it are all that is decoded.
        assert_eq!(run.measures.len(), 24, "{reading}: {:?}", run.measures);
        let decoded = decoded(&run);
        assert!(
            !decoded.is_empty() && decoded.len() <= 6,
            "{reading}: {decoded:?}"
        );
        assert!(
            decoded.contains(&"p01".to_owned()),
            "{reading}: {decoded:?}"
        );
        assert!(
            !decoded.contains(&"p24".to_owned()),
            "{reading}: {decoded:?}"
        );
    }
}

#[test]
#[ignore = "slow"]
fn a_jump_to_the_end_of_24_large_photos_decodes_the_photos_there_and_none_between() {
    for reading in [false, true] {
        let keys: Vec<&[u8]> = vec![b"", b"", b"G", b"", b"", b"", b"q"];
        let mut photos = Photos::new(photos(24, None), PHOTO, keys);
        photos.reading = reading;
        let run = photos.run(always);
        within(&run, BUDGET, bytes_of(PHOTO));
        let decoded = decoded(&run);
        assert!(
            decoded.contains(&"p24".to_owned()),
            "{reading}: {decoded:?}"
        );
        for between in ["p08", "p12", "p16"] {
            let there = decoded.contains(&between.to_owned());
            assert!(!there, "{reading}: {between} decoded in {decoded:?}");
        }
        // The last frame draws the end whole.
        let last = run.seen.last().expect("a frame");
        assert!(
            shown(last).iter().all(|(_, drawn)| *drawn),
            "{:?}",
            shown(last)
        );
    }
}

#[test]
#[ignore = "slow"]
fn a_picture_with_more_in_its_frames_than_the_budget_is_decoded_once_and_stays_let_go_of() {
    // The measure counts the animation at one frame, 6.4 MB, which fits a
    // budget of 16 MB; its three frames take 19.2 MB, which do not. The view
    // moves down three pages, so that it is near and then not in view. It is
    // decoded once and then let go of, and not read again for as long as the
    // view stays. (That its note keeps all three frames' bytes is pinned in
    // the store's tests.)
    let mut keys: Vec<&[u8]> = vec![b"", b""];
    for _ in 0..3 {
        keys.extend([b" ".as_slice(), b"", b""]);
    }
    keys.extend([b"".as_slice(); 30]);
    keys.push(b"q");
    let mut photos = Photos::new(self::photos(24, None), SMALL, keys);
    photos.budget = Some(16 * MEGABYTE as u64);
    photos.clip = true;
    let run = photos.run(always);
    let clip: Vec<usize> = (run.starts.iter())
        .filter(|(_, key)| key.to_string() == "p01.png")
        .map(|(read, _)| *read)
        .collect();
    assert_eq!(clip, [1], "decoded once, as it is in view at first");
    // It is not in view at the end, and the store holds what fits.
    let last = run.seen.last().expect("a frame");
    assert!(
        !in_view(last).contains(&"p01".to_owned()),
        "{:?}",
        in_view(last)
    );
    let held = run.held.last().copied().expect("a frame");
    assert!(held <= 16 * MEGABYTE as u64, "{held} bytes held at the end");
}

#[test]
#[ignore = "slow"]
fn with_the_sizes_not_yet_measured_the_boxes_have_three_rows_and_then_the_right_ones() {
    // As `initial_load = background` has it: the document opens before any
    // measure has come, each photo a box of the three rows it is counted at.
    let keys: Vec<&[u8]> = vec![b"", b"", b"", b"", b"q"];
    let run = Photos::new(photos(24, None), SMALL, keys).run(|read| read >= 2);
    let first = run.seen[0].text();
    assert!(first.contains("⟦loading⟧"), "{first}");
    assert!(!first.contains("⟦p01 r"), "{first}");
    assert!(
        first.contains("Photo 2") && first.contains("Photo 6"),
        "{first}"
    );
    // No decode before a size came: nothing was measured yet.
    assert!(
        run.starts.iter().all(|(read, _)| *read >= 2),
        "{:?}",
        run.starts
    );
    // Once the measures have come, the boxes are as high as the photos.
    let last = run.seen.last().expect("a frame").text();
    assert!(
        last.contains("⟦p01 r20⟧") || last.contains("⟦p01 r19⟧"),
        "{last}"
    );
    assert!(!last.contains("Photo 3"), "{last}");
}

#[test]
fn the_bytes_of_the_prepared_stills_are_told_to_the_budget_after_a_draw() {
    // Polls between the draws, and a first draw with none after it.
    for keys in [&[&b""[..], b"", b"", b"q"][..], &[b"q"]] {
        prepared_told_after(keys);
    }
}

/// Checks that the budget knows the bytes of the stills that wait once the
/// pager quits at the last of `keys`.
fn prepared_told_after(keys: &[&[u8]]) {
    let base = photos(4, None);
    let mut terminal = Fake::new(80, 24, keys);
    let mut inputs = Inputs::new(Capabilities {
        cell_pixels: Some((10, 20)),
        ..Capabilities::kitty(80)
    });
    for url in crate::typeset::images::plan::shown_urls(&base) {
        let (width, height) = SMALL;
        let pixels = image::RgbaImage::from_pixel(width, height, image::Rgba([90; 4]));
        let source = crate::images::Source::Raster((pixels).into());
        inputs.images.insert(ImageKey::from(url), Ok(source));
    }
    let options = Options {
        planner: Some(planner()),
        ..Options::new(SearchCase::Smart)
    };
    let mut loads = Loads::inline_builds();
    let session = session_for(&options);
    let mut driver = Driver::new(
        Content::Document(&base),
        None,
        session,
        &mut inputs,
        options,
        &mut loads,
        &mut terminal,
    );
    while driver.round().unwrap() {}
    let (source, encoder) = (&driver.tools.source, &driver.tools.encoder);
    assert!(encoder.ready_bytes() > 0, "stills wait for a draw");
    assert_eq!(
        source.prepared,
        encoder.ready_bytes(),
        "{} reads",
        keys.len()
    );
    assert_eq!(source.room(), source.budget - source.prepared);
}
