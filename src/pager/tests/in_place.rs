//! The rounds of a stream in which pictures come: they lay out the files of
//! those alone, and show what a layout made with the pictures there shows.

use super::loading::Coming;
use super::*;
use crate::typeset::driver::layouts_begun;

const IMAGES: usize = 3;

/// A long file, one with [`IMAGES`] images and another long one.
fn files() -> [File; 3] {
    let long = "A paragraph.\n\n".repeat(80);
    let images: String = (0..IMAGES)
        .map(|n| format!("![{n}]({n}.png)\n\n"))
        .collect();
    [("a.md", long.as_str()), ("b.md", &images), ("c.md", &long)].map(|(name, text)| File {
        name: name.to_owned(),
        document: crate::typeset::parse::parse(text).into(),
    })
}

/// What a run of the files shows last, with `budget` bytes for the pictures,
/// and how many layouts were begun after its first read. The images are there
/// at the start or, when `come`, come one after another.
fn ran(reading: bool, come: bool, budget: usize, last: &[u8]) -> (Seen, usize) {
    let files = files();
    let coming = Coming::default();
    let mut inputs = match reading {
        true => super::reading::reading_on(screen_caps(80)),
        false => Inputs::new(screen_caps(80)),
    };
    for n in 0..IMAGES {
        let key = ImageKey::from(format!("{n}.png")).in_document(1);
        let picture = crate::images::Source::Raster(image::RgbaImage::new(40, 100).into());
        if come {
            coming.planned.borrow_mut().push(key.clone());
            coming.outcomes.borrow_mut().insert(key, Ok(picture));
        } else {
            inputs.images.insert(key, Ok(picture));
        }
    }
    let mut keys: Vec<&[u8]> = vec![b""; 60];
    // The view goes to the images once reading mode has laid them out.
    keys[20] = b":n";
    keys.extend([last, b"", b"", b"", b""]);
    let mut terminal = Fake::new(80, 24, &keys);
    let begun = std::rc::Rc::new(std::cell::Cell::new(0));
    let (bring, noted) = (coming.clone(), begun.clone());
    terminal.hook = Some(Box::new(move |read| {
        if read == 0 {
            noted.set(layouts_begun());
        }
        if come && [30, 35, 40].contains(&read) {
            bring.bring();
        }
    }));
    let mut options = Options::new(SearchCase::Smart);
    options.image_budget = budget;
    let (options, mut loads) = coming.options(options);
    run(
        Content::Files(&files),
        None,
        Session::new(["a.md", "b.md", "c.md"]),
        &mut inputs,
        options,
        &mut loads,
        &mut terminal,
    )
    .unwrap();
    loads.halt();
    let seen = terminal.seen().last().expect("a frame").clone();
    (seen, layouts_begun() - begun.get())
}

#[test]
fn pictures_that_come_begin_no_layout_and_show_as_if_they_had_been_there() {
    for reading in [false, true] {
        for last in [&b"gg"[..], b":n", b"G"] {
            let (there, _) = ran(reading, false, usize::MAX, last);
            let (came, begun) = ran(reading, true, usize::MAX, last);
            assert_eq!(begun, 0, "reading mode: {reading}");
            assert_eq!(came, there, "reading mode: {reading}, {last:?}");
        }
    }
}

