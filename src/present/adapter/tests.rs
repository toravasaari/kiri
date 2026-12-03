//! Two test adapters that record their calls and build no terminal: `Blocks`
//! is the Inline model with nothing held and no answers, `Stored` the Held
//! model with answers. The contract is accepted when both compile against it
//! and each one's log of rows matches what `Seen` reads of a scene.

use std::collections::HashMap;
use std::num::NonZeroU32;
use std::rc::Rc;

use super::*;
use crate::present::adapter::Identity;
use crate::present::encoder::Encoder;
use crate::present::scene::{Area, Scene, Surface, flatten};
use crate::present::seen::Seen;
use crate::typeset::caps::Capabilities;
use crate::typeset::images::size::{Shows, Size};
use crate::typeset::images::{ImageKey, Source};
use crate::typeset::style::{Embed, Line, Span, Style};

/// What an adapter was asked to do, as the encoder and the writer ask it.
#[derive(Debug, Clone, PartialEq)]
enum Call {
    Row {
        image: Identity,
        row: u16,
        columns: Range<u16>,
        frame: Option<u32>,
        placeholder: bool,
    },
    Send(Identity, Kind),
    Delete(Identity),
    Check(Identity, Cells),
    Nudge,
    Control(Identity, Play),
    Place(Placing),
    ReleaseUnused,
    ReleaseAll,
}

/// An adapter with a log of its calls.
trait Recorded: Adapter {
    fn log(&self) -> &[Call];
}

fn row_call(row: &Row<'_>) -> Call {
    Call::Row {
        image: row.image,
        row: row.row,
        columns: row.columns.clone(),
        frame: row.frame,
        placeholder: row.placement.shows == Shows::Placeholder,
    }
}

/// The Inline model: a row is written with block characters each time it is
/// drawn. It holds nothing, so it has no held part, and it plays an
/// animation by writing the rows again.
#[derive(Default)]
struct Blocks {
    log: Vec<Call>,
    /// The kind of traffic of each row written.
    traffic: Vec<Traffic>,
}

impl Adapter for Blocks {
    fn facts(&self) -> Facts {
        Facts {
            model: Model::Inline,
            frame_gap: None,
            signal: FrameSignal::Nothing,
            max_cells: None,
            max_pixels_across: None,
            places: false,
            drawing: Drawing::Characters,
            scrolls_on_last_row: false,
            draws_by_row: false,
            redraws_on_focus: false,
        }
    }

    /// Each cell is a half block over the row's background, in the colour
    /// of the top left pixel of the cell where the row offers the pixels.
    fn write_row(&mut self, row: &Row<'_>, out: &mut dyn Write) -> io::Result<()> {
        self.log.push(row_call(row));
        self.traffic.push(row.traffic());
        if let Some([red, green, blue]) = row.background {
            write!(out, "\x1b[48;2;{red};{green};{blue}m")?;
        }
        let Some(pixels) = row.pixels else {
            return out.write_all("▀".repeat(row.columns.len()).as_bytes());
        };
        let pixels = pixels()?;
        let (width, height) = (u32::from(row.cell.0), u32::from(row.cell.1));
        for column in row.columns.clone() {
            let at = (u32::from(column) * width, u32::from(row.row) * height);
            let [red, green, blue, _] = pixels.get_pixel(at.0, at.1).0;
            write!(out, "\x1b[38;2;{red};{green};{blue}m▀")?;
        }
        Ok(())
    }

    fn release_unused(&mut self) {
        self.log.push(Call::ReleaseUnused);
    }

    fn release_all(&mut self) {
        self.log.push(Call::ReleaseAll);
    }
}

impl Recorded for Blocks {
    fn log(&self) -> &[Call] {
        &self.log
    }
}

/// The Held model: images are sent and the cells point at them. A check is
/// answered by whoever scripts the terminal, with bytes `held N` or `lost N`
/// for the image `N`.
#[derive(Default)]
struct Stored {
    log: Vec<Call>,
    /// The kind of traffic of each image or frame sent.
    traffic: Vec<Traffic>,
}

impl Adapter for Stored {
    fn facts(&self) -> Facts {
        Facts {
            model: Model::Held,
            frame_gap: None,
            signal: FrameSignal::Answer,
            max_cells: Some(8),
            max_pixels_across: None,
            places: true,
            drawing: Drawing::Characters,
            scrolls_on_last_row: false,
            draws_by_row: false,
            redraws_on_focus: false,
        }
    }

