//! The worker's protocol: the requests the pager writes to the worker and
//! the answers it writes back, written and read on both sides.
//!
//! Requests go to the worker's standard input, and answers come from its
//! standard output.
//!
//! A request is one line of words, and an open carries a body after it:
//!
//! ```text
//! open path 18\n/home/me/paper.pdf
//! open bytes 52340\n%PDF-1.7…
//! page 3 1200\n
//! outline 0 200\n
//! text 12 1000\n
//! ```
//!
//! An answer is a header line, `KIND LENGTH WORD…`, and then `LENGTH`
//! bytes: `PAGES` answers an open with the page count and the size of
//! every page in points, `RGBA` answers a page with its width,
//! its height and its pixels, and `ERROR` answers any request with a line of
//! text. A kind the pager does not know is skipped by its length, so that a
//! later kiri can send more without a new [`PROTOCOL`]. So `FILE`, the
//! identity of the file an open mapped, comes on a line of its own just
//! before `PAGES`: a pager that knows it reads the two as one answer, and
//! one that does not skips it. `NOTE`, the regions whose text is left out of
//! a page, comes before its `RGBA` in the same way.
//!
//! `LINKS`, the links of a page, comes before its `NOTE` and its `RGBA`,
//! with a body and their number: `LINKS LENGTH COUNT`. A link is a line, here
//! one to page 7 in two pieces with a frame 1.5 points wide, and one to an
//! address with no frame:
//!
//! ```text
//! 1.5:ff000a 2 1 2 30.5 14 0 16 8.25 28 page 7 5381
//! - 1 40 2 60 14 address https://a.example/
//! ```
//!
//! After the frame, its width and its colour, come the number of pieces and
//! the left, top, right and bottom of each in points of the page as it is
//! drawn. A page is followed by the number of the place on it that the link
//! goes to ([`PageLink::spot`]). An address goes on to the end of the line, and
//! is one that
//! [`takes_address`](crate::typeset::images::page_links::takes_address)
//! takes: of the web or of mail, not too long, with no control characters.
//!
//! `OUTLINE` answers a request for the outline: its entries from the one
//! numbered as the request says, from 0, as many as the worker read in the
//! milliseconds it says. `OUTLINE LENGTH COUNT more` means that the outline
//! goes on after them, and `whole` in place of `more` that it does not. An
//! entry is a line: its level, whether it starts `folded` or `open`, its page
//! or `-` without one, and its title up to the end of the line:
//!
//! ```text
//! 1 folded 7 Page sizes
//! 2 open - An entry with no page
//! ```
//!
//! `TEXT` answers a request for the text of pages: those from the one numbered
//! as the request says, from 1, as many as the worker read in [`TEXT_SLICE`]
//! and at least one, but no more than the request says. `TEXT LENGTH COUNT` is
//! followed by the pages, one after another. A page is a line, `BYTES LINES`,
//! and then the bytes of its text, how far each character of it starts from
//! the left, and the top and the bottom of each of its lines, as
//! [`PageText`] has them, each a number of 4 bytes, the least significant
//! first. A page whose text could not be read is the line `-` alone.
//!
//! The pager checks each answer against what it asked ([`Expect`]) as soon
//! as the header is in, before the body comes: a page of another width, one
//! taller than it allows, or a length that is not the pixels' is refused. The
//! links that come are checked again as they are read: their numbers and
//! lengths against the limits of [`page_links`](crate::typeset::images::page_links),
//! and their addresses against that rule. So are the entries of an outline,
//! against [`bookmarks`](crate::typeset::images::bookmarks), and the texts of
//! pages ([`PageText::holds`]).

use std::collections::BTreeSet;
use std::ffi::OsString;
use std::fmt::Write as _;
use std::io::{self, BufRead, Read, Write};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::PathBuf;
use std::time::Duration;

use image::RgbaImage;

use crate::typeset::contents::Given;
use crate::typeset::fonts::Region;
use crate::typeset::images::bookmarks::{
    Bookmarks, DEEPEST, LONGEST_TITLE, MOST_ENTRIES, takes_title,
};
use crate::typeset::images::page_links::{
    LONGEST_ADDRESS, LinkFrame, LinkTarget, MOST_LINKS, MOST_PIECES, PageLink, Piece, WIDEST_FRAME,
    takes_address,
};
use crate::typeset::images::page_text::{MOST_TEXT, PageText};

/// The number of this protocol, the worker's first argument: a worker that
/// uses another number refuses to start. It changes when a request or an answer
/// that a worker or a pager knows changes, not when a kind is added that
/// the other side may skip.
pub const PROTOCOL: u32 = 4;

/// The error a worker answers a page with when the file is no longer the
/// one it opened, which the pager tells as a file that changed.
pub const FILE_CHANGED: &str = "the file changed";

/// The longest request line, its newline included.
const LONGEST_REQUEST: usize = 256;

/// The longest path an open may name.
const LONGEST_PATH: usize = 4096;

/// The longest header line of an answer, its newline included.
const LONGEST_HEADER: usize = 256;

