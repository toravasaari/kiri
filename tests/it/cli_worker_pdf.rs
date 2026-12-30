//! kiri's worker drawing PDF pages, run as the built binary: the fixture's
//! page, the hostile files of `tests/fixtures/pdf/` against the worker's
//! limits, and the example PDFs of `examples/`. Each hostile file is opened
//! twice: once by the pager's `ask`, which must get an answer or see the
//! worker end rather than hang, and once with its raw bytes, to see how the
//! worker ended and what it said on standard error.

use std::os::unix::fs::MetadataExt;
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::Output;
use std::time::Duration;

use kiri::child::{Asked, Living};
use kiri::load::worker::client::ask;
use kiri::load::worker::protocol::{
    Answer, Drawn, Expect, FileIdentity, Request, Size, Source, complete, parse_answer,
};
use kiri::typeset::images::bookmarks::Bookmarks;
use kiri::typeset::images::page_text::PageText;

use crate::cli_worker::{LONG, living, protocol_word, worker};
use crate::common::{Scratch, fixtures};

/// Long enough for a worker that runs into its CPU limit of a second on a
/// loaded machine.
const PATIENT: Duration = Duration::from_secs(120);

/// The heap limit of the tests of the heap: 64 MiB.
const SMALL_HEAP: &str = "67108864";

fn pdf(name: &str) -> PathBuf {
    fixtures().join("pdf").join(name)
}

fn open(path: &Path) -> Request {
    Request::Open(Source::Path(path.to_owned()))
}

fn page(page: usize, width: u32) -> Request {
    Request::Page { page, width }
}

/// The answers in `bytes`, read as the pager reads them: the answer to an
/// open, with its file or not, a page of the width its header says, with its
/// links, or an error.
fn answers(mut bytes: &[u8]) -> Vec<Answer> {
    let mut answers = Vec::new();
    while !bytes.is_empty() {
        let expect = match bytes.split(|&b| b == b' ').collect::<Vec<_>>()[..] {
            [b"PAGES" | b"FILE", ..] => Expect::Pages,
            _ => page_expected(bytes),
        };
        let length = complete(bytes, expect).unwrap().expect("a whole answer");
        answers.extend(parse_answer(&bytes[..length], expect).unwrap());
        bytes = &bytes[length..];
    }
    answers
}

/// A page of the width that the first header of a page in `bytes` says: the
/// page's own, or that of the page whose links or note come first. Of a
/// width of 1 when there is none.
fn page_expected(bytes: &[u8]) -> Expect {
    let header = (bytes.split(|&b| b == b'\n')).find(|line| line.starts_with(b"RGBA "));
    let width = header.and_then(|header| header.split(|&b| b == b' ').nth(2));
    let width = width.map(|width| String::from_utf8_lossy(width).parse().unwrap());
    Expect::Page {
        width: width.unwrap_or(1),
        tallest: match header {
            Some(_) => 65532,
            None => 1,
        },
    }
}