    fn write_row(&mut self, row: &Row<'_>, out: &mut dyn Write) -> io::Result<()> {
        self.log.push(row_call(row));
        let whole = if row.whole { " whole" } else { "" };
        let cell = format!("[{} r{}{whole}]", row.image.value(), row.row);
        out.write_all(cell.repeat(row.columns.len()).as_bytes())
    }

    fn release_unused(&mut self) {
        self.log.push(Call::ReleaseUnused);
    }

    fn release_all(&mut self) {
        self.log.push(Call::ReleaseAll);
    }

    fn held(&mut self) -> Option<&mut dyn Held> {
        Some(self)
    }
}

impl Held for Stored {
    fn send(&mut self, image: &Outgoing<'_>, out: &mut dyn Write) -> io::Result<()> {
        self.log.push(Call::Send(image.image, image.kind));
        self.traffic.push(image.kind.traffic());
        write!(out, "send {}", image.image.value())
    }

    fn delete(&mut self, image: Identity, out: &mut dyn Write) -> io::Result<()> {
        self.log.push(Call::Delete(image));
        write!(out, "delete {}", image.value())
    }

    fn check(&mut self, image: Identity, cells: Cells, out: &mut dyn Write) -> io::Result<()> {
        self.log.push(Call::Check(image, cells));
        write!(out, "check {}", image.value())
    }

    fn read_answer(&self, bytes: &[u8]) -> Option<Answer> {
        let text = std::str::from_utf8(bytes).ok()?;
        let (word, value) = text.split_once(' ')?;
        let image = Identity::new(value.parse().ok()?);
        match word {
            "held" => Some(Answer { image, held: true }),
            "lost" => Some(Answer { image, held: false }),
            _ => None,
        }
    }

    fn nudge(&mut self, out: &mut dyn Write) -> io::Result<()> {
        self.log.push(Call::Nudge);
        out.write_all(b"nudge")
    }

    fn control(&mut self, image: Identity, play: Play, out: &mut dyn Write) -> io::Result<()> {
        self.log.push(Call::Control(image, play));
        write!(out, "control {}", image.value())
    }

    fn place(&mut self, placing: Placing, out: &mut dyn Write) -> io::Result<()> {
        self.log.push(Call::Place(placing));
        write!(out, "place {}", placing.image.value())
    }
}

impl Recorded for Stored {
    fn log(&self) -> &[Call] {
        &self.log
    }
}

/// A held adapter that implements only what the contract requires.
struct Bare;

impl Adapter for Bare {
    fn facts(&self) -> Facts {
        Facts {
            places: false,
            ..Stored::default().facts()
        }
    }

    fn write_row(&mut self, _row: &Row<'_>, _out: &mut dyn Write) -> io::Result<()> {
        Ok(())
    }

    fn release_unused(&mut self) {}

    fn release_all(&mut self) {}

    fn held(&mut self) -> Option<&mut dyn Held> {
        Some(self)
    }
}

impl Held for Bare {
    fn send(&mut self, _image: &Outgoing<'_>, _out: &mut dyn Write) -> io::Result<()> {
        Ok(())
    }

    fn delete(&mut self, _image: Identity, _out: &mut dyn Write) -> io::Result<()> {
        Ok(())
    }

    fn check(&mut self, _image: Identity, _cells: Cells, _out: &mut dyn Write) -> io::Result<()> {
        Ok(())
    }

    fn read_answer(&self, _bytes: &[u8]) -> Option<Answer> {
        None
    }

    fn nudge(&mut self, _out: &mut dyn Write) -> io::Result<()> {
        Ok(())
    }

    fn control(&mut self, _image: Identity, _play: Play, _out: &mut dyn Write) -> io::Result<()> {
        Ok(())
    }
}

// The scenes. Each is a window of lines with images in it, as the pager's
// frames are.

const WINDOW: (u16, u16) = (20, 8);

fn size(columns: u16, rows: u16) -> Size {
    Size {
        width: u32::from(columns) * 10,
        height: u32::from(rows) * 20,
        columns,
        rows,
    }
}

fn placement(name: &str, columns: u16, rows: u16, shows: Shows) -> Rc<Placement> {
    let key = ImageKey::from(format!("img/{name}.png").as_str());
    Rc::new(Placement::block(key, size(columns, rows), shows))
}

fn plain(text: &str) -> Line {
    Line::new(vec![Span::new(text, Style::default())])
}

/// The name an image has in `Seen`: its file's name without the extension.
fn name_of(placement: &Placement) -> String {
    let ImageKey::Url { url, .. } = &placement.key else {
        unreachable!("the scenes show files");
    };
    let file = url.rsplit('/').next().unwrap_or(url);
    file.split_once('.')
        .map_or(file, |(stem, _)| stem)
        .to_owned()
}