/// The longest kind of an answer.
const LONGEST_KIND: usize = 16;

/// The longest text of an error.
const LONGEST_ERROR: usize = 4096;

/// The longest line of a page's size in an open's answer.
const LONGEST_SIZE: usize = 64;

/// The longest line of a link: its address, four numbers of up to 49 bytes
/// for each of its pieces, and the rest.
const LONGEST_LINK: usize = LONGEST_ADDRESS + MOST_PIECES * 4 * 50 + 128;

/// The longest line of an entry of an outline: its title, of characters of up
/// to 4 bytes, and the rest.
const LONGEST_ENTRY: usize = LONGEST_TITLE * 4 + 32;

/// The most pages a document kiri opens may have. An open that claims more
/// is refused from its header, before its sizes come.
pub const CEILING: usize = 100000;

/// How long the worker reads the texts of pages for one answer, about: a page
/// begun is read to its end. A page that the view wants waits this long at most
/// behind an ordinary one, and some 60 pages are read in it.
pub const TEXT_SLICE: Duration = Duration::from_millis(50);

/// The most pages whose text one answer may bring, far more than are read in
/// [`TEXT_SLICE`].
pub const MOST_TEXTS: usize = 1000;

/// The bytes of the texts and places of an answer ([`PageText::bytes`]) after
/// which the worker reads no more pages for it. At 12 kB for a page it is met
/// only by pages that a file made large.
pub const TEXTS_BYTES: usize = 4_000_000;

/// The most bytes of a page's text and places: 4 for a character and 4 for its
/// place, and 8 for a line, of at least a character.
const LONGEST_TEXT: usize = MOST_TEXT * 16;

/// The longest line before a page's text, its newline included.
const LONGEST_TEXT_LINE: usize = 32;

/// The kinds of answer this kiri knows.
const PAGES: &str = "PAGES";
const RGBA: &str = "RGBA";
const ERROR: &str = "ERROR";
const FILE: &str = "FILE";
const NOTE: &str = "NOTE";
const LINKS: &str = "LINKS";
const OUTLINE: &str = "OUTLINE";
const TEXT: &str = "TEXT";

/// Whether an outline goes on after the entries of an answer.
const MORE: &str = "more";
const WHOLE: &str = "whole";

/// How an entry of an outline starts.
const FOLDED: &str = "folded";
const OPEN: &str = "open";

/// What the pager asks the worker.
#[derive(Debug, PartialEq)]
pub enum Request {
    /// Opens a document; answered with [`Answer::Pages`].
    Open(Source),
    /// Draws page `page`, the first being 1, `width` pixels wide; answered
    /// with [`Answer::Page`].
    Page { page: usize, width: u32 },
    /// Reads the outline from its entry `from`, the first being 0, for at
    /// most `most`, in whole milliseconds; answered with
    /// [`Answer::Outline`].
    Outline { from: usize, most: Duration },
    /// Reads the texts of the pages from `from`, the first being 1, of at
    /// most `most` of them, which is 1 to [`MOST_TEXTS`]; answered with
    /// [`Answer::Text`].
    Text { from: usize, most: usize },
}

/// Where the document of an open is.
#[derive(Debug, PartialEq)]
pub enum Source {
    /// In the file at this path, which the worker reads itself.
    Path(PathBuf),
    /// Here, as read from the pager's standard input.
    Bytes(Vec<u8>),
}

/// What the worker answers.
#[derive(Debug, PartialEq)]
pub enum Answer {
    /// The pages of the document opened: the size of each, and the
    /// identity of its file when it was opened from one. The header that
    /// carries them says how many there are.
    Pages {
        sizes: Vec<Size>,
        file: Option<FileIdentity>,
    },
    /// A page, drawn.
    Page(Drawn),
    /// A slice of the outline.
    Outline(Bookmarks),
    /// The texts of pages, one after the other from the one asked for: `None`
    /// for a page whose text could not be read.
    Text(Vec<Option<PageText>>),
    /// Why the request could not be done, as one line of text.
    Error(String),
}

/// A page as the worker drew it.
#[derive(Debug, Clone, PartialEq)]
pub struct Drawn {
    pub image: RgbaImage,
    /// The regions whose text is left out of it: it shows such text in a font
    /// the document does not carry, and no font of the system fits.
    pub missing: BTreeSet<Region>,
    /// Its links, in the order of the file.
    pub links: Vec<PageLink>,
}

/// A page with no text left out and no links.
impl From<RgbaImage> for Drawn {
    fn from(image: RgbaImage) -> Self {
        Drawn {
            image,
            missing: BTreeSet::new(),
            links: Vec::new(),
        }
    }
}

/// The size of a page in points, 72 to the inch.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Size {
    pub width: f32,
    pub height: f32,
}

