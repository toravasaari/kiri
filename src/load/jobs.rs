//! The kinds of work the loads do: what is fetched, what is computed from
//! it, and how an image is loaded from a job. A job is owned data, so that
//! a thread of its own can run it; the runner (`runner.rs`) decides where.
//!
//! A `Job` is the key of an image, what is fetched first (`Fetch`) and what
//! is computed from it (`What`: decode, measure, draw a diagram or draw a
//! heading),
//! with the `Context` that the jobs of one call share. `load` fetches and
//! computes a job, and `crashed` tells why a load that panicked failed.

use std::any::Any;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use crate::diagrams::{FormulaColors, Renderer, Request};
use crate::images::{
    HeadingWord, ImageError, ImageKey, LevelLook, LoadOptions, Source, draw_heading,
};
use crate::load::url::{Fetched, fetch_url, read_file};
use crate::load::worker::handle::Page;
use crate::session::look::Look;
use crate::typeset::fonts::Fonts;
use crate::typeset::images::decode::{decode_named_as, measure_named};
use crate::typeset::images::drawn::finish_diagram;
use crate::typeset::images::page_links::PageLink;
use crate::typeset::images::{Images, Measured};
use crate::typeset::theme::Paper;

/// What is read before an image is computed, as owned data, so that a
/// thread of its own can read it.
#[derive(Debug, Clone)]
pub(crate) enum Fetch {
    /// An image file or `data:` URL, with relative paths from `base`.
    Url { url: String, base: PathBuf },
    /// An image file named on the command line, read by its path as it is
    /// written, not as a URL: `a#1.jpg` and `ab:c.png` are files.
    Path { path: PathBuf },
}

impl Fetch {
    /// Reads it, refusing a file larger than `max_file_size` bytes.
    fn run(&self, max_file_size: u64) -> Result<Fetched, ImageError> {
        match self {
            Fetch::Url { url, base } => fetch_url(url, base, max_file_size),
            Fetch::Path { path } => read_file(path, max_file_size),
        }
    }
}

/// What a load comes to: the pixels of an image, or only its size, when its
/// pixels were not decoded ([`What::Measure`]), or, for work that is no image
/// ([`What::Ask`]), an answer.
#[derive(Debug, Clone)]
pub enum Loaded {
    Pixels(Source),
    /// The picture of a page of a PDF, and the page's links.
    Page {
        picture: Source,
        links: Vec<PageLink>,
    },
    Size(Measured),
    Answer(Answer),
}

/// What work that is no image brings: a value of a type that the one who
/// asked for it knows, held where the loads can pass it on and clone it.
#[derive(Clone)]
pub struct Answer(Arc<dyn Any + Send + Sync>);

impl Answer {
    /// An answer that holds `value`.
    pub fn new<T: Any + Send + Sync>(value: T) -> Self {
        Answer(Arc::new(value))
    }

    /// The value held, when it is a `T`.
    pub fn get<T: Any>(&self) -> Option<&T> {
        self.0.downcast_ref()
    }
}

impl std::fmt::Debug for Answer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Answer")
    }
}

/// What an [`Ask`] runs: given the stop flag of its load, it gives an answer
/// or why it could not.
type Run = dyn Fn(&AtomicBool) -> Result<Answer, ImageError> + Send + Sync;

/// Work whose result is no image, as owned data that a thread can run.
#[derive(Clone)]
pub struct Ask(Arc<Run>);

impl Ask {
    /// Work that is `run` when it starts.
    pub fn new(
        run: impl Fn(&AtomicBool) -> Result<Answer, ImageError> + Send + Sync + 'static,
    ) -> Self {
        Ask(Arc::new(run))
    }
}

impl std::fmt::Debug for Ask {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Ask")
    }
}