/// A stand-in for the identity of an image: it makes the id with the call
/// that kiri makes ids with, `Identity::of`, but from the image's name where
/// kiri hashes its scaled pixels (see `the_identity_the_encoder_gives_is_made`
/// for a real one). It gives each image of a scene a stable id of its own.
fn identity_of(placement: &Placement) -> Identity {
    let size = placement.size;
    let cells = Cells {
        columns: size.columns,
        rows: size.rows,
    };
    let content = name_of(placement);
    Identity::of(content.as_bytes(), size.width, size.height, cells, None)
}

/// A block image of four columns and two rows between two lines of text.
fn block_scene() -> Vec<Line> {
    let fern = placement("fern", 4, 2, Shows::Image);
    vec![
        plain("one"),
        Line::image(Rc::clone(&fern), 0),
        Line::image(fern, 1),
        plain("two"),
    ]
}

/// Two images in one line of text, one of them two rows tall, and a block
/// that only a part of its columns is shown of, as a heading's words are.
fn embeds_scene() -> Vec<Line> {
    let sun = placement("sun", 3, 2, Shows::Image);
    let moon = placement("moon", 2, 1, Shows::Image);
    let spans = vec![
        Span::new("a ", Style::default()),
        Span::embed("sun", Style::default(), Embed::new(sun, 0, 2)),
        Span::new(" b ", Style::default()),
        Span::embed("moon", Style::default(), Embed::new(moon, 0, 1)),
    ];
    let mut part = Line::image(placement("title", 6, 1, Shows::Image), 0);
    part.image.as_mut().unwrap().columns = 1..4;
    vec![Line::new(spans), part]
}

/// An image that is still loading, which a block of placeholder shows.
fn loading_scene() -> Vec<Line> {
    vec![
        plain("before"),
        Line::image(placement("slow", 5, 1, Shows::Placeholder), 0),
    ]
}

fn scene(lines: &[Line]) -> Scene<'_> {
    Scene {
        window: WINDOW,
        surfaces: vec![Surface::Lines {
            area: Area::window(WINDOW),
            lines,
            dim: false,
        }],
    }
}

/// Draws a scene through `adapter` as the writer will: the rows of the
/// lines from the top, each image row after what the adapter holds of its
/// image has been sent. An adapter of the Held model is sent an image the
/// first time a row of it is drawn, as the encoder does. Returns what the
/// adapter wrote.
fn draw(adapter: &mut dyn Adapter, scene: &Scene<'_>) -> Vec<u8> {
    let images = Images::new();
    let mut sent = Vec::new();
    let mut written = Vec::new();
    let flat = flatten(scene, Line::rows);
    for area in &flat.areas {
        for row in &area.rows {
            let Some((line, at)) = row.line else { continue };
            // What an embed shows of its image on this row of its line, and
            // then the image of the line itself on its first row.
            let mut shown: Vec<(&Placement, u16, Range<u16>, &[RowLink])> = Vec::new();
            for span in &line.spans {
                if let Some(embed) = &span.embed
                    && u16::from(at) < embed.rows
                {
                    let columns = 0..embed.placement.size.columns;
                    shown.push((&embed.placement, embed.row + u16::from(at), columns, &[]));
                }
            }
            if let (0, Some(image)) = (at, &line.image) {
                let links = &image.links[..];
                let columns = image.columns.clone();
                shown.push((&image.placement, image.row, columns, links));
            }
            for (placement, row, columns, links) in shown {
                let image = identity_of(placement);
                if let Some(held) = adapter.held()
                    && !sent.contains(&image)
                {
                    sent.push(image);
                    let pixels = RgbaImage::new(placement.size.width, placement.size.height);
                    let cells = Cells {
                        columns: placement.size.columns,
                        rows: placement.size.rows,
                    };
                    let outgoing = Outgoing {
                        image,
                        pixels: &pixels,
                        kind: Kind::Image(cells),
                        effort: Effort::new(1),
                    };
                    held.send(&outgoing, &mut written).unwrap();
                }
                let row = Row {
                    image,
                    placement,
                    images: &images,
                    row,
                    columns,
                    frame: None,
                    background: None,
                    links,
                    inset: None,
                    whole: false,
                    last: false,
                    cell: (10, 20),
                    pixels: None,
                };
                adapter.write_row(&row, &mut written).unwrap();
            }
        }
    }
    written
}