/// Which file an open mapped, and as it was then: the worker sends it with
/// the pages, and answers a page with an error when the file is no longer
/// so, and the pager can tell from it whether a new worker opened the same
/// file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FileIdentity {
    /// The device that holds it.
    pub device: u64,
    /// Its number on that device.
    pub inode: u64,
    /// Its length in bytes.
    pub size: u64,
    /// When it was last written: seconds since 1970, which may be before,
    /// and nanoseconds within the second.
    pub modified: (i64, u32),
}

impl FileIdentity {
    /// The identity of the file `stat` was read of.
    pub fn of(stat: &std::fs::Metadata) -> FileIdentity {
        use std::os::unix::fs::MetadataExt;

        FileIdentity {
            device: stat.dev(),
            inode: stat.ino(),
            size: stat.size(),
            // Within a second, so it fits.
            modified: (stat.mtime(), u32::try_from(stat.mtime_nsec()).unwrap_or(0)),
        }
    }
}

/// What the pager expects in answer to a request.
#[derive(Clone, Copy, Debug)]
pub enum Expect {
    /// The pages of an open.
    Pages,
    /// A page `width` pixels wide and at most `tallest` tall.
    Page { width: u32, tallest: u32 },
    /// A slice of the outline.
    Outline,
    /// The texts of 1 to `most` pages.
    Text { most: usize },
}

impl Request {
    /// The request as the pager writes it.
    pub fn to_bytes(&self) -> Vec<u8> {
        let framed = |words: &str, body: &[u8]| {
            let mut bytes = format!("{words} {}\n", body.len()).into_bytes();
            bytes.extend_from_slice(body);
            bytes
        };
        match self {
            Request::Open(Source::Path(path)) => framed("open path", path.as_os_str().as_bytes()),
            Request::Open(Source::Bytes(bytes)) => framed("open bytes", bytes),
            Request::Page { page, width } => format!("page {page} {width}\n").into_bytes(),
            Request::Outline { from, most } => {
                format!("outline {from} {}\n", most.as_millis()).into_bytes()
            }
            Request::Text { from, most } => format!("text {from} {most}\n").into_bytes(),
        }
    }

    /// What the pager expects in answer: a page at most `tallest` pixels
    /// tall.
    pub fn expect(&self, tallest: u32) -> Expect {
        match self {
            Request::Open(_) => Expect::Pages,
            Request::Page { width, .. } => Expect::Page {
                width: *width,
                tallest,
            },
            Request::Outline { .. } => Expect::Outline,
            Request::Text { most, .. } => Expect::Text { most: *most },
        }
    }
}

/// The next request line from `from`, without its newline; `None` at the
/// end of the input. A line too long, or one the input ends in, breaks the
/// protocol.
pub fn read_line(from: &mut dyn BufRead) -> Result<Option<Vec<u8>>, String> {
    let mut line = Vec::new();
    let longest = LONGEST_REQUEST as u64;
    (from.take(longest).read_until(b'\n', &mut line))
        .map_err(|error| format!("cannot read a request: {error}"))?;
    match line.pop() {
        None => Ok(None),
        Some(b'\n') => Ok(Some(line)),
        Some(_) if line.len() + 1 == LONGEST_REQUEST => Err(format!(
            "a request line longer than {LONGEST_REQUEST} bytes"
        )),
        Some(_) => Err("the input ends inside a request".into()),
    }
}

/// The request whose line is `line`, its body, if it has one, read from
/// `from`. A line that is no request breaks the protocol, as does an input
/// that ends before the body does.
///
/// `room` is told the length of the body of an open before it is read: the
/// bytes of a document, which the worker keeps, or 0 for a path. The
/// document's room is then reserved at once, and a length that does not fit
/// in memory is an error that ends the worker, not an abort.
pub fn read_request(
    line: &[u8],
    from: &mut dyn Read,
    room: &mut dyn FnMut(usize),
) -> Result<Request, String> {
    let unknown = || format!("not a request: \"{}\"", shown(line));
    let text = std::str::from_utf8(line).map_err(|_| unknown())?;
    let words: Vec<&str> = text.split(' ').collect();
    let positive = |word: &str| number(word).filter(|&n: &u64| n > 0);
    match words[..] {
        ["open", kind @ ("path" | "bytes"), length] => {
            let length: usize = number(length).ok_or_else(unknown)?;
            let path = kind == "path";
            if path && !(1..=LONGEST_PATH).contains(&length) {
                return Err(format!(
                    "a path of {length} bytes: it has from 1 to {LONGEST_PATH}"
                ));
            }
            let mut body = Vec::new();
            let unfit = || "an open's body does not fit in memory".to_owned();
            room(if path { 0 } else { length });
            if !path {
                // All at once, so that it takes no more than its length.
                body.try_reserve_exact(length).map_err(|_| unfit())?;
            }
            let ended = || "the input ends inside an open's body".to_owned();
            from.take(length as u64)
                .read_to_end(&mut body)
                .map_err(|error| match error.kind() {
                    io::ErrorKind::OutOfMemory => unfit(),
                    _ => ended(),
                })?;
            if body.len() != length {
                return Err(ended());
            }
            Ok(Request::Open(match path {
                true => Source::Path(PathBuf::from(OsString::from_vec(body))),
                false => Source::Bytes(body),
            }))
        }
        ["page", page, width] => {
            let page = positive(page).and_then(|page| usize::try_from(page).ok());
            let width = positive(width).and_then(|width| u32::try_from(width).ok());
            match (page, width) {
                (Some(page), Some(width)) => Ok(Request::Page { page, width }),
                _ => Err(unknown()),
            }
        }
        ["outline", from, most] => match (number(from), positive(most)) {
            (Some(from), Some(most)) => Ok(Request::Outline {
                from,
                most: Duration::from_millis(most),
            }),
            _ => Err(unknown()),
        },
        ["text", from, most] => {
            let from = positive(from).and_then(|from| usize::try_from(from).ok());
            let most = number(most).filter(|most| (1..=MOST_TEXTS).contains(most));
            match (from, most) {
                (Some(from), Some(most)) => Ok(Request::Text { from, most }),
                _ => Err(unknown()),
            }
        }
        _ => Err(unknown()),
    }
}

