//! The rule of files laid out again in place, as a property: after any row of
//! changes the layout is the one that laying out everything anew gives.

use std::time::{Duration, Instant};

use proptest::prelude::*;

use super::*;
use crate::steps::{assert_prefix, ranges};
use crate::testing::props_config;
use crate::typeset::caps::Capabilities;
use crate::typeset::driver::{self, Colouring};
use crate::typeset::images::{ImageKey, Placeholder, Source};
use crate::typeset::inputs::NearPages;
use crate::typeset::model::{Block, Document, File, PdfPage};
use crate::typeset::parse::{csv, file as text_file, parse};
use crate::typeset::reading::engine::Reading;

/// The images the documents name.
const IMAGES: [&str; 3] = ["a.png", "b.png", "c.png"];

/// Blocks of Markdown: of one line and more, with and without images, with
/// blocks inside blocks, with parts of the driver's own, and with characters
/// that hide or reorder text, one of them with no end in its paragraph.
const PIECES: &[&str] = &[
    "A paragraph.\n",
    "# A heading\n",
    "A paragraph with enough words in it to take more than one line in a window of forty cells.\n",
    "![a](a.png)\n",
    "Text with ![b](b.png) in it.\n",
    "> A quote\n>\n> ![c](c.png)\n",
    "- one\n- two\n\n  ![a](a.png)\n",
    "```rust\nfn main() {}\n```\n",
    "| a | b |\n|---|---|\n| 1 | 2 |\n",
    "<details>\n<summary>More</summary>\n\nHidden ![b](b.png)\n\n</details>\n",
    "<div align=\"center\">\n\nIn the middle\n\n</div>\n",
    "# Hid\u{200b}den\n\nText that \u{202e}turns and ==is \u{e0041}marked==\n",
    "```rust\nlet a = \"\u{202e}b\u{200b}\";\n```\n",
    "| a\u{200b} | b |\n|---|---|\n| \u{2066}1 | \u{e0041} |\n",
];

/// A file, by what it is made of.
#[derive(Debug, Clone)]
enum Kind {
    Markdown(Vec<usize>),
    /// Code of so many lines, which may be cut in stretches, and whether it
    /// is highlighted. Some lines have hidden characters, so there is a
    /// notice below it.
    Code(usize, bool),
    /// A CSV of so many rows.
    Table(usize),
    Image(usize),
    Pdf(usize),
}

impl Kind {
    fn document(&self) -> Document {
        match self {
            Kind::Markdown(pieces) => {
                let pieces: Vec<&str> = pieces.iter().map(|&at| PIECES[at]).collect();
                parse(&pieces.join("\n"))
            }
            Kind::Code(lines, colours) => {
                let code: String = (0..*lines)
                    .map(|n| match n % 60 {
                        30 => "/* a comment\n".to_owned(),
                        31 => "that ends */\n".to_owned(),
                        40 => format!("let y{n} = \"\u{202e}{n}\u{200b}\";\n"),
                        _ => format!("let x{n} = \"{n}\";\n"),
                    })
                    .collect();
                text_file(&code, colours.then_some("rust"))
            }
            Kind::Table(rows) => {
                let rows: String = (0..*rows).map(|n| format!("{n},name {n}\n")).collect();
                csv::parse(&format!("id,name\n{rows}"), csv::Separator::Comma).expect("a CSV")
            }
            Kind::Image(at) => Document::new(vec![Block::ImageFile(IMAGES[*at].into())]),
            Kind::Pdf(pages) => {
                let page = |number| Block::PdfPage(PdfPage::new(number, 300.0, 200.0));
                Document::new((1..=*pages).map(page).collect())
            }
        }
    }
}

fn kind() -> impl Strategy<Value = Kind> {
    prop_oneof![
        5 => proptest::collection::vec(0..PIECES.len(), 0..8).prop_map(Kind::Markdown),
        1 => (1..500usize, any::<bool>()).prop_map(|(lines, colours)| Kind::Code(lines, colours)),
        1 => (1..300usize).prop_map(Kind::Table),
        1 => (0..IMAGES.len()).prop_map(Kind::Image),
        3 => (1..6usize).prop_map(Kind::Pdf),
    ]
}

/// The pages from a page of a file to a page of a file that are near, for a
/// window of so many rows.
type Range = (prop::sample::Index, usize, prop::sample::Index, usize, u8);

fn range() -> impl Strategy<Value = Option<Range>> {
    let at = any::<prop::sample::Index>;
    proptest::option::weighted(0.9, (at(), 1..7usize, at(), 1..7usize, 10u8..30))
}

/// The near pages of `range` among `count` files.
fn near_pages(range: Range, count: usize) -> NearPages {
    let (one, from, two, to, rows) = range;
    let (one, two) = ((one.index(count), from), (two.index(count), to));
    NearPages {
        pages: one.min(two)..=one.max(two),
        rows,
    }
}