/// What the worker wrote on its standard error.
fn said(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn requests(requests: &[Request]) -> Vec<u8> {
    requests.iter().flat_map(Request::to_bytes).collect()
}

/// The answer to an open of a document of pages of `sizes`, from the file
/// `file`, if from a file.
fn pages(sizes: &[(f32, f32)], file: Option<FileIdentity>) -> Answer {
    Answer::Pages {
        sizes: sizes
            .iter()
            .map(|&(width, height)| Size { width, height })
            .collect(),
        file,
    }
}

/// The identity of the file at `path`, as the worker that opens it says.
fn identity(path: &Path) -> Option<FileIdentity> {
    let file = std::fs::metadata(path).unwrap();
    Some(FileIdentity {
        device: file.dev(),
        inode: file.ino(),
        size: file.size(),
        modified: (file.mtime(), u32::try_from(file.mtime_nsec()).unwrap()),
    })
}

fn opened(worker: &mut Living, path: &Path) -> Answer {
    ask(worker, &open(path), 65532, LONG).unwrap()
}

#[test]
fn the_worker_opens_a_pdf_and_draws_its_page() {
    let dir = Scratch::new("worker-pdf-page");
    let (_, mut worker) = living(&dir, &[&protocol_word()]);
    let answer = opened(&mut worker, &pdf("one-page.pdf"));
    assert_eq!(
        answer,
        pages(&[(200.0, 100.0)], identity(&pdf("one-page.pdf")))
    );
    // The pager's side keeps 1 MiB here: a page of 701 × 351 fits.
    for width in [300, 701] {
        let Answer::Page(Drawn { image: drawn, .. }) =
            ask(&mut worker, &page(1, width), 65532, LONG).unwrap()
        else {
            panic!("not a page");
        };
        assert_eq!(drawn.width(), width);
        // As tall as the page in points is in proportion, to a whole pixel.
        let off = (f64::from(drawn.height()) - f64::from(width) / 2.0).abs();
        assert!(off <= 0.5, "{width} × {}", drawn.height());
        assert!(drawn.pixels().any(|pixel| pixel.0[0] < 128), "no text");
    }
}

#[test]
fn the_worker_opens_a_pdf_from_the_bytes_of_the_open() {
    let dir = Scratch::new("worker-pdf-bytes");
    let (_, mut worker) = living(&dir, &[&protocol_word()]);
    let bytes = std::fs::read(pdf("one-page.pdf")).unwrap();
    let request = Request::Open(Source::Bytes(bytes));
    let answer = ask(&mut worker, &request, 65532, LONG).unwrap();
    assert_eq!(answer, pages(&[(200.0, 100.0)], None));
    let drawn = ask(&mut worker, &page(1, 40), 65532, LONG).unwrap();
    assert!(matches!(drawn, Answer::Page(page) if page.image.dimensions() == (40, 20)));
}

#[test]
fn an_open_body_larger_than_the_heap_limit_is_opened() {
    let dir = Scratch::new("worker-pdf-large-bytes");
    // The fixture and 8 MB of comment after it.
    let mut bytes = std::fs::read(pdf("one-page.pdf")).unwrap();
    bytes.push(b'%');
    bytes.resize(bytes.len() + 8_000_000, b' ');
    bytes.push(b'\n');
    // A heap limit of 4 MiB, raised by the body's 8 MB.
    let (_, mut pager) = living(&dir, &[&protocol_word(), "10", "4194304"]);
    let request = Request::Open(Source::Bytes(bytes));
    let answer = ask(&mut pager, &request, 65532, LONG).unwrap();
    assert_eq!(answer, pages(&[(200.0, 100.0)], None));
}

#[test]
fn a_page_of_a_file_changed_since_the_open_is_an_error_answer() {
    let dir = Scratch::new("worker-pdf-changed");
    let path = dir.join("changing.pdf");
    std::fs::copy(pdf("one-page.pdf"), &path).unwrap();
    let (_, mut pager) = living(&dir, &[&protocol_word()]);
    let answer = opened(&mut pager, &path);
    assert_eq!(answer, pages(&[(200.0, 100.0)], identity(&path)));
    // Written in place, longer: the map still reads the bytes it had.
    let mut file = std::fs::OpenOptions::new()
        .append(true)
        .open(&path)
        .unwrap();
    std::io::Write::write_all(&mut file, b"% more\n").unwrap();
    let asked = ask(&mut pager, &page(1, 100), 65532, LONG).unwrap();
    assert_eq!(asked, Answer::Error("the file changed".into()));
}

#[test]
fn an_encrypted_or_damaged_pdf_is_an_error_answer_and_the_worker_goes_on() {
    let dir = Scratch::new("worker-pdf-errors");
    let (_, mut worker) = living(&dir, &[&protocol_word()]);
    for (name, why) in [
        ("encrypted.pdf", "the PDF is encrypted"),
        ("truncated.pdf", "the PDF is damaged"),
    ] {
        let answer = opened(&mut worker, &pdf(name));
        assert_eq!(answer, Answer::Error(why.into()), "{name}");
    }
    let missing = opened(&mut worker, &dir.join("missing.pdf"));
    assert!(
        matches!(&missing, Answer::Error(why) if why.starts_with("cannot open the file: ")),
        "{missing:?}"
    );
    let answer = opened(&mut worker, &pdf("one-page.pdf"));
    assert_eq!(
        answer,
        pages(&[(200.0, 100.0)], identity(&pdf("one-page.pdf")))
    );
}

#[test]
fn a_page_too_tall_to_draw_is_an_error_answer_without_a_panic() {
    let dir = Scratch::new("worker-pdf-tall");
    let tall = pdf("tall.pdf");
    let (_, mut pager) = living(&dir, &[&protocol_word()]);
    assert_eq!(
        opened(&mut pager, &tall),
        pages(&[(612.0, 21000.0)], identity(&tall))
    );
    let answer = ask(&mut pager, &page(1, 1920), 65532, LONG).unwrap();
    let why = "page 1 would be 1920 × 65882 pixels, more than 65532 on a side";
    assert_eq!(answer, Answer::Error(why.into()));
    // The raw run: the worker answers and ends at the end of its input.
    let input = requests(&[open(&tall), page(1, 1920), page(1, 50)]);
    let output = worker(&dir, &[&protocol_word()], &input);
    assert!(output.status.success(), "{output:?}");
    let heard = answers(&output.stdout);
    assert_eq!(heard[1], Answer::Error(why.into()));
    assert!(matches!(&heard[2], Answer::Page(page) if page.image.dimensions() == (50, 1716)));
    assert!(!said(&output).contains("panicked"), "{}", said(&output));
}

/// How a worker started with `arguments` ended when it was asked to open
/// the fixture `name` and then to draw its page 1 at `width`: by signal
/// `signal`, after one answer, having said `told` on standard error if
/// that is given. The pager's side, asked the same, sees it end.
fn ends(name: &str, arguments: &[&str], width: u32, signal: i32, told: Option<&str>) {
    let dir = Scratch::new(&format!("worker-pdf-{name}"));
    let path = pdf(name);
    let (_, mut pager) = living(&dir, arguments);
    let answer = ask(&mut pager, &open(&path), 65532, PATIENT).unwrap();
    assert!(
        matches!(&answer, Answer::Pages { sizes, .. } if sizes.len() == 1),
        "{answer:?}"
    );
    let asked = ask(&mut pager, &page(1, width), 65532, PATIENT);
    assert!(matches!(asked, Err(Asked::Closed)), "{asked:?}");
    let output = worker(&dir, arguments, &requests(&[open(&path), page(1, width)]));
    assert_eq!(output.status.signal(), Some(signal), "{output:?}");
    assert_eq!(answers(&output.stdout).len(), 1, "{output:?}");
    if let Some(told) = told {
        assert!(said(&output).contains(told), "{}", said(&output));
    }
}

#[test]
#[ignore = "slow"]
fn a_page_past_the_cpu_limit_ends_the_worker_by_sigxcpu() {
    ends(
        "fanout.pdf",
        &[&protocol_word(), "1"],
        200,
        libc::SIGXCPU,
        None,
    );
}

#[test]
fn an_inflate_bomb_past_the_heap_limit_ends_the_worker_by_sigabrt() {
    let failed = "memory allocation of ";
    ends(
        "bomb.pdf",
        &[&protocol_word(), "10", SMALL_HEAP],
        200,
        libc::SIGABRT,
        Some(failed),
    );
}

#[test]
fn an_image_whose_header_lies_ends_the_worker_by_sigabrt() {
    let failed = "memory allocation of ";
    ends(
        "lie.pdf",
        &[&protocol_word(), "10", SMALL_HEAP],
        200,
        libc::SIGABRT,
        Some(failed),
    );
}

/// The lines of the links that the worker writes of page 1 of the fixture
/// `name`, and whether the page came after them.
fn links_written(name: &str) -> (Vec<String>, bool) {
    let dir = Scratch::new(&format!("worker-pdf-{name}"));
    let input = requests(&[open(&pdf(name)), page(1, 20)]);
    let output = worker(&dir, &[&protocol_word()], &input);
    assert!(output.status.success(), "{output:?}");
    let page = answers(&output.stdout).pop();
    let heard = String::from_utf8_lossy(&output.stdout).into_owned();
    let links = heard.lines().skip_while(|line| !line.starts_with("LINKS "));
    let links = links.take_while(|line| !line.starts_with("RGBA "));
    let links = links.skip(1).map(str::to_owned).collect();
    (links, matches!(page, Some(Answer::Page(_))))
}

#[test]
fn the_worker_writes_the_good_links_of_a_hostile_page_and_the_page() {
    let (links, drawn) = links_written("bad-links.pdf");
    let [to_page, to_web] = <[String; 2]>::try_from(links).expect("two links");
    // The last word of a link to a page is the number of its destination,
    // whose value is the worker's own.
    let (to_page, spot) = to_page.rsplit_once(' ').expect("words");
    assert!(spot.parse::<u64>().is_ok(), "{spot}");
    assert_eq!(to_page, "1:000000 1 10 80 60 90 page 1");
    assert_eq!(
        to_web,
        "1:000000 1 10 80 60 90 address https://good.example/"
    );
    assert!(drawn);
}

#[test]
fn a_page_of_a_million_links_is_drawn_with_the_first_of_them() {
    let (links, drawn) = links_written("many-links.pdf");
    assert_eq!((links.len(), drawn), (2000, true));
}

/// A slice of the outline of `path` from its entry `from`, read for `most`
/// by a worker of its own.
fn outline(path: &Path, from: usize, most: Duration) -> Bookmarks {
    let dir = Scratch::new("worker-pdf-outline");
    let (_, mut worker) = living(&dir, &[&protocol_word()]);
    opened(&mut worker, path);
    let asked = Request::Outline { from, most };
    match ask(&mut worker, &asked, 1, LONG).unwrap() {
        Answer::Outline(read) => read,
        answer => panic!("not an outline: {answer:?}"),
    }
}

#[test]
fn the_worker_reads_the_outline_from_the_entry_asked_for() {
    let example = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/S11a-pdf.pdf");
    let whole = outline(&example, 0, LONG);
    assert_eq!((whole.entries.len(), whole.more), (15, false));
    assert_eq!(outline(&example, 9, LONG).entries, whole.entries[9..]);
}

#[test]
fn the_worker_reads_a_hostile_outline_within_its_limits() {
    let read = outline(&pdf("bad-outline.pdf"), 0, LONG);
    assert_eq!((read.entries.len(), read.more), (35, false));
}

#[test]
fn an_outline_of_a_file_that_changed_is_an_error() {
    let dir = Scratch::new("worker-pdf-outline-changed");
    let path = dir.join("changed.pdf");
    std::fs::copy(pdf("bad-outline.pdf"), &path).unwrap();
    let (_, mut worker) = living(&dir, &[&protocol_word()]);
    opened(&mut worker, &path);
    let file = std::fs::File::options().append(true).open(&path).unwrap();
    std::io::Write::write_all(&mut &file, b"\n").unwrap();
    let most = Duration::from_millis(200);
    let asked = ask(&mut worker, &Request::Outline { from: 0, most }, 1, LONG).unwrap();
    assert_eq!(asked, Answer::Error("the file changed".into()));
}

/// The texts of at most `most` pages of `path` from page `from`, read by
/// `worker`, which has it open.
fn texts(worker: &mut Living, from: usize, most: usize) -> Vec<Option<PageText>> {
    match ask(worker, &Request::Text { from, most }, 1, LONG).unwrap() {
        Answer::Text(texts) => texts,
        answer => panic!("not a text: {answer:?}"),
    }
}

#[test]
fn the_worker_reads_the_texts_of_a_document_a_slice_at_a_time() {
    let dir = Scratch::new("worker-pdf-text");
    let (_, mut worker) = living(&dir, &[&protocol_word()]);
    let Answer::Pages { sizes, .. } = opened(&mut worker, &example("S11a-pdf.pdf")) else {
        panic!("no pages");
    };
    let mut read = Vec::new();
    while read.len() < sizes.len() {
        read.extend(texts(&mut worker, read.len() + 1, 1000));
    }
    assert_eq!(read.len(), sizes.len());
    assert_eq!(texts(&mut worker, 1, 1), read[..1]);
    let first = read[0].as_ref().unwrap();
    assert!(first.text.contains("PDF"), "{:?}", first.text);
    let past = Request::Text {
        from: sizes.len() + 1,
        most: 1,
    };
    let answer = ask(&mut worker, &past, 1, LONG).unwrap();
    assert!(matches!(answer, Answer::Error(_)), "{answer:?}");
}

#[test]
fn the_page_to_search_of_the_example_pdf_has_the_matches_it_promises() {
    let dir = Scratch::new("worker-pdf-search-page");
    let (_, mut worker) = living(&dir, &[&protocol_word()]);
    opened(&mut worker, &example("S11a-pdf.pdf"));
    let page = texts(&mut worker, 12, 1).remove(0).unwrap();
    let folded = page.folded();
    // Those in the lines at the top of the page count too.
    let counts = ["classification", "chain-of-thought", "reading room"]
        .map(|term| folded.find(term, true, 100).len());
    assert_eq!(counts, [4, 2, 2]);
    // The left column whole, and then the right one.
    let at = |words: &str| page.text.find(words).unwrap();
    assert!(at("Some bought two copies.") < at("This column is drawn after"));
}

#[test]
fn a_text_of_a_file_that_changed_is_an_error() {
    let dir = Scratch::new("worker-pdf-text-changed");
    let path = dir.join("changed.pdf");
    std::fs::copy(pdf("one-page.pdf"), &path).unwrap();
    let (_, mut worker) = living(&dir, &[&protocol_word()]);
    opened(&mut worker, &path);
    let file = std::fs::File::options().append(true).open(&path).unwrap();
    std::io::Write::write_all(&mut &file, b"\n").unwrap();
    let asked = ask(&mut worker, &Request::Text { from: 1, most: 1 }, 1, LONG).unwrap();
    assert_eq!(asked, Answer::Error("the file changed".into()));
}

/// A document of one page whose media box is `media_box`.
fn one_page(media_box: &str) -> Vec<u8> {
    let objects = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_owned(),
        format!("<< /Type /Page /Parent 2 0 R /MediaBox [{media_box}] >>"),
    ];
    let mut out = String::from("%PDF-1.4\n");
    let mut offsets = Vec::new();
    for (number, body) in objects.iter().enumerate() {
        offsets.push(out.len());
        out += &format!("{} 0 obj\n{body}\nendobj\n", number + 1);
    }
    let xref = out.len();
    out += "xref\n0 4\n0000000000 65535 f \n";
    for offset in offsets {
        out += &format!("{offset:010} 00000 n \n");
    }
    out += &format!("trailer\n<< /Size 4 /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n");
    out.into_bytes()
}

