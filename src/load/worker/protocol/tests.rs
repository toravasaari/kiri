use super::*;
use crate::typeset::fonts::Region;
use crate::typeset::images::page_links::{
    LONGEST_ADDRESS, LinkFrame, LinkTarget, MOST_LINKS, MOST_PIECES, Piece,
};

/// `answer` as the worker writes it.
fn written(answer: &Answer) -> Vec<u8> {
    let mut bytes = Vec::new();
    write_answer(&mut bytes, answer).unwrap();
    bytes
}

/// The first answer in `heard`, read as the pager reads it, and how long it
/// is.
fn read(heard: &[u8], expect: Expect) -> Result<(Option<Answer>, usize), String> {
    let length = complete(heard, expect)?.ok_or("not whole")?;
    Ok((parse_answer(&heard[..length], expect)?, length))
}

const PAGE: Expect = Expect::Page {
    width: 3,
    tallest: 10,
};

fn sizes() -> Vec<Size> {
    vec![
        Size {
            width: 612.0,
            height: 792.0,
        },
        Size {
            width: 595.28,
            height: 841.89,
        },
    ]
}

#[test]
fn the_answer_to_an_open_goes_round() {
    let answer = Answer::Pages {
        sizes: sizes(),
        file: None,
    };
    let bytes = written(&answer);
    assert_eq!(bytes, b"PAGES 22 2\n612 792\n595.28 841.89\n");
    assert_eq!(read(&bytes, Expect::Pages), Ok((Some(answer), bytes.len())));
}

const FILE: FileIdentity = FileIdentity {
    device: 64769,
    inode: 1234567,
    size: 52340,
    modified: (-86400, 999_999_999),
};

#[test]
fn the_identity_of_a_file_goes_round_before_its_pages() {
    let answer = Answer::Pages {
        sizes: sizes(),
        file: Some(FILE),
    };
    let bytes = written(&answer);
    let file = b"FILE 0 64769 1234567 52340 -86400 999999999\n";
    assert!(
        bytes.starts_with(file),
        "{}",
        String::from_utf8_lossy(&bytes)
    );
    assert_eq!(
        &bytes[file.len()..],
        b"PAGES 22 2\n612 792\n595.28 841.89\n"
    );
    assert_eq!(read(&bytes, Expect::Pages), Ok((Some(answer), bytes.len())));
    // Whole only with its pages.
    for end in 0..bytes.len() {
        assert_eq!(complete(&bytes[..end], Expect::Pages), Ok(None), "{end}");
    }
}

#[test]
fn the_identity_of_a_file_that_is_not_one_is_refused() {
    let pages = b"PAGES 0 0\n";
    for file in [
        "FILE 0 1 2 3 4\n",
        "FILE 0 1 2 3 4 5 6\n",
        "FILE 0 1 2 3 -0 5\n",
        "FILE 0 1 2 3 +4 5\n",
        "FILE 0 1 2 3 4 1000000000\n",
        "FILE 0 1 2 x 4 5\n",
        "FILE 1 1 2 3 4 5\nx",
    ] {
        let mut heard = file.as_bytes().to_vec();
        heard.extend_from_slice(pages);
        assert!(refused(&heard, Expect::Pages), "{file}");
    }
}

#[test]
fn the_identity_of_a_file_comes_only_before_pages() {
    let file = b"FILE 0 1 2 3 4 5\n";
    for after in [&b"ERROR 2\nno"[..], b"FILE 0 1 2 3 4 5\n", b"LINKS 0\n"] {
        let mut heard = file.to_vec();
        heard.extend_from_slice(after);
        assert!(refused(&heard, Expect::Pages));
    }
    let mut heard = file.to_vec();
    heard.extend_from_slice(&written(&Answer::Page(RgbaImage::new(3, 1).into())));
    assert!(refused(&heard, PAGE));
}

#[test]
fn a_page_goes_round() {
    let image = RgbaImage::from_fn(3, 2, |x, y| image::Rgba([x as u8, y as u8, 7, 255]));
    let answer = Answer::Page(image.into());
    let bytes = written(&answer);
    assert!(bytes.starts_with(b"RGBA 24 3 2\n\0\0\x07\xff\x01\0\x07\xff"));
    assert_eq!(bytes.len(), 12 + 24);
    assert_eq!(read(&bytes, PAGE), Ok((Some(answer), bytes.len())));
}