/// What changes between two rounds. A file is a share of the files there are.
#[derive(Debug, Clone)]
enum Change {
    /// An image of a file comes, so many pixels tall.
    Comes(prop::sample::Index, usize, u32),
    /// A file becomes another document.
    Becomes(prop::sample::Index, Kind),
    /// Other pages are near, from a page of a file to a page of a file, for
    /// a window of so many rows; or none is chosen, and all pages are near.
    Near(Option<Range>),
    /// Two files change in one round.
    Both(prop::sample::Index, Kind, prop::sample::Index, Kind),
}

fn change() -> impl Strategy<Value = Change> {
    let at = any::<prop::sample::Index>;
    prop_oneof![
        3 => (at(), 0..IMAGES.len(), 1..300u32).prop_map(|(at, image, tall)| Change::Comes(at, image, tall)),
        3 => (at(), kind()).prop_map(|(at, kind)| Change::Becomes(at, kind)),
        3 => range().prop_map(Change::Near),
        1 => (at(), kind(), at(), kind()).prop_map(|(a, one, b, two)| Change::Both(a, one, b, two)),
    ]
}

/// How a layout is made and how far it goes.
#[derive(Debug, Clone, Copy)]
struct Way {
    reading: bool,
    /// Whether there are colours: without them a code block has a frame.
    colours: bool,
    /// Whether it only measures what is far from the view.
    measures: bool,
    /// The lines each round lays out at first.
    first: usize,
    /// The lines a file laid out again is laid out to; all when none.
    until: Option<usize>,
    /// The lines each round lays out after that.
    more: usize,
    /// Where the view is.
    top: usize,
}

fn way(reading: bool) -> impl Strategy<Value = Way> {
    let far = || prop_oneof![Just(usize::MAX), 0..200usize];
    (
        any::<(bool, bool)>(),
        far(),
        proptest::option::of(0..80usize),
        0..60usize,
        0..400usize,
    )
        .prop_map(move |((measures, colours), first, until, more, top)| Way {
            reading,
            colours,
            measures,
            first,
            until,
            more,
            top,
        })
}

/// The files as they are now and the images that came.
struct World {
    files: Vec<File>,
    came: Vec<(ImageKey, u32)>,
    near: Option<NearPages>,
}

fn named(at: usize, kind: &Kind) -> File {
    File {
        name: format!("dir\u{200b}/\u{202e}file {at}"),
        document: kind.document().into(),
    }
}

fn picture(tall: u32) -> Source {
    Source::Raster(image::RgbaImage::from_pixel(50, tall, image::Rgba([9, 9, 9, 255])).into())
}

impl World {
    /// Inputs with the images that came, the others loading.
    fn inputs(&self, way: Way) -> Inputs {
        let mut inputs = Inputs::new(Capabilities {
            cell_pixels: Some((10, 20)),
            height: Some(24),
            color: way.colours,
            ..Capabilities::kitty(40)
        });
        inputs.tables = Some(Default::default());
        inputs.reading = way.reading.then(Reading::fixture);
        // The fonts are part of a page's id only once some text has loaded
        // them, so both layouts begin with them loaded.
        if let Some(reading) = &inputs.reading {
            reading.fonts.fingerprint();
        }
        self.load(&mut inputs);
        inputs
    }

    /// Brings the images and the near pages of `inputs` up to date.
    fn load(&self, inputs: &mut Inputs) {
        for file in 0..self.files.len() {
            for image in IMAGES {
                let key = ImageKey::from(image).in_document(file);
                match self.came.iter().rfind(|(came, _)| *came == key) {
                    Some(&(_, tall)) => inputs.images.insert(key, Ok(picture(tall))),
                    None => inputs.images.wait(key, Placeholder::Unsized),
                }
            }
        }
        inputs.near_pages = self.near.clone();
    }

    /// Makes `change`: the files to lay out again.
    fn make(&mut self, change: &Change, inputs: &mut Inputs) -> Vec<usize> {
        let count = self.files.len();
        match change {
            Change::Comes(at, image, tall) => {
                let at = at.index(count);
                let key = ImageKey::from(IMAGES[*image]).in_document(at);
                (inputs.images).insert(key.clone(), Ok(picture(*tall)));
                self.came.push((key, *tall));
                vec![at]
            }
            Change::Becomes(at, kind) => {
                let at = at.index(count);
                self.files[at] = named(at, kind);
                vec![at]
            }
            Change::Near(range) => {
                let near = range.map(|range| near_pages(range, count));
                let old = std::mem::replace(&mut self.near, near);
                inputs.near_pages = self.near.clone();
                let (old, new) = (old.as_ref(), self.near.as_ref());
                (0..count)
                    .filter(|&at| near_differs(old, new, at, &self.files[at].document))
                    .collect()
            }
            Change::Both(one, first, two, second) => {
                let (one, two) = (one.index(count), two.index(count));
                self.files[one] = named(one, first);
                self.files[two] = named(two, second);
                vec![two, one]
            }
        }
    }
}