#[test]
fn a_page_with_an_empty_box_is_listed_as_a4_and_cannot_be_drawn() {
    let dir = Scratch::new("worker-pdf-empty-box");
    let path = dir.join("empty-box.pdf");
    std::fs::write(&path, one_page("0 0 200 0")).unwrap();
    let (_, mut pager) = living(&dir, &[&protocol_word()]);
    let a4 = (595.275_6, 841.889_8);
    assert_eq!(opened(&mut pager, &path), pages(&[a4], identity(&path)));
    let answer = ask(&mut pager, &page(1, 100), 65532, LONG).unwrap();
    assert_eq!(answer, Answer::Error("page 1 has an empty box".into()));
}

/// A PDF of `examples/`, written by `tests/fixtures/pdf/examples.py`.
fn example(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("examples")
        .join(name)
}

/// Draws the page `number` of the document the worker has open.
fn draw(worker: &mut Living, number: usize, width: u32) -> Drawn {
    match ask(worker, &page(number, width), 65532, LONG).unwrap() {
        Answer::Page(drawn) => drawn,
        other => panic!("page {number}: {other:?}"),
    }
}

/// Whether anything but white was drawn.
fn has_ink(drawn: &Drawn) -> bool {
    drawn
        .image
        .pixels()
        .any(|pixel| pixel.0[..3].iter().any(|&channel| channel < 240))
}