/// The images `seen` shows: each marker as its image's name, its row and
/// how many cells it covers, whether it is the loading stand-in, from the
/// top left and across.
fn markers(seen: &Seen) -> Vec<(String, u16, usize, bool)> {
    let mut found = Vec::new();
    for row in &seen.rows {
        for (at, cell) in row.cells.iter().enumerate() {
            let Some(inside) = (cell.text.strip_prefix('⟦')).and_then(|t| t.strip_suffix('⟧'))
            else {
                continue;
            };
            let (inside, placeholder) = match inside.strip_suffix(" dimmed") {
                Some(inside) => (inside, true),
                None => (inside, false),
            };
            let (name, number) = inside.rsplit_once(" r").unwrap();
            let covered = row.cells[at + 1..]
                .iter()
                .take_while(|cell| cell.text.is_empty())
                .count();
            found.push((
                name.to_owned(),
                number.parse().unwrap(),
                1 + covered,
                placeholder,
            ));
        }
    }
    found
}

/// The images the log of `adapter` wrote rows of: the name of each, its row,
/// the cells it was written over and whether it is the stand-in.
fn written(
    adapter: &impl Recorded,
    names: &HashMap<Identity, String>,
) -> Vec<(String, u16, usize, bool)> {
    (adapter.log().iter())
        .filter_map(|call| match call {
            Call::Row {
                image,
                row,
                columns,
                placeholder,
                ..
            } => Some((names[image].clone(), *row, columns.len(), *placeholder)),
            _ => None,
        })
        .collect()
}

/// The names of the images of `lines` by their identities.
fn names(lines: &[Line]) -> HashMap<Identity, String> {
    let mut names = HashMap::new();
    for line in lines {
        let embeds = line.spans.iter().filter_map(|span| span.embed.as_ref());
        let placements = (line.image.iter().map(|image| &image.placement))
            .chain(embeds.map(|embed| &embed.placement));
        for placement in placements {
            names.insert(identity_of(placement), name_of(placement));
        }
    }
    names
}

/// Draws `lines` through `adapter` and checks that the images it wrote rows
/// of are the images `Seen` reads in the scene, in the same order, over the
/// same cells.
fn log_matches_seen(adapter: &mut impl Recorded, lines: &[Line]) {
    let scene = scene(lines);
    let seen = markers(&Seen::of(&scene, Line::rows));
    assert!(!seen.is_empty(), "a scene with images");
    draw(adapter, &scene);
    assert_eq!(written(adapter, &names(lines)), seen);
}

#[test]
fn the_inline_adapters_rows_are_the_images_seen_in_a_scene() {
    for lines in [block_scene(), embeds_scene(), loading_scene()] {
        log_matches_seen(&mut Blocks::default(), &lines);
    }
}

#[test]
fn the_held_adapters_rows_are_the_images_seen_in_a_scene() {
    for lines in [block_scene(), embeds_scene(), loading_scene()] {
        log_matches_seen(&mut Stored::default(), &lines);
    }
}

#[test]
fn the_scenes_name_the_cases_the_contract_carries() {
    // A part of the columns, an image two rows tall in a line, a stand-in:
    // the scenes above are not all block images of full width.
    let seen = markers(&Seen::of(&scene(&embeds_scene()), Line::rows));
    assert!(seen.contains(&("title".to_owned(), 0, 3, false)));
    assert!(seen.contains(&("sun".to_owned(), 1, 3, false)));
    let seen = markers(&Seen::of(&scene(&loading_scene()), Line::rows));
    assert_eq!(seen, [("slow".to_owned(), 0, 5, true)]);
}

#[test]
fn an_inline_adapter_has_no_held_part_and_writes_the_cells_alone() {
    let mut adapter = Blocks::default();
    assert_eq!(adapter.facts().model, Model::Inline);
    assert!(!adapter.holds_images());
    assert!(adapter.held().is_none());
    assert_eq!(adapter.holds_images(), adapter.held().is_some());
    assert_eq!(adapter.frame_signal(), FrameSignal::Nothing);
    let written = draw(&mut adapter, &scene(&block_scene()));
    assert_eq!(String::from_utf8(written).unwrap(), "▀▀▀▀▀▀▀▀");
    assert!(
        !adapter
            .log()
            .iter()
            .any(|call| !matches!(call, Call::Row { .. }))
    );
}