#[test]
fn an_error_goes_round_as_one_line_of_printable_text() {
    let bytes = written(&Answer::Error("bad\x1b[31m file\nhere".into()));
    assert_eq!(bytes, "ERROR 20\nbad\u{fffd}[31m file here".as_bytes());
    // The pager does not trust the worker to have done it.
    let lying = b"ERROR 6\na\x07b\nc!";
    let error = Answer::Error("a\u{fffd}b c!".into());
    assert_eq!(read(lying, PAGE), Ok((Some(error), lying.len())));
}

#[test]
fn an_open_lists_every_page() {
    let size = Size {
        width: 1.0,
        height: 2.0,
    };
    let answer = Answer::Pages {
        sizes: vec![size; 20_000],
        file: None,
    };
    let bytes = written(&answer);
    assert_eq!(read(&bytes, Expect::Pages), Ok((Some(answer), bytes.len())));
}

#[test]
fn an_open_of_as_many_pages_as_the_ceiling_goes_round() {
    let size = Size {
        width: 1.0,
        height: 2.0,
    };
    let answer = Answer::Pages {
        sizes: vec![size; CEILING],
        file: None,
    };
    let bytes = written(&answer);
    assert_eq!(read(&bytes, Expect::Pages), Ok((Some(answer), bytes.len())));
}

#[test]
fn an_open_claiming_more_pages_than_the_ceiling_is_refused_from_its_header() {
    let said = |count: usize| Err(format!("an open claiming {count} pages, more than 100000"));
    // Only the header is in: no size is read, nor waited for.
    let claim = b"PAGES 0 1000000000\n";
    assert_eq!(complete(claim, Expect::Pages), said(1_000_000_000));
    let header = format!("PAGES {} {}\n", (CEILING + 1) * 4, CEILING + 1);
    assert_eq!(
        complete(header.as_bytes(), Expect::Pages),
        said(CEILING + 1)
    );
    // Behind the identity of a file, as an open of a file answers.
    let mut filed = b"FILE 0 1 2 3 4 0\n".to_vec();
    filed.extend_from_slice(claim);
    assert_eq!(complete(&filed, Expect::Pages), said(1_000_000_000));
    // At the ceiling, its sizes are waited for.
    let header = format!("PAGES {} {CEILING}\n", CEILING * 4);
    assert_eq!(complete(header.as_bytes(), Expect::Pages), Ok(None));
}

#[test]
fn an_answer_of_an_unknown_kind_is_skipped_by_its_length() {
    let mut heard = b"MARKS 11 7 x\nhello\nworld".to_vec();
    let page = written(&Answer::Page(RgbaImage::new(3, 1).into()));
    heard.extend_from_slice(&page);
    assert_eq!(read(&heard, PAGE), Ok((None, 24)));
    assert_eq!(
        read(&heard[24..], PAGE),
        Ok((Some(Answer::Page(RgbaImage::new(3, 1).into())), page.len()))
    );
}

#[test]
fn an_answer_is_whole_only_when_all_its_bytes_are_in() {
    let bytes = written(&Answer::Page(RgbaImage::new(3, 2).into()));
    for end in 0..bytes.len() {
        assert_eq!(complete(&bytes[..end], PAGE), Ok(None), "{end}");
    }
    let mut more = bytes.clone();
    more.extend_from_slice(b"RGBA");
    assert_eq!(complete(&more, PAGE), Ok(Some(bytes.len())));
}

/// Whether `heard` is refused at once by a pager that expects `expect`.
fn refused(heard: &[u8], expect: Expect) -> bool {
    complete(heard, expect).is_err()
}

#[test]
fn a_page_of_another_size_or_length_is_refused_from_its_header() {
    // A length that is not width × height × 4.
    assert!(refused(b"RGBA 25 3 2\n", PAGE));
    assert!(refused(b"RGBA 0 3 2\n", PAGE));
    // A width other than asked.
    assert!(refused(b"RGBA 32 4 2\n", PAGE));
    // Taller than allowed, though its length is true.
    assert!(refused(b"RGBA 132 3 11\n", PAGE));
    assert!(!refused(b"RGBA 120 3 10\n", PAGE));
    // No rows, a height past what a length can count.
    assert!(refused(b"RGBA 0 3 0\n", PAGE));
    assert!(refused(b"RGBA 0 3 99999999999999999999\n", PAGE));
    // Words missing or too many.
    assert!(refused(b"RGBA 24 3\n", PAGE));
    assert!(refused(b"RGBA 24 3 2 1\n", PAGE));
}