/// Writes `answer` to `to`, and flushes it.
pub fn write_answer(to: &mut dyn Write, answer: &Answer) -> io::Result<()> {
    match answer {
        Answer::Pages { sizes, file } => {
            if let Some(file) = file {
                let (seconds, nanoseconds) = file.modified;
                let (device, inode, size) = (file.device, file.inode, file.size);
                writeln!(
                    to,
                    "{FILE} 0 {device} {inode} {size} {seconds} {nanoseconds}"
                )?;
            }
            let mut body = String::new();
            for size in sizes {
                let _ = writeln!(body, "{} {}", size.width, size.height);
            }
            writeln!(to, "{PAGES} {} {}", body.len(), sizes.len())?;
            to.write_all(body.as_bytes())?;
        }
        Answer::Page(Drawn {
            image,
            missing,
            links,
        }) => {
            if !links.is_empty() {
                let body: String = links.iter().map(link_line).collect();
                writeln!(to, "{LINKS} {} {}", body.len(), links.len())?;
                to.write_all(body.as_bytes())?;
            }
            if !missing.is_empty() {
                write!(to, "{NOTE} 0")?;
                for region in missing {
                    write!(to, " {}", region.word())?;
                }
                writeln!(to)?;
            }
            let (width, height) = image.dimensions();
            writeln!(to, "{RGBA} {} {width} {height}", image.as_raw().len())?;
            to.write_all(image.as_raw())?;
        }
        Answer::Outline(Bookmarks { entries, more }) => {
            let body: String = entries.iter().map(entry_line).collect();
            let rest = if *more { MORE } else { WHOLE };
            writeln!(to, "{OUTLINE} {} {} {rest}", body.len(), entries.len())?;
            to.write_all(body.as_bytes())?;
        }
        Answer::Text(pages) => {
            let mut body = Vec::new();
            for page in pages {
                write_text(&mut body, page.as_ref())?;
            }
            writeln!(to, "{TEXT} {} {}", body.len(), pages.len())?;
            to.write_all(&body)?;
        }
        Answer::Error(text) => {
            let text = one_line(text);
            writeln!(to, "{ERROR} {}", text.len())?;
            to.write_all(text.as_bytes())?;
        }
    }
    to.flush()
}

/// The line of `link` in the body of a page's links, its newline included.
fn link_line(link: &PageLink) -> String {
    let mut line = match &link.frame {
        None => "-".to_owned(),
        Some(frame) => {
            let [red, green, blue] = frame.colour;
            format!("{}:{red:02x}{green:02x}{blue:02x}", frame.width)
        }
    };
    let _ = write!(line, " {}", link.pieces.len());
    for piece in &link.pieces {
        let (left, top, right, bottom) = (piece.left, piece.top, piece.right, piece.bottom);
        let _ = write!(line, " {left} {top} {right} {bottom}");
    }
    let _ = match &link.target {
        LinkTarget::Page(page) => writeln!(line, " page {page} {}", link.spot),
        LinkTarget::Address(address) => writeln!(line, " address {address}"),
    };
    line
}

/// The line of `entry` in the body of an outline, its newline included.
fn entry_line(entry: &Given) -> String {
    let fold = if entry.folded { FOLDED } else { OPEN };
    let page = entry
        .page
        .map_or("-".to_owned(), |page| (page + 1).to_string());
    format!("{} {fold} {page} {}\n", entry.level, entry.text)
}

/// Writes the text of a page, `page`, to the body of an answer.
fn write_text(body: &mut Vec<u8>, page: Option<&PageText>) -> io::Result<()> {
    let Some(PageText { text, edges, lines }) = page else {
        return body.write_all(b"-\n");
    };
    writeln!(body, "{} {}", text.len(), lines.len())?;
    body.extend_from_slice(text.as_bytes());
    let sides = lines.iter().flat_map(|&(top, bottom)| [top, bottom]);
    let numbers = edges.iter().copied().chain(sides);
    body.extend(numbers.flat_map(f32::to_le_bytes));
    Ok(())
}

