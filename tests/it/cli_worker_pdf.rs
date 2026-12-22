//! kiri's worker drawing PDF pages, run as the built binary: the fixture's
//! page, and the hostile files of `tests/fixtures/pdf/` against the
//! worker's limits. Each hostile file is opened twice: once by the pager's
//! `ask`, which must get an answer or see the worker end rather than hang,
//! and once with its raw bytes, to see how the worker ended and what it
//! said on standard error.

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
/// open, with its file or not, a page of the width its header says, or an
/// error.
fn answers(mut bytes: &[u8]) -> Vec<Answer> {
    let mut answers = Vec::new();
    while !bytes.is_empty() {
        let expect = match bytes.split(|&b| b == b' ').collect::<Vec<_>>()[..] {
            [b"PAGES" | b"FILE", ..] => Expect::Pages,
            [b"RGBA", _, width, ..] => Expect::Page {
                width: String::from_utf8_lossy(width).parse().unwrap(),
                tallest: 65532,
            },
            _ => Expect::Page {
                width: 1,
                tallest: 1,
            },
        };
        let length = complete(bytes, expect).unwrap().expect("a whole answer");
        answers.extend(parse_answer(&bytes[..length], expect).unwrap());
        bytes = &bytes[length..];
    }
    answers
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