#[test]
fn an_answer_of_a_kind_not_asked_for_is_refused() {
    assert!(refused(b"PAGES 0 0\n", PAGE));
    assert!(refused(b"RGBA 24 3 2\n", Expect::Pages));
}

#[test]
fn a_header_that_is_no_header_is_refused() {
    for header in [
        &b"rgba 24 3 2\n"[..],
        b"RGBA\n",
        b"RGBA x 3 2\n",
        b"RGBA 024 3 2\n",
        b"RGBA -24 3 2\n",
        b"RGBA  24 3 2\n",
        b"\n",
        b"ABCDEFGHIJKLMNOPQ 0\n",
        b"\xff 0\n",
        b"ERROR 0 x\n",
    ] {
        assert!(refused(header, PAGE), "{}", String::from_utf8_lossy(header));
    }
    assert!(refused(&[b'A'; LONGEST_HEADER], PAGE));
    assert_eq!(complete(&[b'A'; LONGEST_HEADER - 1], PAGE), Ok(None));
}

#[test]
fn an_answer_longer_than_its_kind_allows_is_refused_from_its_header() {
    assert!(refused(b"ERROR 4097\n", PAGE));
    assert!(refused(b"PAGES 99999999 1\n", Expect::Pages));
}

#[test]
fn the_length_of_a_list_of_pages_is_bound_by_its_count() {
    // 64 bytes of sizes for one page is the most there is room for.
    assert!(refused(b"PAGES 65 1\n", Expect::Pages));
    assert_eq!(complete(b"PAGES 64 1\n", Expect::Pages), Ok(None));
}

#[test]
fn a_list_of_pages_that_is_not_one_is_refused() {
    for answer in [
        &b"PAGES 4 2\n1 2\n"[..],
        b"PAGES 8 1\n1 2\n3 4\n",
        b"PAGES 3 1\n1 2",
        b"PAGES 4 1\n1 2 \n",
        b"PAGES 4 1\n0 2\n",
        b"PAGES 6 1\nNaN 2\n",
        b"PAGES 6 1\ninf 2\n",
        b"PAGES 5 1\n-1 2\n",
    ] {
        let result = read(answer, Expect::Pages);
        assert!(result.is_err(), "{}", String::from_utf8_lossy(answer));
    }
}

/// The requests in `input`, read as the worker reads them.
fn requests(mut input: &[u8]) -> Result<Vec<Request>, String> {
    let mut read = Vec::new();
    while let Some(line) = read_line(&mut input)? {
        read.push(read_request(&line, &mut input, &mut |_| {})?);
    }
    Ok(read)
}

#[test]
fn requests_go_round() {
    let sent = [
        Request::Open(Source::Path(PathBuf::from("/a b/c\nd.pdf"))),
        Request::Open(Source::Bytes(b"%PDF-\n\0".to_vec())),
        Request::Page {
            page: 3,
            width: 1200,
        },
    ];
    let bytes: Vec<u8> = sent.iter().flat_map(Request::to_bytes).collect();
    assert!(bytes.starts_with(b"open path 12\n/a b/c\nd.pdfopen bytes 7\n%PDF-\n\0"));
    assert!(bytes.ends_with(b"page 3 1200\n"));
    assert_eq!(requests(&bytes), Ok(sent.into()));
}

#[test]
fn a_path_that_is_not_text_goes_round() {
    let path = PathBuf::from(OsString::from_vec(b"/x\xff.pdf".to_vec()));
    let sent = Request::Open(Source::Path(path));
    assert_eq!(requests(&sent.to_bytes()), Ok(vec![sent]));
}

#[test]
fn a_request_that_is_no_request_breaks_the_protocol() {
    for input in [
        &b"hello\n"[..],
        b"page 1\n",
        b"page 0 100\n",
        b"page 1 0\n",
        b"page 01 100\n",
        b"page 1 100 \n",
        b"page 1 99999999999\n",
        b"PAGE 1 100\n",
        b"open file 3\nx.p",
        b"open path\n",
        b"open path 4097\n",
        b"open path 0\n",
        b"\n",
    ] {
        assert!(
            requests(input).is_err(),
            "{}",
            String::from_utf8_lossy(input)
        );
    }
}

#[test]
fn an_input_that_ends_inside_a_request_breaks_the_protocol() {
    assert!(requests(b"page 1 100").is_err());
    assert!(requests(b"open bytes 10\n%PDF-").is_err());
    assert_eq!(requests(b""), Ok(vec![]));
}