/// How many bytes at the start of `heard` the first answer is, once it is
/// whole; `None` while it is not. Its header is checked against `expect` as
/// soon as it is in, and one this protocol does not allow is refused.
pub fn complete(heard: &[u8], expect: Expect) -> Result<Option<usize>, String> {
    let Some(header) = header(heard)? else {
        return Ok(None);
    };
    let follows = kind(&header, expect)?.follows();
    let whole = (header.size.checked_add(header.length))
        .ok_or_else(|| format!("an answer of {} bytes", header.length))?;
    if follows.is_empty() {
        return Ok((heard.len() >= whole).then_some(whole));
    }
    // What follows the body is the rest of the answer.
    let Some(rest) = heard.get(whole..) else {
        return Ok(None);
    };
    if header_kind(rest)?.is_some_and(|kind| !follows.contains(&kind)) {
        return Err(unfollowed(header.kind, follows));
    }
    Ok(complete(rest, expect)?.map(|length| whole + length))
}

/// The answer `whole` is, as [`complete`] measured it with `expect`; `None`
/// for a kind this kiri does not know, which is skipped.
pub fn parse_answer(whole: &[u8], expect: Expect) -> Result<Option<Answer>, String> {
    let header = header(whole)?.ok_or("an answer without a header")?;
    let body = || {
        (whole.get(header.size..))
            .filter(|body| body.len() == header.length)
            .ok_or("an answer shorter or longer than its header says")
    };
    Ok(Some(match kind(&header, expect)? {
        Kind::File(file) => return pages_of(&whole[header.size..], file, expect),
        Kind::Note(missing) => return page_of(&whole[header.size..], missing, expect),
        Kind::Links { count } => {
            let (body, rest) = (whole.get(header.size..))
                .and_then(|after| after.split_at_checked(header.length))
                .ok_or("an answer shorter than its header says")?;
            return linked_page(rest, lines(body, count, "a link", page_link)?, expect);
        }
        Kind::Pages { count } => Answer::Pages {
            sizes: lines(body()?, count, "a page's size", page_size)?,
            file: None,
        },
        Kind::Page { width, height } => Answer::Page(
            RgbaImage::from_raw(width, height, body()?.to_vec())
                .ok_or("a page of no size")?
                .into(),
        ),
        Kind::Outline { count, more } => Answer::Outline(Bookmarks {
            entries: lines(body()?, count, "an entry of an outline", entry)?,
            more,
        }),
        Kind::Text { count } => Answer::Text(texts(body()?, count)?),
        Kind::Error => Answer::Error(one_line(&String::from_utf8_lossy(body()?))),
        Kind::Unknown => {
            body()?;
            return Ok(None);
        }
    }))
}

/// The pages of the file `file`, which `rest` must be, read as
/// [`parse_answer`] reads them.
fn pages_of(rest: &[u8], file: FileIdentity, expect: Expect) -> Result<Option<Answer>, String> {
    let pages = match header_kind(rest)? {
        Some(PAGES) => parse_answer(rest, expect)?,
        _ => None,
    };
    let Some(Answer::Pages { sizes, .. }) = pages else {
        return Err(unfollowed(FILE, &[PAGES]));
    };
    let file = Some(file);
    Ok(Some(Answer::Pages { sizes, file }))
}

/// The page that `rest` must be, with the text of `missing` left out of it,
/// read as [`parse_answer`] reads it.
fn page_of(
    rest: &[u8],
    missing: BTreeSet<Region>,
    expect: Expect,
) -> Result<Option<Answer>, String> {
    let page = match header_kind(rest)? {
        Some(RGBA) => parse_answer(rest, expect)?,
        _ => None,
    };
    let Some(Answer::Page(page)) = page else {
        return Err(unfollowed(NOTE, &[RGBA]));
    };
    Ok(Some(Answer::Page(Drawn { missing, ..page })))
}

/// The page that `rest` must be, or its note and then it, with its `links`,
/// read as [`parse_answer`] reads it.
fn linked_page(
    rest: &[u8],
    links: Vec<PageLink>,
    expect: Expect,
) -> Result<Option<Answer>, String> {
    let page = match header_kind(rest)? {
        Some(NOTE | RGBA) => parse_answer(rest, expect)?,
        _ => None,
    };
    let Some(Answer::Page(page)) = page else {
        return Err(unfollowed(LINKS, &[NOTE, RGBA]));
    };
    Ok(Some(Answer::Page(Drawn { links, ..page })))
}