/// The pictures past the budget go in these rounds too, from the files that
/// are laid out again and from the others.
#[test]
fn the_budget_holds_in_the_rounds_that_lay_files_out_in_place() {
    let picture = || crate::images::Source::Raster(image::RgbaImage::new(40, 100).into());
    let one = 40 * 100 * 4;
    let image = |n: usize| ImageKey::from(format!("{n}.png")).in_document(n);
    let files: Vec<File> = (0..IMAGES)
        .map(|n| File {
            name: format!("{n}.md"),
            document: crate::typeset::parse::parse(&format!("![{n}]({n}.png)\n")).into(),
        })
        .collect();
    let mut inputs = Inputs::new(screen_caps(80));
    let mut terminal = Fake::new(80, 10, &[b"".as_slice(); 40]);
    let started = crate::load::testing::Expecting::default();
    let begun = std::rc::Rc::new(std::cell::Cell::new(0));
    let (coming, noted) = (started.clone(), begun.clone());
    terminal.hook = Some(Box::new(move |read| {
        if read == 0 {
            noted.set(layouts_begun());
        }
        if read % 3 == 2 && !coming.0.borrow().is_empty() {
            coming.take().1.come(Ok(picture()));
        }
    }));
    let mut options = Options::new(SearchCase::Smart);
    options.image_budget = one * 3 / 2;
    options.planner = Some(Box::new(move |_, _, _, _| {
        let job = |n: usize| crate::images::Job {
            key: image(n),
            ..crate::images::Job::image("photo.png", std::path::Path::new("/photos"))
        };
        (0..IMAGES).map(job).collect()
    }));
    let mut loads = Loads::with(Box::new(started));
    let session = Session::new(["0.md", "1.md", "2.md"]);
    let content = Content::Files(&files);
    run(
        content,
        None,
        session,
        &mut inputs,
        options,
        &mut loads,
        &mut terminal,
    )
    .unwrap();
    loads.halt();
    let most = terminal.held.iter().map(|&(_, bytes)| bytes).max();
    assert_eq!(most, Some(one as u64), "one picture is held at a time");
    assert_eq!(layouts_begun(), begun.get());
}

/// The keys a reader presses, each at a read.
type Moves<'a> = &'a [(usize, &'a [u8])];

/// How many layouts a run of the files in reading mode begins after its first
/// read, with `budget` bytes for the pictures, which come at the reads of
/// `come`, while the reader presses `moves` at the reads given.
fn begun_with(budget: usize, come: &[usize], moves: Moves) -> usize {
    let files = files();
    let coming = Coming::default();
    let mut inputs = super::reading::reading_on(screen_caps(80));
    for n in 0..IMAGES {
        let key = ImageKey::from(format!("{n}.png")).in_document(1);
        let picture = crate::images::Source::Raster(image::RgbaImage::new(400, 300).into());
        coming.planned.borrow_mut().push(key.clone());
        coming.outcomes.borrow_mut().insert(key, Ok(picture));
    }
    let mut keys: Vec<&[u8]> = vec![b""; 80];
    for &(read, key) in moves {
        keys[read] = key;
    }
    let mut terminal = Fake::new(80, 24, &keys);
    let begun = std::rc::Rc::new(std::cell::Cell::new(0));
    let (bring, noted, come) = (coming.clone(), begun.clone(), come.to_vec());
    terminal.hook = Some(Box::new(move |read| {
        if read == 0 {
            noted.set(layouts_begun());
        }
        if come.contains(&read) {
            bring.bring();
        }
    }));
    let mut options = Options::new(SearchCase::Smart);
    options.image_budget = budget;
    let (options, mut loads) = coming.options(options);
    run(
        Content::Files(&files),
        None,
        Session::new(["a.md", "b.md", "c.md"]),
        &mut inputs,
        options,
        &mut loads,
        &mut terminal,
    )
    .unwrap();
    loads.halt();
    layouts_begun() - begun.get()
}

/// The rule of [`crate::session::eviction::drops_layout`] in the pager: past a
/// budget that letting go of the layout does not get the pictures within, the
/// files are not laid out anew round after round.
#[test]
fn a_budget_that_stays_passed_does_not_have_the_files_laid_out_anew_each_round() {
    let orders: [(&[usize], Moves); 3] = [
        (&[30, 35, 40], &[(20, b":n")]),
        (&[5, 10, 15], &[(30, b":n"), (40, b"G"), (50, b"gg")]),
        (&[30, 45, 60], &[(20, b":n"), (40, b":n"), (55, b":p")]),
    ];
    let one = 400 * 300 * 4;
    for budget in [1, one, one * 2, one * 5 / 2] {
        for (come, moves) in orders {
            let begun = begun_with(budget, come, moves);
            assert!(begun <= 1, "budget {budget}, pictures at {come:?}: {begun}");
        }
    }
}