#[test]
fn a_request_line_too_long_breaks_the_protocol() {
    let mut line = vec![b'x'; LONGEST_REQUEST - 1];
    line.push(b'\n');
    assert_eq!(
        read_line(&mut &line[..]),
        Ok(Some(line[..line.len() - 1].to_vec()))
    );
    line.insert(0, b'x');
    assert!(read_line(&mut &line[..]).is_err());
}

#[test]
fn a_body_length_that_the_input_does_not_have_is_an_error_not_a_panic() {
    // Room for the body is reserved before it is read: a length that does
    // not fit in memory fails then, and one that does at the input's end.
    for length in [isize::MAX as u64 + 1, isize::MAX as u64 - 1, 1 << 40] {
        let input = format!("open bytes {length}\n%PDF-");
        let error = requests(input.as_bytes()).unwrap_err();
        let errors = [
            "an open's body does not fit in memory",
            "the input ends inside an open's body",
        ];
        assert!(errors.contains(&error.as_str()), "{length}: {error}");
    }
    let error = requests(b"open bytes 6\n%PDF-").unwrap_err();
    assert_eq!(error, "the input ends inside an open's body");
}

/// A page of 3 by 1 pixels with the text of `missing` left out of it.
fn without(missing: &[Region]) -> Answer {
    Answer::Page(Drawn {
        image: RgbaImage::new(3, 1),
        missing: missing.iter().copied().collect(),
        links: Vec::new(),
    })
}

#[test]
fn the_regions_left_out_of_a_page_go_round_before_it() {
    use Region::{Japan, Korea, SimplifiedChinese, TraditionalChinese};
    let answer = without(&[Korea, Japan]);
    let bytes = written(&answer);
    let note = b"NOTE 0 Japan1 Korea1\n";
    assert!(
        bytes.starts_with(note),
        "{}",
        String::from_utf8_lossy(&bytes)
    );
    assert_eq!(&bytes[note.len()..], written(&without(&[])));
    assert_eq!(read(&bytes, PAGE), Ok((Some(answer), bytes.len())));
    // Whole only with its page.
    for end in 0..bytes.len() {
        assert_eq!(complete(&bytes[..end], PAGE), Ok(None), "{end}");
    }
    let all = without(&[Japan, SimplifiedChinese, TraditionalChinese, Korea]);
    let bytes = written(&all);
    assert!(bytes.starts_with(b"NOTE 0 Japan1 GB1 CNS1 Korea1\n"));
    assert_eq!(read(&bytes, PAGE), Ok((Some(all), bytes.len())));
}

#[test]
fn every_region_goes_round_in_a_note() {
    for region in Region::ALL {
        let answer = without(&[region]);
        let bytes = written(&answer);
        let back = read(&bytes, PAGE);
        assert_eq!(back, Ok((Some(answer), bytes.len())), "{region:?}");
    }
}

#[test]
fn a_note_that_is_not_one_is_refused() {
    for note in [
        "NOTE 0\n",
        "NOTE 0 \n",
        "NOTE 0 Japan\n",
        "NOTE 0 japan1\n",
        "NOTE 0 Japan1 Japan1\n",
        "NOTE 0 Japan1 Identity\n",
        "NOTE 1 Japan1\nx",
    ] {
        let mut heard = note.as_bytes().to_vec();
        heard.extend_from_slice(&written(&without(&[])));
        assert!(refused(&heard, PAGE), "{note}");
    }
}

#[test]
fn a_note_comes_only_before_a_page() {
    let note = b"NOTE 0 Japan1\n";
    for after in [&b"ERROR 2\nno"[..], b"NOTE 0 Japan1\n", b"LINKS 0\n"] {
        let mut heard = note.to_vec();
        heard.extend_from_slice(after);
        assert!(refused(&heard, PAGE));
    }
    let mut heard = note.to_vec();
    heard.extend_from_slice(b"PAGES 0 0\n");
    assert!(refused(&heard, Expect::Pages));
}

#[test]
fn a_pager_that_does_not_know_a_note_skips_its_line() {
    // What such a pager sees: a kind it does not know with no body, as this
    // one sees a kind that is not out yet.
    let note = written(&without(&[Region::Japan]));
    let line = note.iter().position(|&b| b == b'\n').unwrap() + 1;
    let mut heard = [b"MARKS", &note[b"NOTE".len()..]].concat();
    assert_eq!(read(&heard, PAGE), Ok((None, line + 1)));
    heard.drain(..line + 1);
    assert_eq!(read(&heard, PAGE), Ok((Some(without(&[])), heard.len())));
}