/// The link whose line is `line`, if it is one within the limits of a page's
/// links.
fn page_link(line: &str) -> Option<PageLink> {
    let (frame, rest) = line.split_once(' ')?;
    let frame = match frame {
        "-" => None,
        frame => Some(link_frame(frame)?),
    };
    let (count, mut rest) = rest.split_once(' ')?;
    let count: usize = number(count).filter(|count| (1..=MOST_PIECES).contains(count))?;
    let mut side = || {
        let (word, after) = rest.split_once(' ')?;
        rest = after;
        (word.parse::<f32>().ok()).filter(|side| side.is_finite() && *side >= 0.0)
    };
    let pieces = (0..count)
        .map(|_| {
            let piece = Piece {
                left: side()?,
                top: side()?,
                right: side()?,
                bottom: side()?,
            };
            (piece.left < piece.right && piece.top < piece.bottom).then_some(piece)
        })
        .collect::<Option<Vec<_>>>()?;
    let (target, spot) = match rest.split_once(' ')? {
        ("page", words) => {
            let (page, spot) = words.split_once(' ')?;
            let page = number(page).filter(|page| (1..=CEILING).contains(page))?;
            (LinkTarget::Page(page), number(spot)?)
        }
        ("address", address) => {
            let address = takes_address(address).then(|| address.to_owned())?;
            (LinkTarget::Address(address), 0)
        }
        _ => return None,
    };
    Some(PageLink {
        pieces,
        target,
        spot,
        frame,
    })
}

/// The frame `word` is, its width and its colour.
fn link_frame(word: &str) -> Option<LinkFrame> {
    let (width, colour) = word.split_once(':')?;
    let width: f32 = width.parse().ok()?;
    let digits = colour.len() == 6 && colour.bytes().all(|b| b.is_ascii_hexdigit());
    let part = |from: usize| u8::from_str_radix(colour.get(from..from + 2)?, 16).ok();
    let colour = [part(0)?, part(2)?, part(4)?];
    // NaN and infinity are outside the range too.
    let widths = width > 0.0 && width <= WIDEST_FRAME;
    (digits && widths).then_some(LinkFrame { width, colour })
}

/// The `count` things in `body`, one on each line, as `read` reads the line
/// of one; `what` says in an error what a line is not. Not `str::lines`,
/// which would take a carriage return off a line.
fn lines<T>(
    body: &[u8],
    count: usize,
    what: &str,
    read: impl Fn(&str) -> Option<T>,
) -> Result<Vec<T>, String> {
    let text = std::str::from_utf8(body).map_err(|_| format!("not {what}: not text"))?;
    let lines: Vec<&str> = match (text.is_empty(), text.strip_suffix('\n')) {
        (true, _) => Vec::new(),
        (false, Some(text)) => text.split('\n').collect(),
        (false, None) => return Err(format!("not {what}: no newline at the end")),
    };
    if lines.len() != count {
        return Err(format!("{} lines for {count}", lines.len()));
    }
    let read = |line: &str| {
        read(line).ok_or_else(|| format!("not {what}: \"{}\"", shown(line.as_bytes())))
    };
    lines.into_iter().map(read).collect()
}

/// The entry of an outline whose line is `line`, if it is one within the
/// limits.
fn entry(line: &str) -> Option<Given> {
    let mut words = line.splitn(4, ' ');
    let level = number(words.next()?).filter(|level| (1..=DEEPEST).contains(level))?;
    let folded = match words.next()? {
        FOLDED => true,
        OPEN => false,
        _ => return None,
    };
    let page = match words.next()? {
        "-" => None,
        page => Some(number(page).filter(|page| (1..=CEILING).contains(page))? - 1),
    };
    let text = words.next().filter(|title| takes_title(title))?.to_owned();
    Some(Given {
        level,
        text,
        page,
        folded,
    })
}

/// The texts of `count` pages that `body` is.
fn texts(mut body: &[u8], count: usize) -> Result<Vec<Option<PageText>>, String> {
    let pages: Option<Vec<_>> = (0..count).map(|_| page_text(&mut body)).collect();
    pages
        .filter(|_| body.is_empty())
        .ok_or_else(|| format!("not the text of {count} pages"))
}

/// The next page's text in `body`, which is then what comes after it; the
/// inner `None` for a page whose text could not be read. `None` when it is not
/// the text of a page.
fn page_text(body: &mut &[u8]) -> Option<Option<PageText>> {
    let line = body
        .iter()
        .take(LONGEST_TEXT_LINE)
        .position(|&b| b == b'\n')?;
    let line = std::str::from_utf8(taken(body, line + 1)?).ok()?;
    let line = line.strip_suffix('\n')?;
    if line == "-" {
        return Some(None);
    }
    let (bytes, lines) = line.split_once(' ')?;
    let text = std::str::from_utf8(taken(body, number(bytes)?)?).ok()?;
    let edges = taken(body, text.chars().count().checked_mul(4)?)?;
    let sides = taken(body, number::<usize>(lines)?.checked_mul(8)?)?;
    let (edges, _) = edges.as_chunks::<4>();
    let (sides, _) = sides.as_chunks::<8>();
    let side = |[a, b, c, d, e, f, g, h]: [u8; 8]| {
        let (top, bottom) = ([a, b, c, d], [e, f, g, h]);
        (f32::from_le_bytes(top), f32::from_le_bytes(bottom))
    };
    let page = PageText {
        text: text.to_owned(),
        edges: edges.iter().copied().map(f32::from_le_bytes).collect(),
        lines: sides.iter().copied().map(side).collect(),
    };
    page.holds().then_some(Some(page))
}

