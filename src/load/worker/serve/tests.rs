use std::cell::RefCell;
use std::io;
use std::path::PathBuf;
use std::rc::Rc;

use image::RgbaImage;

use super::*;
use crate::load::worker::protocol::{Drawn, Expect, complete, parse_answer};
use crate::typeset::contents::Given;

/// What happened, in order: the limits armed, the work's calls, the answers
/// written.
type Log = Rc<RefCell<Vec<String>>>;

/// A fake work: a document of two pages, each drawn in one colour, as tall
/// as half its width and one more row for each page before it.
struct Fake {
    log: Log,
}

impl Work for Fake {
    fn open(&mut self, from: Source) -> Result<Opened, String> {
        self.log.borrow_mut().push(format!("open {from:?}"));
        let sizes = match from {
            Source::Path(path) if path.as_os_str() == "bad.pdf" => return Err("damaged".into()),
            // More pages than kiri listed before it listed them all.
            Source::Path(path) if path.as_os_str() == "many.pdf" => {
                let size = Size {
                    width: 1.0,
                    height: 1.0,
                };
                return Ok(Opened {
                    sizes: vec![size; 20_000],
                    file: None,
                });
            }
            _ => vec![
                Size {
                    width: 612.0,
                    height: 792.0,
                },
                Size {
                    width: 595.28,
                    height: 841.89,
                },
            ],
        };
        Ok(Opened { sizes, file: None })
    }

    fn page(&mut self, index: usize, width: u32) -> Result<Drawn, String> {
        self.log.borrow_mut().push(format!("page {index} {width}"));
        if width == 13 {
            return Err("cannot draw it".into());
        }
        let height = width / 2 + index as u32;
        let pixel = image::Rgba([index as u8, 0, 0, 255]);
        Ok(RgbaImage::from_pixel(width, height, pixel).into())
    }

    fn outline(&mut self, from: usize, most: Duration) -> Result<Bookmarks, String> {
        (self.log.borrow_mut()).push(format!("outline {from} {}", most.as_millis()));
        let entry = |text: &str| Given {
            level: 1,
            text: text.to_owned(),
            page: Some(1),
            folded: false,
        };
        match from {
            0 => Ok(Bookmarks {
                entries: vec![entry("One")],
                more: true,
            }),
            _ => Err("no more".into()),
        }
    }

    fn text(&mut self, pages: Range<usize>) -> Result<Vec<Option<PageText>>, String> {
        self.log.borrow_mut().push(format!("text {pages:?}"));
        Ok(pages.map(|_| None).collect())
    }
}

/// Answers written: each flush logs one.
struct Out {
    bytes: Vec<u8>,
    log: Log,
}

impl Write for Out {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.bytes.extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.log.borrow_mut().push("answer".into());
        Ok(())
    }
}

/// Limits that log what the loop asks of them, and are armed with `armed`.
struct Logged {
    log: Log,
    armed: Result<(), String>,
}

impl Limit for Logged {
    fn arm(&mut self) -> Result<(), String> {
        if self.armed.is_ok() {
            self.log.borrow_mut().push("limit".into());
        }
        self.armed.clone()
    }

    fn room(&mut self, bytes: usize) {
        self.log.borrow_mut().push(format!("room {bytes}"));
    }
}

/// What the loop does with `requests`: how it ended, the answers it wrote,
/// and the log.
fn served(requests: &[u8]) -> (Result<(), String>, Vec<Answer>, Vec<String>) {
    let log = Log::default();
    let mut work = Fake { log: log.clone() };
    let mut out = Out {
        bytes: Vec::new(),
        log: log.clone(),
    };
    let mut limit = Logged {
        log: log.clone(),
        armed: Ok(()),
    };
    let ended = serve(&mut work, &mut &requests[..], &mut out, &mut limit);
    let answers = answers(&out.bytes);
    (ended, answers, log.take())
}

