use super::*;

/// The images a test has loading: the keys the planner wants once the
/// document was read, what each comes as, and the loads the runner has
/// started, which the test brings to come.
#[derive(Clone, Default)]
pub(super) struct Coming {
    pub(super) planned: std::rc::Rc<std::cell::RefCell<Vec<ImageKey>>>,
    pub(super) outcomes: std::rc::Rc<
        std::cell::RefCell<
            std::collections::HashMap<ImageKey, Result<crate::images::Source, ImageError>>,
        >,
    >,
    started: crate::load::testing::Expecting,
}

impl Coming {
    /// Brings the first load that has started: it comes as what its key
    /// was to come as.
    pub(super) fn bring(&self) {
        let (key, arrival) = self.started.take();
        arrival.come(self.outcomes.borrow_mut().remove(&key).expect("an outcome"));
    }

    /// The pager's loads, which this runs, and its planner, which wants
    /// the keys planned.
    pub(super) fn options<'a>(&self, options: Options<'a>) -> (Options<'a>, Loads) {
        let planned = std::rc::Rc::clone(&self.planned);
        let planner: crate::pager::Planner = Box::new(move |_, _, _, _| {
            (planned.borrow().iter())
                .map(|key| crate::images::Job::named(key.clone()))
                .collect()
        });
        let options = Options {
            planner: Some(planner),
            ..options
        };
        (options, Loads::with(Box::new(self.started.clone())))
    }
}

/// [`run_document`] with the loads of `coming`.
pub(super) fn run_coming(
    document: &Document,
    inputs: &mut Inputs,
    options: Options<'_>,
    coming: &Coming,
    terminal: &mut Fake,
) {
    let (options, mut loads) = coming.options(options);
    run_document_in(document, inputs, options, &mut loads, terminal);
    loads.halt();
}

/// Reloads the document as `document`, with the images under `wanted`
/// keys loading in the background, to come as their pixels, and the
/// ones under `aside` set aside as no longer shown. Those under
/// `fails` come as errors. A reload after the first fails with
/// `afterwards`, when it is given. A link opens `document` as well, as a
/// document of its own, with the keys of `wanted` in it.
pub(super) struct Background {
    document: Document,
    wanted: Vec<(ImageKey, crate::images::Source)>,
    aside: Vec<ImageKey>,
    coming: Coming,
    fails: Vec<ImageKey>,
    afterwards: Option<String>,
    asked: usize,
}

impl SourceFiles for Background {
    fn reread(
        &mut self,
        _: &Reread,
        _: Option<&crate::typeset::model::Document>,
        images: &mut Images,
        _: &mut Loads,
        _: &Capabilities,
    ) -> (Option<Look>, Reloaded) {
        self.asked += 1;
        if let Some(why) = self.afterwards.clone().filter(|_| self.asked > 1) {
            return (Some(READ), Reloaded::Failed(why));
        }
        for key in &self.aside {
            images.set_aside(key);
        }
        for (key, image) in self.wanted.drain(..) {
            let image = match self.fails.contains(&key) {
                true => Err(ImageError::Missing("gone.png".into())),
                false => Ok(image),
            };
            self.coming.planned.borrow_mut().push(key.clone());
            self.coming.outcomes.borrow_mut().insert(key, image);
        }
        (Some(READ), Reloaded::Document(self.document.clone()))
    }

    fn open(
        &mut self,
        _: &Path,
        _: Input,
        document: usize,
        _: &mut Images,
        _: &mut Loads,
        _: &Capabilities,
    ) -> (Option<Look>, Reloaded) {
        for (key, image) in self.wanted.drain(..) {
            let key = key.in_document(document);
            self.coming.planned.borrow_mut().push(key.clone());
            self.coming.outcomes.borrow_mut().insert(key, Ok(image));
        }
        (Some(READ), Reloaded::Document(self.document.clone()))
    }

    fn look(&mut self, _: &Path) -> Result<Look, String> {
        Ok(READ)
    }
}

impl Background {
    /// Opens `document` for a link, with the image `url` loading in the
    /// background to come as `image`.
    pub(super) fn linked(document: Document, url: &str, image: crate::images::Source) -> Self {
        Self::wanting(document, vec![(ImageKey::from(url), image)])
    }

    /// Reloads as `document`, with the images of `wanted` loading in the
    /// background and nothing set aside, failing or afterwards.
    pub(super) fn wanting(
        document: Document,
        wanted: Vec<(ImageKey, crate::images::Source)>,
    ) -> Self {
        Self {
            document,
            wanted,
            aside: Vec::new(),
            coming: Default::default(),
            fails: Vec::new(),
            afterwards: None,
            asked: 0,
        }
    }
}

/// The pixels of an image `width` × `height` in `rgba`.
pub(super) fn filled(width: u32, height: u32, rgba: [u8; 4]) -> crate::images::Source {
    crate::images::Source::Raster(
        (image::RgbaImage::from_pixel(width, height, image::Rgba(rgba))).into(),
    )
}

/// A pager for kitty in a window of 60 × `rows` showing `before`,
/// with the images in `images`, that reloads it on `r` as `reload`
/// says, with the reads `reads`; the images loading come in order,
/// one at each read numbered in `comes`.
fn loading_in(
    rows: u16,
    before: &Document,
    images: Vec<(&str, crate::images::Source)>,
    reload: &mut Background,
    reads: &[&[u8]],
    comes: &[usize],
    follow: settings::Follow,
) -> Fake {
    let caps = screen_caps(80);
    loading_with(caps, rows, before, images, reload, reads, comes, follow)
}

/// As [`loading_in`], on a terminal with `caps`.
#[allow(clippy::too_many_arguments)]
fn loading_with(
    caps: Capabilities,
    rows: u16,
    before: &Document,
    images: Vec<(&str, crate::images::Source)>,
    reload: &mut Background,
    reads: &[&[u8]],
    comes: &[usize],
    follow: settings::Follow,
) -> Fake {
    let mut inputs = Inputs::new(caps);
    for (url, image) in images {
        inputs.images.insert(url, Ok(image));
    }
    loading_for(&mut inputs, rows, before, reload, (reads, comes), follow)
}

/// As [`loading_in`], with `inputs`, which hold the images, and the reads
/// and those the images come at as `keys`.
pub(super) fn loading_for(
    inputs: &mut Inputs,
    rows: u16,
    before: &Document,
    reload: &mut Background,
    (reads, comes): (&[&[u8]], &[usize]),
    follow: settings::Follow,
) -> Fake {
    let mut terminal = Fake::new(60, rows, reads);
    let coming = reload.coming.clone();
    let comes = comes.to_vec();
    let bringing = coming.clone();
    terminal.hook = Some(Box::new(move |read| {
        if comes.contains(&read) {
            bringing.bring();
        }
    }));
    let options = Options {
        pager: PagerSettings {
            follow,
            ..PagerSettings::new(SearchCase::Smart)
        },
        files: Some(reload),
        ..Options::new(SearchCase::Smart)
    };
    run_coming(before, inputs, options, &coming, &mut terminal);
    terminal
}

/// A document with `above` lines above the image `url` and three
/// below.
pub(super) fn around(above: usize, url: &str) -> Document {
    let mut source: String = (1..=above).map(|n| format!("Line {n}\n\n")).collect();
    source.push_str(&format!(
        "![an image]({url})\n\nAfter 1\n\nAfter 2\n\nAfter 3\n"
    ));
    crate::typeset::parse::parse(&source)
}

/// Reloads `around(2, "a.png")`, whose image is a red square, as
/// `around(2, "b.png")` whose image is `b` loading.
fn red_then(b: crate::images::Source) -> Background {
    Background {
        aside: vec![ImageKey::from("a.png")],
        ..Background::wanting(around(2, "b.png"), vec![(ImageKey::from("b.png"), b)])
    }
}