#[test]
#[ignore = "slow"]
fn every_page_of_the_example_pdf_draws_but_the_broken_one() {
    let dir = Scratch::new("worker-pdf-examples");
    let path = example("S11a-pdf.pdf");
    let (_, mut worker) = living(&dir, &[&protocol_word()]);
    let Answer::Pages { sizes, .. } = opened(&mut worker, &path) else {
        panic!("not opened");
    };
    assert_eq!(sizes.len(), 13);
    for number in 1..=13 {
        if number == 11 {
            let answer = ask(&mut worker, &page(number, 400), 65532, LONG).unwrap();
            assert_eq!(answer, Answer::Error("page 11 has an empty box".into()));
            continue;
        }
        // The receipt is 30 times as tall as wide, and the pager's side keeps
        // 1 MiB here.
        let width = if number == 13 { 90 } else { 400 };
        assert!(
            has_ink(&draw(&mut worker, number, width)),
            "page {number} is blank"
        );
    }
}

/// The mean colour of the pixels within `half` of the place `(across, down)`,
/// fractions of the cell `cell` of page 2, drawn 400 pixels wide.
fn cell_colour(drawn: &Drawn, cell: u32, (across, down): (f64, f64), half: i64) -> [f64; 3] {
    // The cells of examples.py, in points from the page's bottom left: three
    // to a row, 160 by 120.
    let left = 40.0 + f64::from(cell % 3) * 177.5;
    let bottom = 560.0 - f64::from(cell / 3) * 155.0;
    let scale = 400.0 / 595.0;
    let x = ((left + across * 160.0) * scale).round() as i64;
    let y = ((842.0 - bottom - 120.0 + down * 120.0) * scale).round() as i64;
    let mut sum = [0.0; 3];
    let mut count = 0.0;
    for row in y - half..=y + half {
        for column in x - half..=x + half {
            let pixel = drawn.image.get_pixel(column as u32, row as u32);
            for (sum, &channel) in sum.iter_mut().zip(&pixel.0) {
                *sum += f64::from(channel);
            }
            count += 1.0;
        }
    }
    sum.map(|sum| sum / count)
}