impl Loaded {
    /// The pixels, when it has them.
    #[cfg(test)]
    pub fn pixels(self) -> Option<Source> {
        match self {
            Loaded::Pixels(source)
            | Loaded::Page {
                picture: source, ..
            } => Some(source),
            Loaded::Size(_) | Loaded::Answer(_) => None,
        }
    }

    /// The width and height of the image, in the unit it comes in.
    #[cfg(test)]
    pub fn size(&self) -> (u32, u32) {
        match self {
            Loaded::Pixels(source)
            | Loaded::Page {
                picture: source, ..
            } => source.size(),
            Loaded::Size(measured) => measured.size,
            Loaded::Answer(_) => unreachable!("an answer is no image"),
        }
    }
}

impl Loaded {
    /// Records what came for `key` in `images`: pixels and a failure as
    /// [`Images::insert`] does, or as [`Images::came`] does when `late` (the
    /// load came after the layout that showed its box, so the picture is
    /// marked as arrived late); for a size, [`Images::sized`], which sets no
    /// such mark: only late pixels or a failure do.
    pub fn record(
        images: &mut Images,
        key: ImageKey,
        image: Result<Loaded, ImageError>,
        late: bool,
    ) {
        // A page's links are kept apart from its picture, which goes in as any
        // other.
        let image = match image {
            Ok(Loaded::Page { picture, links }) => {
                images.set_page_links(&key, links);
                Ok(Loaded::Pixels(picture))
            }
            image => image,
        };
        match (image, late) {
            (Ok(Loaded::Size(measured)), _) => images.sized(key, measured),
            // An answer is no picture: nothing is recorded; the loads give it apart.
            (Ok(Loaded::Answer(_)), _) => {}
            (Ok(Loaded::Pixels(source)), true) => images.came(key, Ok(source)),
            (Ok(Loaded::Pixels(source)), false) => images.insert(key, Ok(source)),
            (Err(error), true) => images.came(key, Err(error)),
            (Err(error), false) => images.insert(key, Err(error)),
            (Ok(Loaded::Page { .. }), _) => unreachable!("a page's picture is pixels by now"),
        }
    }

    /// The pixels that came, or why there are none. A load that measures
    /// is not asked for where the pixels are wanted: printing decodes.
    pub fn into_pixels(image: Result<Loaded, ImageError>) -> Result<Source, ImageError> {
        match image? {
            Loaded::Pixels(source)
            | Loaded::Page {
                picture: source, ..
            } => Ok(source),
            Loaded::Size(_) => Err(ImageError::Corrupt(
                "the picture was measured, not decoded".to_owned(),
            )),
            Loaded::Answer(_) => Err(ImageError::Corrupt(
                "the work gave an answer, not a picture".to_owned(),
            )),
        }
    }
}

/// An image to compute from what was fetched, as owned data, so that a
/// thread of its own can compute it.
#[derive(Debug, Clone)]
pub(crate) enum What {
    /// The image that the bytes fetched hold.
    Decode,
    /// The size of the image that the bytes fetched hold, read from the
    /// bytes with no pixel decoded, and the bytes it will take once it is.
    Measure,
    /// A code block drawn as a diagram, as `Wanted::Diagram` is, named in a
    /// warning by its line or not.
    Diagram {
        language: String,
        source: String,
        line: usize,
        by_line: bool,
    },
    /// A heading drawn as an image as `look` says, in cells of `cell`
    /// pixels.
    Heading {
        words: Vec<HeadingWord>,
        look: LevelLook,
        cell: (u16, u16),
    },
    /// Work that is no image, whose result is an answer.
    Ask(Ask),
    /// A page of a PDF, drawn by the worker of the document in the
    /// context, through its handle: no thread of the loads waits for it.
    Page(Page),
}