/// The answers in `bytes`, read as the pager would: a page of any width,
/// up to 100,000 pixels tall.
fn answers(mut bytes: &[u8]) -> Vec<Answer> {
    let mut answers = Vec::new();
    while !bytes.is_empty() {
        let width = match bytes.starts_with(b"RGBA") {
            true => {
                let header = String::from_utf8_lossy(&bytes[..20]);
                header.split(' ').nth(2).unwrap().parse().unwrap()
            }
            false => 1,
        };
        let expect = match bytes {
            _ if bytes.starts_with(b"PAGES") => Expect::Pages,
            _ if bytes.starts_with(b"OUTLINE") => Expect::Outline,
            _ if bytes.starts_with(b"TEXT") => Expect::Text { most: 1000 },
            _ => Expect::Page {
                width,
                tallest: 100_000,
            },
        };
        let length = complete(bytes, expect).unwrap().unwrap();
        answers.push(parse_answer(&bytes[..length], expect).unwrap().unwrap());
        bytes = &bytes[length..];
    }
    answers
}

fn page(index: u8, width: u32) -> Answer {
    let height = width / 2 + u32::from(index);
    let image = RgbaImage::from_pixel(width, height, image::Rgba([index, 0, 0, 255]));
    Answer::Page(image.into())
}

fn open(path: &str) -> Vec<u8> {
    Request::Open(Source::Path(PathBuf::from(path))).to_bytes()
}

fn error(answer: &Answer) -> &str {
    match answer {
        Answer::Error(why) => why,
        _ => panic!("not an error: {answer:?}"),
    }
}

#[test]
fn requests_are_answered_in_order_one_at_a_time() {
    let mut requests = open("a.pdf");
    requests.extend_from_slice(b"page 2 10\npage 1 4\n");
    let (ended, answers, log) = served(&requests);
    assert_eq!(ended, Ok(()));
    assert_eq!(answers.len(), 3);
    assert!(matches!(&answers[0], Answer::Pages { sizes, .. } if sizes.len() == 2));
    assert_eq!(answers[1..], [page(1, 10), page(0, 4)]);
    // The limits are armed before each request, and each answer is written
    // before the next request is done. A file's open needs no room.
    let expected = [
        "limit",
        "room 0",
        "open Path(\"a.pdf\")",
        "answer",
        "limit",
        "page 1 10",
        "answer",
        "limit",
        "page 0 4",
        "answer",
    ];
    assert_eq!(log, expected);
}

#[test]
fn a_slice_of_the_outline_is_read_from_the_entry_asked_for() {
    let mut requests = open("a.pdf");
    requests.extend_from_slice(b"outline 0 200\noutline 1 500\n");
    let (ended, answers, log) = served(&requests);
    assert_eq!(ended, Ok(()));
    let Answer::Outline(slice) = &answers[1] else {
        panic!("not an outline: {:?}", answers[1]);
    };
    assert_eq!((slice.entries.len(), slice.more), (1, true));
    assert_eq!(answers[2], Answer::Error("no more".into()));
    assert!(log.contains(&"outline 0 200".into()), "{log:?}");
    assert!(log.contains(&"outline 1 500".into()), "{log:?}");
    // With no document there is no outline to read.
    let (_, answers, log) = served(b"outline 0 200\n");
    assert_eq!(error(&answers[0]), "no document is open");
    assert_eq!(log, ["limit", "answer"]);
}

#[test]
fn the_texts_of_the_pages_there_are_are_read_from_the_one_asked_for() {
    let mut requests = open("a.pdf");
    requests.extend_from_slice(b"text 1 1\ntext 2 1000\ntext 3 1\n");
    let (ended, answers, log) = served(&requests);
    assert_eq!(ended, Ok(()));
    assert_eq!(
        answers[1..3],
        [Answer::Text(vec![None]), Answer::Text(vec![None])]
    );
    let said = "there is no page 3: the document has 2 pages";
    assert_eq!(error(&answers[3]), said);
    let asked: Vec<_> = log
        .iter()
        .filter(|event| event.starts_with("text"))
        .collect();
    assert_eq!(asked, ["text 0..1", "text 1..2"]);
    let (_, answers, log) = served(b"text 1 1\n");
    assert_eq!(error(&answers[0]), "no document is open");
    assert_eq!(log, ["limit", "answer"]);
}

#[test]
fn the_heap_makes_room_for_the_body_of_an_open_before_it_is_read() {
    let requests = Request::Open(Source::Bytes(b"%PDF-1.7".to_vec())).to_bytes();
    let (ended, _, log) = served(&requests);
    assert_eq!(ended, Ok(()));
    assert_eq!(
        log[..3],
        [
            "limit",
            "room 8",
            "open Bytes([37, 80, 68, 70, 45, 49, 46, 55])"
        ]
    );
}