/// The page of [`without`] with two links: one of two pieces with a frame
/// of its own, to page 7, and one to an address with a space in it.
fn linked(missing: &[Region]) -> Answer {
    let piece = |left, top, right, bottom| Piece {
        left,
        top,
        right,
        bottom,
    };
    let Answer::Page(page) = without(missing) else {
        unreachable!("a page")
    };
    let links = vec![
        PageLink {
            pieces: vec![piece(1.0, 2.0, 30.5, 14.0), piece(0.0, 16.0, 8.25, 28.0)],
            target: LinkTarget::Page(7),
            spot: 18_000_000_000_000_000_000,
            frame: Some(LinkFrame {
                width: 1.5,
                colour: [255, 0, 10],
            }),
        },
        PageLink {
            pieces: vec![piece(40.0, 2.0, 60.0, 14.0)],
            target: LinkTarget::Address("https://a.example/ü b".into()),
            spot: 0,
            frame: None,
        },
    ];
    Answer::Page(Drawn { links, ..page })
}

/// What the worker writes of the links of [`linked`].
const LINKS: &str = "LINKS 112 2\n\
    1.5:ff000a 2 1 2 30.5 14 0 16 8.25 28 page 7 18000000000000000000\n\
    - 1 40 2 60 14 address https://a.example/ü b\n";

#[test]
fn the_links_of_a_page_are_written_before_its_note_and_its_pixels() {
    let bytes = written(&linked(&[]));
    let rest = bytes.strip_prefix(LINKS.as_bytes());
    let shown = String::from_utf8_lossy(&bytes);
    assert_eq!(rest, Some(&written(&without(&[]))[..]), "{shown}");
    let bytes = written(&linked(&[Region::Japan]));
    let rest = bytes.strip_prefix(LINKS.as_bytes());
    let shown = String::from_utf8_lossy(&bytes);
    let noted = written(&without(&[Region::Japan]));
    assert_eq!(rest, Some(&noted[..]), "{shown}");
}

#[test]
fn the_links_of_a_page_go_round_with_it() {
    for missing in [&[][..], &[Region::Japan]] {
        let answer = linked(missing);
        let bytes = written(&answer);
        assert_eq!(read(&bytes, PAGE), Ok((Some(answer), bytes.len())));
        // Whole only with its page.
        for end in 0..bytes.len() {
            assert_eq!(complete(&bytes[..end], PAGE), Ok(None), "{end}");
        }
    }
}

/// Whether a page whose links are `body`, said to be `count` of them, is
/// refused.
fn links_refused(count: usize, body: &[u8]) -> bool {
    let mut heard = format!("LINKS {} {count}\n", body.len()).into_bytes();
    heard.extend_from_slice(body);
    heard.extend_from_slice(&written(&without(&[])));
    match complete(&heard, PAGE) {
        Err(_) => true,
        Ok(whole) => parse_answer(&heard[..whole.expect("all in")], PAGE).is_err(),
    }
}

#[test]
fn links_that_are_as_the_worker_writes_them_are_taken() {
    let line = "- 1 1 2 3 4 page 7 0\n";
    assert!(!links_refused(1, line.as_bytes()));
    let most = line.repeat(MOST_LINKS);
    assert!(!links_refused(MOST_LINKS, most.as_bytes()));
    let pieces = " 1 2 3 4".repeat(MOST_PIECES);
    let line = format!("- {MOST_PIECES}{pieces} page {CEILING} 0\n");
    assert!(!links_refused(1, line.as_bytes()));
    let start = "https://";
    let address = start.to_owned() + &"a".repeat(LONGEST_ADDRESS - start.len());
    let line = format!("- 1 1 2 3 4 address {address}\n");
    assert!(!links_refused(1, line.as_bytes()));
}