/// One image to load: its key, what is read before computing it, what it
/// is, whether a program outside kiri draws it, and what loading it needs
/// besides, which the jobs of one call share.
#[derive(Clone)]
pub struct Job {
    pub(crate) key: ImageKey,
    /// What is read first; `None` when the job holds all it needs, as a
    /// diagram's source or a heading's words.
    pub(crate) fetch: Option<Fetch>,
    pub(crate) compute: What,
    /// Whether a program outside kiri draws it (a program place).
    pub(crate) program: bool,
    /// Whether its image is shown in the middle of text somewhere in its
    /// document, where it is drawn from its pixels.
    pub(crate) in_text: bool,
    pub(crate) context: Arc<Context>,
}

impl Job {
    /// The job that runs `ask`, whose result is no image, under `key`
    /// (`ImageKey::Answer`), with what the jobs of its call share.
    pub(crate) fn asking(key: ImageKey, ask: Ask, program: bool, context: Arc<Context>) -> Job {
        Job {
            key,
            fetch: None,
            compute: What::Ask(ask),
            program,
            in_text: false,
            context,
        }
    }

    /// Whether it draws a code block as a diagram.
    pub fn draws_diagram(&self) -> bool {
        matches!(self.compute, What::Diagram { .. })
    }

    /// Whether the pager may let go of the pixels of its image, to keep to
    /// the budget of decoded pictures, and load it again: an image file, one
    /// named by its path too, or `data:` URL that is decoded, shown nowhere in the middle of text.
    /// Diagrams and headings are not, nor an image in text, which would
    /// fall back to its alt text.
    ///
    /// A page of a PDF may go too: the worker draws it again.
    pub fn may_go(&self) -> bool {
        self.decodes_a_file() || self.is_page()
    }

    /// Whether it draws a page of a PDF.
    pub(crate) fn is_page(&self) -> bool {
        matches!(self.compute, What::Page(_))
    }

    /// Whether it decodes an image file, one the pager can measure first.
    fn decodes_a_file(&self) -> bool {
        matches!(self.fetch, Some(Fetch::Url { .. } | Fetch::Path { .. }))
            && matches!(self.compute, What::Decode)
            && !self.in_text
    }

    /// Whether it measures its image instead of decoding it.
    pub(crate) fn measures(&self) -> bool {
        matches!(self.compute, What::Measure)
    }

    /// The job that measures its image instead of decoding it, when it may
    /// be let go of; `None` for any other. The one place a job becomes its
    /// measuring twin. A page has none: it has no file to read, and its size
    /// came with the open.
    pub fn measuring(&self) -> Option<Job> {
        self.decodes_a_file().then(|| Job {
            compute: What::Measure,
            ..self.clone()
        })
    }
}

impl std::fmt::Debug for Job {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Job")
            .field("key", &self.key)
            .field("fetch", &self.fetch)
            .field("compute", &self.compute)
            .field("program", &self.program)
            .field("in_text", &self.in_text)
            .finish_non_exhaustive()
    }
}

/// What loading the jobs of one call of an entry point needs, besides each
/// job.
pub(crate) struct Context {
    pub(crate) renderer: Box<dyn Renderer + Send + Sync>,
    pub(crate) theme: Paper,
    pub(crate) formula: FormulaColors,
    pub(crate) panel: bool,
    pub(crate) largest: Option<(u32, u32)>,
    pub(crate) max_file_size: u64,
    /// Whether an animated image is decoded with all its frames.
    pub(crate) animated: bool,
    /// The fonts that text in SVGs is drawn with: the run's, shared by
    /// every thread that loads.
    pub(crate) fonts: Arc<Fonts>,
    /// The worker of the document's PDF, when it is one: the last job that
    /// holds it ends it.
    pub(crate) worker: Option<crate::load::worker::share::Share>,
}

/// The image that `job` is: what it fetches read, and then computed as its
/// context says until `stop` is set; and how the file read looked.
pub(super) fn load(job: &Job, stop: &AtomicBool) -> (Result<Loaded, ImageError>, Option<Look>) {
    let context = &job.context;
    let fetched = match (job.fetch.as_ref()).map(|fetch| fetch.run(context.max_file_size)) {
        Some(Err(error)) => return (Err(error), None),
        Some(Ok(fetched)) => Some(fetched),
        None => None,
    };
    let look = fetched.as_ref().and_then(|fetched| fetched.look);
    (compute(context, &job.compute, fetched, stop), look)
}