/// The first `count` bytes of `body`, which is then the rest; `None` when it
/// has fewer.
fn taken<'a>(body: &mut &'a [u8], count: usize) -> Option<&'a [u8]> {
    let (first, rest) = body.split_at_checked(count)?;
    *body = rest;
    Some(first)
}

/// Why an answer `kind`, which comes before one of `follows`, is refused
/// when it does not.
fn unfollowed(kind: &str, follows: &[&str]) -> String {
    let follows = follows.join(" or ");
    format!("an answer {kind} that {follows} does not follow")
}

/// The header line of an answer.
struct Header<'a> {
    kind: &'a str,
    length: usize,
    /// The words after the length.
    words: Vec<&'a str>,
    /// The bytes of the line, its newline included.
    size: usize,
}

/// The header of the answer `heard` starts with; `None` while its line is
/// not whole.
fn header(heard: &[u8]) -> Result<Option<Header<'_>>, String> {
    let Some(end) = heard.iter().take(LONGEST_HEADER).position(|&b| b == b'\n') else {
        return match heard.len() >= LONGEST_HEADER {
            true => Err(format!("a header line longer than {LONGEST_HEADER} bytes")),
            false => Ok(None),
        };
    };
    let line = &heard[..end];
    let wrong = || format!("not an answer's header: \"{}\"", shown(line));
    let mut words = std::str::from_utf8(line).map_err(|_| wrong())?.split(' ');
    let kind = words.next().unwrap_or_default();
    let named =
        (1..=LONGEST_KIND).contains(&kind.len()) && kind.bytes().all(|b| b.is_ascii_uppercase());
    let length = words.next().and_then(number).filter(|_| named);
    let length = length.ok_or_else(wrong)?;
    Ok(Some(Header {
        kind,
        length,
        words: words.collect(),
        size: end + 1,
    }))
}

/// The kind of the answer `heard` starts with; `None` while its header
/// line is not whole.
fn header_kind(heard: &[u8]) -> Result<Option<&str>, String> {
    Ok(header(heard)?.map(|header| header.kind))
}

/// What an answer is, as its header says.
enum Kind {
    /// The identity of a file, which the pages follow.
    File(FileIdentity),
    Pages {
        count: usize,
    },
    Page {
        width: u32,
        height: u32,
    },
    Error,
    /// The regions left out of a page, which follows.
    Note(BTreeSet<Region>),
    /// The links of a page, which follows with or without its note.
    Links {
        count: usize,
    },
    /// Entries of the outline, and whether it goes on after them.
    Outline {
        count: usize,
        more: bool,
    },
    /// The texts of pages.
    Text {
        count: usize,
    },
    Unknown,
}

impl Kind {
    /// The kinds one of which must come after it; none for a whole answer.
    fn follows(&self) -> &'static [&'static str] {
        match self {
            Kind::File(_) => &[PAGES],
            Kind::Note(_) => &[RGBA],
            Kind::Links { .. } => &[NOTE, RGBA],
            _ => &[],
        }
    }
}