#[test]
fn links_that_are_not_ones_are_refused() {
    let longest = "https://".to_owned() + &"a".repeat(LONGEST_ADDRESS - 7);
    let many = " 1 2 3 4".repeat(MOST_PIECES + 1);
    let lines = [
        "- 1 1 2 3 4 page 0 0\n".to_owned(),
        format!("- 1 1 2 3 4 page {} 0\n", CEILING + 1),
        "- 1 1 2 3 4 page 7 0 x\n".into(),
        "- 1 1 2 3 4 page 7\n".into(),
        "- 1 1 2 3 4 page 7 -1\n".into(),
        "- 1 1 2 3 4 file /etc/passwd\n".into(),
        "- 1 1 2 3 4 address \n".into(),
        format!("- 1 1 2 3 4 address {longest}\n"),
        "- 1 1 2 3 4 address https://a.example/\x1b]8;;evil\n".into(),
        "- 1 1 2 3 4 address https://a.example/\r\n".into(),
        "- 1 1 2 3 4 address https://a.example/\u{9b}\n".into(),
        "- 0 page 7 0\n".into(),
        format!("- {}{many} page 7 0\n", MOST_PIECES + 1),
        "- 2 1 2 3 4 page 7 0\n".into(),
        "- 1 NaN 2 3 4 page 7 0\n".into(),
        "- 1 1 2 inf 4 page 7 0\n".into(),
        "- 1 -1 2 3 4 page 7 0\n".into(),
        "- 1 3 2 3 4 page 7 0\n".into(),
        "- 1 1 4 3 2 page 7 0\n".into(),
        "0:000000 1 1 2 3 4 page 7 0\n".into(),
        "NaN:000000 1 1 2 3 4 page 7 0\n".into(),
        "1:00000 1 1 2 3 4 page 7 0\n".into(),
        "1:00000g 1 1 2 3 4 page 7 0\n".into(),
        "1:+1+1+1 1 1 2 3 4 page 7 0\n".into(),
        "1 1 1 2 3 4 page 7 0\n".into(),
        "- 1 1 2 3 4 page 7".into(),
        "- 1 1 2 3 4 page 7 0\n- 1 1 2 3 4 page 7 0\n".into(),
        "\n".into(),
    ];
    for line in lines {
        assert!(links_refused(1, line.as_bytes()), "{line:?}");
    }
    assert!(links_refused(1, b"- 1 1 2 3 4 address \xff\n"));
    assert!(links_refused(2, b"- 1 1 2 3 4 page 7 0\n"));
}

#[test]
fn an_address_of_the_web_or_of_mail_alone_is_taken() {
    let is_refused = |address: &str| {
        let line = format!("- 1 1 2 3 4 address {address}\n");
        links_refused(1, line.as_bytes())
    };
    for address in [
        "http://a.example/",
        "HTTPS://a.example/",
        "mailto:a@a.example",
    ] {
        assert!(!is_refused(address), "{address}");
    }
    for address in [
        "file:///etc/passwd",
        "javascript:alert(1)",
        "ssh://a.example/",
        "a.example/page",
        "//a.example/",
        "#page=2",
    ] {
        assert!(is_refused(address), "{address}");
    }
}

#[test]
fn a_frame_wider_than_the_worker_writes_is_refused() {
    let is_refused = |width: &str| {
        let line = format!("{width}:000000 1 1 2 3 4 page 7 0\n");
        links_refused(1, line.as_bytes())
    };
    assert!(!is_refused("36"));
    for width in ["36.5", "1000000", "inf"] {
        assert!(is_refused(width), "{width}");
    }
}

#[test]
fn a_header_of_links_that_claims_too_much_is_refused_before_its_body() {
    for header in [
        "LINKS 10 0\n".to_owned(),
        "LINKS 10\n".into(),
        "LINKS 10 1 1\n".into(),
        format!("LINKS 10 {}\n", MOST_LINKS + 1),
        "LINKS 100000000 1\n".into(),
    ] {
        assert!(refused(header.as_bytes(), PAGE), "{header}");
    }
    assert!(refused(b"LINKS 10 1\n", Expect::Pages));
}

#[test]
fn links_come_only_before_a_note_or_a_page() {
    let links = b"LINKS 21 1\n- 1 1 2 3 4 page 7 0\n";
    for after in [&b"ERROR 2\nno"[..], b"PAGES 0 0\n", links] {
        let mut heard = links.to_vec();
        heard.extend_from_slice(after);
        assert!(refused(&heard, PAGE), "{}", String::from_utf8_lossy(after));
    }
}

/// Two entries, one closed and one of no page.
fn bookmarks(more: bool) -> Bookmarks {
    let entry = |level, text: &str, page, folded| Given {
        level,
        text: text.to_owned(),
        page,
        folded,
    };
    Bookmarks {
        entries: vec![
            entry(1, "Page  sizes", Some(6), true),
            entry(2, "", None, false),
        ],
        more,
    }
}