/// The top row of `seen`, without its margin.
fn top_of(seen: &Seen) -> String {
    seen.row(1).trim().to_owned()
}

#[test]
fn a_reload_shows_the_new_text_at_once_and_the_image_when_it_comes() {
    on_both(|| {
        let mut reload = red_then(filled(20, 20, [0, 0, 255, 255]));
        let red = filled(20, 20, [255, 0, 0, 255]);
        let terminal = loading_in(
            12,
            &around(2, "a.png"),
            vec![("a.png", red)],
            &mut reload,
            &[b"r", b"", b"", b"", b"", b"", b"", b""],
            &[7],
            settings::Follow::Off,
        );
        let frames = terminal.frames();
        let screens = terminal.seen();
        // The first frame, the one that says it reloads, the reload's,
        // drawn anew while the band moves, then the image's. A sixel
        // terminal draws no band, so there is nothing to move.
        let drawn = if on_sixel() { 4 } else { 6 };
        assert_eq!(frames.len(), drawn, "{frames:#?}");
        let reloaded = &frames[2];
        assert!(screens[2].text().contains("After 2"), "{:?}", screens[2]);
        assert!(
            screens[2].row(12).contains("[rendering: 0/1]"),
            "{:?}",
            screens[2]
        );
        assert!(!screens[2].row(12).contains("notes.md"), "{:?}", screens[2]);
        let came = frames.last().unwrap();
        let came_seen = screens.last().unwrap();
        assert!(came_seen.row(12).contains("notes.md"), "{came_seen:?}");
        assert!(!came_seen.row(12).contains("rendering"), "{came_seen:?}");
        let out = String::from_utf8(terminal.out.clone()).unwrap();
        if on_sixel() {
            // Red, red dimmed, then blue, each drawn with the row that shows
            // it; no band, and no kitty command.
            assert_eq!(image_data(&out).len(), 3, "{out:?}");
            assert!(!out.contains("\x1b_G"), "{out:?}");
            return;
        }
        // Red, red dimmed, then blue; and the band, placed in the reload's
        // frame.
        let sent = sent_ids(&out);
        assert_eq!(sorted(sent.clone()).len(), 3, "{sent:?}");
        let bands = band_ids(&out);
        assert_eq!(sorted(bands.clone()).len(), 1, "{bands:?}");
        assert_eq!(reloaded.matches("\x1b_Ga=p,").count(), 1, "{reloaded:?}");
        assert!(!came.contains("\x1b_Ga=p,"), "{came:?}");
        // The band went with the last placeholder, and the rest on quitting.
        let all = sorted(sent.into_iter().chain(bands).collect());
        assert_eq!(sorted(deleted_ids(&out)), all, "{out:?}");
    });
}

#[test]
fn the_band_moves_on_at_each_frame_while_an_image_loads() {
    let mut reload = red_then(filled(20, 20, [0, 0, 255, 255]));
    let red = filled(20, 20, [255, 0, 0, 255]);
    let terminal = loading_in(
        12,
        &around(2, "a.png"),
        vec![("a.png", red)],
        &mut reload,
        &[&[b"r".as_slice()][..], &[b"".as_slice(); 13]].concat(),
        &[13],
        settings::Follow::Off,
    );
    // Looks for the image often while it loads, and for the band's next step
    // when a frame's time has passed; waits a poll's time after.
    let waits = &terminal.waits;
    let step = [LOAD, LOAD, FRAME - 2 * LOAD];
    assert_eq!(waits[1..13], step.repeat(4), "{waits:?}");
    assert_eq!(waits[13..15], [LOAD, POLL], "{waits:?}");
    let out = String::from_utf8(terminal.out.clone()).unwrap();
    // Sent with the frame that shows it, then with a frame drawn anew
    // after each of the four steps before the image came, as it is
    // then.
    let bands = band_ids(&out);
    assert_eq!(bands.len(), 5, "{out:?}");
    assert_eq!(sorted(bands).len(), 1, "{out:?}");
    let frames = terminal.frames();
    assert_eq!(frames.len(), 8, "{frames:#?}");
}

#[test]
fn on_the_placed_path_the_band_is_placed_under_a_number_of_its_own_each_frame() {
    use super::placed::{agree, caps};
    let mut reload = red_then(filled(20, 20, [0, 0, 255, 255]));
    let red = filled(20, 20, [255, 0, 0, 255]);
    let terminal = loading_with(
        caps(80),
        12,
        &around(2, "a.png"),
        vec![("a.png", red)],
        &mut reload,
        &[&[b"r".as_slice()][..], &[b"".as_slice(); 13]].concat(),
        &[13],
        settings::Follow::Off,
    );
    // After every frame the pieces are those of the scene, none stuck: the
    // dimmed image's piece among them.
    agree(&terminal).unwrap_or_else(|error| panic!("{error}"));
    // A band is a placement over the text (`z=1`), with a number, and a
    // number is never placed twice in the run: the frame that moves it is
    // drawn whole, and what is placed again under the number of one that
    // is there leaves a copy in zellij that nothing takes away.
    let out = String::from_utf8(terminal.out.clone()).unwrap();
    let bands: Vec<&str> = (out.split("\x1b_Ga=p,").skip(1))
        .filter_map(|command| command.split("\x1b\\").next())
        .filter(|keys| keys.ends_with("z=1"))
        .collect();
    assert!(bands.len() >= 5, "{bands:?}");
    let numbers: Vec<Option<&str>> = (bands.iter())
        .map(|keys| keys.split(',').find(|key| key.starts_with("p=")))
        .collect();
    assert!(numbers.iter().all(Option::is_some), "{bands:?}");
    let mut once = numbers.clone();
    once.sort_unstable();
    once.dedup();
    assert_eq!(once.len(), numbers.len(), "{bands:?}");
}

#[test]
fn a_new_image_without_an_old_one_shows_its_alt_text_with_the_band_below_it() {
    on_both(|| {
        let mut reload = Background::wanting(
            around(2, "b.png"),
            vec![(ImageKey::from("b.png"), filled(20, 20, [0, 0, 255, 255]))],
        );
        let terminal = loading_in(
            12,
            &numbers(2),
            Vec::new(),
            &mut reload,
            &[b"r"],
            &[],
            settings::Follow::Off,
        );
        let reloaded = &terminal.seen()[2];
        assert!(
            reloaded.text().contains("an image"),
            "{:?}",
            reloaded.text()
        );
        // Placed on the blank line below the alt text, two cells in.
        assert!(
            reloaded.row(5).contains("an image"),
            "{:?}",
            reloaded.text()
        );
        match screen_caps(80).places_bands() {
            true => assert_eq!(reloaded.row(6), "  ⟦loading⟧", "{:?}", reloaded.text()),
            false => assert!(
                !reloaded.text().contains("⟦loading⟧"),
                "{:?}",
                reloaded.text()
            ),
        }
        // The progress is on the status line on every terminal.
        assert!(
            reloaded.row(12).contains("[rendering: 0/1]"),
            "{:?}",
            reloaded.text()
        );
        assert!(!reloaded.text().contains("⟦a"), "{:?}", reloaded.text());
    });
}