fn near(a: [f64; 3], b: [f64; 3], tolerance: f64) -> bool {
    a.iter().zip(b).all(|(a, b)| (a - b).abs() <= tolerance)
}

#[test]
fn the_cells_of_the_example_pictures_are_the_same_picture() {
    let dir = Scratch::new("worker-pdf-cells");
    let (_, mut worker) = living(&dir, &[&protocol_word()]);
    opened(&mut worker, &example("S11a-pdf.pdf"));
    let drawn = draw(&mut worker, 2, 400);
    // The corner square, the disc, and three places of the gradient.
    let places = [
        (0.06, 0.08),
        (0.5, 0.5),
        (0.1, 0.7),
        (0.9, 0.2),
        (0.85, 0.9),
    ];
    // The raw cell is the picture itself.
    let disc = cell_colour(&drawn, 0, places[1], 2);
    assert!(near(disc, [250.0, 210.0, 40.0], 3.0), "{disc:?}");
    // Raw, Flate, predicted, LZW, RunLength and ASCII85 lose nothing, so they
    // differ only by where the gradient falls on the pixels of each cell (3 at
    // most when measured, and a broken decoder by far more); the two JPEGs and
    // JPEG 2000 do. The CMYK one (8) is drawn differently by
    // hayro and is not compared.
    for (cell, tolerance) in [
        (1, 8.0),
        (2, 8.0),
        (3, 8.0),
        (4, 8.0),
        (5, 8.0),
        (6, 12.0),
        (7, 12.0),
        (9, 12.0),
    ] {
        for place in places {
            let raw = cell_colour(&drawn, 0, place, 2);
            let other = cell_colour(&drawn, cell, place, 2);
            assert!(
                near(raw, other, tolerance),
                "cell {cell} at {place:?}: {other:?}, raw {raw:?}"
            );
        }
    }
    // The black and white cells are dithered, so they are compared as means
    // over areas, which the gradient and the disc tell apart.
    for place in places {
        let fax = cell_colour(&drawn, 10, place, 5);
        let jbig2 = cell_colour(&drawn, 11, place, 5);
        assert!(
            near(fax, jbig2, 16.0),
            "at {place:?}: {fax:?}, JBIG2 {jbig2:?}"
        );
    }
    for cell in [10, 11] {
        let square = cell_colour(&drawn, cell, places[0], 3)[0];
        let disc = cell_colour(&drawn, cell, places[1], 5)[0];
        assert!(
            square < 130.0 && disc > 170.0,
            "cell {cell}: {square} {disc}"
        );
    }
}

