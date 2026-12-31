use std::path::Path;

use super::*;
use crate::images::{Arrived, ImageError, Loaded, Source};
use crate::session::loading::Need;
use crate::session::look::Look;
use crate::testing::Scratch;
use crate::typeset::fonts::Fonts;
use crate::typeset::model::Document;

/// `document` alone, the first, with images relative to `base`.
fn alone<'a>(document: &'a Document, base: &'a Path) -> [Part<'a>; 1] {
    [Part {
        document,
        number: 0,
        base,
        by_line: true,
        inline_images: false,
    }]
}

/// A run's settings with `command` for Mermaid.
fn settings(command: &[&str]) -> Settings {
    let mut settings = crate::config::Config::default();
    let command = command.iter().map(|arg| (*arg).to_owned()).collect();
    settings
        .diagrams
        .commands
        .insert("mermaid".to_owned(), command);
    let choices = crate::config::choose(&Default::default(), &Environment::default(), &settings);
    choices.with_theme(crate::typeset::theme::Theme::default())
}

/// Has the loads load the images `parts` want, as the pager does after
/// each layout: those `images` does not hold, in the order of the
/// documents, and stopping the loads of the others.
fn want(parts: &[Part<'_>], loading: &Loading, images: &Images, loads: &mut Loads) {
    let jobs = jobs(parts, loading);
    let keys: Vec<ImageKey> = jobs.iter().map(|job| job.key.clone()).collect();
    let held = |key: &ImageKey| images.get(key).is_some();
    loads.want(&jobs, crate::session::loading::wanted(&keys, &[], held));
}

/// The images of `parts` as the foreground load before the pager loads
/// them: the jobs run through `Loads::want`, waited for until nothing
/// loads, and inserted in the order of the documents. It mirrors
/// `frontend::loads::load_parts`.
fn loaded(parts: &[Part<'_>], loading: &Loading) -> Images {
    let jobs = jobs(parts, loading);
    let mut loads = Loads::new();
    loads.want(
        &jobs,
        (0..jobs.len()).map(|at| (at, Need::Missing)).collect(),
    );
    let mut came = std::collections::HashMap::new();
    while !loads.is_empty() {
        loads.wait_by(std::time::Instant::now() + std::time::Duration::from_secs(1));
        for Arrived { key, image, .. } in loads.poll() {
            came.insert(key, Loaded::into_pixels(image));
        }
    }
    let mut images = Images::new();
    for job in jobs {
        if let Some(image) = came.remove(&job.key) {
            images.insert(job.key, image);
        }
    }
    images
}

/// How the file at `path` looks on the real disk, as the platform tells it.
fn disk(path: &Path) -> Result<Look, String> {
    let metadata = std::fs::metadata(path).map_err(|error| error.to_string())?;
    Ok(Look {
        modified: metadata.modified().ok(),
        length: metadata.len(),
    })
}

/// What the pager does for a reload: [`reload_in_background`] brings
/// `images` up to date, and the loads then load what is missing.
fn reconciled(
    parts: &[Part<'_>],
    loading: &Loading,
    images: &mut Images,
    stamps: &mut Stamps,
    loads: &mut Loads,
) {
    reload_in_background(parts, loading, images, stamps, &disk, loads);
    want(parts, loading, images, loads);
}

/// `parts`, all of them reading the images in the middle of text.
fn reading<'a>(parts: &[Part<'a>]) -> Vec<Part<'a>> {
    (parts.iter())
        .map(|part| Part {
            inline_images: true,
            ..*part
        })
        .collect()
}