#[test]
fn an_image_that_comes_keeps_the_top_line_in_place() {
    on_both(|| {
        // Ten rows for one: below the top line, and above it.
        let short = crate::typeset::parse::parse(
            "Line 1\n\nLine 2\n\nLine 3\n\n![an image](b.png)\n\nAfter\n",
        );
        for (document, rows, keys, top) in [
            // At the end, which the view would follow down otherwise.
            (short, 8, b"G".as_slice(), "Line 3"),
            (around(2, "b.png"), 4, b"jjjjjj", "After 1"),
        ] {
            let mut reload = red_then(filled(20, 200, [0, 0, 255, 255]));
            reload.document = document;
            let red = filled(20, 20, [255, 0, 0, 255]);
            let terminal = loading_in(
                rows,
                &around(2, "a.png"),
                vec![("a.png", red)],
                &mut reload,
                &[keys, b"r", b"", b""],
                &[3],
                settings::Follow::Off,
            );
            let screens = terminal.seen();
            let (before, after) = (&screens[screens.len() - 2], screens.last().unwrap());
            assert!(before.row(rows).contains("rendering"), "{screens:#?}");
            assert!(!after.row(rows).contains("rendering"), "{screens:#?}");
            assert_eq!(top_of(before), top, "{screens:#?}");
            assert_eq!(top_of(after), top, "{screens:#?}");
        }
    });
}

#[test]
fn auto_following_jumps_when_the_text_comes_and_not_when_the_image_does() {
    on_both(|| {
        let before = numbers(30);
        let mut changed: String = (1..=30).map(|n| format!("Line {n}\n\n")).collect();
        changed = changed.replace("Line 20\n", "![changed](b.png)\n");
        let mut reload = Background::wanting(
            crate::typeset::parse::parse(&changed),
            vec![(ImageKey::from("b.png"), filled(20, 200, [0, 0, 255, 255]))],
        );
        let terminal = loading_in(
            8,
            &before,
            Vec::new(),
            &mut reload,
            &[b"r", b"", b""],
            &[2],
            settings::Follow::Auto,
        );
        let screens = terminal.seen();
        let jumped = top_of(&screens[2]);
        assert_ne!(jumped, top_of(&screens[0]), "{screens:#?}");
        assert_eq!(top_of(screens.last().unwrap()), jumped, "{screens:#?}");
    });
}

#[test]
fn auto_following_reads_once_when_the_file_never_changes() {
    let before = numbers(30);
    let mut changed: String = (1..=30).map(|n| format!("Line {n}\n\n")).collect();
    changed = changed.replace("Line 20\n", "![changed](b.png)\n");
    let mut reload = Background::wanting(
        crate::typeset::parse::parse(&changed),
        vec![(ImageKey::from("b.png"), filled(20, 200, [0, 0, 255, 255]))],
    );
    let keys: [&[u8]; 8] = [b"r", b"", b"", b"", b"", b"", b"", b""];
    loading_in(
        8,
        &before,
        Vec::new(),
        &mut reload,
        &keys,
        &[2],
        settings::Follow::Auto,
    );
    assert_eq!(reload.asked, 1);
}

#[test]
fn the_status_line_counts_the_images_that_came_until_all_have() {
    on_both(|| {
        let mut reload = Background::wanting(
            crate::typeset::parse::parse("![a](a.png)\n\n![b](b.png)\n"),
            vec![
                (ImageKey::from("a.png"), filled(20, 20, [0, 0, 255, 255])),
                (ImageKey::from("b.png"), filled(20, 20, [0, 255, 0, 255])),
            ],
        );
        let terminal = loading_in(
            12,
            &numbers(2),
            Vec::new(),
            &mut reload,
            &[b"r", b"", b"", b""],
            &[2, 3],
            settings::Follow::Off,
        );
        let statuses: Vec<String> = (terminal.seen().iter()).map(|seen| seen.row(12)).collect();
        // After kiri's name.
        let named = |status: &String| status.split_whitespace().nth(1).unwrap_or("").to_owned();
        let mut names: Vec<String> = statuses.iter().map(named).collect();
        // Frames drawn anew as the band moves say the same.
        names.dedup();
        assert_eq!(
            names,
            ["notes.md", "[rendering:", "notes.md"],
            "{statuses:#?}"
        );
        let at = |count: &str| statuses.iter().position(|status| status.contains(count));
        let (none, one) = (at("[rendering: 0/2]"), at("[rendering: 1/2]"));
        assert!(
            none.is_some() && one.is_some() && none < one,
            "{statuses:#?}"
        );
    });
}

#[test]
fn the_tint_stays_on_its_lines_when_an_image_above_comes_taller() {
    on_both(|| {
        let source = |changed: bool| {
            let mut source = String::from("Line 1\n\n![a](a.png)\n\n");
            for n in 2..=30 {
                match n == 25 && changed {
                    true => source.push_str("Line 25 changed\n\n"),
                    false => source.push_str(&format!("Line {n}\n\n")),
                }
            }
            crate::typeset::parse::parse(&source)
        };
        // The file of the image changed too, and loads again, taller.
        let mut reload = Background {
            aside: vec![ImageKey::from("a.png")],
            ..Background::wanting(
                source(true),
                vec![(ImageKey::from("a.png"), filled(20, 100, [0, 0, 255, 255]))],
            )
        };
        let mut caps = known_colours();
        caps.graphics = match on_sixel() {
            true => crate::typeset::caps::Graphics::sixel(),
            false => crate::typeset::caps::Graphics::kitty(),
        };
        caps.playback = match on_sixel() {
            true => crate::typeset::caps::Playback::None,
            false => crate::typeset::caps::Playback::Terminal,
        };
        // A sixel is as high as a cell, which has to be known.
        caps.cell_pixels = caps.cell_pixels.or(on_sixel().then_some((10, 20)));
        let terminal = loading_with(
            caps,
            21,
            &source(false),
            vec![("a.png", filled(20, 20, [255, 0, 0, 255]))],
            &mut reload,
            &[b"r", b""],
            &[1],
            settings::Follow::Auto,
        );
        let screens = terminal.seen();
        let tint = |seen: &Seen, text: &str| seen.style_of(text).and_then(|style| style.bg);
        assert_eq!(screens.len(), 4, "{screens:#?}");
        for seen in &screens[2..] {
            assert_eq!(
                tint(seen, "Line 25 changed"),
                Some(Color::Rgb(30, 30, 30)),
                "{}",
                seen.text()
            );
            assert_eq!(tint(seen, "Line 24"), None, "{}", seen.text());
        }
        // The image came, above the view, which kept its place.
        assert!(screens[2].row(21).contains("[rendering: 0/1]"));
        assert!(screens[3].row(21).contains("notes.md"));
        let row = |seen: &Seen| seen.row_of(21, "Line 25 changed");
        assert_eq!(row(&screens[3]), row(&screens[2]));
    });
}

#[test]
fn quitting_stops_the_loads_before_it_deletes_the_images() {
    let mut reload = red_then(filled(20, 20, [0, 0, 255, 255]));
    let mut inputs = Inputs::new(screen_caps(80));
    inputs
        .images
        .insert("a.png", Ok(filled(20, 20, [255, 0, 0, 255])));
    let mut terminal = Fake::new(60, 12, &[b"r", b"", b"q"]);
    // Whether the load was stopped at each flush, once there is one.
    let stopped: std::rc::Rc<std::cell::RefCell<Vec<bool>>> = Default::default();
    let coming = reload.coming.clone();
    let seen = std::rc::Rc::clone(&stopped);
    let started = coming.started.clone();
    terminal.flushed = Some(Box::new(move || {
        if let Some((_, arrival)) = started.0.borrow().first() {
            seen.borrow_mut().push(arrival.stopped());
        }
    }));
    let options = Options {
        files: Some(&mut reload),
        ..Options::new(SearchCase::Smart)
    };
    let document = around(2, "a.png");
    run_coming(&document, &mut inputs, options, &coming, &mut terminal);
    let stopped = stopped.borrow();
    // Running while it is shown; stopped by the flush that deletes the
    // images on quitting.
    let (last, before) = stopped.split_last().unwrap();
    assert!(*last, "{stopped:?}");
    assert!(before.iter().all(|stopped| !stopped), "{stopped:?}");
    let out = String::from_utf8(terminal.out).unwrap();
    assert!(until_quit(&out).1.contains("\x1b_Ga=d,"), "{out:?}");
}