/// The pixels of the area `left..right`, `bottom..top`, in points from the
/// bottom left of an A4 page drawn 400 pixels wide.
fn area(drawn: &Drawn, (left, right): (f64, f64), (bottom, top): (f64, f64)) -> Vec<[u8; 4]> {
    let scale = 400.0 / 595.0;
    let pixel = |points: f64| (points * scale).round() as u32;
    let mut pixels = Vec::new();
    for y in pixel(842.0 - top)..pixel(842.0 - bottom) {
        for x in pixel(left)..pixel(right) {
            pixels.push(drawn.image.get_pixel(x, y).0);
        }
    }
    pixels
}

fn red(pixel: &[u8; 4]) -> bool {
    pixel[0] > 130 && pixel[1] < 120 && pixel[2] < 120
}

#[test]
fn the_turned_page_of_the_example_is_lying_and_cut() {
    let dir = Scratch::new("worker-pdf-turned");
    let (_, mut worker) = living(&dir, &[&protocol_word()]);
    opened(&mut worker, &example("S11a-pdf.pdf"));
    let drawn = draw(&mut worker, 6, 400);
    let (width, height) = drawn.image.dimensions();
    assert!(width > height, "{width} × {height}");
    // Red is only outside the cut.
    assert!(!drawn.image.pixels().any(|pixel| red(&pixel.0)));
}

