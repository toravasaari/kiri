//! The near range is never short of the window, as a property: a layout that
//! has the pages [`near_of`] chooses as their rows, with the view put at the
//! place it chose them for, has no stand-in within reach of the window. One
//! there would end the round again for the same choice, for ever.

use proptest::prelude::*;

use super::*;
use crate::images::{ImageError, ImageKey};
use crate::testing::props_config;
use crate::typeset::caps::Capabilities;
use crate::typeset::driver;
use crate::typeset::images::{Placeholder, Source};
use crate::typeset::inputs::FrontMatterStyle;
use crate::typeset::laid::Laid;
use crate::typeset::model::{File, PdfPage};
use crate::typeset::parse::{file as text_file, parse};
use crate::typeset::reading::engine::Reading;

/// Markdown blocks, among them ones that lay out no line.
const PIECES: &[&str] = &[
    "A paragraph.\n",
    "# A heading\n",
    "A paragraph with enough words in it to take more than one line in a window of forty cells.\n",
    ">\n",
    "<!-- a comment -->\n",
    "[a]: https://a.example/\n",
    "![a](a.png)\n",
    "```rust\nfn main() {}\n```\n",
    "| a | b |\n|---|---|\n| 1 | 2 |\n",
    "<details>\n<summary>More</summary>\n\nHidden\n\n</details>\n",
    "---\n",
];

/// Page shapes, in points: tall, wide, short and tiny, and one with no size.
const SHAPES: &[(f32, f32)] = &[
    (600.0, 849.0),
    (849.0, 600.0),
    (600.0, 200.0),
    (600.0, 60.0),
    (600.0, 4000.0),
    (0.0, 0.0),
];

/// The tiny one of [`SHAPES`].
const TINY: usize = 3;

#[derive(Debug, Clone)]
enum Kind {
    Markdown {
        front: bool,
        pieces: Vec<usize>,
    },
    /// So many empty quotes, none of which lays out a line.
    Empty(usize),
    Pdf(Vec<usize>),
    Code(usize),
    Image,
}

fn kind() -> impl Strategy<Value = Kind> {
    let shape = prop_oneof![4 => 0..4usize, 1 => 4..SHAPES.len()];
    let pieces = proptest::collection::vec(0..PIECES.len(), 0..40);
    prop_oneof![
        3 => (any::<bool>(), pieces).prop_map(|(front, pieces)| Kind::Markdown { front, pieces }),
        2 => (1..100usize).prop_map(Kind::Empty),
        4 => proptest::collection::vec(shape, 1..16).prop_map(Kind::Pdf),
        // Many tiny pages: a window has a page margin of few rows.
        2 => (4..24usize).prop_map(|count| Kind::Pdf(vec![TINY; count])),
        1 => (0..80usize).prop_map(Kind::Code),
        1 => Just(Kind::Image),
    ]
}

impl Kind {
    fn file(&self, at: usize) -> File {
        let document = match self {
            Kind::Markdown { front, pieces } => {
                let front = if *front { "---\na: 1\n---\n" } else { "" };
                let pieces: Vec<&str> = pieces.iter().map(|&at| PIECES[at]).collect();
                parse(&format!("{front}{}", pieces.join("\n")))
            }
            Kind::Empty(count) => parse(&">\n\n".repeat(*count)),
            Kind::Pdf(shapes) => {
                let page = |(at, &shape): (usize, &usize)| {
                    let (width, height) = SHAPES[shape];
                    Block::PdfPage(PdfPage::new(at + 1, width, height))
                };
                Document::new(shapes.iter().enumerate().map(page).collect())
            }
            Kind::Code(lines) => text_file(&"a line\n".repeat(*lines), None),
            Kind::Image => Document::new(vec![Block::ImageFile("a.png".into())]),
        };
        File {
            name: format!("file {at}"),
            document: document.into(),
        }
    }
}

/// Where the view is put: on a line of the whole stream, at the end, or to a
/// block the next layout is to go to.
#[derive(Debug, Clone)]
enum Want {
    Line(prop::sample::Index),
    End,
    Place(prop::sample::Index, prop::sample::Index),
}

fn want() -> impl Strategy<Value = Want> {
    let at = any::<prop::sample::Index>;
    prop_oneof![
        6 => at().prop_map(Want::Line),
        1 => Just(Want::End),
        1 => (at(), at()).prop_map(|(file, block)| Want::Place(file, block)),
    ]
}