#[test]
fn a_reload_that_fails_while_images_load_keeps_their_placeholders() {
    on_both(|| {
        let mut reload = red_then(filled(20, 20, [0, 0, 255, 255]));
        reload.afterwards = Some("gone".to_owned());
        let red = filled(20, 20, [255, 0, 0, 255]);
        let terminal = loading_in(
            12,
            &around(2, "a.png"),
            vec![("a.png", red)],
            &mut reload,
            &[b"r", b"r", b"", b"", b""],
            &[],
            settings::Follow::Off,
        );
        let frames = terminal.frames();
        // The first, reloading, reloaded, reloading, failed, and it drawn
        // anew as the band moves, which a terminal with no band does not do.
        let placed = screen_caps(80).places_bands();
        let drawn = if placed { 6 } else { 5 };
        assert_eq!(frames.len(), drawn, "{frames:#?}");
        let screens = terminal.seen();
        // The dimmed image, and the band below it.
        for at in [2, 4] {
            let text = screens[at].text();
            // Two cells of one row.
            assert_eq!(text.matches("dimmed⟧").count(), 1, "{text:?}");
            let row = (screens[at].rows.iter())
                .find(|row| row.text().contains("dimmed⟧"))
                .expect("the row of the image");
            let covered = row.cells.iter().filter(|cell| cell.text.is_empty()).count();
            assert_eq!(covered, 1, "{text:?}");
            assert_eq!(
                text.matches("⟦loading⟧").count(),
                usize::from(placed),
                "{text:?}"
            );
            assert!(screens[at].row(12).contains("[rendering: 0/1]"), "{text:?}");
            if !on_sixel() {
                assert_eq!(frames[at].matches("\x1b_Ga=p,").count(), 1, "{frames:#?}");
            }
        }
        let status = screens[4].row(12);
        assert!(
            status.contains("[rendering: 0/1]") && status.contains("gone"),
            "{status:?}"
        );
    });
}

#[test]
fn an_image_that_fails_to_load_shows_as_a_missing_image_does() {
    on_both(|| {
        let mut reload = red_then(filled(20, 20, [0, 0, 255, 255]));
        reload.fails = vec![ImageKey::from("b.png")];
        let red = filled(20, 20, [255, 0, 0, 255]);
        let terminal = loading_in(
            12,
            &around(2, "a.png"),
            vec![("a.png", red)],
            &mut reload,
            &[b"r", b"", b""],
            &[2],
            settings::Follow::Off,
        );
        let last = terminal.seen().last().unwrap();
        assert!(last.text().contains("an image"), "{:?}", last.text());
        assert!(!last.text().contains('⟦'), "{:?}", last.text());
        assert!(last.row(12).contains("notes.md"), "{:?}", last.text());
        // The same as a document whose image is missing shows at once, down to
        // the status line.
        let mut inputs = Inputs::new(screen_caps(80));
        inputs
            .images
            .insert("b.png", Err(ImageError::Missing("gone.png".into())));
        let mut fresh = Fake::new(60, 12, &[b"q"]);
        let options = Options::new(SearchCase::Smart);
        run_document(&around(2, "b.png"), &mut inputs, options, &mut fresh);
        assert_eq!(last.rows[..11], fresh.seen()[0].rows[..11]);
    });
}

#[test]
fn a_band_scrolled_out_of_view_does_not_move_on() {
    let mut reload = red_then(filled(20, 20, [0, 0, 255, 255]));
    let red = filled(20, 20, [255, 0, 0, 255]);
    let terminal = loading_in(
        4,
        &around(2, "a.png"),
        vec![("a.png", red)],
        &mut reload,
        // The band on the second row, then below the view, past it.
        &[b"jjj", b"r", b"", b"", b"", b"jjjj", b"", b""],
        &[],
        settings::Follow::Off,
    );
    let waits = &terminal.waits;
    assert_eq!(waits[2..5], [LOAD, LOAD, FRAME - 2 * LOAD], "{waits:?}");
    // Nor is the image looked for often once it is out of view.
    assert_eq!(waits[6..8], [POLL, POLL], "{waits:?}");
    // Placed in the frame that showed it and the one a step later; not once
    // it is out of view.
    let out = String::from_utf8(terminal.out.clone()).unwrap();
    let (_, after) = out.rsplit_once("\x1b[?2026h").unwrap();
    assert_eq!(band_ids(&out).len(), 2, "{out:?}");
    assert!(band_ids(after).is_empty(), "{out:?}");
    assert!(!after.contains("\x1b_Ga=p,"), "{out:?}");
}

#[test]
fn quitting_leaves_the_programs_ending_to_the_caller() {
    let mut loads = Loads::new();
    let ending = crate::load::testing::Ending::default();
    loads.program(ImageKey::rendered("mermaid", "slow\n"), ending.clone());
    let mut inputs = Inputs::new(screen_caps(80));
    let mut terminal = Fake::new(60, 6, &[b"q"]);
    // The program is wanted, so that it runs until the reader quits.
    let key = ImageKey::rendered("mermaid", "slow\n");
    let options = Options {
        planner: Some(Box::new(move |_, _, _, _| {
            vec![crate::images::Job::named(key.clone())]
        })),
        ..Options::new(SearchCase::Smart)
    };
    run_document_in(&numbers(3), &mut inputs, options, &mut loads, &mut terminal);
    // Back with the loads stopped, and the program still running: the pager
    // did not wait for it (see [`Ending`](crate::load::testing::Ending)).
    assert!(loads.is_empty());
    assert!(!loads.wait(Duration::ZERO));
    ending.let_end();
    assert!(loads.wait(Duration::from_secs(10)));
}

#[test]
fn an_image_that_comes_at_its_placeholder_s_size_moves_nothing() {
    on_both(|| {
        // As large as the red one that stands in for it.
        let mut reload = red_then(filled(20, 20, [0, 0, 255, 255]));
        let red = filled(20, 20, [255, 0, 0, 255]);
        let terminal = loading_in(
            12,
            &around(2, "a.png"),
            vec![("a.png", red)],
            &mut reload,
            &[b"r", b"", b""],
            &[2],
            settings::Follow::Off,
        );
        let screens = terminal.seen();
        let (before, after) = (&screens[screens.len() - 2], screens.last().unwrap());
        assert!(before.row(12).contains("rendering"), "{screens:#?}");
        assert!(!after.row(12).contains("rendering"), "{screens:#?}");
        for text in ["After 1", "After 2", "After 3"] {
            assert_eq!(
                after.row_of(12, text),
                before.row_of(12, text),
                "{text}: {screens:#?}"
            );
            assert!(after.row_of(12, text).is_some(), "{text}");
        }
    });
}