#[test]
fn the_loop_ends_at_the_end_of_the_input() {
    assert_eq!(served(b""), (Ok(()), vec![], vec![]));
}

#[test]
fn a_request_that_breaks_the_protocol_is_answered_and_ends_the_loop() {
    let mut requests = open("a.pdf");
    requests.extend_from_slice(b"hello\npage 1 10\n");
    let (ended, answers, log) = served(&requests);
    assert!(
        ended.as_ref().is_err_and(|why| why.contains("hello")),
        "{ended:?}"
    );
    assert_eq!(answers.len(), 2);
    assert!(error(&answers[1]).contains("\"hello\""), "{answers:?}");
    assert!(
        !log.iter().any(|event| event.starts_with("page")),
        "{log:?}"
    );
}

#[test]
fn an_input_that_ends_inside_a_request_ends_the_loop() {
    let (ended, answers, _) = served(b"page 1");
    assert!(ended.is_err());
    assert_eq!(answers.len(), 1);
}

#[test]
fn a_page_is_drawn_only_from_an_open_document_that_has_it() {
    let mut requests = b"page 1 10\n".to_vec();
    requests.extend_from_slice(&open("a.pdf"));
    requests.extend_from_slice(b"page 3 10\n");
    requests.extend_from_slice(&open("bad.pdf"));
    requests.extend_from_slice(b"page 1 10\n");
    let (ended, answers, log) = served(&requests);
    assert_eq!(ended, Ok(()));
    assert_eq!(error(&answers[0]), "no document is open");
    assert_eq!(
        error(&answers[2]),
        "there is no page 3: the document has 2 pages"
    );
    assert_eq!(error(&answers[3]), "damaged");
    assert_eq!(error(&answers[4]), "no document is open");
    assert!(
        !log.iter().any(|event| event.starts_with("page")),
        "{log:?}"
    );
}

#[test]
fn every_page_of_a_long_pdf_is_listed_and_drawn() {
    let mut requests = open("many.pdf");
    requests.extend_from_slice(b"page 15000 10\npage 20001 10\n");
    let (ended, answers, log) = served(&requests);
    assert_eq!(ended, Ok(()));
    let listed = match &answers[0] {
        Answer::Pages { sizes, .. } => sizes.len(),
        other => panic!("{other:?}"),
    };
    assert_eq!(listed, 20_000);
    assert!(matches!(&answers[1], Answer::Page(_)), "{:?}", answers[1]);
    assert!(log.contains(&"page 14999 10".to_owned()), "{log:?}");
    let said = "there is no page 20001: the document has 20000 pages";
    assert_eq!(error(&answers[2]), said);
}

#[test]
fn what_the_work_cannot_do_is_answered_and_the_loop_goes_on() {
    let mut requests = open("a.pdf");
    requests.extend_from_slice(b"page 1 13\npage 1 4\n");
    let (ended, answers, _) = served(&requests);
    assert_eq!(ended, Ok(()));
    assert_eq!(error(&answers[1]), "cannot draw it");
    assert_eq!(answers[2], page(0, 4));
}

#[test]
fn a_limit_that_cannot_be_armed_is_answered_and_ends_the_loop() {
    let log = Log::default();
    let mut work = Fake { log: log.clone() };
    let mut out = Out {
        bytes: Vec::new(),
        log: log.clone(),
    };
    let mut limit = Logged {
        log: log.clone(),
        armed: Err("no limit".to_owned()),
    };
    let ended = serve(&mut work, &mut &open("a.pdf")[..], &mut out, &mut limit);
    assert_eq!(ended, Err("no limit".into()));
    assert_eq!(answers(&out.bytes), [Answer::Error("no limit".into())]);
    assert_eq!(log.take(), ["answer"]);
}

/// A pipe whose reader has gone.
struct Broken;

impl Write for Broken {
    fn write(&mut self, _: &[u8]) -> io::Result<usize> {
        Err(io::ErrorKind::BrokenPipe.into())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[test]
fn an_answer_that_cannot_be_written_ends_the_loop() {
    let mut work = Fake {
        log: Log::default(),
    };
    let mut limit = Logged {
        log: Log::default(),
        armed: Ok(()),
    };
    let ended = serve(&mut work, &mut &open("a.pdf")[..], &mut Broken, &mut limit);
    assert!(ended.is_err());
}