/// The bytes and the format name of what a job that decodes or measures an
/// image fetched; such a job always fetches.
fn fetched_bytes(fetched: &Option<Fetched>) -> (&[u8], Option<image::ImageFormat>) {
    let Some(fetched) = fetched else {
        unreachable!("a job that decodes or measures an image fetches it");
    };
    (&fetched.bytes, fetched.named)
}

/// The image `what` names, computed as `context` says from what was
/// `fetched`, until `stop` is set.
pub(super) fn compute(
    context: &Context,
    what: &What,
    fetched: Option<Fetched>,
    stop: &AtomicBool,
) -> Result<Loaded, ImageError> {
    let fonts = &*context.fonts;
    match what {
        What::Decode => {
            let (bytes, named) = fetched_bytes(&fetched);
            decode_named_as(bytes, named, context.max_file_size, fonts, context.animated)
                .map(Loaded::Pixels)
        }
        What::Measure => {
            let (bytes, named) = fetched_bytes(&fetched);
            measure_named(bytes, named, context.max_file_size, fonts).map(Loaded::Size)
        }
        What::Diagram {
            language,
            source,
            line,
            by_line,
        } => {
            let renderer = context.renderer.as_ref();
            let request = Request::new(language, source, context.theme)
                .in_colors(context.formula)
                .stopped_by(stop);
            let drawn = renderer.render(&request);
            let options = LoadOptions {
                renderer,
                theme: context.theme,
                formula: context.formula,
                by_line: *by_line,
                progress: None,
                panel: context.panel,
                largest: context.largest,
                headings: None,
            };
            let max = context.max_file_size;
            finish_diagram(language, source, *line, drawn, max, fonts, &options).map(Loaded::Pixels)
        }
        What::Heading { words, look, cell } => {
            draw_heading(words, look, *cell, fonts).map(Loaded::Pixels)
        }
        What::Ask(ask) => (ask.0)(stop).map(Loaded::Answer),
        What::Page(_) => unreachable!("a page is drawn through the handle, not on a thread"),
    }
}