#[test]
fn no_band_is_placed_under_the_help_panel() {
    on_both(|| {
        let mut reload = red_then(filled(20, 20, [0, 0, 255, 255]));
        let red = filled(20, 20, [255, 0, 0, 255]);
        let terminal = loading_in(
            12,
            &around(2, "a.png"),
            vec![("a.png", red)],
            &mut reload,
            &[b"r", b"", b"?", b"", b""],
            &[],
            settings::Follow::Off,
        );
        let (frames, screens) = (terminal.frames(), terminal.seen());
        // The band is placed before the help opens, and not under it; a
        // sixel terminal draws none.
        assert_eq!(frames[2].contains("\x1b_Ga=p,"), !on_sixel(), "{frames:#?}");
        let placed = screen_caps(80).places_bands();
        assert_eq!(
            screens[2].text().contains("⟦loading⟧"),
            placed,
            "{screens:#?}"
        );
        assert!(
            screens[2].row(12).contains("[rendering: 0/1]"),
            "{screens:#?}"
        );
        let last = frames.last().unwrap();
        let last_seen = screens.last().unwrap();
        assert!(last_seen.text().contains("down a line"), "{screens:#?}");
        // The shade round the help is placed, as an image of its own.
        let shade = format!(
            "\x1b_Ga=p,q=2,i={},",
            crate::present::kitty::graphics::SHADE_ID
        );
        let band_placements = last.matches("\x1b_Ga=p,").count() - last.matches(&shade).count();
        assert_eq!(band_placements, 0, "{last:?}");
        assert!(!last_seen.text().contains("⟦loading⟧"), "{last_seen:?}");
        // Nothing moves on under the panel, but the image beside it is
        // looked for.
        let waits = &terminal.waits;
        assert_eq!(waits[waits.len() - 2..], [LOAD, LOAD], "{waits:?}");
    });
}

/// Reloads the document as the first, and the Mermaid diagrams of the
/// second, which the planner wants once it was, load with the third, one
/// at a time.
struct Gating(Document, std::rc::Rc<std::cell::Cell<bool>>);

impl SourceFiles for Gating {
    fn reread(
        &mut self,
        _: &Reread,
        _: Option<&crate::typeset::model::Document>,
        _: &mut Images,
        _: &mut Loads,
        _: &Capabilities,
    ) -> (Option<Look>, Reloaded) {
        self.1.set(true);
        (Some(READ), Reloaded::Document(self.0.clone()))
    }

    fn look(&mut self, _: &Path) -> Result<Look, String> {
        Ok(READ)
    }
}

/// `numbers(40)` with the diagram `x` after line 1, `up` after line
/// 20 and `down` after line 37.
fn diagrammed() -> Document {
    let source: String = (1..=40)
        .map(|n| match n {
            1 => "x",
            20 => "up",
            37 => "down",
            _ => "",
        })
        .enumerate()
        .map(|(at, diagram)| match diagram {
            "" => format!("Line {}\n\n", at + 1),
            _ => format!("Line {}\n\n```mermaid\n{diagram}\n```\n\n", at + 1),
        })
        .collect();
    crate::typeset::parse::parse(&source)
}

/// The diagrams of [`diagrammed`] in the order they start when the
/// pager shows `numbers(40)` in a window of 10 rows, with `reads`,
/// and reloads it as `diagrammed()`. The read numbered `first` waits
/// for the first diagram to start, and the one numbered `open` lets
/// them all draw and waits for them.
fn started_in(reads: &[&[u8]], first: usize, open: usize) -> Vec<String> {
    started_with(screen_caps(80), reads, first, open)
}

/// As [`started_in`], on a terminal with `caps`.
fn started_with(caps: Capabilities, reads: &[&[u8]], first: usize, open: usize) -> Vec<String> {
    let gated = crate::load::testing::Gated::default();
    let reloaded: std::rc::Rc<std::cell::Cell<bool>> = Default::default();
    let mut gating = Gating(diagrammed(), std::rc::Rc::clone(&reloaded));
    let mut terminal = Fake::new(60, 10, reads);
    let hooked = gated.clone();
    terminal.hook = Some(Box::new(move |read| {
        if read == first {
            // The jobs are told their order before the frame is drawn, not
            // only at the first poll after the wait for keys.
            let started = hooked.until(1);
            assert!(!started.is_empty(), "no load started by read {first}");
        } else if read == open {
            hooked.open.store(true, std::sync::atomic::Ordering::SeqCst);
            hooked.until(3);
        }
    }));
    let mut inputs = Inputs::new(caps);
    let planning = gated.clone();
    let planner: crate::pager::Planner = Box::new(move |_, caps, _, _| {
        let look = crate::typeset::images::diagram_look_for(
            &crate::typeset::theme::Theme::default(),
            caps,
            true,
        );
        match reloaded.get() {
            true => planning.jobs(&["x", "up", "down"], look),
            false => Vec::new(),
        }
    });
    run_document(
        &numbers(40),
        &mut inputs,
        Options {
            files: Some(&mut gating),
            planner: Some(planner),
            ..Options::new(SearchCase::Smart)
        },
        &mut terminal,
    );
    gated.started()
}

#[test]
fn a_reload_loads_the_diagram_in_view_first() {
    on_both(|| {
        // At the end, where `down` is after the reload.
        assert_eq!(started_in(&[b"G", b"r", b""], 2, 3), ["down", "up", "x"]);
    });
}

#[test]
fn scrolling_loads_a_diagram_further_down_before_one_above_it() {
    on_both(|| {
        // `x` starts first, in view at the top, and `down` comes into view.
        let started = started_in(&[b"r", b"", b"G", b""], 1, 3);
        assert_eq!(started, ["x", "down", "up"]);
    });
}

#[test]
fn under_tmux_no_band_is_on_the_screen_the_progress_is_and_the_order_is_the_same() {
    let tmux = Capabilities {
        carrier: crate::typeset::caps::Carrier::tmux(),
        ..Capabilities::kitty(80)
    };
    assert!(!tmux.places_bands());
    let mut reload = Background::wanting(
        around(2, "b.png"),
        vec![(ImageKey::from("b.png"), filled(20, 20, [0, 0, 255, 255]))],
    );
    let terminal = loading_with(
        tmux.clone(),
        12,
        &numbers(2),
        Vec::new(),
        &mut reload,
        &[b"r"],
        &[],
        settings::Follow::Off,
    );
    let reloaded = &terminal.seen()[2];
    assert!(
        reloaded.row(5).contains("an image"),
        "{:?}",
        reloaded.text()
    );
    assert!(
        !reloaded.text().contains("⟦loading⟧"),
        "{:?}",
        reloaded.text()
    );
    assert!(
        reloaded.row(12).contains("[rendering: 0/1]"),
        "{:?}",
        reloaded.text()
    );
    // The diagrams in view still load first.
    let started = started_with(tmux, &[b"G", b"r", b""], 2, 3);
    assert_eq!(started, ["down", "up", "x"]);
}

#[test]
fn a_heading_image_comes_after_its_text_and_keeps_the_top_line() {
    on_both(|| {
        let caps = Capabilities {
            text_sizing: false,
            cell_pixels: Some((10, 20)),
            ..screen_caps(80)
        };
        let image = image::RgbaImage::from_pixel(100, 40, image::Rgba([200, 30, 30, 255]));
        let text = crate::images::Source::Text {
            image,
            breaks: Vec::new(),
            ends: vec![10],
        };
        let document = |heading: &str| {
            let mut source = format!("# {heading}\n\n");
            source.extend((1..=12).map(|n| format!("Line {n}\n\n")));
            crate::typeset::parse::parse(&source)
        };
        // The line at the top stays, a blank one too.
        for (keys, top) in [(b"".as_slice(), "Kiri"), (b"jjjj", "")] {
            let mut reload = Background::wanting(
                document("Kiri"),
                vec![(
                    Inputs::new(caps.clone()).drawn(crate::images::ImageKey::heading(
                        1,
                        "Kiri",
                        (10, 20),
                    )),
                    text.clone(),
                )],
            );
            let terminal = loading_with(
                caps.clone(),
                6,
                &document("Old"),
                Vec::new(),
                &mut reload,
                &[keys, b"r", b"", b""],
                &[3],
                settings::Follow::Off,
            );
            let screens = terminal.seen();
            let (before, after) = (&screens[screens.len() - 2], screens.last().unwrap());
            // First as text, then as the image.
            assert!(!before.text().contains("⟦h1"), "{screens:#?}");
            assert_eq!(top_of(before), top, "{screens:#?}");
            if top == "Kiri" {
                assert!(after.text().contains("⟦h1"), "{screens:#?}");
            } else {
                assert_eq!(top_of(after), top, "{screens:#?}");
                assert_eq!(after.row(2).trim(), "Line 2", "{screens:#?}");
            }
        }
    });
}