#[test]
fn a_held_adapter_sends_an_image_once_before_the_cells_that_show_it() {
    let mut adapter = Stored::default();
    assert!(adapter.holds_images());
    assert_eq!(adapter.holds_images(), adapter.held().is_some());
    assert_eq!(adapter.facts().model, Model::Held);
    assert_eq!(adapter.frame_signal(), FrameSignal::Answer);
    let lines = block_scene();
    draw(&mut adapter, &scene(&lines));
    let fern = identity_of(&lines[1].image.as_ref().unwrap().placement);
    let cells = Cells {
        columns: 4,
        rows: 2,
    };
    let rows = |row| Call::Row {
        image: fern,
        row,
        columns: 0..4,
        frame: None,
        placeholder: false,
    };
    assert_eq!(
        adapter.log(),
        [Call::Send(fern, Kind::Image(cells)), rows(0), rows(1)]
    );
}

#[test]
fn the_identity_the_encoder_gives_is_made_of_the_pixels_as_sent() {
    let mut images = Images::new();
    let red = RgbaImage::from_pixel(20, 20, image::Rgba([255, 0, 0, 255]));
    let red_pixels = red.clone();
    images.insert("a.png", Ok(Source::Raster(red)));
    let placement = Placement::block(ImageKey::from("a.png"), size(2, 1), Shows::Image);
    let caps = Capabilities {
        cell_pixels: Some((10, 20)),
        ..Capabilities::kitty(80)
    };
    let id = Encoder::new()
        .id(&placement, &images, &caps, &mut Vec::new())
        .unwrap();
    // The red square fills the two cells of 10 × 20 pixels as it is.
    let cells = Cells {
        columns: 2,
        rows: 1,
    };
    assert_eq!(id, Identity::of(red_pixels.as_raw(), 20, 20, cells, None));
    let identity = id;
    // The adapter names the image to the terminal by the same number.
    let pixels = RgbaImage::new(20, 20);
    let outgoing = Outgoing {
        image: identity,
        pixels: &pixels,
        kind: Kind::Bare,
        effort: Effort::new(1),
    };
    let mut out = Vec::new();
    Stored::default().send(&outgoing, &mut out).unwrap();
    assert_eq!(
        String::from_utf8(out).unwrap(),
        format!("send {}", id.value())
    );
}