fn begun(content: Content, inputs: &Inputs, way: Way) -> Laid {
    match way.measures {
        true => Laid::begin_measured(content, 0, inputs),
        false => Laid::begin(content, 0, inputs),
    }
}

/// Holds `laid`, whose every line is laid out, against `anew`, which is as
/// long or longer.
fn assert_the_same(laid: &Laid, anew: &Laid, content: Content, what: &str) {
    assert_prefix(laid, anew, what);
    assert_eq!(laid.blocks(), anew.blocks(), "{what}: the table");
    for (file, header) in laid.blocks().headers() {
        assert_eq!(anew.blocks().headers().get(file), Some(header), "{what}");
    }
    if laid.is_whole() {
        assert_eq!(laid.blocks().headers(), anew.blocks().headers(), "{what}");
    }
    let (map, other) = (laid.map(), anew.map());
    for line in 0..laid.len() {
        assert_eq!(map.first_on(line), other.first_on(line), "{what}: {line}");
        assert_eq!(laid.hit(line, 3), anew.hit(line, 3), "{what}: {line}");
    }
    for range in ranges(content) {
        if !map.not_laid_out(&range) {
            assert_eq!(
                laid.locate(&range),
                anew.locate(&range),
                "{what}: {range:?}"
            );
        }
    }
}

/// Makes `changes` one after another on a layout of `kinds` made in `way`,
/// and holds it after each against a layout made anew.
fn holds(kinds: &[Kind], near: Option<Range>, changes: &[Change], way: Way) {
    let files = kinds.iter().enumerate();
    let mut world = World {
        files: files.map(|(at, kind)| named(at, kind)).collect(),
        came: Vec::new(),
        near: near.map(|near| near_pages(near, kinds.len())),
    };
    let mut inputs = world.inputs(way);
    let near = way.top..way.top + 24;
    let mut laid = begun(Content::Files(&world.files), &inputs, way);
    laid.keeps_near(near.clone());
    laid.extend(Content::Files(&world.files), &inputs, way.first);
    laid.show(Content::Files(&world.files), &inputs, near.clone());
    for (round, change) in changes.iter().enumerate() {
        let what = format!("round {round}, {change:?}, {way:?}");
        let again = world.make(change, &mut inputs);
        let content = Content::Files(&world.files);
        let whole = laid.is_whole();
        assert!(laid.lay_again(content, &inputs, again, |_| way.until.unwrap_or(usize::MAX)));
        if whole && way.until.is_none() {
            assert!(laid.is_whole(), "{what}");
        }
        laid.extend(content, &inputs, laid.len() + way.more);
        // Everything is laid out in both, to hold all the lines.
        laid.show(content, &inputs, 0..usize::MAX);
        let fresh = world.inputs(way);
        let mut anew = begun(content, &fresh, way);
        anew.extend(content, &fresh, usize::MAX);
        anew.show(content, &fresh, 0..usize::MAX);
        assert_the_same(&laid, &anew, content, &what);
        if laid.is_whole() {
            assert_eq!(laid.len(), anew.len(), "{what}");
        }
        laid.show(content, &inputs, near.clone());
        if round % 2 == 1 {
            laid.extend(content, &inputs, usize::MAX);
        }
    }
    // It goes on to the whole, and to its colours.
    let content = Content::Files(&world.files);
    laid.extend(content, &inputs, usize::MAX);
    laid.show(content, &inputs, 0..usize::MAX);
    let colouring = Colouring {
        budget: Duration::MAX,
        now: &Instant::now,
    };
    while laid.pending(0..laid.len(), colouring.budget) {
        laid.work(content, &inputs, 0..laid.len(), colouring);
    }
    let fresh = world.inputs(way);
    let whole = driver::laid(content, &fresh);
    assert_eq!(laid.len(), whole.len());
    assert_the_same(&laid, &whole, content, &format!("at the end, {way:?}"));
}

proptest! {
    #![proptest_config(props_config())]

    #[test]
    #[ignore = "slow"]
    fn files_laid_out_again_in_place_are_as_laid_out_anew_in_cells(
        kinds in proptest::collection::vec(kind(), 1..5),
        near in range(),
        changes in proptest::collection::vec(change(), 1..4),
        way in way(false),
    ) {
        holds(&kinds, near, &changes, way);
    }

    #[test]
    #[ignore = "slow"]
    fn files_laid_out_again_in_place_are_as_laid_out_anew_in_reading_mode(
        kinds in proptest::collection::vec(kind(), 1..5),
        near in range(),
        changes in proptest::collection::vec(change(), 1..4),
        way in way(true),
    ) {
        holds(&kinds, near, &changes, way);
    }
}