#[test]
fn pictures_that_come_after_the_end_was_reached_leave_the_row_through_a_resize() {
    let mut source: String = (1..=12).map(|n| format!("Line {n}\n\n")).collect();
    source.push_str("![an image](a.png)\n\nAfter 1\n\nAfter 2\n");
    let document = crate::typeset::parse::parse(&source);
    // `G`, and Space to the end.
    for keys in [b"G".as_slice(), b"    "] {
        let coming = Coming::default();
        let key = ImageKey::from("a.png");
        coming.planned.borrow_mut().push(key.clone());
        let picture = filled(100, 160, [200, 30, 30, 255]);
        coming.outcomes.borrow_mut().insert(key, Ok(picture));
        let reads: &[&[u8]] = &[keys, b"", b"", b"", b"", b""];
        let mut terminal = Fake::new(60, 12, reads);
        let sizes = [window(60, 12); 4].into_iter().chain([window(50, 12); 3]);
        terminal.sizes = sizes.collect();
        let bringing = coming.clone();
        terminal.hook = Some(Box::new(move |read| {
            if read == 2 {
                bringing.bring();
            }
        }));
        let caps = Capabilities {
            cell_pixels: Some((10, 20)),
            ..screen_caps(80)
        };
        let mut inputs = Inputs::new(caps);
        let options = Options::new(SearchCase::Smart);
        run_coming(&document, &mut inputs, options, &coming, &mut terminal);
        let screens = terminal.seen();
        let came = screens.iter().position(|seen| seen.text().contains("⟦a r"));
        let came = came.unwrap_or_else(|| panic!("the picture came: {screens:#?}"));
        let (before, with) = (&screens[came - 1], &screens[came]);
        assert_eq!(top_of(with), top_of(before), "keys {keys:?}: {screens:#?}");
        assert!(!with.text().contains("After 2"), "the end is pushed off");
        let after = screens.last().expect("a frame");
        assert_eq!(top_of(after), top_of(before), "keys {keys:?}: {screens:#?}");
    }
}

#[test]
fn a_changed_diagram_loads_with_its_old_drawing_dimmed_under_the_layouts_look() {
    let caps = screen_caps(60);
    let key = |code: &str| Inputs::new(caps.clone()).drawn(ImageKey::rendered("mermaid", code));
    let diagram = |code: &str| format!("Before\n\n```mermaid\n{code}```\n\nAfter\n");
    let (old, new) = (key("flowchart TD\n"), key("flowchart LR\n"));
    let mut inputs = Inputs::new(caps.clone());
    inputs
        .images
        .insert(old.clone(), Ok(filled(40, 20, [255, 0, 0, 255])));
    let mut reload = Background {
        aside: vec![old],
        ..Background::wanting(
            crate::typeset::parse::parse(&diagram("flowchart LR\n")),
            vec![(new.clone(), filled(40, 20, [0, 0, 255, 255]))],
        )
    };
    let mut terminal = Fake::new(60, 12, &[b"r", b"", b"q"]);
    let coming = reload.coming.clone();
    let options = Options {
        files: Some(&mut reload),
        ..Options::new(SearchCase::Smart)
    };
    let before = crate::typeset::parse::parse(&diagram("flowchart TD\n"));
    run_coming(&before, &mut inputs, options, &coming, &mut terminal);
    let shown = inputs.images.placeholder(&new);
    assert!(
        matches!(shown, Some(crate::images::Placeholder::Old(_))),
        "{shown:?}"
    );
}

/// Reloads the document as the first, as a reload that plans the diagram
/// `key` does: a diagram that failed is left out of what is kept, so the
/// planner's key is missing and loads anew; the planner wants the key once
/// the document was read. Each load comes as a failure.
struct Retrying {
    document: Document,
    key: ImageKey,
    coming: Coming,
}

impl SourceFiles for Retrying {
    fn reread(
        &mut self,
        _: &Reread,
        _: Option<&crate::typeset::model::Document>,
        images: &mut Images,
        _: &mut Loads,
        _: &Capabilities,
    ) -> (Option<Look>, Reloaded) {
        if matches!(images.get(&self.key), Some(Err(_))) {
            images.set_aside(&self.key);
        }
        let mut planned = self.coming.planned.borrow_mut();
        if planned.is_empty() {
            planned.push(self.key.clone());
        }
        let failed = Err(ImageError::Missing("x.mmd".into()));
        self.coming
            .outcomes
            .borrow_mut()
            .insert(self.key.clone(), failed);
        (Some(READ), Reloaded::Document(self.document.clone()))
    }

    fn look(&mut self, _: &Path) -> Result<Look, String> {
        Ok(READ)
    }
}

#[test]
fn a_diagram_that_failed_in_the_background_loads_again_only_when_the_document_is_read_again() {
    let source = "```mermaid\nx\n```\n\nAfter\n";
    let document = crate::typeset::parse::parse(source);
    let mut reload = Retrying {
        document: document.clone(),
        key: ImageKey::rendered("mermaid", "x\n"),
        coming: Default::default(),
    };
    // The first load comes, failed, at read 1; then the reader scrolls,
    // and at read 6 the document is read again.
    let reads: &[&[u8]] = &[b"r", b"", b"G", b"gg", b"j", b"", b"r", b"", b""];
    let mut terminal = Fake::new(60, 10, reads);
    let coming = reload.coming.clone();
    let counted: std::rc::Rc<std::cell::RefCell<Vec<usize>>> = Default::default();
    let (note, taken) = (std::rc::Rc::clone(&counted), std::cell::Cell::new(0));
    let watching = coming.clone();
    terminal.hook = Some(Box::new(move |read| {
        if read == 1 {
            watching.bring();
            taken.set(taken.get() + 1);
        }
        // The loads that started: those brought and those still waiting.
        note.borrow_mut()
            .push(taken.get() + watching.started.0.borrow().len());
    }));
    let mut inputs = Inputs::new(screen_caps(80));
    let options = Options {
        files: Some(&mut reload),
        ..Options::new(SearchCase::Smart)
    };
    run_coming(&document, &mut inputs, options, &coming, &mut terminal);
    // Run once by the first reload and not again while the document stays
    // as it was read; twice once it is read again.
    let counted = counted.borrow();
    assert_eq!(counted[0], 0, "{counted:?}");
    assert!(counted[1..=6].iter().all(|&runs| runs == 1), "{counted:?}");
    assert!(counted[7..].iter().all(|&runs| runs == 2), "{counted:?}");
}

/// Runs the pager on `document` on a terminal that gives `keys`, wanting
/// the jobs `plan` gives for the caps and whether reading mode is on, on a
/// runner that only notes the loads. What it noted, in the order they
/// started, each with whether it was stopped at the read numbered `last`,
/// which is the one that quits; the images the pager says it shows.
fn noted(
    document: &Document,
    terminal: Fake,
    mut inputs: Inputs,
    last: usize,
    plan: impl Fn(&Capabilities, bool) -> Vec<crate::images::Job> + 'static,
) -> (Vec<(ImageKey, bool)>, Vec<ImageKey>) {
    noted_in(document, terminal, &mut inputs, last, None, plan)
}