#[test]
fn a_program_s_diagram_is_reduced_to_the_largest_size_it_can_be_shown_at() {
    // A 60 × 30 pixel PNG at three pixels to the CSS pixel.
    let scratch = Scratch::new("pipeline-largest");
    let mut png = std::io::Cursor::new(Vec::new());
    let image = image::RgbaImage::from_pixel(60, 30, image::Rgba([255, 0, 0, 255]));
    image.write_to(&mut png, image::ImageFormat::Png).unwrap();
    std::fs::write(scratch.join("drawn.png"), png.into_inner()).unwrap();
    let copy = format!("cp '{}' \"$2\"", scratch.join("drawn.png").display());
    let settings = settings(&[
        "/bin/sh", "-c", &copy, "sh", "{input}", "{output}", "{scale}",
    ]);
    let env = Environment {
        tmpdir: Some(scratch.as_os_str().to_owned()),
        ..Environment::default()
    };
    let document = crate::typeset::parse::parse("```mermaid\nflowchart TD\n```\n");
    let loading = Loading {
        largest: Some((15, 100)),
        ..bare_loading(&env, &settings)
    };
    let parts = alone(&document, &scratch);
    // A program draws a diagram, so the foreground load catches the signals.
    assert!(jobs(&parts, &loading).iter().any(|job| job.program));
    let images = loaded(&parts, &loading);
    let key = crate::images::ImageKey::rendered("mermaid", "flowchart TD\n")
        .with_look(loading.looks().diagram_look_loading());
    match images.get(&key) {
        Some(Ok(Source::Dense { image, css })) => {
            assert_eq!((image.dimensions(), *css), ((15, 8), (20, 10)));
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn no_diagrams_are_drawn_when_they_are_off() {
    let mut settings = settings(&["/bin/false", "{input}", "{output}"]);
    settings.diagrams = false;
    let document = crate::typeset::parse::parse("```mermaid\nflowchart TD\n```\n");
    let env = Environment::default();
    let loading = bare_loading(&env, &settings);
    let parts = alone(&document, Path::new(""));
    let images = loaded(&parts, &loading);
    assert!(images.is_empty());
    assert!(!jobs(&parts, &loading).iter().any(|job| job.program));
}

/// A PNG of `width` × `height` pixels at `path`, last modified
/// `modified` seconds after the start of the epoch.
fn write_png(path: &Path, width: u32, height: u32, modified: u64) {
    let mut png = std::io::Cursor::new(Vec::new());
    let image = image::RgbaImage::from_pixel(width, height, image::Rgba([255, 0, 0, 255]));
    image.write_to(&mut png, image::ImageFormat::Png).unwrap();
    std::fs::write(path, png.into_inner()).unwrap();
    let time = std::time::UNIX_EPOCH + std::time::Duration::from_secs(modified);
    let file = std::fs::File::options().write(true).open(path).unwrap();
    file.set_modified(time).unwrap();
}

fn size_of(images: &Images, url: &str) -> (u32, u32) {
    match images.get(&url.into()) {
        Some(Ok(image)) => image.size(),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_reload_loads_an_image_file_again_only_when_its_look_changed() {
    let scratch = Scratch::new("pipeline-stamps");
    write_png(&scratch.join("a.png"), 4, 2, 1000);
    let settings = settings(&["/bin/false"]);
    let env = Environment::default();
    let loading = bare_loading(&env, &settings);
    let document = crate::typeset::parse::parse("![x](a.png)\n");
    let parts = alone(&document, &scratch);
    let mut stamps = Stamps::of(&parts, &disk);
    let mut images = loaded(&parts, &loading);
    assert_eq!(size_of(&images, "a.png"), (4, 2));

    // The same content, the same time: the file is taken as it was.
    write_png(&scratch.join("a.png"), 4, 2, 1000);
    let mut loads = Loads::new();
    reconciled(&parts, &loading, &mut images, &mut stamps, &mut loads);
    assert_eq!(size_of(&images, "a.png"), (4, 2));
    assert!(loads.is_empty());

    // Another length, the same time: the file is another one.
    write_png(&scratch.join("a.png"), 6, 3, 1000);
    reconciled(&parts, &loading, &mut images, &mut stamps, &mut loads);
    assert!(images.is_empty());
    let came = until(&mut loads, &"a.png".into());
    assert!(
        matches!(&came[..], [Arrived { image: Ok(image), .. }] if image.size() == (6, 3)),
        "{came:?}"
    );

    // The same length, a later time: the file is another one too.
    let mut images = loaded(&parts, &loading);
    write_png(&scratch.join("a.png"), 6, 3, 2000);
    reconciled(&parts, &loading, &mut images, &mut stamps, &mut loads);
    assert!(images.is_empty());
    let came = until(&mut loads, &"a.png".into());
    assert!(
        matches!(&came[..], [Arrived { image: Ok(image), .. }] if image.size() == (6, 3)),
        "{came:?}"
    );
}

#[test]
fn the_stamps_list_the_local_files_of_a_document_once_each_with_their_looks() {
    let scratch = Scratch::new("pipeline-stamps-files");
    write_png(&scratch.join("a.png"), 4, 2, 1000);
    let text = "![a](a.png) ![again](./a.png) ![same](a.png) ![gone](gone.png)\n\n\
        ![remote](https://example.com/r.png) ![data](data:image/png;base64,AAAA)\n";
    let document = crate::typeset::parse::parse(text);
    let parts = alone(&document, &scratch);
    let stamps = Stamps::of(&parts, &disk);
    let files = stamps.files(0);
    // Two spellings of one file are two images and one file; a file that
    // is not there is listed without a look, to be watched for; a remote
    // image and a `data:` URL are not files at all.
    let names: Vec<_> = files
        .iter()
        .filter_map(|(path, _)| path.file_name())
        .collect();
    assert_eq!(names, ["a.png", "gone.png"], "{files:?}");
    assert_eq!(files[0].1, disk(&scratch.join("a.png")).ok());
    assert_eq!(files[1].1, None);
    // Another document's files are another list.
    assert!(stamps.files(1).is_empty());
}

#[test]
fn a_reload_of_another_document_keeps_the_stamps_of_the_base() {
    let scratch = Scratch::new("pipeline-stamps-views");
    write_png(&scratch.join("a.png"), 4, 2, 1000);
    let settings = settings(&["/bin/false"]);
    let env = Environment::default();
    let loading = bare_loading(&env, &settings);
    let base = crate::typeset::parse::parse("![x](a.png)\n");
    let other = crate::typeset::parse::parse("No pictures.\n");
    let base_parts = alone(&base, &scratch);
    let other_parts = [Part {
        number: 3,
        ..alone(&other, &scratch)[0]
    }];
    let mut stamps = Stamps::of(&base_parts, &disk);
    let mut images = loaded(&base_parts, &loading);
    let mut loads = Loads::new();
    // A view is opened and the base comes back, its file as it was.
    reconciled(&other_parts, &loading, &mut images, &mut stamps, &mut loads);
    reconciled(&base_parts, &loading, &mut images, &mut stamps, &mut loads);
    assert!(
        images.get(&"a.png".into()).is_some(),
        "a.png reloaded though unchanged"
    );
    assert!(loads.is_empty());
}

#[test]
fn forgetting_a_document_takes_its_stamps_and_leaves_those_of_others() {
    let scratch = Scratch::new("pipeline-stamps-forget");
    write_png(&scratch.join("a.png"), 4, 2, 1000);
    let document = crate::typeset::parse::parse("![x](a.png)\n");
    let numbered = |number| Part {
        number,
        ..alone(&document, &scratch)[0]
    };
    let (base, view) = ([numbered(0)], [numbered(3)]);
    let mut stamps = Stamps::of(&base, &disk);
    let mut images = Images::new();
    let both = [numbered(0), numbered(3)];
    stamps.refresh(&both, &mut images, &disk);
    // Both are stamped, and nothing is new for either.
    assert!(stamps.refresh(&both, &mut images, &disk).is_empty());
    stamps.forget(3);
    let keys = |changed: Vec<(ImageKey, _)>| -> Vec<usize> {
        changed.iter().map(|(key, _)| key.document()).collect()
    };
    assert_eq!(
        keys(stamps.refresh(&base, &mut images, &disk)),
        [] as [usize; 0]
    );
    assert_eq!(keys(stamps.refresh(&view, &mut images, &disk)), [3]);
}

#[test]
fn a_reload_in_reading_mode_loads_an_image_in_the_text_again_when_its_file_changed() {
    let scratch = Scratch::new("pipeline-stamps-inline");
    write_png(&scratch.join("a.png"), 4, 2, 1000);
    let settings = settings(&["/bin/false"]);
    let env = Environment::default();
    let loading = bare_loading(&env, &settings);
    let document = crate::typeset::parse::parse("Words ![x](a.png) in a line.\n");
    let parts = [Part {
        inline_images: true,
        ..alone(&document, &scratch)[0]
    }];
    let mut stamps = Stamps::of(&parts, &disk);
    let mut images = loaded(&parts, &loading);
    assert_eq!(size_of(&images, "a.png"), (4, 2));

    // The same content, the same time: the file is taken as it was.
    write_png(&scratch.join("a.png"), 4, 2, 1000);
    let mut loads = Loads::new();
    reconciled(&parts, &loading, &mut images, &mut stamps, &mut loads);
    assert_eq!(size_of(&images, "a.png"), (4, 2));
    assert!(loads.is_empty());

    // Another length, the same time: the file is another one.
    write_png(&scratch.join("a.png"), 6, 3, 1000);
    reconciled(&parts, &loading, &mut images, &mut stamps, &mut loads);
    assert!(images.is_empty());
    let came = until(&mut loads, &"a.png".into());
    assert!(
        matches!(&came[..], [Arrived { image: Ok(image), .. }] if image.size() == (6, 3)),
        "{came:?}"
    );
}

#[test]
fn a_reload_after_reading_mode_came_on_keeps_an_image_in_the_text_whose_file_did_not_change() {
    let scratch = Scratch::new("pipeline-stamps-inline-m");
    write_png(&scratch.join("a.png"), 4, 2, 1000);
    let settings = settings(&["/bin/false"]);
    let env = Environment::default();
    let loading = bare_loading(&env, &settings);
    let document = crate::typeset::parse::parse("Words ![x](a.png) in a line.\n");
    // Opened as text, then `M` loads what reading mode shows in the text.
    let text = alone(&document, &scratch);
    let mut stamps = Stamps::of(&text, &disk);
    let mut images = loaded(&text, &loading);
    let mut loads = Loads::new();
    want(&reading(&text), &loading, &images, &mut loads);
    let came = until(&mut loads, &"a.png".into());
    images.came(
        "a.png".into(),
        Ok(came
            .into_iter()
            .next()
            .unwrap()
            .image
            .unwrap()
            .pixels()
            .unwrap()),
    );

    // `r` in reading mode: the file is as it was, so nothing loads again.
    let reading = reading(&text);
    reconciled(&reading, &loading, &mut images, &mut stamps, &mut loads);
    assert!(loads.is_empty(), "{:?}", loads.keys().collect::<Vec<_>>());
    assert_eq!(size_of(&images, "a.png"), (4, 2));
}

#[test]
fn a_reload_loads_an_image_whose_file_was_missing_when_it_appears() {
    let scratch = Scratch::new("pipeline-stamps-missing");
    let settings = settings(&["/bin/false"]);
    let env = Environment::default();
    let loading = bare_loading(&env, &settings);
    let document = crate::typeset::parse::parse("![x](a.png)\n");
    let parts = alone(&document, &scratch);
    let mut stamps = Stamps::of(&parts, &disk);
    let mut images = loaded(&parts, &loading);
    assert!(matches!(images.get(&"a.png".into()), Some(Err(_))));
    write_png(&scratch.join("a.png"), 4, 2, 1000);
    let mut loads = Loads::new();
    reconciled(&parts, &loading, &mut images, &mut stamps, &mut loads);
    let came = until(&mut loads, &"a.png".into());
    assert!(
        matches!(&came[..], [Arrived { image: Ok(image), .. }] if image.size() == (4, 2)),
        "{came:?}"
    );
}

#[test]
fn a_reload_keeps_an_image_that_has_no_file() {
    let settings = settings(&["/bin/false"]);
    let env = Environment::default();
    let loading = bare_loading(&env, &settings);
    let document = crate::typeset::parse::parse("![x](https://example.com/a.png)\n");
    let parts = alone(&document, Path::new(""));
    let mut stamps = Stamps::of(&parts, &disk);
    let mut images = Images::new();
    images.insert(
        "https://example.com/a.png",
        Err(crate::images::ImageError::Remote),
    );
    let mut loads = Loads::new();
    reconciled(&parts, &loading, &mut images, &mut stamps, &mut loads);
    assert!(loads.is_empty());
    assert_eq!(images.len(), 1);
    assert!(matches!(
        images.get(&"https://example.com/a.png".into()),
        Some(Err(crate::images::ImageError::Remote))
    ));
}

#[test]
fn a_reload_keeps_the_images_of_other_documents() {
    let settings = settings(&["/bin/false"]);
    let env = Environment::default();
    let loading = bare_loading(&env, &settings);
    let document = crate::typeset::parse::parse("![x](https://example.com/a.png)\n");
    // The reload is of the document numbered 3; the images of the
    // documents 0 and 1 belong to other views.
    let parts = [Part {
        number: 3,
        ..alone(&document, Path::new(""))[0]
    }];
    let mut stamps = Stamps::of(&parts, &disk);
    let mut images = Images::new();
    let remote =
        |document: usize| ImageKey::from("https://example.com/a.png").in_document(document);
    for number in [0, 1, 3] {
        images.insert(remote(number), Err(crate::images::ImageError::Remote));
    }
    // Twelve more of the document 0, in an order a hash map would not keep,
    // one of them come in the background, and one with an alt text.
    let many: Vec<ImageKey> = (0..12)
        .map(|n| ImageKey::from(format!("https://example.com/{n}.png").as_str()))
        .collect();
    for key in &many {
        images.insert(key.clone(), Err(crate::images::ImageError::Remote));
    }
    images.came(many[5].clone(), Err(crate::images::ImageError::Remote));
    images.note_alt(&many[7], "seven");
    // One of the others is shown, and one has an extent and no outcome.
    let pending = ImageKey::from("https://example.com/pending.png");
    images.shown = vec![many[5].clone()];
    images.sized(
        pending.clone(),
        crate::typeset::images::Measured {
            size: (3, 4),
            unit: crate::typeset::images::size::Unit::Css,
            bytes: 48,
            print: None,
        },
    );
    let order_of = |images: &Images| -> Vec<ImageKey> {
        let keys = images.iter().map(|(key, _)| key.clone());
        keys.filter(|key| key.document() == 0).collect()
    };
    let before = order_of(&images);
    let mut loads = Loads::new();
    reconciled(&parts, &loading, &mut images, &mut stamps, &mut loads);
    for number in [0, 1, 3] {
        assert!(
            matches!(
                images.get(&remote(number)),
                Some(Err(crate::images::ImageError::Remote))
            ),
            "the image of document {number}"
        );
    }
    assert!(images.take_replaced().is_empty());
    assert_eq!(order_of(&images), before, "the order of the others");
    assert!(
        images.late.contains(&many[5]),
        "the late mark of the others"
    );
    assert!(!images.late.contains(&many[4]));
    assert_eq!(images.alt(&many[7]).as_deref(), Some("seven"));
    assert_eq!(images.shown, vec![many[5].clone()], "the shown keys");
    let extent = images.extent(&pending);
    assert_eq!(extent.map(|(size, _)| size), Some((3, 4)), "the extent");
}

#[test]
fn a_reload_loads_a_diagram_that_failed_again_and_an_image_file_that_failed_it_does_not() {
    let scratch = Scratch::new("pipeline-failed-diagram");
    let settings = settings(&["/bin/false"]);
    let env = Environment::default();
    let loading = bare_loading(&env, &settings);
    let document =
        crate::typeset::parse::parse("![x](missing.png)\n\n```mermaid\nflowchart TD\n```\n");
    let parts = alone(&document, &scratch);
    let mut stamps = Stamps::of(&parts, &disk);
    let mut images = loaded(&parts, &loading);
    let diagram = ImageKey::rendered("mermaid", "flowchart TD\n")
        .with_look(loading.looks().diagram_look_loading());
    let missing = ImageKey::from("missing.png");
    assert!(matches!(images.get(&diagram), Some(Err(_))), "{images:?}");
    assert!(matches!(images.get(&missing), Some(Err(_))), "{images:?}");
    let mut loads = Loads::new();
    reconciled(&parts, &loading, &mut images, &mut stamps, &mut loads);
    // The diagram is drawn anew, and the failed image file, which did not
    // change, is not read again.
    assert!(loads.loading(&diagram));
    assert!(images.get(&diagram).is_none());
    assert!(!loads.loading(&missing));
    assert!(matches!(images.get(&missing), Some(Err(_))), "{images:?}");
}

/// The settings and environment for a run whose Mermaid diagrams the
/// shell script `script` draws, with its files in `scratch`.
fn scripted(scratch: &Scratch, script: &str) -> (Settings, Environment) {
    let path = scratch.join("draw.sh");
    std::fs::write(&path, script).unwrap();
    let path = path.to_string_lossy().into_owned();
    let settings = settings(&["/bin/sh", &path, "{input}", "{output}"]);
    let env = Environment {
        tmpdir: Some(scratch.as_os_str().to_owned()),
        ..Environment::default()
    };
    (settings, env)
}

/// Draws a diagram as an SVG square, once a file named as its first
/// line is in `scratch`; notes its process id, in a file named as that line
/// with `.pid` after it, that it started, in `started` with its source, and
/// that it got SIGINT, in a file with `.stopped` after the line, when it has
/// the time before it is killed. Without the file it draws in the end by
/// itself, after half a minute, longer than a test waits, so that a failing
/// test leaves no program running.
fn waiting_script(scratch: &Scratch) -> String {
    let dir = scratch.to_string_lossy();
    format!(
        "name=$(head -n 1 \"$1\")\n\
             trap \"touch '{dir}/$name.stopped'; exit 130\" INT\n\
             echo $$ > \"{dir}/$name.pid\"\n\
             echo \"$name\" >> '{dir}/started'\n\
             i=0; while [ ! -e \"{dir}/$name\" ] && [ $i -lt 1500 ]; do sleep 0.02; i=$((i+1)); done\n\
             printf '<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"8\" height=\"8\"/>' > \"$2\"\n"
    )
}

/// What comes of `loads` until `key` does, for at most ten seconds.
fn until(loads: &mut Loads, key: &ImageKey) -> Vec<Arrived> {
    let mut came = Vec::new();
    let done = crate::testing::comes_true(|| {
        came.extend(loads.poll());
        came.iter().any(|came| came.key == *key)
    });
    assert!(done, "{key:?} did not come: {came:?}");
    came
}

/// The process id that the [`waiting_script`] drawing `name` noted.
fn pid_of(scratch: &Scratch, name: &str) -> String {
    let pid = std::fs::read_to_string(scratch.join(format!("{name}.pid")));
    pid.unwrap().trim().to_owned()
}

/// Waits up to ten seconds for `path` to be there.
fn wait_for(path: &Path) {
    assert!(crate::testing::comes_true(|| path.exists()), "{path:?}");
}

#[test]
fn a_reload_in_the_background_keeps_what_it_has_and_loads_the_rest() {
    let scratch = Scratch::new("pipeline-background");
    write_png(&scratch.join("a.png"), 4, 2, 1000);
    let (settings, env) = scripted(&scratch, &waiting_script(&scratch));
    let loading = bare_loading(&env, &settings);
    let before = crate::typeset::parse::parse("![x](a.png)\n");
    let parts = alone(&before, &scratch);
    let mut stamps = Stamps::of(&parts, &disk);
    let mut images = loaded(&parts, &loading);
    let document = crate::typeset::parse::parse("![x](a.png)\n\n```mermaid\none\n```\n");
    let parts = alone(&document, &scratch);
    let mut loads = Loads::new();
    reconciled(&parts, &loading, &mut images, &mut stamps, &mut loads);
    let diagram = ImageKey::rendered("mermaid", "one\n");
    assert_eq!(size_of(&images, "a.png"), (4, 2));
    assert!(images.get(&diagram).is_none());
    assert!(loads.loading(&diagram));
    assert_eq!(loads.progress(), Some((0, 1)));
    std::fs::write(scratch.join("one"), "").unwrap();
    let came = until(&mut loads, &diagram);
    assert!(
        matches!(
            came[..],
            [Arrived {
                image: Ok(Loaded::Pixels(Source::Svg(_))),
                ..
            }]
        ),
        "{came:?}"
    );
    assert!(loads.is_empty());
    assert_eq!(loads.progress(), None);
}

#[test]
fn a_newer_reload_stops_the_loads_it_no_longer_wants_and_keeps_the_others() {
    let scratch = Scratch::new("pipeline-newer");
    let (settings, env) = scripted(&scratch, &waiting_script(&scratch));
    let loading = bare_loading(&env, &settings);
    let both = crate::typeset::parse::parse("```mermaid\none\n```\n\n```mermaid\ntwo\n```\n");
    let parts = alone(&both, &scratch);
    let (mut images, mut stamps, mut loads) =
        (Images::new(), Stamps::of(&parts, &disk), Loads::new());
    reconciled(&parts, &loading, &mut images, &mut stamps, &mut loads);
    assert_eq!(loads.progress(), Some((0, 2)));
    // Both programs run before the newer reload.
    let started = || std::fs::read_to_string(scratch.join("started")).unwrap_or_default();
    let both = crate::testing::comes_true(|| started().lines().count() >= 2);
    assert!(both, "{:?}", started());
    let one = crate::typeset::parse::parse("```mermaid\none\n```\n");
    let parts = alone(&one, &scratch);
    reconciled(&parts, &loading, &mut images, &mut stamps, &mut loads);
    // Ended by the SIGINT, or killed after its grace.
    let two = pid_of(&scratch, "two");
    let ended = crate::testing::comes_true(|| !crate::testing::runs(&two));
    assert!(ended, "two still runs");
    assert!(crate::testing::runs(&pid_of(&scratch, "one")));
    assert!(!scratch.join("one.stopped").exists());
    assert_eq!(
        loads.keys().collect::<Vec<_>>(),
        [&ImageKey::rendered("mermaid", "one\n")]
    );
    assert_eq!(loads.progress(), Some((0, 1)));
    std::fs::write(scratch.join("one"), "").unwrap();
    std::fs::write(scratch.join("two"), "").unwrap();
    let key = ImageKey::rendered("mermaid", "one\n");
    let came = until(&mut loads, &key);
    assert_eq!(came.len(), 1, "{came:?}");
    // Drawn once: the load the first reload started carried on.
    let mut started = started();
    started.retain(|c| c != '\n');
    assert_eq!(started.matches("one").count(), 1, "{started}");
}

#[test]
fn stopping_the_loads_ends_their_programs_before_it_returns() {
    let scratch = Scratch::new("pipeline-stop");
    let (settings, env) = scripted(&scratch, &waiting_script(&scratch));
    let loading = bare_loading(&env, &settings);
    let document = crate::typeset::parse::parse("```mermaid\none\n```\n");
    let parts = alone(&document, &scratch);
    let (mut images, mut stamps, mut loads) =
        (Images::new(), Stamps::of(&parts, &disk), Loads::new());
    reconciled(&parts, &loading, &mut images, &mut stamps, &mut loads);
    wait_for(&scratch.join("started"));
    let start = std::time::Instant::now();
    loads.stop();
    assert!(!crate::testing::runs(&pid_of(&scratch, "one")));
    assert!(start.elapsed() < std::time::Duration::from_secs(5));
    assert!(loads.is_empty());
    assert!(loads.poll().is_empty());
}

#[test]
fn a_reload_in_the_background_loads_a_changed_file_again_and_sets_the_old_image_aside() {
    let scratch = Scratch::new("pipeline-background-stamps");
    write_png(&scratch.join("a.png"), 4, 2, 1000);
    write_png(&scratch.join("b.png"), 2, 2, 1000);
    let settings = settings(&["/bin/false"]);
    let env = Environment::default();
    let loading = bare_loading(&env, &settings);
    let before = crate::typeset::parse::parse("![x](a.png)\n\n![y](b.png)\n");
    let parts = alone(&before, &scratch);
    let mut stamps = Stamps::of(&parts, &disk);
    let mut images = loaded(&parts, &loading);
    write_png(&scratch.join("a.png"), 6, 3, 2000);
    let document = crate::typeset::parse::parse("![x](a.png)\n");
    let parts = alone(&document, &scratch);
    let mut loads = Loads::new();
    reconciled(&parts, &loading, &mut images, &mut stamps, &mut loads);
    assert!(images.is_empty(), "{images:?}");
    let mut replaced: Vec<_> = (images.take_replaced().into_iter())
        .map(|(key, image)| (key.to_string(), image.size()))
        .collect();
    replaced.sort();
    assert_eq!(
        replaced,
        [("a.png".to_owned(), (4, 2)), ("b.png".to_owned(), (2, 2))]
    );
    let came = until(&mut loads, &"a.png".into());
    assert!(
        matches!(&came[..], [Arrived { image: Ok(image), .. }] if image.size() == (6, 3)),
        "{came:?}"
    );
}

#[test]
fn overlapping_reloads_run_no_more_programs_at_once_than_one_reload() {
    let scratch = Scratch::new("pipeline-at-once");
    let (settings, env) = scripted(&scratch, &waiting_script(&scratch));
    let loading = bare_loading(&env, &settings);
    let diagrams = |names: &[&str]| {
        let blocks: Vec<String> = (names.iter())
            .map(|name| format!("```mermaid\n{name}\n```\n"))
            .collect();
        crate::typeset::parse::parse(&blocks.join("\n"))
    };
    let started = || {
        let started = std::fs::read_to_string(scratch.join("started")).unwrap_or_default();
        started.lines().count()
    };
    let wait_until = |count| {
        let came = crate::testing::comes_true(|| started() >= count);
        assert!(came, "{} of {count} started", started());
    };
    let first = diagrams(&["a1", "a2", "a3", "a4"]);
    let parts = alone(&first, &scratch);
    let (mut images, mut stamps, mut loads) =
        (Images::new(), Stamps::of(&parts, &disk), Loads::new());
    reconciled(&parts, &loading, &mut images, &mut stamps, &mut loads);
    wait_until(4);
    // Four more, while the first four, still wanted, are drawing.
    let both = diagrams(&["a1", "a2", "a3", "a4", "b1", "b2", "b3", "b4"]);
    let parts = alone(&both, &scratch);
    reconciled(&parts, &loading, &mut images, &mut stamps, &mut loads);
    std::thread::sleep(std::time::Duration::from_millis(500));
    assert_eq!(started(), crate::load::runner::AT_ONCE);
    // One ends, and one more starts.
    std::fs::write(scratch.join("a1"), "").unwrap();
    wait_until(5);
    std::thread::sleep(std::time::Duration::from_millis(300));
    assert_eq!(started(), 5);
    for name in ["a2", "a3", "a4", "b1", "b2", "b3", "b4"] {
        std::fs::write(scratch.join(name), "").unwrap();
    }
    let mut came = 0;
    let all = crate::testing::comes_true(|| {
        came += loads.poll().len();
        came >= 8
    });
    assert!(all, "{came} came");
    assert_eq!(came, 8);
}

#[test]
fn the_inline_pictures_load_when_asked_for_and_only_those_that_are_missing() {
    let scratch = Scratch::new("pipeline-inline");
    let settings = settings(&["/bin/false"]);
    let env = Environment::default();
    let loading = bare_loading(&env, &settings);
    write_png(&scratch.join("a.png"), 4, 2, 1000);
    write_png(&scratch.join("f.png"), 3, 3, 1000);
    let document = crate::typeset::parse::parse("![alone](f.png)\n\nText ![a](a.png) in a line.\n");
    let parts = alone(&document, &scratch);
    // Without reading mode the lone image is all there is to load.
    let mut images = loaded(&parts, &loading);
    assert!(images.get(&"f.png".into()).is_some());
    assert!(images.get(&"a.png".into()).is_none());
    let mut loads = Loads::new();
    let parts = reading(&parts);
    want(&parts, &loading, &images, &mut loads);
    // Only the one in the line loads; the other is held, untouched.
    assert_eq!(loads.keys().collect::<Vec<_>>(), [&ImageKey::from("a.png")]);
    assert!(images.get(&"f.png".into()).is_some());
    let came = until(&mut loads, &"a.png".into());
    assert!(
        matches!(&came[..], [Arrived { image: Ok(image), .. }] if image.size() == (4, 2)),
        "{came:?}"
    );
    // Asked again, while it is loading or held, it starts nothing.
    images.came(
        "a.png".into(),
        Ok(came
            .into_iter()
            .next()
            .unwrap()
            .image
            .unwrap()
            .pixels()
            .unwrap()),
    );
    want(&parts, &loading, &images, &mut loads);
    assert!(loads.is_empty());
}

/// What the loads of the entry points below are given: no program draws
/// anything, and a heading is drawn in cells of 10 × 20 pixels.
fn plain_loading<'a>(env: &'a Environment, settings: &'a Settings) -> Loading<'a> {
    Loading {
        env,
        settings,
        diagrams: settings.diagrams,
        max_file_size: super::super::DEFAULT_MAX_FILE_SIZE,
        theme: Paper::Light,
        formula: FormulaColors::default(),
        largest: None,
        playback: crate::typeset::caps::Playback::Terminal,
        // Headings are drawn with a font, which the threads of the loads
        // take from here.
        fonts: Arc::new(Fonts::fixture()),
        pdf: None,
        headings: None,
    }
}

/// As `plain_loading`, but with no fonts. These tests were written with no
/// fonts, and draw no text with one. The fonts also reach `load::Context`
/// and draw text in SVGs, so a test that draws text needs `plain_loading`.
fn bare_loading<'a>(env: &'a Environment, settings: &'a Settings) -> Loading<'a> {
    Loading {
        fonts: Arc::new(Fonts::none()),
        pdf: None,
        ..plain_loading(env, settings)
    }
}

fn heading_look() -> HeadingLook {
    let level = crate::images::LevelLook {
        rows: 2,
        font_px: 30.0,
        bold: true,
        italic: false,
        color: [0x20, 0x60, 0xd0],
        code: crate::images::CodeLook {
            color: [0xe0, 0x20, 0xe0],
            background: None,
            padding: true,
        },
    };
    HeadingLook {
        cell: (10, 20),
        levels: [level; 6],
        marking: None,
    }
}

fn square() -> Result<Source, ImageError> {
    Ok(Source::Raster((image::RgbaImage::new(2, 2)).into()))
}

/// The key of the heading `# Kiri`, drawn as `heading_look` says.
fn heading_key() -> ImageKey {
    let document = crate::typeset::parse::parse("# Kiri\n");
    let parts = alone(&document, Path::new("."));
    let (settings, env) = (settings(&["/bin/false"]), Environment::default());
    let loading = Loading {
        headings: Some(heading_look()),
        ..plain_loading(&env, &settings)
    };
    let [job] = &jobs(&parts, &loading)[..] else {
        panic!("one heading")
    };
    job.key.clone()
}

#[test]
fn loading_in_the_background_leaves_the_loads_of_other_images_under_way() {
    let scratch = Scratch::new("pipeline-leaves-others");
    write_png(&scratch.join("a.png"), 4, 2, 1000);
    let settings = settings(&["/bin/false"]);
    let env = Environment::default();
    let loading = plain_loading(&env, &settings);
    let document = crate::typeset::parse::parse("![x](a.png)\n");
    let parts = alone(&document, &scratch);
    let (mut images, mut loads) = (Images::new(), Loads::new());
    let other = loads.expect("other.png");
    load_in_background(&parts, &loading, &mut images, &mut loads);
    assert!(loads.loading(&"other.png".into()));
    assert!(!other.stopped());
    assert!(loads.loading(&"a.png".into()));
    assert_eq!(loads.progress(), Some((0, 2)));
    until(&mut loads, &"a.png".into());
    // The other load, still under way, comes as it was started.
    other.come(square());
    assert_eq!(loads.poll().len(), 1);
    assert!(loads.is_empty());
}

#[test]
fn loading_in_the_background_starts_an_image_under_way_anew_and_drops_the_old_result() {
    let scratch = Scratch::new("pipeline-restarts");
    write_png(&scratch.join("a.png"), 4, 2, 1000);
    let settings = settings(&["/bin/false"]);
    let env = Environment::default();
    let loading = plain_loading(&env, &settings);
    let document = crate::typeset::parse::parse("![x](a.png)\n");
    let parts = alone(&document, &scratch);
    let (mut images, mut loads) = (Images::new(), Loads::new());
    let old = loads.expect("a.png");
    load_in_background(&parts, &loading, &mut images, &mut loads);
    assert!(old.stopped());
    assert!(loads.loading(&"a.png".into()));
    assert_eq!(loads.progress(), Some((0, 1)));
    // What the stopped load brings is dropped; the new one's is not.
    old.come(Ok(Source::Raster((image::RgbaImage::new(9, 9)).into())));
    let came = until(&mut loads, &"a.png".into());
    assert!(
        matches!(&came[..], [Arrived { image: Ok(image), .. }] if image.size() == (4, 2)),
        "{came:?}"
    );
}

#[test]
fn wanting_a_heading_carries_on_one_under_way_and_loads_one_that_is_not_held() {
    let document = crate::typeset::parse::parse("# Kiri\n");
    let parts = alone(&document, Path::new("."));
    let (settings, env) = (settings(&["/bin/false"]), Environment::default());
    let loading = Loading {
        headings: Some(heading_look()),
        ..plain_loading(&env, &settings)
    };
    let key = heading_key();
    let (mut images, mut loads) = (Images::new(), Loads::new());
    let heading = loads.expect(key.clone());
    want(&parts, &loading, &images, &mut loads);
    // The one under way is not stopped, nor started again.
    assert!(!heading.stopped());
    assert_eq!(loads.progress(), Some((0, 1)));
    heading.come(square());
    assert_eq!(loads.poll().len(), 1);
    assert!(!loads.loading(&key));
    // Wanted with nothing held for it, it starts.
    want(&parts, &loading, &images, &mut loads);
    assert!(loads.loading(&key));
    assert_eq!(loads.progress(), Some((0, 1)));
    let came = until(&mut loads, &key);
    assert!(
        matches!(&came[..], [Arrived { image: Ok(_), .. }]),
        "{came:?}"
    );
    // Held, it is not wanted again.
    images.came(key.clone(), square());
    want(&parts, &loading, &images, &mut loads);
    assert!(loads.is_empty());
}

#[test]
fn wanting_the_inline_pictures_carries_on_a_load_under_way_and_loads_one_that_is_not() {
    let scratch = Scratch::new("pipeline-inline-leaves");
    write_png(&scratch.join("a.png"), 4, 2, 1000);
    let settings = settings(&["/bin/false"]);
    let env = Environment::default();
    let loading = plain_loading(&env, &settings);
    let document = crate::typeset::parse::parse("Text ![a](a.png) in a line.\n");
    let parts = reading(&alone(&document, &scratch));
    let (images, mut loads) = (Images::new(), Loads::new());
    let under_way = loads.expect("a.png");
    want(&parts, &loading, &images, &mut loads);
    assert!(!under_way.stopped());
    assert_eq!(loads.progress(), Some((0, 1)));
    // The load under way is the one that comes.
    under_way.come(Ok(Source::Raster((image::RgbaImage::new(5, 5)).into())));
    let came = loads.poll();
    assert!(
        matches!(&came[..], [Arrived { image: Ok(image), .. }] if image.size() == (5, 5)),
        "{came:?}"
    );
    // Not loaded, nor loading: it starts.
    want(&parts, &loading, &images, &mut loads);
    assert!(loads.loading(&"a.png".into()));
    until(&mut loads, &"a.png".into());
}

#[test]
fn a_reload_carries_on_a_load_under_way_of_an_image_still_shown_and_stops_the_rest() {
    let scratch = Scratch::new("pipeline-reload-expect");
    write_png(&scratch.join("a.png"), 4, 2, 1000);
    let settings = settings(&["/bin/false"]);
    let env = Environment::default();
    let loading = plain_loading(&env, &settings);
    let document = crate::typeset::parse::parse("![x](a.png)\n");
    let parts = alone(&document, &scratch);
    let (mut images, mut stamps, mut loads) =
        (Images::new(), Stamps::of(&parts, &disk), Loads::new());
    let shown = loads.expect("a.png");
    let gone = loads.expect("gone.png");
    reconciled(&parts, &loading, &mut images, &mut stamps, &mut loads);
    assert!(!shown.stopped());
    assert!(gone.stopped());
    assert_eq!(loads.keys().collect::<Vec<_>>(), [&ImageKey::from("a.png")]);
    assert_eq!(loads.progress(), Some((0, 1)));
    // The load that was under way is the one that comes.
    shown.come(Ok(Source::Raster((image::RgbaImage::new(7, 7)).into())));
    let came = loads.poll();
    assert!(
        matches!(&came[..], [Arrived { image: Ok(image), .. }] if image.size() == (7, 7)),
        "{came:?}"
    );
    assert!(loads.is_empty());
}

#[test]
fn a_reload_starts_a_load_under_way_anew_when_its_file_changed_again() {
    let scratch = Scratch::new("pipeline-reload-again");
    write_png(&scratch.join("a.png"), 4, 2, 1000);
    let settings = settings(&["/bin/false"]);
    let env = Environment::default();
    let loading = plain_loading(&env, &settings);
    let document = crate::typeset::parse::parse("![x](a.png)\n");
    let parts = alone(&document, &scratch);
    let mut stamps = Stamps::of(&parts, &disk);
    let mut images = loaded(&parts, &loading);
    write_png(&scratch.join("a.png"), 6, 3, 2000);
    let mut loads = Loads::new();
    let old = loads.expect("a.png");
    reconciled(&parts, &loading, &mut images, &mut stamps, &mut loads);
    assert!(old.stopped());
    assert_eq!(loads.progress(), Some((0, 1)));
    old.come(Ok(Source::Raster((image::RgbaImage::new(7, 7)).into())));
    let came = until(&mut loads, &"a.png".into());
    assert!(
        matches!(&came[..], [Arrived { image: Ok(image), .. }] if image.size() == (6, 3)),
        "{came:?}"
    );
}

/// A document with a heading, an image file and a diagram, and a loading
/// that draws the heading as an image.
const MEASURED: &str = "# Kiri\n\n![x](a.png)\n\n```mermaid\none\n```\n";

#[test]
fn the_images_planned_for_paging_are_those_loading_in_the_background_waits_for() {
    let scratch = Scratch::new("pipeline-measured");
    write_png(&scratch.join("a.png"), 4, 2, 1000);
    let settings = settings(&["/bin/false"]);
    let env = Environment::default();
    let loading = Loading {
        headings: Some(heading_look()),
        ..plain_loading(&env, &settings)
    };
    let document = crate::typeset::parse::parse(MEASURED);
    let parts = alone(&document, &scratch);
    let planned = planned_keys(&parts, &loading);
    let mut waited = Images::new();
    let mut loads = Loads::new();
    load_in_background(&parts, &loading, &mut waited, &mut loads);
    loads.halt();
    assert_eq!(waited.shown.len(), 3, "a heading, an image and a diagram");
    assert_eq!(planned, waited.shown);
}

#[test]
fn loading_before_the_pager_measures_a_picture_that_may_go_and_draws_the_rest() {
    // A heading, an image file and a diagram: the image is only measured,
    // as the pager decodes it when the view comes near it.
    let scratch = Scratch::new("pipeline-measures-first");
    write_png(&scratch.join("a.png"), 4, 2, 1000);
    let settings = settings(&["/bin/false"]);
    let env = Environment::default();
    let loading = Loading {
        headings: Some(heading_look()),
        ..plain_loading(&env, &settings)
    };
    let document = crate::typeset::parse::parse(MEASURED);
    let parts = alone(&document, &scratch);
    let runner = crate::load::testing::Expecting::default();
    let mut loads = Loads::with(Box::new(runner.clone()));
    load_in_background(&parts, &loading, &mut Images::new(), &mut loads);
    let started: Vec<(bool, bool)> = (runner.0.borrow().iter())
        .map(|(key, arrival)| (*key == ImageKey::from("a.png"), arrival.measures()))
        .collect();
    assert_eq!(started.len(), 3, "{started:?}");
    for (picture, measures) in started {
        assert_eq!(measures, picture, "only the picture is measured");
    }
    // The measure is a load as the others are: the wait goes on for it.
    assert_eq!(loads.progress(), Some((0, 3)));
}

#[test]
fn a_reload_carries_on_a_load_under_way_of_an_image_it_holds() {
    let scratch = Scratch::new("pipeline-reload-held");
    write_png(&scratch.join("a.png"), 4, 2, 1000);
    let settings = settings(&["/bin/false"]);
    let env = Environment::default();
    let loading = plain_loading(&env, &settings);
    let document = crate::typeset::parse::parse("![x](a.png)\n");
    let parts = alone(&document, &scratch);
    let mut stamps = Stamps::of(&parts, &disk);
    let mut images = loaded(&parts, &loading);
    let mut loads = Loads::new();
    let under_way = loads.expect("a.png");
    reconciled(&parts, &loading, &mut images, &mut stamps, &mut loads);
    assert_eq!(size_of(&images, "a.png"), (4, 2));
    assert!(!under_way.stopped());
    assert!(loads.loading(&"a.png".into()));
}

#[test]
fn the_jobs_of_the_parts_are_their_heading_image_and_diagram_in_the_order_of_the_documents() {
    let settings = settings(&["/bin/false"]);
    let env = Environment::default();
    let loading = Loading {
        headings: Some(heading_look()),
        ..plain_loading(&env, &settings)
    };
    let document = crate::typeset::parse::parse(MEASURED);
    let parts = alone(&document, Path::new("."));
    let jobs = jobs(&parts, &loading);
    let keys: Vec<ImageKey> = jobs.iter().map(|job| job.key.clone()).collect();
    assert_eq!(keys, planned_keys(&parts, &loading));
    assert_eq!(keys.len(), 3, "{keys:?}");
    assert!(matches!(jobs[0].compute, What::Heading { .. }), "{jobs:?}");
    assert!(jobs[0].fetch.is_none());
    assert!(matches!(jobs[1].compute, What::Decode), "{jobs:?}");
    assert!(jobs[1].fetch.is_some());
    assert!(matches!(jobs[2].compute, What::Diagram { .. }), "{jobs:?}");
    // Nothing started, and no heading without a look.
    let without = plain_loading(&env, &settings);
    assert_eq!(super::jobs(&parts, &without).len(), 2);
}

#[test]
fn the_jobs_of_a_part_include_the_pictures_in_text_only_when_it_reads_them() {
    let settings = settings(&["/bin/false"]);
    let env = Environment::default();
    let loading = plain_loading(&env, &settings);
    let document = crate::typeset::parse::parse("![alone](f.png)\n\nText ![a](a.png) in a line.\n");
    let mut parts = alone(&document, Path::new("."));
    let keys = |parts: &[Part]| -> Vec<String> {
        (jobs(parts, &loading).iter())
            .map(|job| job.key.to_string())
            .collect()
    };
    assert_eq!(keys(&parts), ["f.png"]);
    parts[0].inline_images = true;
    assert_eq!(keys(&parts), ["f.png", "a.png"]);
}

/// Whether the load of `animated.gif` through the queue keeps its frames,
/// on a terminal where `playback` plays them.
fn keeps_frames(playback: crate::typeset::caps::Playback) -> bool {
    let scratch = Scratch::new("pipeline-animated");
    std::fs::copy(
        crate::load::tests::fixtures().join("images/animated.gif"),
        scratch.join("animated.gif"),
    )
    .unwrap();
    let document = crate::typeset::parse::parse("![a](animated.gif)\n");
    let settings = settings(&[]);
    let env = Environment::default();
    let loading = Loading {
        playback,
        ..plain_loading(&env, &settings)
    };
    let images = loaded(&alone(&document, &scratch), &loading);
    matches!(
        images.get(&"animated.gif".into()),
        Some(Ok(Source::Animated(_)))
    )
}

#[test]
fn the_queue_keeps_an_animation_s_frames_only_when_the_terminal_plays_them() {
    use crate::typeset::caps::Playback::{None, Redraw, Terminal};
    assert!(keeps_frames(Terminal));
    assert!(keeps_frames(Redraw));
    // Behind tmux, printing, or without graphics.
    assert!(!keeps_frames(None));
}

#[test]
fn a_reload_of_a_changed_file_clears_the_size_noted_for_its_evicted_picture() {
    let scratch = Scratch::new("pipeline-evicted");
    write_png(&scratch.join("a.png"), 4, 2, 1000);
    write_png(&scratch.join("b.png"), 8, 8, 1000);
    let settings = settings(&["/bin/false"]);
    let env = Environment::default();
    let loading = bare_loading(&env, &settings);
    let document = crate::typeset::parse::parse("![x](a.png)\n");
    let other = crate::typeset::parse::parse("![y](b.png)\n");
    let parts = alone(&document, &scratch);
    let other_part = [Part {
        number: 3,
        ..alone(&other, &scratch)[0]
    }];
    let mut stamps = Stamps::of(&parts, &disk);
    let mut images = loaded(&parts, &loading);
    images.extend(loaded(&other_part, &loading));
    let (a, b) = (
        ImageKey::from("a.png"),
        ImageKey::from("b.png").in_document(3),
    );
    assert!(images.evict(&a).is_some() && images.evict(&b).is_some());
    assert_eq!(
        images.extent(&a),
        Some(((4, 2), crate::typeset::images::size::Unit::Pixel))
    );

    // The file changed while its pixels were let go of: no size of the old
    // file stays, and the picture is not evicted but to be loaded.
    write_png(&scratch.join("a.png"), 6, 3, 2000);
    let mut loads = Loads::new();
    reconciled(&parts, &loading, &mut images, &mut stamps, &mut loads);
    assert!(!images.is_evicted(&a));
    assert_eq!(images.extent(&a), None);
    assert!(images.get(&a).is_none());
    let came = until(&mut loads, &"a.png".into());
    assert!(
        matches!(&came[..], [Arrived { image: Ok(image), .. }] if image.size() == (6, 3)),
        "{came:?}"
    );
    // The other document's evicted picture is as it was.
    assert!(images.is_evicted(&b));
    assert_eq!(
        images.extent(&b),
        Some(((8, 8), crate::typeset::images::size::Unit::Pixel))
    );
}

#[test]
fn a_reload_keeps_the_notes_of_unchanged_files_and_measures_only_the_changed_one() {
    let scratch = Scratch::new("pipeline-notes");
    write_png(&scratch.join("a.png"), 100, 100, 1000);
    write_png(&scratch.join("b.png"), 100, 100, 1000);
    let settings = settings(&["/bin/false"]);
    let env = Environment::default();
    let loading = bare_loading(&env, &settings);
    let document = crate::typeset::parse::parse("![x](a.png)\n\n![y](b.png)\n");
    let parts = alone(&document, &scratch);
    let mut stamps = Stamps::of(&parts, &disk);
    let mut images = loaded(&parts, &loading);
    let (a, b) = (ImageKey::from("a.png"), ImageKey::from("b.png"));
    assert!(images.evict(&a).is_some() && images.evict(&b).is_some());
    // The file `a.png` grows; `b.png` is as it was.
    write_png(&scratch.join("a.png"), 200, 100, 2000);
    let mut loads = Loads::new();
    reload_in_background(
        &parts,
        &loading,
        &mut images,
        &mut stamps,
        &disk,
        &mut loads,
    );
    let order: Vec<_> = images.iter().map(|(key, _)| key.clone()).collect();
    assert!(order.is_empty(), "no pixels are held: {order:?}");
    // The unchanged file keeps its rows: its note.
    assert!(images.is_evicted(&b));
    assert_eq!(
        images.extent(&b),
        Some(((100, 100), crate::typeset::images::size::Unit::Pixel))
    );
    assert_eq!(images.evicted_bytes(&b), Some(40000));
    assert!(!images.is_evicted(&a) && images.extent(&a).is_none());
    // The pager asks for what it has no note of, measured, and for nothing
    // that it has a note of and does not protect.
    let jobs = jobs(&parts, &loading);
    let keys: Vec<&ImageKey> = jobs.iter().map(|job| &job.key).collect();
    let may_go: Vec<bool> = jobs.iter().map(|job| job.may_go()).collect();
    let wanted = crate::session::eviction::wanted(
        &keys,
        &may_go,
        &[],
        (&images, &Default::default()),
        std::collections::HashSet::new,
    );
    assert_eq!(wanted, [(0, Need::Measure)]);
    loads.want(&jobs, wanted);
    assert_eq!(loads.keys().collect::<Vec<_>>(), [&a]);
    // Only the size of the changed file comes, and notes the new rows.
    let came = until(&mut loads, &a);
    let [
        Arrived {
            image: Ok(Loaded::Size(measured)),
            ..
        },
    ] = &came[..]
    else {
        panic!("a size was to come: {came:?}");
    };
    assert_eq!(measured.size, (200, 100));
    Loaded::record(&mut images, a.clone(), Ok(Loaded::Size(*measured)), true);
    assert_eq!(
        images.extent(&a),
        Some(((200, 100), crate::typeset::images::size::Unit::Pixel))
    );
    assert!(images.get(&a).is_none());
    let order: Vec<_> = images.size_notes(&[0]).into_keys().collect();
    assert_eq!(order.len(), 2, "{order:?}");
}

#[test]
fn a_reload_keeps_the_print_of_a_picture_let_go_of_only_while_its_file_is_unchanged() {
    let scratch = Scratch::new("pipeline-prints");
    write_png(&scratch.join("a.png"), 10, 10, 1000);
    write_png(&scratch.join("b.png"), 10, 10, 1000);
    let settings = settings(&["/bin/false"]);
    let env = Environment::default();
    let loading = bare_loading(&env, &settings);
    let document = crate::typeset::parse::parse("![x](a.png)\n\n![y](b.png)\n");
    let parts = alone(&document, &scratch);
    let mut stamps = Stamps::of(&parts, &disk);
    let mut images = loaded(&parts, &loading);
    let (a, b) = (ImageKey::from("a.png"), ImageKey::from("b.png"));
    let prints = [&a, &b].map(|key| images.print(key).expect("a print"));
    assert!(images.evict(&a).is_some() && images.evict(&b).is_some());
    // `a.png` changes to other pixels of the same size; `b.png` does not.
    let mut png = std::io::Cursor::new(Vec::new());
    let blue = image::RgbaImage::from_pixel(10, 10, image::Rgba([0, 0, 255, 255]));
    blue.write_to(&mut png, image::ImageFormat::Png).unwrap();
    std::fs::write(scratch.join("a.png"), png.into_inner()).unwrap();
    let file = std::fs::File::options()
        .write(true)
        .open(scratch.join("a.png"))
        .unwrap();
    file.set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(2000))
        .unwrap();
    let mut loads = Loads::new();
    reconciled(&parts, &loading, &mut images, &mut stamps, &mut loads);
    // The unchanged file keeps its print with its note: its copies serve.
    assert!(images.is_evicted(&b));
    assert_eq!(images.print(&b), Some(prints[1]));
    // The changed one has none, so no copy of the old pixels is found, and
    // its new pixels have another.
    assert_eq!(images.print(&a), None);
    let Some(Arrived { image, .. }) = until(&mut loads, &a).into_iter().next() else {
        panic!("the changed file was to be read");
    };
    images.came(a.clone(), Loaded::into_pixels(image));
    assert!(images.print(&a).is_some_and(|print| print != prints[0]));
}

#[test]
fn a_reload_of_the_top_document_keeps_the_prints_of_the_covered_ones() {
    let scratch = Scratch::new("pipeline-covered-prints");
    write_png(&scratch.join("a.png"), 4, 2, 1000);
    write_png(&scratch.join("b.png"), 8, 8, 1000);
    write_png(&scratch.join("c.png"), 6, 6, 1000);
    let settings = settings(&["/bin/false"]);
    let env = Environment::default();
    let loading = bare_loading(&env, &settings);
    let document = crate::typeset::parse::parse("![x](a.png)\n");
    let covered = crate::typeset::parse::parse("![y](b.png)\n\n![z](c.png)\n");
    let parts = alone(&document, &scratch);
    let covered_part = [Part {
        number: 3,
        ..alone(&covered, &scratch)[0]
    }];
    let mut stamps = Stamps::of(&parts, &disk);
    let mut images = loaded(&parts, &loading);
    images.extend(loaded(&covered_part, &loading));
    let (b, c) = (
        ImageKey::from("b.png").in_document(3),
        ImageKey::from("c.png").in_document(3),
    );
    let prints = [&b, &c].map(|key| images.print(key));
    assert!(prints.iter().all(Option::is_some));
    assert!(images.evict(&b).is_some());
    let mut loads = Loads::new();
    reconciled(&parts, &loading, &mut images, &mut stamps, &mut loads);
    // The covered document's pictures keep their prints, the one let go of
    // among them, which then names the copies reading mode kept of it.
    assert!(images.is_evicted(&b));
    assert_eq!([&b, &c].map(|key| images.print(key)), prints);
}

#[test]
fn only_an_image_file_shown_nowhere_in_text_may_have_its_pixels_let_go_of() {
    let settings = settings(&["/bin/false"]);
    let env = Environment::default();
    let loading = Loading {
        headings: Some(heading_look()),
        ..plain_loading(&env, &settings)
    };
    // `b.png` is a block of its own and in a line of text too.
    let source = "# Title\n\n![alone](f.png)\n\n![b](b.png)\n\nText ![a](a.png) and \
                  ![b](b.png).\n\n```mermaid\ngraph TD; A-->B\n```\n";
    let document = crate::typeset::parse::parse(source);
    let mut parts = alone(&document, Path::new("."));
    let may_go = |parts: &[Part]| -> Vec<(String, bool)> {
        (jobs(parts, &loading).iter())
            .map(|job| (job.key.to_string(), job.may_go()))
            .collect()
    };
    let named = |found: Vec<(String, bool)>| -> Vec<(String, bool)> {
        (found.into_iter())
            .filter(|(key, _)| key.ends_with(".png"))
            .collect()
    };
    assert_eq!(
        named(may_go(&parts)),
        [("f.png".to_owned(), true), ("b.png".to_owned(), true)]
    );
    parts[0].inline_images = true;
    assert_eq!(
        named(may_go(&parts)),
        [
            ("f.png".to_owned(), true),
            ("b.png".to_owned(), false),
            ("a.png".to_owned(), false)
        ]
    );
    // The heading and the diagram never go.
    let others: Vec<bool> = (jobs(&parts, &loading).iter())
        .filter(|job| !job.key.to_string().ends_with(".png"))
        .map(crate::images::Job::may_go)
        .collect();
    assert_eq!(others, [false, false]);
}

#[test]
fn an_image_file_is_a_job_that_reads_its_path_and_may_be_let_go_of() {
    let settings = settings(&["/bin/false"]);
    let env = Environment::default();
    let loading = plain_loading(&env, &settings);
    let document = Document::new(vec![crate::typeset::model::Block::ImageFile(
        "a#1.jpg".to_owned(),
    )]);
    let part = Part {
        number: 3,
        by_line: false,
        ..alone(&document, Path::new(""))[0]
    };
    let jobs = jobs(&[part], &loading);
    assert_eq!(jobs.len(), 1, "{jobs:?}");
    let job = &jobs[0];
    assert_eq!(job.key, ImageKey::from("a#1.jpg").in_document(3));
    assert!(
        matches!(&job.fetch, Some(Fetch::Path { path }) if path == Path::new("a#1.jpg")),
        "{:?}",
        job.fetch
    );
    assert!(job.may_go());
    assert!(job.measuring().is_some());
}

#[test]
fn an_image_file_is_read_from_the_path_its_part_gives_when_it_has_one() {
    // The name shown for a file is lossy for a path that is not UTF-8, so the
    // part carries the path the file was opened by.
    let settings = settings(&["/bin/false"]);
    let env = Environment::default();
    let loading = plain_loading(&env, &settings);
    let document =
        crate::typeset::model::Document::new(vec![crate::typeset::model::Block::ImageFile(
            "shown-name.jpg".to_owned(),
        )]);
    let part = Part {
        base: Path::new("dir/real-path.jpg"),
        ..alone(&document, Path::new(""))[0]
    };
    let jobs = jobs(&[part], &loading);
    assert!(
        matches!(&jobs[0].fetch, Some(Fetch::Path { path }) if path == Path::new("dir/real-path.jpg")),
        "{:?}",
        jobs[0].fetch
    );
    assert_eq!(jobs[0].key, ImageKey::from("shown-name.jpg").in_document(0));
}

#[test]
fn the_pages_of_a_pdf_are_jobs_of_its_worker_that_hold_no_place_of_a_program() {
    use crate::load::jobs::What;
    use crate::load::worker::limits::Limits;
    use crate::load::worker::protocol::Source as Pdf;
    use crate::load::worker::share::Share;
    use crate::load::worker::workers::PdfWorkers;
    use crate::typeset::images::size::PageRoom;
    use crate::typeset::model::{Block, PdfPage};

    let (env, settings) = (Environment::default(), settings(&[]));
    let seat = crate::load::worker::pool::WorkerPool::default().seat(0);
    let worker = Share::start(Pdf::Path("a.pdf".into()), Limits { cpu: 1, heap: 1 }, seat).unwrap();
    let room = PageRoom {
        cell: (10, 20),
        columns: 60,
        rows: 297,
        zoom: 100,
    };
    let loading = bare_loading(&env, &settings).with_pdf(room, PdfWorkers::one(0, worker));
    let document = Document::new(vec![
        Block::PdfPage(PdfPage::new(1, 595.0, 842.0)),
        Block::PdfPage(PdfPage::new(2, 100.0, 10_000.0)),
    ]);
    let jobs = jobs(&alone(&document, Path::new("")), &loading);
    let pages: Vec<_> = (jobs.iter())
        .map(|job| {
            let page = match &job.compute {
                What::Page(page) => Some((page.number, page.width, page.tallest)),
                _ => None,
            };
            (
                job.key.to_string(),
                page,
                job.program,
                job.context.workers.get(0).is_some(),
            )
        })
        .collect();
    // 60 columns of 10 pixels are 600 wide when drawn; the second page, tall
    // and narrow, is shrunk to the rows an image may cover. Each may be as
    // tall as its shape makes it at that width, and no taller.
    assert_eq!(
        pages,
        [
            ("page 1".to_owned(), Some((1, 600, 849)), false, true),
            ("page 2".to_owned(), Some((2, 59, 5900)), false, true),
        ]
    );
    assert!(
        jobs.iter()
            .all(|job| job.may_go() && job.measuring().is_none())
    );
}

#[test]
fn a_page_of_document_2_is_drawn_by_worker_2() {
    use crate::load::worker::handle::Rules;
    use crate::load::worker::limits::Limits;
    use crate::load::worker::protocol::Source as Pdf;
    use crate::load::worker::share::Share;
    use crate::load::worker::workers::PdfWorkers;
    use crate::typeset::images::size::PageRoom;
    use crate::typeset::model::{Block, PdfPage};

    // Each worker refuses the page with its own name.
    let worker = |name: &str| {
        let script = format!(
            r#"while read -r w a b; do case $w in
                open) dd bs=1 count=$b of=/dev/null 2>/dev/null; printf 'PAGES 4 1\n1 1\n';;
                page) printf 'ERROR 3\n{name}';; esac; done"#
        );
        let rules = Rules::of(Limits {
            cpu: 1,
            heap: 1 << 30,
        });
        Share::fake(Pdf::Path("a.pdf".into()), &script, rules).unwrap()
    };
    let (env, settings) = (Environment::default(), settings(&[]));
    let room = PageRoom {
        cell: (10, 20),
        columns: 60,
        rows: 297,
        zoom: 100,
    };
    let workers = [(1, worker("one")), (2, worker("two"))]
        .into_iter()
        .collect::<PdfWorkers>();
    let loading = bare_loading(&env, &settings).with_pdf(room, workers);
    let document = Document::new(vec![Block::PdfPage(PdfPage::new(1, 595.0, 842.0))]);
    let part = |number| Part {
        document: &document,
        number,
        base: Path::new(""),
        by_line: true,
        inline_images: false,
    };
    // Document 3 has no worker, so its page is no job.
    let jobs = jobs(&[part(2), part(3)], &loading);
    assert_eq!(jobs.len(), 1);
    let drawn = jobs.into_iter().next().unwrap().drawn_by_its_worker();
    let why = drawn.err().map(|error| error.to_string());
    assert!(
        why.as_deref().is_some_and(|why| why.contains("two")),
        "{why:?}"
    );
}

#[test]
fn the_pages_of_a_pdf_are_no_jobs_and_no_planned_keys_without_its_worker() {
    use crate::typeset::model::{Block, PdfPage};

    let (env, settings) = (Environment::default(), settings(&[]));
    let loading = bare_loading(&env, &settings);
    let document = Document::new(vec![Block::PdfPage(PdfPage::new(1, 595.0, 842.0))]);
    let parts = alone(&document, Path::new(""));
    assert!(jobs(&parts, &loading).is_empty());
    assert!(planned_keys(&parts, &loading).is_empty());
}

#[test]
fn a_page_may_be_as_tall_as_its_shape_and_no_taller_than_a_picture_can_be() {
    use crate::load::jobs::What;
    use crate::load::worker::limits::Limits;
    use crate::load::worker::protocol::Source as Pdf;
    use crate::load::worker::share::Share;
    use crate::load::worker::workers::PdfWorkers;
    use crate::typeset::images::size::{PageRoom, drawn_height};
    use crate::typeset::model::{Block, PdfPage};

    let (env, settings) = (Environment::default(), settings(&[]));
    let seat = crate::load::worker::pool::WorkerPool::default().seat(0);
    let worker = Share::start(Pdf::Path("a.pdf".into()), Limits { cpu: 1, heap: 1 }, seat).unwrap();
    let room = PageRoom {
        cell: (10, 20),
        columns: 60,
        rows: 297,
        zoom: 100,
    };
    let loading = bare_loading(&env, &settings).with_pdf(room, PdfWorkers::one(0, worker));
    // `tests/fixtures/pdf/tall.pdf`, which the worker draws at the width asked,
    // and a page too tall for any picture even one pixel wide.
    let sizes = [(612.0, 21_000.0), (1.0, 100_000.0)];
    let pages = (sizes.iter().enumerate())
        .map(|(at, &(wide, tall))| Block::PdfPage(PdfPage::new(at + 1, wide, tall)));
    let document = Document::new(pages.collect());
    let jobs = jobs(&alone(&document, Path::new("")), &loading);
    let asked: Vec<_> = (jobs.iter())
        .filter_map(|job| match &job.compute {
            What::Page(page) => Some((page.width, page.tallest)),
            _ => None,
        })
        .collect();
    let [(tall, tallest), (narrow, capped)] = asked[..] else {
        panic!("{asked:?}");
    };
    assert_eq!(tallest, drawn_height(612.0, 21_000.0, tall));
    assert_eq!((narrow, capped), (1, 65532));
}

#[test]
fn a_pdf_read_again_forgets_the_links_of_its_pages_and_keeps_the_others() {
    use crate::typeset::images::page_links::{LinkTarget, PageLink};

    let links = vec![PageLink {
        pieces: Vec::new(),
        target: LinkTarget::Page(2),
        spot: 0,
        frame: None,
    }];
    let mut images = Images::new();
    for document in [0, 1] {
        let key = ImageKey::Page {
            document,
            number: 1,
            width: 10,
        };
        images.set_page_links(&key, links.clone());
    }
    let mut loads = Loads::with(Box::new(crate::load::testing::Expecting::default()));
    reload_pages(1, &mut images, &mut loads);
    assert_eq!(images.page_links(1, 1), []);
    assert_eq!(images.page_links(0, 1), links);
    loads.halt();
}