/// Why loading `what` failed when it panicked with `panic`: a diagram
/// fails as one its renderer could not draw, an image as a broken one,
/// with the panic's message when it has one.
pub(super) fn crashed(what: &What, panic: &(dyn Any + Send)) -> ImageError {
    let message = (panic.downcast_ref::<&str>().copied())
        .or_else(|| panic.downcast_ref::<String>().map(String::as_str));
    let with = |crashed: &str| match message {
        Some(message) => format!("{crashed}: {message}"),
        None => crashed.to_owned(),
    };
    match what {
        What::Diagram {
            language,
            source,
            line,
            by_line,
        } => ImageError::Diagram {
            name: crate::diagrams::name(language, source, *line, *by_line),
            reason: with("the renderer crashed").into(),
        },
        What::Decode | What::Measure | What::Heading { .. } => {
            ImageError::Corrupt(with("the decoder crashed"))
        }
        What::Ask(_) => ImageError::Corrupt(with("the work crashed")),
        What::Page(_) => ImageError::Page(with("the page crashed")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::load::testing::context;
    use crate::typeset::images::decode::pixel_bytes;

    #[test]
    fn a_formula_loaded_in_the_background_is_in_the_text_colour() {
        let mut context = context(crate::diagrams::BuiltIn);
        context.formula.text = Some([0x12, 0x34, 0x56]);
        let what = What::Diagram {
            language: "math".to_owned(),
            source: "\\rule{1em}{1em}\n".to_owned(),
            line: 1,
            by_line: true,
        };
        let loaded = compute(&context, &what, None, &AtomicBool::new(false));
        let image = loaded.unwrap().pixels().unwrap().render(8, 8);
        assert_eq!(image.get_pixel(4, 4).0, [0x12, 0x34, 0x56, 255]);
    }

    /// What `job` comes to, without a stop.
    fn run(job: &Job) -> Result<Loaded, ImageError> {
        load(job, &AtomicBool::new(false)).0
    }

    fn data_job(url: &str) -> Job {
        Job::image(url, std::path::Path::new("/nonexistent"))
    }

    /// A job that measures the image file `name` of the fixtures.
    fn twin_of(name: &str) -> Job {
        let base = crate::load::tests::fixtures().join("images");
        Job::image(name, &base).measuring().expect("it may go")
    }

    fn measured(loaded: Result<Loaded, ImageError>) -> Measured {
        match loaded {
            Ok(Loaded::Size(measured)) => measured,
            other => panic!("not a size: {other:?}"),
        }
    }

    #[test]
    fn a_job_that_may_go_has_a_measuring_twin_and_no_other_has() {
        let image = Job::file("a.png");
        let twin = image.measuring().expect("a twin");
        assert!(matches!(twin.compute, What::Measure));
        assert_eq!((&twin.key, twin.in_text), (&image.key, image.in_text));
        assert!(matches!(twin.fetch, Some(Fetch::Url { .. })));
        // An image in text, a diagram and a heading load as they do.
        let in_text = Job {
            in_text: true,
            ..image.clone()
        };
        assert!(in_text.measuring().is_none());
        let named = Job::named("heading");
        assert!(named.measuring().is_none());
    }

    #[test]
    fn files_named_like_urls_are_fetched_by_their_paths() {
        let png = crate::load::tests::fixtures().join("images/pattern.png");
        let scratch = crate::testing::Scratch::new("named-like-urls");
        for name in ["a#1.jpg", "100%.jpg", "ab:c.png", "a?b.png"] {
            std::fs::copy(&png, scratch.join(name)).unwrap();
            let job = Job::path(&scratch.join(name));
            assert!(run(&job).is_ok(), "{name}: {:?}", run(&job).err());
            let twin = job.measuring().expect("a path job may go");
            assert!(matches!(twin.fetch, Some(Fetch::Path { .. })));
            assert_eq!(measured(run(&twin)).size, (320, 240), "{name}");
        }
    }

    #[test]
    fn a_job_that_reads_a_path_may_be_let_go_of() {
        let job = Job::path(std::path::Path::new("a.png"));
        assert!(job.may_go());
        let in_text = Job {
            in_text: true,
            ..job
        };
        assert!(!in_text.may_go());
    }

    #[test]
    fn a_measured_file_is_its_size_with_the_bytes_it_will_take_and_no_pixels() {
        let size = measured(run(&twin_of("pattern.png")));
        assert_eq!(size.size, (320, 240));
        assert_eq!(size.unit, crate::typeset::images::size::Unit::Pixel);
        assert_eq!(size.bytes, 320 * 240 * 4);
    }

    #[test]
    fn a_measured_svg_is_its_css_size_and_the_bytes_of_its_file() {
        let size = measured(run(&twin_of("pattern.svg")));
        let Ok(Loaded::Pixels(Source::Svg(svg))) = run(&Job::image(
            "pattern.svg",
            &crate::load::tests::fixtures().join("images"),
        )) else {
            panic!("an SVG");
        };
        assert_eq!(size.size, svg.size);
        assert_eq!(size.unit, crate::typeset::images::size::Unit::Css);
        assert_eq!(size.bytes, svg.file_bytes());
    }

    #[test]
    fn a_measured_jpeg_with_an_exif_rotation_has_the_size_turned() {
        // The files exif-1 to exif-8 show the same picture, stored turned
        // as their orientations say: exif-6 is stored tall (399 × 600) and
        // measured upright, as exif-1 is stored.
        let turned = measured(run(&twin_of("exif-6.jpg")));
        let straight = measured(run(&twin_of("exif-1.jpg")));
        assert_eq!(turned.size, straight.size);
        assert_eq!(turned.size, (600, 399));
        let Ok(Loaded::Pixels(decoded)) = run(&Job::image(
            "exif-6.jpg",
            &crate::load::tests::fixtures().join("images"),
        )) else {
            panic!("a JPEG");
        };
        assert_eq!(turned.size, decoded.size());
    }

    #[cfg(feature = "full")]
    #[test]
    fn a_measured_tga_is_measured_in_the_format_its_name_gives() {
        // A TGA has no signature: only its name tells it.
        let size = measured(run(&twin_of("pattern.tga")));
        assert_eq!(size.size, (320, 240));
    }

    #[test]
    fn a_data_url_is_measured() {
        let bytes = std::fs::read(crate::load::tests::fixtures().join("images/pattern.png"));
        let url = format!("data:image/png;base64,{}", base64(&bytes.unwrap()));
        let twin = data_job(&url).measuring().expect("it may go");
        assert_eq!(measured(run(&twin)).size, (320, 240));
    }

    /// A JPEG named as another format decodes by its bytes, and measures as
    /// well: a wrong name does not turn it into a picture shown by its alt
    /// text.
    #[test]
    fn a_jpeg_named_png_or_given_as_a_png_data_url_is_measured_as_the_jpeg_it_is() {
        let dir = crate::load::tests::fixtures().join("images");
        let jpeg = std::fs::read(dir.join("exif-1.jpg")).unwrap();
        let wanted = measured(run(&twin_of("exif-1.jpg"))).size;
        // By a name that says PNG.
        let scratch = crate::testing::Scratch::new("misnamed-jpeg");
        std::fs::write(scratch.join("photo.png"), &jpeg).unwrap();
        let named = Job::image("photo.png", &scratch).measuring().unwrap();
        assert!(run(&Job::image("photo.png", &scratch)).is_ok());
        assert_eq!(measured(run(&named)).size, wanted);
        // By a media type that says PNG.
        let url = format!("data:image/png;base64,{}", base64(&jpeg));
        assert!(run(&data_job(&url)).is_ok());
        let twin = data_job(&url).measuring().unwrap();
        assert_eq!(measured(run(&twin)).size, wanted);
    }

    #[test]
    fn a_file_that_is_no_image_fails_to_measure_as_it_fails_to_decode() {
        let decoded = run(&Job::image(
            "not-an-image.png",
            &crate::load::tests::fixtures().join("images"),
        ));
        let measuring = run(&twin_of("not-an-image.png"));
        assert_eq!(
            measuring.unwrap_err().to_string(),
            decoded.unwrap_err().to_string()
        );
        // A file that is not there fails the same, too.
        let missing = run(&twin_of("no-such-file.png")).unwrap_err();
        assert!(matches!(missing, ImageError::Missing(_)), "{missing:?}");
    }

    /// Every file under the fixtures that decodes measures to the size and
    /// the unit of its decode, and to the bytes of one frame's pixels or
    /// less than those of its frames, or of its file for an SVG.
    #[test]
    fn what_a_fixture_measures_is_what_it_decodes_to() {
        fn files(dir: &std::path::Path, found: &mut Vec<std::path::PathBuf>) {
            for entry in std::fs::read_dir(dir).unwrap().map(Result::unwrap) {
                let path = entry.path();
                if path.is_dir() {
                    files(&path, found);
                } else {
                    found.push(path);
                }
            }
        }
        let root = crate::load::tests::fixtures().join("images");
        let mut found = Vec::new();
        files(&root, &mut found);
        let (mut checked, mut animations) = (0, 0);
        for path in found {
            let name = path
                .strip_prefix(&root)
                .unwrap()
                .to_string_lossy()
                .into_owned();
            if name.ends_with(".md") || name.ends_with(".sh") || name.ends_with(".txt") {
                continue;
            }
            let (decode, measure) = (Job::image(&name, &root), twin_of(&name));
            // The frontend decodes an animation with all its frames; the
            // measure is the same either way.
            let mut animated = Job::image(&name, &root);
            let mut with_frames = context(crate::diagrams::NoRenderer);
            with_frames.animated = true;
            animated.context = Arc::new(with_frames);
            match (run(&decode), run(&animated), run(&measure)) {
                (Ok(Loaded::Pixels(still)), Ok(Loaded::Pixels(source)), Ok(Loaded::Size(size))) => {
                    for decoded in [&still, &source] {
                        assert_eq!(size.size, decoded.size(), "{name}");
                        assert_eq!(size.unit, decoded.unit(), "{name}");
                    }
                    match &source {
                        Source::Raster(_) => assert_eq!(size.bytes, source.bytes(), "{name}"),
                        Source::Svg(_) => assert_eq!(size.bytes, source.bytes(), "{name}"),
                        Source::Animated(_) => {
                            animations += 1;
                            assert_eq!(size.bytes, pixel_bytes(size.size), "{name}");
                            assert!(size.bytes <= source.bytes(), "{name}");
                        }
                        _ => assert!(size.bytes <= source.bytes(), "{name}"),
                    }
                    checked += 1;
                }
                (Err(_), _, Err(_)) | (Ok(_), Err(_), Err(_)) => {}
                // A good header over a body that fails.
                (Err(_), _, Ok(_)) | (Ok(_), Err(_), Ok(_)) => {
                    let corpus = name.starts_with("wuffs/") || name.starts_with("image-rs/");
                    let broken = corpus || name.contains("truncated");
                    assert!(broken, "{name} does not decode but measures");
                }
                (Ok(_), Ok(_), Err(error)) => {
                    panic!("{name} decodes but fails to measure: {error}")
                }
                other => panic!("{name}: {other:?}"),
            }
        }
        assert!(checked > 60, "{checked} files checked");
        assert!(animations >= 5, "{animations} animations checked");
    }

    /// `bytes` as base64.
    fn base64(bytes: &[u8]) -> String {
        use base64::Engine;
        base64::engine::general_purpose::STANDARD.encode(bytes)
    }

    #[test]
    fn a_panic_is_told_by_its_message_when_it_has_one() {
        let url = What::Decode;
        let diagram = What::Diagram {
            language: "mermaid".to_owned(),
            source: "x\n".to_owned(),
            line: 2,
            by_line: true,
        };
        let told =
            |what: &What, panic: Box<dyn Any + Send>| crashed(what, panic.as_ref()).to_string();
        assert_eq!(
            told(&url, Box::new("bad pixels")),
            "broken image: the decoder crashed: bad pixels"
        );
        assert_eq!(
            told(&url, Box::new(String::from("bad pixels"))),
            "broken image: the decoder crashed: bad pixels"
        );
        assert_eq!(told(&url, Box::new(7)), "broken image: the decoder crashed");
        assert_eq!(
            told(&diagram, Box::new(String::from("no layout"))),
            "mermaid diagram on line 2: the renderer crashed: no layout"
        );
        assert_eq!(
            told(&diagram, Box::new(7)),
            "mermaid diagram on line 2: the renderer crashed"
        );
    }

    #[test]
    fn a_page_may_go_and_makes_no_measuring_twin() {
        let page = Job::page(3, 640, None);
        assert!(page.may_go(), "the budget may let a page go");
        assert!(page.measuring().is_none(), "a page has no file to measure");
        assert!(!page.measures());
        // An image file still may go, and is still measured first.
        let file = Job::path(std::path::Path::new("/nonexistent/a.png"));
        assert!(file.may_go());
        assert!(file.measuring().is_some_and(|twin| twin.measures()));
        // Nothing else may go.
        assert!(!Job::named("heading").may_go());
    }
}