#[test]
fn the_colours_page_of_the_example_hides_its_layer_and_shows_its_stamp() {
    let dir = Scratch::new("worker-pdf-colours");
    let (_, mut worker) = living(&dir, &[&protocol_word()]);
    opened(&mut worker, &example("S11a-pdf.pdf"));
    let drawn = draw(&mut worker, 3, 400);
    // The frame of the hidden layer's red cross.
    let frame = area(&drawn, (42.0, 553.0), (92.0, 148.0));
    assert!(!frame.iter().any(red), "the hidden layer is drawn");
    // Written as red, in an ICC space that swaps red and blue.
    let square = area(&drawn, (455.0, 545.0), (500.0, 560.0));
    assert!(
        square.iter().all(|p| p[0] < 40 && p[2] > 200),
        "the ICC square is not blue: {:?}",
        square.first()
    );
    let stamp = area(&drawn, (445.0, 555.0), (360.0, 420.0));
    assert!(stamp.iter().any(red), "no stamp");
}

#[test]
fn the_font_the_example_pdf_carries_draws_its_text() {
    let dir = Scratch::new("worker-pdf-font");
    let (_, mut worker) = living(&dir, &[&protocol_word()]);
    opened(&mut worker, &example("S11a-pdf.pdf"));
    let drawn = draw(&mut worker, 4, 400);
    // The three lines in DejaVu Sans, between their label and the next.
    let lines = area(&drawn, (40.0, 300.0), (498.0, 568.0));
    assert!(lines.iter().any(|p| p[0] < 128), "no text");
}

#[test]
fn the_long_example_pdf_has_a_thousand_pages_and_its_last_draws() {
    let dir = Scratch::new("worker-pdf-long");
    let (_, mut worker) = living(&dir, &[&protocol_word()]);
    let Answer::Pages { sizes, .. } = opened(&mut worker, &example("S11b-long.pdf")) else {
        panic!("not opened");
    };
    assert_eq!(sizes.len(), 1000);
    assert!(has_ink(&draw(&mut worker, 1000, 100)));
}