/// [`noted`] on `inputs`, which the test then looks at.
fn noted_in(
    document: &Document,
    mut terminal: Fake,
    inputs: &mut Inputs,
    last: usize,
    bringing: Option<(usize, crate::images::Source)>,
    plan: impl Fn(&Capabilities, bool) -> Vec<crate::images::Job> + 'static,
) -> (Vec<(ImageKey, bool)>, Vec<ImageKey>) {
    let started = crate::load::testing::Expecting::default();
    let (watching, flags) = (started.clone(), Rc::new(RefCell::new(Vec::new())));
    let seen = Rc::clone(&flags);
    let bringer = watching.clone();
    terminal.hook = Some(Box::new(move |read| {
        // The first load that was not stopped comes, as `bringing` says.
        if let Some((_, picture)) = bringing.as_ref().filter(|(at, _)| *at == read) {
            let mut noted = bringer.0.borrow_mut();
            if let Some(load) = noted.iter().position(|(_, arrival)| !arrival.stopped()) {
                noted.remove(load).1.come(Ok(picture.clone()));
            }
        }
        if read == last {
            let noted = watching.0.borrow();
            *seen.borrow_mut() = (noted.iter())
                .map(|(key, arrival)| (key.clone(), arrival.stopped()))
                .collect();
        }
    }));
    let options = Options {
        reading: Some(super::reading::reading()),
        planner: Some(Box::new(move |_, caps, reading, _| plan(caps, reading))),
        ..Options::new(SearchCase::Smart)
    };
    let mut loads = Loads::with(Box::new(started));
    run_document_in(document, inputs, options, &mut loads, &mut terminal);
    loads.halt();
    (flags.take(), inputs.images.shown.clone())
}

use std::cell::RefCell;
use std::rc::Rc;

fn named(urls: &[&str]) -> Vec<crate::images::Job> {
    urls.iter()
        .map(|url| crate::images::Job::named(*url))
        .collect()
}

#[test]
fn m_off_stops_the_loads_of_the_pictures_in_text_and_m_on_starts_them_anew() {
    let plan = |_: &Capabilities, reading: bool| match reading {
        true => named(&["text.png", "p.png"]),
        false => named(&["text.png"]),
    };
    let flags = |keys: &[&[u8]]| {
        let terminal = Fake::new(80, 10, keys);
        let inputs = Inputs::new(screen_caps(80));
        let flags = noted(&numbers(3), terminal, inputs, keys.len(), plan).0;
        (flags.into_iter())
            .map(|(key, stopped)| (key.to_string(), stopped))
            .collect::<Vec<_>>()
    };
    let (p, t) = ("p.png".to_owned(), "text.png".to_owned());
    // Text alone loads its image once and carries on through the modes.
    assert_eq!(
        flags(&[b"M", b"M"]),
        [(t.clone(), false), (p.clone(), true)]
    );
    // On again, the pictures start anew: the old load was stopped.
    assert_eq!(
        flags(&[b"M", b"M", b"M"]),
        [(t, false), (p.clone(), true), (p, false)]
    );
}

#[test]
fn a_new_cell_size_stops_the_loads_of_the_headings_of_the_old_cells() {
    let caps = Capabilities {
        text_sizing: false,
        cell_pixels: Some((10, 20)),
        ..screen_caps(60)
    };
    let pixels = |columns: u16, cell: (u16, u16)| WindowSize {
        columns,
        rows: 6,
        width: columns * cell.0,
        height: 6 * cell.1,
    };
    let mut terminal = Fake::new(60, 6, &[b"", b"", b""]);
    terminal.size = pixels(60, (10, 20));
    terminal.sizes = [pixels(60, (10, 20)), pixels(70, (8, 16))].into();
    let plan = |caps: &Capabilities, _: bool| {
        let cell = crate::typeset::images::size::cell_size(caps);
        vec![crate::images::Job::named(ImageKey::heading(
            1, "Kiri", cell,
        ))]
    };
    let flags = noted(&numbers(3), terminal, Inputs::new(caps), 2, plan).0;
    // The heading for the old cells was stopped; that for the new one runs.
    let (old, new) = (
        ImageKey::heading(1, "Kiri", (10, 20)),
        ImageKey::heading(1, "Kiri", (8, 16)),
    );
    assert_eq!(flags, [(old, true), (new, false)]);
}

#[test]
fn the_loads_not_near_the_view_start_in_plan_order_with_headings_and_pictures_among_them() {
    let caps = screen_caps(80);
    let drawn = |key: ImageKey| Inputs::new(caps.clone()).drawn(key);
    let diagram = |name: &str| drawn(ImageKey::rendered("mermaid", &format!("{name}\n")));
    let heading = ImageKey::heading(1, "Kiri", (10, 20));
    let (x, up, down) = (diagram("x"), diagram("up"), diagram("down"));
    let planned = [
        heading.clone(),
        down.clone(),
        up.clone(),
        ImageKey::from("p.png"),
        x.clone(),
    ];
    let plan = move |_: &Capabilities, _: bool| -> Vec<crate::images::Job> {
        let jobs = planned.iter().cloned();
        jobs.map(crate::images::Job::named).collect()
    };
    let terminal = Fake::new(60, 10, &[b""]);
    let flags = noted(&diagrammed(), terminal, Inputs::new(caps.clone()), 1, plan).0;
    let order: Vec<ImageKey> = flags.into_iter().map(|(key, _)| key).collect();
    // The diagrams by how far they are from the view at the top, which are
    // the images that stand somewhere in the lines; then the rest, as
    // planned: the heading and the picture in the text.
    assert_eq!(order, [x, up, down, heading, ImageKey::from("p.png")]);
}

#[test]
fn the_images_shown_are_those_planned_in_their_order_and_follow_reading_mode() {
    let plan = |_: &Capabilities, reading: bool| match reading {
        true => named(&["a.png", "p.png", "b.png"]),
        false => named(&["a.png", "b.png"]),
    };
    let shown = |keys: &[&[u8]]| {
        let terminal = Fake::new(80, 10, keys);
        let inputs = Inputs::new(screen_caps(80));
        let shown = noted(&numbers(3), terminal, inputs, keys.len(), plan).1;
        shown
            .into_iter()
            .map(|key| key.to_string())
            .collect::<Vec<_>>()
    };
    assert_eq!(shown(&[]), ["a.png", "b.png"]);
    // The picture in the text between them while reading mode is on, and
    // not told of once it is off again.
    assert_eq!(shown(&[b"M"]), ["a.png", "p.png", "b.png"]);
    assert_eq!(shown(&[b"M", b"M"]), ["a.png", "b.png"]);
}

/// The keys the planner wants for a document of a heading, an image and a
/// diagram, and those its layout looks up, both with `fonts`.
fn planned_and_drawn(
    fonts: std::sync::Arc<crate::typeset::fonts::Fonts>,
) -> (Vec<ImageKey>, Vec<ImageKey>) {
    let caps = Capabilities {
        text_sizing: false,
        cell_pixels: Some((10, 20)),
        ..screen_caps(80)
    };
    let env = crate::config::Environment::default();
    let settings = crate::config::Settings {
        headings: crate::typeset::inputs::Headings::Auto,
        images: crate::session::settings::ImageMode::On,
        ..plain_settings()
    };
    let document =
        crate::typeset::parse::parse("# Kiri\n\n![x](a.png)\n\n```mermaid\nflowchart TD\n```\n");
    // As the frontend's planner asks for it, from the settings and the caps:
    // this mirrors `frontend::loads::loading`, which it does not call.
    let loading = crate::images::Loading {
        env: &env,
        settings: &settings,
        diagrams: settings.diagrams,
        max_file_size: crate::images::DEFAULT_MAX_FILE_SIZE,
        theme: crate::typeset::theme::Paper::for_page(caps.dark_background),
        formula: crate::typeset::images::formula_colors(&settings.theme, &caps),
        largest: Some(crate::typeset::images::size::largest(&caps)),
        playback: crate::typeset::caps::Playback::Terminal,
        fonts: std::sync::Arc::clone(&fonts),
        pdf: None,
        headings: crate::typeset::inputs::heading_look(
            settings.headings,
            !settings.images.shown(),
            &settings.theme,
            &caps,
            None,
        ),
    };
    let part = crate::images::Part {
        document: &document,
        number: 0,
        base: std::path::Path::new(""),
        by_line: true,
        inline_images: false,
    };
    let keys: Vec<ImageKey> = (crate::images::jobs(&[part], &loading).into_iter())
        .map(|job| job.key)
        .collect();
    let mut inputs = Inputs::new(caps);
    inputs.theme = settings.theme.clone();
    inputs.headings = settings.headings.with_images(settings.images.shown());
    inputs.diagram_panel = settings.diagram_background_panel;
    inputs.fonts = Some(fonts);
    let mut drawn = vec![
        inputs.drawn(ImageKey::heading(1, "Kiri", (10, 20))),
        inputs.drawn(ImageKey::from("a.png")),
    ];
    // Without the built-in renderer nothing draws the diagram.
    if cfg!(feature = "mermaid") {
        drawn.push(inputs.drawn(ImageKey::rendered("mermaid", "flowchart TD\n")));
    }
    (keys, drawn)
}