#[test]
fn an_outline_is_a_line_for_each_entry_and_whether_it_goes_on() {
    for (more, word) in [(true, "more"), (false, "whole")] {
        let answer = Answer::Outline(bookmarks(more));
        let bytes = written(&answer);
        let written = format!("OUTLINE 33 2 {word}\n1 folded 7 Page  sizes\n2 open - \n");
        assert_eq!(String::from_utf8_lossy(&bytes), written);
        assert_eq!(
            read(&bytes, Expect::Outline),
            Ok((Some(answer), bytes.len()))
        );
        for end in 0..bytes.len() {
            assert_eq!(complete(&bytes[..end], Expect::Outline), Ok(None), "{end}");
        }
    }
    // One of no entries is an answer too.
    let none = b"OUTLINE 0 0 whole\n";
    let answer = Answer::Outline(Bookmarks::default());
    assert_eq!(read(none, Expect::Outline), Ok((Some(answer), none.len())));
}

/// Whether the pager refuses an outline of `count` entries in `body`.
fn outline_refused(count: usize, body: &str) -> bool {
    let heard = format!("OUTLINE {} {count} whole\n{body}", body.len());
    read(heard.as_bytes(), Expect::Outline).is_err()
}

#[test]
fn entries_that_are_not_ones_are_refused() {
    let longest = "é".repeat(LONGEST_TITLE);
    assert!(!outline_refused(
        1,
        &format!("32 open {CEILING} {longest}\n")
    ));
    for line in [
        "0 open 1 x\n".to_owned(),
        "33 open 1 x\n".into(),
        "1 closed 1 x\n".into(),
        "1 open 0 x\n".into(),
        format!("1 open {} x\n", CEILING + 1),
        "1 open 1\n".into(),
        "1 open 1 x".into(),
        format!("1 open 1 {longest}é\n"),
        "1 open 1 x\x1b]8;;evil\n".into(),
        "1 open 1 x\r\n".into(),
        "1 open 1 x\u{9b}\n".into(),
        "1 open 1 x\n1 open 1 y\n".into(),
        "\n".into(),
        String::new(),
    ] {
        assert!(outline_refused(1, &line), "{line:?}");
    }
    assert!(outline_refused(0, "1 open 1 x\n"));
}

#[test]
fn a_header_of_an_outline_that_claims_too_much_is_refused_before_its_body() {
    for header in [
        "OUTLINE 10 1\n".to_owned(),
        "OUTLINE 10 1 some\n".into(),
        "OUTLINE 10 1 more more\n".into(),
        format!("OUTLINE 10 {} more\n", MOST_ENTRIES + 1),
        "OUTLINE 100000000 1 more\n".into(),
        "PAGES 0 0\n".into(),
        "RGBA 4 1 1\n".into(),
    ] {
        assert!(refused(header.as_bytes(), Expect::Outline), "{header}");
    }
    assert!(refused(b"OUTLINE 0 0 whole\n", PAGE));
    assert!(refused(b"OUTLINE 0 0 whole\n", Expect::Pages));
}

#[test]
fn a_request_for_the_outline_reads_back() {
    let request = Request::Outline {
        from: 120,
        most: Duration::from_millis(500),
    };
    assert_eq!(request.to_bytes(), b"outline 120 500\n");
    let read = |line: &[u8]| read_request(line, &mut &b""[..], &mut |_| {});
    assert_eq!(read(b"outline 120 500"), Ok(request));
    for line in ["outline 1", "outline -1 5", "outline 1 0", "outline 1 5 5"] {
        assert!(read(line.as_bytes()).is_err(), "{line}");
    }
}

/// The text of a page of the line `line`, each character 6 points wide.
fn page_of_text(line: &str) -> PageText {
    let text = format!("{line}\n");
    PageText {
        edges: (0..text.chars().count()).map(|n| 6.5 * n as f32).collect(),
        lines: vec![(10.0, 20.25)],
        text,
    }
}

const TEXTS: Expect = Expect::Text { most: 3 };

#[test]
fn the_texts_of_pages_go_round() {
    let pages = vec![Some(page_of_text("é")), None, Some(PageText::default())];
    let answer = Answer::Text(pages);
    let bytes = written(&answer);
    let mut expected = b"TEXT 29 3\n3 1\n\xc3\xa9\n".to_vec();
    for number in [0.0_f32, 6.5, 10.0, 20.25] {
        expected.extend(number.to_le_bytes());
    }
    expected.extend(b"-\n0 0\n");
    assert_eq!(bytes, expected);
    assert_eq!(read(&bytes, TEXTS), Ok((Some(answer), bytes.len())));
    for end in 0..bytes.len() {
        assert_eq!(complete(&bytes[..end], TEXTS), Ok(None), "{end}");
    }
}