#[test]
fn a_frame_of_a_stream_is_a_row_written_again_inline_and_a_swap_held() {
    let fern = placement("fern", 4, 2, Shows::Image);
    let images = Images::new();
    let image = identity_of(&fern);
    let mut out = Vec::new();
    // Inline: the rows of frame k, one frame after the other.
    let mut blocks = Blocks::default();
    for frame in 0..3 {
        let row = Row {
            image,
            placement: &fern,
            images: &images,
            row: 1,
            columns: 0..4,
            frame: Some(frame),
            background: None,
            links: &[],
            inset: None,
            whole: false,
            last: false,
            cell: (10, 20),
            pixels: None,
        };
        blocks.write_row(&row, &mut out).unwrap();
    }
    let frames: Vec<Option<u32>> = (blocks.log().iter())
        .map(|call| match call {
            Call::Row { frame, .. } => *frame,
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(frames, [Some(0), Some(1), Some(2)]);
    // Held: the frames are sent once, and the terminal told to show them.
    let mut stored = Stored::default();
    let pixels = RgbaImage::new(40, 40);
    let gap = Duration::from_millis(80);
    let held = stored.held().unwrap();
    let cells = Cells {
        columns: 4,
        rows: 2,
    };
    // The root of the image, widened for the frames that follow, and one of
    // them.
    let root = Kind::Animated {
        cells,
        first_gap: Duration::from_millis(120),
    };
    let last = Kind::Frame { gap, last: true };
    for kind in [root, last] {
        let outgoing = Outgoing {
            image,
            pixels: &pixels,
            kind,
            effort: Effort::new(1),
        };
        held.send(&outgoing, &mut out).unwrap();
    }
    held.control(image, Play::Replay(NonZeroU32::new(2)), &mut out)
        .unwrap();
    held.control(image, Play::Stop, &mut out).unwrap();
    held.control(image, Play::Show(1), &mut out).unwrap();
    assert_eq!(
        stored.log(),
        [
            Call::Send(image, root),
            Call::Send(image, last),
            Call::Control(image, Play::Replay(NonZeroU32::new(2))),
            Call::Control(image, Play::Stop),
            Call::Control(image, Play::Show(1)),
        ]
    );
}

#[test]
fn a_check_is_asked_and_its_answer_read() {
    let mut adapter = Stored::default();
    let image = Identity::new(12);
    let cells = Cells {
        columns: 3,
        rows: 1,
    };
    let mut out = Vec::new();
    let held = adapter.held().unwrap();
    held.check(image, cells, &mut out).unwrap();
    held.delete(image, &mut out).unwrap();
    held.nudge(&mut out).unwrap();
    assert_eq!(String::from_utf8(out).unwrap(), "check 12delete 12nudge");
    assert_eq!(
        held.read_answer(b"held 12"),
        Some(Answer { image, held: true })
    );
    assert_eq!(
        held.read_answer(b"lost 12"),
        Some(Answer { image, held: false })
    );
    assert_eq!(held.read_answer(b"something else"), None);
    assert_eq!(
        adapter.log(),
        [Call::Check(image, cells), Call::Delete(image), Call::Nudge]
    );
}

#[test]
fn what_is_placed_is_placed_only_by_an_adapter_that_says_it_can() {
    let placing = Placing {
        image: Identity::new(3),
        down: 4,
    };
    let mut out = Vec::new();
    let mut stored = Stored::default();
    assert!(stored.facts().places);
    stored.held().unwrap().place(placing, &mut out).unwrap();
    assert_eq!(stored.log(), [Call::Place(placing)]);
    let mut bare = Bare;
    assert_eq!(bare.holds_images(), bare.held().is_some());
    assert!(!bare.facts().places);
    let error = bare.held().unwrap().place(placing, &mut out).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::Unsupported);
}

#[test]
fn the_cache_is_released_through_either_model() {
    let mut blocks = Blocks::default();
    blocks.release_unused();
    blocks.release_all();
    let mut stored = Stored::default();
    stored.release_unused();
    stored.release_all();
    for log in [blocks.log(), stored.log()] {
        assert_eq!(log, [Call::ReleaseUnused, Call::ReleaseAll]);
    }
}

#[test]
fn the_adapters_write_no_escape_sequence() {
    // The test adapters stand for no protocol, so the guard of the
    // sequences has nothing of theirs to find.
    for adapter in [
        &mut Blocks::default() as &mut dyn Adapter,
        &mut Stored::default(),
    ] {
        let written = draw(adapter, &scene(&embeds_scene()));
        assert!(!written.contains(&0x1b));
    }
}

/// How an identity is made: from the content and the size, as kitty needs.
mod identity {
    use super::*;

    #[test]
    fn id_is_stable_across_runs() {
        assert_eq!(
            Identity::of(
                b"kiri",
                40,
                20,
                Cells {
                    columns: 4,
                    rows: 1
                },
                None
            )
            .value(),
            0x4A3C_F7D2
        );
    }

    #[test]
    fn id_depends_on_content_and_size() {
        let id = Identity::of(
            b"kiri",
            40,
            20,
            Cells {
                columns: 4,
                rows: 1,
            },
            None,
        );
        assert_ne!(
            id,
            Identity::of(
                b"kirI",
                40,
                20,
                Cells {
                    columns: 4,
                    rows: 1
                },
                None
            )
        );
        assert_ne!(
            id,
            Identity::of(
                b"kiri",
                41,
                20,
                Cells {
                    columns: 4,
                    rows: 1
                },
                None
            )
        );
        assert_ne!(
            id,
            Identity::of(
                b"kiri",
                40,
                21,
                Cells {
                    columns: 4,
                    rows: 1
                },
                None
            )
        );
        assert_ne!(
            id,
            Identity::of(
                b"kiri",
                40,
                20,
                Cells {
                    columns: 5,
                    rows: 1
                },
                None
            )
        );
        assert_ne!(
            id,
            Identity::of(
                b"kiri",
                40,
                20,
                Cells {
                    columns: 4,
                    rows: 2
                },
                None
            )
        );
    }

    #[test]
    fn equal_content_gives_equal_ids() {
        let content: Vec<u8> = (0..=250).collect();
        let id = |content: &[u8]| {
            Identity::of(
                content,
                40,
                20,
                Cells {
                    columns: 4,
                    rows: 1,
                },
                None,
            )
        };
        assert_eq!(id(&content), id(&content.clone()));
    }

    #[test]
    fn a_changed_byte_anywhere_changes_the_id() {
        // Lengths on both sides of a multiple of eight: the last bytes are
        // not a whole word.
        for len in [1, 7, 8, 9, 15, 16, 17, 31, 32, 33] {
            let content = vec![0x5Au8; len];
            let id = |content: &[u8]| {
                Identity::of(
                    content,
                    40,
                    20,
                    Cells {
                        columns: 4,
                        rows: 1,
                    },
                    None,
                )
            };
            let before = id(&content);
            for at in 0..len {
                for bit in 0..8 {
                    let mut changed = content.clone();
                    changed[at] ^= 1 << bit;
                    assert_ne!(id(&changed), before, "bit {bit} of byte {at} of {len}");
                }
            }
        }
    }

    #[test]
    fn content_of_another_length_gives_another_id() {
        let id = |content: &[u8]| {
            Identity::of(
                content,
                40,
                20,
                Cells {
                    columns: 4,
                    rows: 1,
                },
                None,
            )
        };
        assert_ne!(id(&[0; 7]), id(&[0; 8]));
        assert_ne!(id(&[0; 8]), id(&[0; 9]));
        assert_ne!(id(&[]), id(&[0]));
    }

    #[test]
    fn pieces_hash_as_one_wherever_they_are_cut() {
        let content: Vec<u8> = (0..70).map(|byte| byte * 3).collect();
        let whole = Identity::of(
            &content,
            40,
            20,
            Cells {
                columns: 4,
                rows: 1,
            },
            Some(7),
        );
        for cut in 0..=content.len() {
            let (first, second) = content.split_at(cut);
            let pieces = [first, &[], second];
            assert_eq!(
                Identity::of_pieces(
                    pieces,
                    40,
                    20,
                    Cells {
                        columns: 4,
                        rows: 1
                    },
                    Some(7)
                ),
                whole,
                "cut at {cut}"
            );
            let three = [&content[..cut / 2], &content[cut / 2..cut], second];
            assert_eq!(
                Identity::of_pieces(
                    three,
                    40,
                    20,
                    Cells {
                        columns: 4,
                        rows: 1
                    },
                    Some(7)
                ),
                whole
            );
        }
    }

    #[test]
    fn a_run_of_its_own_gives_ids_of_its_own() {
        let id = |run| {
            Identity::of(
                b"kiri",
                40,
                20,
                Cells {
                    columns: 4,
                    rows: 1,
                },
                run,
            )
        };
        assert_ne!(id(Some(1)), id(None));
        assert_ne!(id(Some(1)), id(Some(2)));
        assert_eq!(id(Some(1)), id(Some(1)));
    }

    #[test]
    fn id_folds_to_exact_values() {
        // low = (hash ^ hash >> 24 ^ hash >> 48) & 0xFFFFFF, high = 1 +
        // (hash >> 32) % 254, worked out by hand.
        for (hash, id) in [
            (0, 0x0100_0000),
            (1, 0x0100_0001),
            (0xFF_FFFF, 0x01FF_FFFF),
            (0x1_0000_0001, 0x0200_0101),
            (u64::MAX, 0x1000_FFFF),
            (0xF09A_0A2E_B649_8FD9, 0x3F43_51F5),
        ] {
            assert_eq!(fold(hash), id, "{hash:#x}");
        }
    }

    #[test]
    fn id_has_a_high_byte_of_1_to_254_and_is_below_the_shade() {
        let mut hash: u64 = 0x9E37_79B9_7F4A_7C15;
        for _ in 0..100_000 {
            hash = hash.wrapping_mul(0x0100_0000_01B3).rotate_left(17) ^ 0xA5A5;
            let id = fold(hash);
            assert!((1..=254).contains(&(id >> 24)), "{hash:#x} -> {id:#x}");
            assert!(
                id < crate::present::kitty::graphics::SHADE_ID,
                "{hash:#x} -> {id:#x}"
            );
        }
    }
}

#[test]
fn a_row_says_when_each_of_its_cells_must_tell_its_place() {
    let fern = Placement::block(ImageKey::from("fern.png"), size(2, 1), Shows::Image);
    let images = Images::new();
    let mut stored = Stored::default();
    let mut out = Vec::new();
    for whole in [false, true] {
        let row = Row {
            image: Identity::new(5),
            placement: &fern,
            images: &images,
            row: 0,
            columns: 0..1,
            frame: None,
            background: None,
            links: &[],
            inset: None,
            whole,
            last: false,
            cell: (10, 20),
            pixels: None,
        };
        stored.write_row(&row, &mut out).unwrap();
    }
    assert_eq!(String::from_utf8(out).unwrap(), "[5 r0][5 r0 whole]");
}

#[test]
fn the_shade_is_only_for_an_adapter_that_places() {
    let mut out = Vec::new();
    let mut bare = Bare;
    let held = bare.held().unwrap();
    let errors = [
        held.send_shade(185, Effort::new(1), &mut out),
        held.place_shade(1, (20, 3), &mut out),
        held.delete_shade(&mut out),
    ];
    for error in errors {
        assert_eq!(error.unwrap_err().kind(), io::ErrorKind::Unsupported);
    }
    assert!(out.is_empty());
}

#[test]
fn what_the_terminal_keeps_is_four_bytes_a_pixel_unless_the_adapter_says_less() {
    let pixels = RgbaImage::new(5, 3);
    let outgoing = Outgoing {
        image: Identity::new(1),
        pixels: &pixels,
        kind: Kind::Bare,
        effort: Effort::new(1),
    };
    assert_eq!(Bare.kept_bytes(&outgoing), 5 * 3 * 4);
}

#[test]
fn an_inline_adapter_draws_the_pixels_a_row_offers_a_cell_high_a_row() {
    // Two cells across and two down, of 10 × 20 pixels: red over blue on
    // the left, green over white on the right.
    let mut picture = RgbaImage::new(20, 40);
    for (x, y, pixel) in picture.enumerate_pixels_mut() {
        let rgb = match (x < 10, y < 20) {
            (true, true) => [255, 0, 0],
            (true, false) => [0, 0, 255],
            (false, true) => [0, 255, 0],
            (false, false) => [255, 255, 255],
        };
        *pixel = image::Rgba([rgb[0], rgb[1], rgb[2], 255]);
    }
    let asked = std::cell::Cell::new(0);
    let pixels = || {
        asked.set(asked.get() + 1);
        Ok(Rc::new(picture.clone()))
    };
    let fern = Placement::block(ImageKey::from("fern.png"), size(2, 2), Shows::Image);
    let images = Images::new();
    let row = Row {
        image: Identity::new(5),
        placement: &fern,
        images: &images,
        row: 1,
        columns: 0..2,
        frame: None,
        background: None,
        links: &[],
        inset: None,
        whole: false,
        last: false,
        cell: (10, 20),
        pixels: Some(&pixels),
    };
    let mut out = Vec::new();
    Blocks::default().write_row(&row, &mut out).unwrap();
    assert_eq!(
        String::from_utf8(out).unwrap(),
        "\x1b[38;2;0;0;255m▀\x1b[38;2;255;255;255m▀"
    );
    assert_eq!(asked.get(), 1);
}

#[test]
fn a_row_carries_the_colour_behind_its_picture_as_rgb() {
    let fern = Placement::block(ImageKey::from("fern.png"), size(2, 1), Shows::Image);
    let images = Images::new();
    let row = Row {
        image: Identity::new(5),
        placement: &fern,
        images: &images,
        row: 0,
        columns: 0..2,
        frame: None,
        background: Some([1, 2, 3]),
        links: &[],
        inset: None,
        whole: false,
        last: false,
        cell: (10, 20),
        pixels: None,
    };
    let mut out = Vec::new();
    Blocks::default().write_row(&row, &mut out).unwrap();
    assert_eq!(String::from_utf8(out).unwrap(), "\x1b[48;2;1;2;3m▀▀");
}

#[test]
fn a_still_image_must_arrive_and_a_frame_of_a_stream_may_be_dropped() {
    let fern = placement("fern", 4, 2, Shows::Image);
    let images = Images::new();
    let image = identity_of(&fern);
    let mut out = Vec::new();
    // Inline: a row of a still image, then rows of frames of a stream.
    let mut blocks = Blocks::default();
    for frame in [None, Some(0), Some(1)] {
        let row = Row {
            image,
            placement: &fern,
            images: &images,
            row: 0,
            columns: 0..4,
            frame,
            background: None,
            links: &[],
            inset: None,
            whole: false,
            last: false,
            cell: (10, 20),
            pixels: None,
        };
        blocks.write_row(&row, &mut out).unwrap();
    }
    assert_eq!(
        blocks.traffic,
        [Traffic::Still, Traffic::Stream, Traffic::Stream]
    );
    // Held: the image and the root of a stream arrive; only the frames
    // after the root may be dropped.
    let cells = Cells {
        columns: 4,
        rows: 2,
    };
    let gap = Duration::from_millis(80);
    let kinds = [
        Kind::Image(cells),
        Kind::Animated {
            cells,
            first_gap: gap,
        },
        Kind::Frame { gap, last: false },
        Kind::Bare,
    ];
    let pixels = RgbaImage::new(40, 40);
    let mut stored = Stored::default();
    for kind in kinds {
        let outgoing = Outgoing {
            image,
            pixels: &pixels,
            kind,
            effort: Effort::new(1),
        };
        stored.held().unwrap().send(&outgoing, &mut out).unwrap();
    }
    assert_eq!(
        stored.traffic,
        [
            Traffic::Still,
            Traffic::Still,
            Traffic::Stream,
            Traffic::Still
        ]
    );
}

#[test]
fn each_adapter_names_how_it_knows_a_frame_is_drawn() {
    assert_eq!(Blocks::default().frame_signal(), FrameSignal::Nothing);
    assert_eq!(Stored::default().frame_signal(), FrameSignal::Answer);
}