#[derive(Debug, Clone)]
struct Case {
    kinds: Vec<Kind>,
    reading: bool,
    hidden_front: bool,
    /// Whether the image is there, so many pixels tall.
    image: Option<u32>,
    /// Pages that failed to draw, as file and page shares.
    failed: Vec<(prop::sample::Index, prop::sample::Index)>,
    columns: u16,
    rows: usize,
    want: Want,
}

fn case(reading: bool) -> impl Strategy<Value = Case> {
    let at = any::<prop::sample::Index>;
    (
        proptest::collection::vec(kind(), 1..6),
        any::<bool>(),
        proptest::option::of(1..900u32),
        proptest::collection::vec((at(), at()), 0..4),
        30..90u16,
        1..80usize,
        want(),
    )
        .prop_map(
            move |(kinds, hidden_front, image, failed, columns, rows, want)| Case {
                kinds,
                reading,
                hidden_front,
                image,
                failed,
                columns,
                rows,
                want,
            },
        )
}

fn inputs(case: &Case, files: &[File]) -> Inputs {
    let mut inputs = Inputs::new(Capabilities {
        cell_pixels: Some((10, 20)),
        height: u16::try_from(case.rows).ok(),
        ..Capabilities::kitty(case.columns)
    });
    inputs.reading = case.reading.then(Reading::fixture);
    if case.hidden_front {
        inputs.front_matter = FrontMatterStyle::Hide;
    }
    for file in 0..files.len() {
        let key = ImageKey::from("a.png").in_document(file);
        match case.image {
            Some(tall) => {
                let picture = image::RgbaImage::new(50, tall);
                inputs
                    .images
                    .insert(key, Ok(Source::Raster(picture.into())));
            }
            None => inputs.images.wait(key, Placeholder::Unsized),
        }
    }
    let room = inputs.page_room();
    for (file, page) in &case.failed {
        let file = file.index(files.len());
        let blocks = &files[file].document.blocks;
        if blocks.is_empty() {
            continue;
        }
        if let Block::PdfPage(page) = &blocks[page.index(blocks.len())] {
            let key = ImageKey::page(page, room).in_document(file);
            let why = ImageError::Page("broken".into());
            inputs.images.insert(key, Err(why));
        }
    }
    inputs
}

/// The stream of `files` laid out whole, and a view of it of `rows` rows.
fn laid(files: &[File], inputs: &Inputs, rows: usize) -> (Laid, View) {
    let content = Content::Files(files);
    let mut laid = driver::laid(content, inputs);
    laid.show(content, inputs, 0..usize::MAX);
    let heights = laid.lines().iter();
    let heights = heights
        .map(|line| usize::from(line.rows_on(&inputs.caps)))
        .collect();
    (laid, View::new(heights, rows))
}

fn holds(case: &Case) {
    let files: Vec<File> = (case.kinds.iter().enumerate())
        .map(|(at, kind)| kind.file(at))
        .collect();
    let content = Content::Files(&files);
    let mut inputs = inputs(case, &files);
    let (whole, mut view) = laid(&files, &inputs, case.rows);
    if whole.is_empty() {
        return;
    }
    // Where the view was, as the pager keeps it.
    let (anchor, need) = match &case.want {
        Want::Line(at) => {
            view.go_to(at.index(whole.len()));
            (Some(view.anchor(whole.map(), false)), None)
        }
        Want::End => (Some(Anchor::End), None),
        Want::Place(file, block) => {
            let file = file.index(files.len());
            let blocks = files[file].document.blocks.len();
            let block = if blocks == 0 { 0 } else { block.index(blocks) };
            (
                None,
                Some(Need::Place {
                    pos: Pos::block(file, &[block]),
                    lines: 0,
                }),
            )
        }
    };
    let at = (anchor.as_ref(), need.as_ref());
    inputs.near_pages = near_of(content, at, (&inputs, 0), case.rows);
    let (near, mut view) = laid(&files, &inputs, case.rows);
    match (anchor, need) {
        (Some(anchor), _) => view.restore(&anchor, near.map(), false),
        (None, Some(Need::Place { pos, lines })) => {
            view.restore(&Anchor::At { pos, lines }, near.map(), false);
        }
        _ => unreachable!("an anchor or a place"),
    }
    let short = stand_in_near(near.lines(), (content, near.map()), &view);
    assert!(
        !short,
        "a stand-in within reach of the window at line {}, near {:?}",
        view.top(),
        inputs.near_pages,
    );
}

proptest! {
    #![proptest_config(props_config())]

    #[test]
    fn the_near_range_is_never_short_of_the_window_in_cells(case in case(false)) {
        holds(&case);
    }

    #[test]
    fn the_near_range_is_never_short_of_the_window_in_reading_mode(case in case(true)) {
        holds(&case);
    }
}