/// What `header` says the answer is, if this protocol allows it when the
/// pager expects `expect`.
fn kind(header: &Header<'_>, expect: Expect) -> Result<Kind, String> {
    let words = &header.words[..];
    let wrong = || {
        let words = words.join(" ");
        format!("a header of {} that is not one: \"{words}\"", header.kind)
    };
    let longest = |most: usize| match header.length <= most {
        true => Ok(()),
        false => Err(format!(
            "an answer {} of {} bytes, more than {most}",
            header.kind, header.length
        )),
    };
    match (header.kind, expect) {
        (PAGES, Expect::Pages) => {
            let [count] = words else { return Err(wrong()) };
            let count: usize = number(count).ok_or_else(wrong)?;
            if count > CEILING {
                return Err(format!(
                    "an open claiming {count} pages, more than {CEILING}"
                ));
            }
            longest(count * LONGEST_SIZE)?;
            Ok(Kind::Pages { count })
        }
        (
            RGBA,
            Expect::Page {
                width: asked,
                tallest,
            },
        ) => {
            let [width, height] = words else {
                return Err(wrong());
            };
            let (Some(width), Some(height)) = (number(width), number(height)) else {
                return Err(wrong());
            };
            if width != asked {
                return Err(format!("a page {width} pixels wide, asked {asked}"));
            }
            if !(1..=tallest).contains(&height) {
                return Err(format!("a page {height} pixels tall, at most {tallest}"));
            }
            let pixels = (width as usize).checked_mul(height as usize);
            if pixels.and_then(|pixels| pixels.checked_mul(4)) != Some(header.length) {
                return Err(format!(
                    "a page of {width} × {height} pixels in {} bytes",
                    header.length
                ));
            }
            Ok(Kind::Page { width, height })
        }
        (ERROR, _) if words.is_empty() => longest(LONGEST_ERROR).map(|()| Kind::Error),
        (ERROR, _) => Err(wrong()),
        (FILE, Expect::Pages) => {
            let [device, inode, size, seconds, nanoseconds] = words else {
                return Err(wrong());
            };
            let file = file_identity([device, inode, size, seconds, nanoseconds]);
            longest(0)?;
            file.map(Kind::File).ok_or_else(wrong)
        }
        (NOTE, Expect::Page { .. }) => {
            longest(0)?;
            regions(words).map(Kind::Note).ok_or_else(wrong)
        }
        (LINKS, Expect::Page { .. }) => {
            let [count] = words else { return Err(wrong()) };
            let count = number(count).filter(|count| (1..=MOST_LINKS).contains(count));
            let count: usize = count.ok_or_else(wrong)?;
            longest(count * LONGEST_LINK)?;
            Ok(Kind::Links { count })
        }
        (OUTLINE, Expect::Outline) => {
            let (count, more) = slice(words).ok_or_else(wrong)?;
            longest(count * LONGEST_ENTRY)?;
            Ok(Kind::Outline { count, more })
        }
        (TEXT, Expect::Text { most }) => {
            let [count] = words else { return Err(wrong()) };
            let count = number(count).filter(|count| (1..=most).contains(count));
            let count: usize = count.ok_or_else(wrong)?;
            // The last page may begin just under the bytes of an answer.
            longest(TEXTS_BYTES + LONGEST_TEXT + count * LONGEST_TEXT_LINE)?;
            Ok(Kind::Text { count })
        }
        (PAGES | RGBA | FILE | NOTE | LINKS | OUTLINE | TEXT, _) => Err(format!(
            "an answer {} to {}",
            header.kind,
            match expect {
                Expect::Pages => "an open",
                Expect::Page { .. } => "a page",
                Expect::Outline => "an outline",
                Expect::Text { .. } => "a text",
            }
        )),
        _ => Ok(Kind::Unknown),
    }
}

/// The regions that the `words` of a header are, each once, and at least one.
fn regions(words: &[&str]) -> Option<BTreeSet<Region>> {
    let mut regions = BTreeSet::new();
    for word in words {
        let region = (Region::ALL.into_iter()).find(|region| region.word() == *word)?;
        if !regions.insert(region) {
            return None;
        }
    }
    (!regions.is_empty()).then_some(regions)
}

/// The identity of the file that the `words` of a header are: its device,
/// its number on it, its length and when it was written, in seconds, which may
/// be before 1970, and nanoseconds.
fn file_identity(words: [&str; 5]) -> Option<FileIdentity> {
    let [device, inode, size, seconds, nanoseconds] = words;
    let seconds = match seconds.strip_prefix('-') {
        Some(before) => number::<i64>(before).filter(|&n| n > 0).map(|n| -n),
        None => number(seconds),
    };
    let nanoseconds = number(nanoseconds).filter(|&n: &u32| n < 1_000_000_000);
    Some(FileIdentity {
        device: number(device)?,
        inode: number(inode)?,
        size: number(size)?,
        modified: (seconds?, nanoseconds?),
    })
}

/// How many entries a slice of an outline whose header's words are `words`
/// has, and whether the outline goes on after them.
fn slice(words: &[&str]) -> Option<(usize, bool)> {
    let [count, rest @ (MORE | WHOLE)] = words else {
        return None;
    };
    let count = number(count).filter(|count| *count <= MOST_ENTRIES)?;
    Some((count, *rest == MORE))
}

/// The size of a page whose line is `line`.
fn page_size(line: &str) -> Option<Size> {
    let (width, height) = line.split_once(' ')?;
    let length = |word: &str| (word.parse().ok()).filter(|&n: &f32| n.is_finite() && n > 0.0);
    Some(Size {
        width: length(width)?,
        height: length(height)?,
    })
}

/// The number `word` is, written in decimal digits without a sign or a
/// leading zero.
fn number<T: std::str::FromStr>(word: &str) -> Option<T> {
    let digits = !word.is_empty() && word.bytes().all(|b| b.is_ascii_digit());
    let leading = word.len() > 1 && word.starts_with('0');
    (digits && !leading).then(|| word.parse().ok()).flatten()
}

/// `text` as one line that is safe to show: control characters replaced,
/// as [`printable`](crate::term::printable) does, a line break or a tab by
/// a space, and cut at [`LONGEST_ERROR`] bytes.
fn one_line(text: &str) -> String {
    let mut line: String = crate::term::printable(text)
        .chars()
        .map(|c| if c == '\n' || c == '\t' { ' ' } else { c })
        .collect();
    let mut end = line.len().min(LONGEST_ERROR);
    while !line.is_char_boundary(end) {
        end -= 1;
    }
    line.truncate(end);
    line
}

/// The start of `bytes`, as text that is safe to quote in an error.
fn shown(bytes: &[u8]) -> String {
    let text = String::from_utf8_lossy(&bytes[..bytes.len().min(64)]);
    one_line(&text)
}

#[cfg(test)]
mod tests;