#[test]
fn the_text_of_a_page_that_is_not_one_is_refused() {
    let is_refused = |body: &[u8], count: usize| {
        let mut heard = format!("TEXT {} {count}\n", body.len()).into_bytes();
        heard.extend_from_slice(body);
        read(&heard, TEXTS).is_err()
    };
    let places =
        |numbers: &[f32]| -> Vec<u8> { numbers.iter().flat_map(|n| n.to_le_bytes()).collect() };
    let good = [&b"2 1\na\n"[..], &places(&[1.0, 2.0, 3.0, 4.0])].concat();
    assert!(!is_refused(&good, 1));
    let cases: [(&str, Vec<u8>, usize); 14] = [
        ("one page for two", good.clone(), 2),
        ("two pages for one", [&good[..], b"-\n"].concat(), 1),
        ("cut short", good[..good.len() - 1].to_vec(), 1),
        ("one byte more", [&good[..], b"x"].concat(), 1),
        ("no line", b"2 1".to_vec(), 1),
        ("no lines told", b"0\n".to_vec(), 1),
        ("a third word", b"0 0 0\n".to_vec(), 1),
        ("a space after a page not read", b"- \n".to_vec(), 1),
        ("a sign", b"+0 0\n".to_vec(), 1),
        (
            "more than there is",
            b"18446744073709551615 0\n".to_vec(),
            1,
        ),
        (
            "lines past counting",
            b"0 18446744073709551615\n".to_vec(),
            1,
        ),
        (
            "a line longer than one",
            [&b"0 "[..], &[b'0'; 40]].concat(),
            1,
        ),
        (
            "not text",
            [&b"2 1\n\xff\n"[..], &places(&[1.0, 2.0, 3.0, 4.0])].concat(),
            1,
        ),
        // As every text that does not hold (`PageText::holds`).
        (
            "an escape sequence",
            [&b"2 1\n\x1b\n"[..], &places(&[1.0, 2.0, 3.0, 4.0])].concat(),
            1,
        ),
    ];
    for (what, body, count) in cases {
        assert!(is_refused(&body, count), "{what}");
    }
}

#[test]
fn a_header_of_texts_that_claims_too_much_is_refused_before_its_body() {
    for header in [
        "TEXT 10 0\n",
        "TEXT 10 4\n",
        "TEXT 10\n",
        "TEXT 10 1 more\n",
        "TEXT 100000000 1\n",
        "PAGES 0 0\n",
        "OUTLINE 0 0 whole\n",
        "RGBA 4 1 1\n",
    ] {
        assert!(refused(header.as_bytes(), TEXTS), "{header}");
    }
    assert!(refused(b"TEXT 2 1\n-\n", PAGE));
    assert!(refused(b"TEXT 2 1\n-\n", Expect::Pages));
    assert!(refused(b"TEXT 2 1\n-\n", Expect::Outline));
}

#[test]
fn the_longest_answer_of_texts_that_the_worker_writes_is_taken() {
    // A page just under the bytes of an answer, and then the largest page: of
    // characters of 4 bytes, each on a line of its own.
    let largest = PageText {
        text: "𝄞\n".repeat(MOST_TEXT / 2),
        edges: vec![1.0; MOST_TEXT],
        lines: vec![(1.0, 2.0); MOST_TEXT / 2],
    };
    let mut pages = vec![Some(largest.clone()); TEXTS_BYTES / largest.bytes() + 1];
    pages.push(Some(largest));
    let expect = Expect::Text { most: pages.len() };
    let bytes = written(&Answer::Text(pages));
    assert!(read(&bytes, expect).is_ok());
}

#[test]
fn a_request_for_texts_reads_back() {
    let request = Request::Text { from: 12, most: 1 };
    assert_eq!(request.to_bytes(), b"text 12 1\n");
    let read = |line: &str| read_request(line.as_bytes(), &mut &b""[..], &mut |_| {});
    assert_eq!(read("text 12 1"), Ok(request));
    assert!(read(&format!("text 12 {MOST_TEXTS}")).is_ok());
    let many = format!("text 12 {}", MOST_TEXTS + 1);
    for line in [
        "text 1",
        "text 0 5",
        "text 1 0",
        "text 1 5 5",
        "text -1 5",
        &many,
    ] {
        assert!(read(line).is_err(), "{line}");
    }
}