#[test]
fn what_the_planner_wants_is_what_the_layout_draws() {
    let none = std::sync::Arc::new(crate::typeset::fonts::Fonts::none());
    let (keys, drawn) = planned_and_drawn(none);
    assert_eq!(keys, drawn);
}

#[test]
fn what_the_planner_wants_is_what_the_layout_draws_in_the_same_fonts() {
    let (keys, drawn) =
        planned_and_drawn(std::sync::Arc::new(crate::typeset::fonts::Fonts::fixture()));
    assert_eq!(keys, drawn);
    // The heading and the diagram name the fonts; the image file does not.
    let none = std::sync::Arc::new(crate::typeset::fonts::Fonts::none());
    let (bare, _) = planned_and_drawn(none);
    assert_eq!(keys.len(), bare.len());
    assert_ne!(keys[0], bare[0], "the heading");
    assert_eq!(keys[1], bare[1], "the image file");
    if cfg!(feature = "mermaid") {
        assert_ne!(keys[2], bare[2], "the diagram");
    }
}

/// A document of one page of a PDF, and the key of the page for the room
/// of `caps`, as the planner of a run keys it.
fn a_page(caps: &Capabilities) -> (Document, ImageKey) {
    use crate::typeset::images::size::PageRoom;
    use crate::typeset::model::{Block, PdfPage};
    let page = PdfPage::new(1, 595.0, 842.0);
    let key = ImageKey::page(&page, PageRoom::of(caps));
    (Document::new(vec![Block::PdfPage(page)]), key)
}

/// A pager on a window that is 60 columns wide and then 70, showing the
/// page of [`a_page`], which `inputs` may hold a picture of for the 60. The
/// load of the page at the new width, if `bringing` says so, comes at that
/// read as that picture.
fn page_resized(
    mut inputs: Inputs,
    bringing: Option<(usize, crate::images::Source)>,
) -> (Vec<(ImageKey, bool)>, Inputs) {
    let caps = Capabilities {
        cell_pixels: Some((10, 20)),
        ..screen_caps(60)
    };
    let pixels = |columns: u16| WindowSize {
        columns,
        rows: 6,
        width: columns * 10,
        height: 6 * 20,
    };
    // Reads enough to pass the rest time, which a picture in the store makes
    // the page at its new width wait for.
    let reads = bringing.as_ref().map_or(5, |(at, _)| at + 3);
    let blank: Vec<&[u8]> = vec![b""; reads];
    let mut terminal = Fake::new(60, 6, &blank);
    terminal.size = pixels(60);
    terminal.sizes = [pixels(60), pixels(70)].into();
    inputs.caps = caps;
    let (document, _) = a_page(&inputs.caps);
    let plan = |caps: &Capabilities, _: bool| {
        let (_, key) = a_page(caps);
        let ImageKey::Page { width, .. } = key else {
            unreachable!("a page has a page key")
        };
        vec![crate::images::Job::page(1, width, None)]
    };
    let last = bringing.as_ref().map_or(2, |(at, _)| at + 1);
    let flags = noted_in(&document, terminal, &mut inputs, last, bringing, plan).0;
    (flags, inputs)
}

#[test]
fn a_new_width_makes_a_new_key_for_a_page_and_stops_the_load_of_the_old_one() {
    let (flags, _) = page_resized(Inputs::new(screen_caps(60)), None);
    let (_, wide) = a_page(&Capabilities {
        cell_pixels: Some((10, 20)),
        ..screen_caps(70)
    });
    let (_, narrow) = a_page(&Capabilities {
        cell_pixels: Some((10, 20)),
        ..screen_caps(60)
    });
    assert_ne!(narrow, wide, "the keys differ by the width of 64 px steps");
    assert_eq!(flags, [(narrow, true), (wide, false)]);
}

#[test]
fn the_old_picture_of_a_page_stands_in_for_the_new_width_until_that_comes() {
    let caps = Capabilities {
        cell_pixels: Some((10, 20)),
        ..screen_caps(60)
    };
    let (_, narrow) = a_page(&caps);
    let (_, wide) = a_page(&Capabilities {
        cell_pixels: Some((10, 20)),
        ..screen_caps(70)
    });
    let mut inputs = Inputs::new(caps);
    inputs.images.came(narrow, Ok(square([1, 2, 3, 255])));
    let (_, inputs) = page_resized(inputs, None);
    let stand = inputs.images.placeholder(&wide);
    assert!(
        matches!(stand, Some(crate::typeset::images::Placeholder::Old(_))),
        "the new width waits as {stand:?}"
    );
}

#[test]
fn a_page_that_has_not_come_is_a_blank_box_and_the_run_goes_on() {
    let caps = screen_caps(60);
    let (document, key) = a_page(&caps);
    let plan = |caps: &Capabilities, _: bool| {
        let ImageKey::Page { width, .. } = a_page(caps).1 else {
            unreachable!("a page has a page key")
        };
        vec![crate::images::Job::page(1, width, None)]
    };
    let terminal = Fake::new(60, 6, &[b""]);
    let (flags, shown) = noted(&document, terminal, Inputs::new(caps), 1, plan);
    assert_eq!(flags, [(key.clone(), false)]);
    assert_eq!(shown, [key]);
}

#[test]
fn the_new_picture_of_a_page_lets_go_of_the_pictures_of_its_other_widths() {
    let caps = Capabilities {
        cell_pixels: Some((10, 20)),
        ..screen_caps(60)
    };
    let (_, narrow) = a_page(&caps);
    let (_, wide) = a_page(&Capabilities {
        cell_pixels: Some((10, 20)),
        ..screen_caps(70)
    });
    let mut inputs = Inputs::new(caps);
    inputs
        .images
        .came(narrow.clone(), Ok(square([1, 2, 3, 255])));
    let (_, inputs) = page_resized(inputs, Some((12, square([0, 255, 0, 255]))));
    assert!(matches!(inputs.images.get(&wide), Some(Ok(_))), "it came");
    assert!(
        inputs.images.get(&narrow).is_none(),
        "the picture of the old width is held still"
    );
}

#[test]
fn the_old_picture_of_a_page_is_held_until_the_new_one_comes() {
    let caps = Capabilities {
        cell_pixels: Some((10, 20)),
        ..screen_caps(60)
    };
    let (_, narrow) = a_page(&caps);
    let mut inputs = Inputs::new(caps);
    inputs
        .images
        .came(narrow.clone(), Ok(square([1, 2, 3, 255])));
    let (_, inputs) = page_resized(inputs, None);
    assert!(matches!(inputs.images.get(&narrow), Some(Ok(_))));
}
