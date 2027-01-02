use std::collections::VecDeque;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Duration;

use super::*;
use crate::images::{ImageError, ImageKey, Images};
use crate::load::watch::Reloaded;
use crate::present::scene::Scene;
use crate::present::seen::Seen;
use crate::session::animation::Pacing;
use crate::session::eviction::Copies;
use crate::session::look::{Change, Look};
use crate::session::settings::{self, FollowJump, PagerSettings, SearchCase};
use crate::session::sources::{FileKind, Session, SourceFile};
use crate::session::state::{FRAME, LOAD, POLL, Told};
use crate::session::step::{Done, Work};
use crate::typeset::caps::Depth;
use crate::typeset::color::Color;
use crate::typeset::input::Input;
use crate::typeset::model::{Document, File};

/// The number of lines of the help.
fn help_lines() -> usize {
    crate::session::panels::help::lines(
        crate::session::panels::help::fit(),
        &crate::session::panels::help::Look::new(
            &crate::typeset::theme::Theme::default(),
            &Capabilities::ansi(80),
        ),
    )
    .len()
}

/// The source of `count` paragraphs, `Line 1` and on.
fn numbers_source(count: usize) -> String {
    (1..=count).map(|n| format!("Line {n}\n\n")).collect()
}

mod animations;
mod arrivals;
mod away;
mod away_props;
mod bar_place;
mod budget;
mod click_selection;
mod code_clicks;
mod code_stops;
mod commands;
mod copy_budget;
mod copy_first;
mod files;
mod first_showing;
mod following;
mod forward;
mod go_to_line;
mod going_on;
mod growing;
mod harness;
mod help_mouse;
mod help_shade;
mod idle;
mod image_budget;
mod images;
mod in_place;
mod kept_place;
mod layers;
mod lend;
mod links;
mod loading;
mod long_blocks;
mod measure;
mod opening;
mod panel_grip;
mod pdf_ahead;
mod pdf_contents;
mod pdf_failed_place;
mod pdf_far;
mod pdf_fonts;
mod pdf_go_to;
mod pdf_links;
mod pdf_measure;
mod pdf_page_number;
mod pdf_place;
mod pdf_place_props;
mod pdf_reload;
mod pdf_resize;
mod pdf_search;
mod pdf_standins_props;
mod pdf_stream;
mod pdf_stream_props;
mod pdf_turns;
mod pdf_zoom;
mod placed;
mod placement;
mod reader_place;
mod reader_place_props;
mod reading;
mod reading_parts;
mod reload;
mod replaced;
mod replaced_props;
mod reread;
mod reread_props;
mod restored_props;
mod screen;
mod scrolling;
mod search;
mod sidebar;
mod sidebar_looks;
mod sidebar_mouse;
mod sidebar_scroll;
mod sidebar_scrollbar;
mod sidebar_view;
mod simulated;
mod status_row;
mod stream_measure;
mod stretches;
mod view;
mod views;
mod waited_jumps;
mod window;

thread_local! {
    /// Whether the test running draws its images as sixels.
    static SIXEL: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Whether the test running is on the sixel terminal, by [`on_both`].
fn on_sixel() -> bool {
    SIXEL.with(std::cell::Cell::get)
}

/// Runs a screen-level `test` on each terminal in turn, kitty and then
/// sixel: what is on the screen is the same on both, whatever bytes each
/// writes. A test that fails says which terminal it was on. Blocks are not
/// among them: that would grow the slowest suite by half, and their frame
/// is pinned in `images.rs`.
fn on_both(test: impl Fn()) {
    struct Terminal(bool);
    impl Drop for Terminal {
        fn drop(&mut self) {
            if std::thread::panicking() {
                eprintln!(
                    "(the test failed on {})",
                    ["kitty", "sixel"][usize::from(self.0)]
                );
            }
            SIXEL.with(|sixel| sixel.set(false));
        }
    }
    for sixel in [false, true] {
        SIXEL.with(|on| on.set(sixel));
        let _on = Terminal(sixel);
        test();
    }
}

/// The capabilities of the terminal a screen-level test is on: kitty's, or
/// sixel's with hyperlinks and a background it has told, which a sixel is
/// flattened onto, in a window `width` columns wide.
fn screen_caps(width: u16) -> Capabilities {
    match on_sixel() {
        true => Capabilities {
            hyperlinks: true,
            background: Some(Color::Rgb(16, 16, 16)),
            ..Capabilities::sixel(width)
        },
        false => Capabilities::kitty(width),
    }
}

/// What a frame draws of images, a piece for each: the id of each image
/// kitty is sent, or each sixel written, for the terminal [`on_both`] is on.
fn image_data(frame: &str) -> Vec<String> {
    match on_sixel() {
        true => (frame.split("\x1bP").skip(1))
            .map(|rest| rest.split("\x1b\\").next().unwrap_or("").to_owned())
            .collect(),
        false => sent_ids(frame).iter().map(u32::to_string).collect(),
    }
}

/// How the file behind `notes.md` looked when it was read, for a pager
/// that can read it again.
const READ: Look = Look {
    modified: None,
    length: 0,
};

/// The session of `notes.md`, read from a file when `options` has a way to
/// read it again.
fn session_for(options: &Options) -> Session {
    let mut session = Session::new(["notes.md"]);
    if options.files.is_some() {
        let (path, input, look) = ("notes.md".into(), Input::Markdown, Some(READ));
        session.read_from(session.sources()[0].id(), SourceFile { path, input, look });
    }
    session
}

/// The keys `PgDn` and `PgUp`.
pub(super) const PAGE_DOWN: &[u8] = b"\x1b[6~";
pub(super) const PAGE_UP: &[u8] = b"\x1b[5~";

/// A notch of the wheel down at `column` and `row`, from 1.
pub(super) fn wheel_down(column: usize, row: usize) -> Vec<u8> {
    format!("\x1b[<65;{column};{row}M").into_bytes()
}

/// A notch of the wheel up at `column` and `row`, from 1.
pub(super) fn wheel_up(column: usize, row: usize) -> Vec<u8> {
    format!("\x1b[<64;{column};{row}M").into_bytes()
}

/// [`wheel_down`] with Ctrl held.
pub(super) fn ctrl_wheel_down(column: usize, row: usize) -> Vec<u8> {
    format!("\x1b[<81;{column};{row}M").into_bytes()
}

/// [`wheel_up`] with Ctrl held.
pub(super) fn ctrl_wheel_up(column: usize, row: usize) -> Vec<u8> {
    format!("\x1b[<80;{column};{row}M").into_bytes()
}

/// A terminal that gives the reads in `keys`, one a call, with the
/// window sizes in `sizes` after each read, and keeps what is written.
struct Fake {
    keys: VecDeque<Vec<u8>>,
    sizes: VecDeque<WindowSize>,
    size: WindowSize,
    out: Vec<u8>,
    /// The time now, which each read moves on by a poll.
    clock: Instant,
    /// How long each read was asked to wait.
    waits: Vec<Duration>,
    /// What had been written and what the time was at each read.
    marks: Vec<(usize, Instant)>,
    /// How long a read that gives keys takes, when not as long as it
    /// was asked to wait.
    typing: Option<Duration>,
    /// Called with the number of each read, counting from 0, before
    /// it gives its keys.
    hook: Option<Box<dyn FnMut(usize)>>,
    /// A terminal that answers: called at each read with its number,
    /// counting from 0, what was written since the last one and the time, it
    /// gives the bytes to read, or `None` when the reader quits.
    answers: Option<Answers>,
    /// The size the window gets with the next read, when `answers` sets one.
    resized: std::rc::Rc<std::cell::Cell<Option<WindowSize>>>,
    /// Called on each flush.
    flushed: Option<Box<dyn FnMut()>>,
    /// Takes, for each frame, how many reads there had been before it.
    reads: Option<std::rc::Rc<std::cell::RefCell<Vec<usize>>>>,
    /// What each frame showed, as the scene meant it.
    seen: Vec<Seen>,
    /// The bytes of decoded pictures the store held after each frame, with
    /// how many reads there had been.
    held: Vec<(usize, u64)>,
    /// What reading mode's copies were after each frame.
    copied: Vec<Copies>,
    /// The reads, counting from 0, after which tmux's hook signals; each is
    /// told once by [`Terminal::moved`].
    moves: VecDeque<usize>,
    /// Set when a signal was told, for a test to answer as tmux would.
    signalled: std::rc::Rc<std::cell::Cell<bool>>,
    /// What the terminal was lent for, in order.
    lent: Vec<Work>,
    /// What comes of each lend; `None` when the terminal does not come back.
    done: Option<Done>,
}

/// What [`Fake::answers`] holds.
type Answers = Box<dyn FnMut(usize, &[u8], Instant) -> Option<Vec<u8>>>;

impl Fake {
    fn new(columns: u16, rows: u16, keys: &[&[u8]]) -> Self {
        Self {
            keys: keys.iter().map(|keys| keys.to_vec()).collect(),
            sizes: VecDeque::new(),
            size: window(columns, rows),
            out: Vec::new(),
            clock: Instant::now(),
            waits: Vec::new(),
            marks: Vec::new(),
            typing: None,
            hook: None,
            answers: None,
            resized: Default::default(),
            flushed: None,
            reads: None,
            seen: Vec::new(),
            held: Vec::new(),
            copied: Vec::new(),
            moves: VecDeque::new(),
            signalled: Default::default(),
            lent: Vec::new(),
            done: Some(Done::Stopped(true)),
        }
    }

    /// As `self`, with tmux's hook signalling after the reads `reads`.
    fn signalling_after(mut self, reads: &[usize]) -> Self {
        self.moves = reads.iter().copied().collect();
        self
    }

    /// The screen each frame showed, as the scene meant it: text, with an
    /// image as a marker, and the styles of the cells. One for each of
    /// [`Fake::frames`].
    fn seen(&self) -> &[Seen] {
        assert_eq!(self.seen.len(), self.frames().len(), "a screen a frame");
        &self.seen
    }

    /// The frames drawn, as text.
    fn frames(&self) -> Vec<String> {
        let out = String::from_utf8(self.out.clone()).unwrap();
        (crate::frontend::sim::frames_in(&out).into_iter())
            .map(str::to_owned)
            .collect()
    }

    /// The synchronized update of each frame, without what was written
    /// after it.
    fn updates(&self) -> Vec<String> {
        (self.frames().iter())
            .map(|frame| frame.split("\x1b[?2026l").next().unwrap_or("").to_owned())
            .collect()
    }

    /// The screen after each frame, a string for each row: the bytes
    /// written to the row since it was last erased, without cursor moves.
    fn screens(&self) -> Vec<Vec<String>> {
        replay(&self.frames())
    }
}

/// Whether `frame` deletes an image before it sends or draws anything.
fn deletes_first(frame: &str) -> bool {
    let delete = frame.find("a=d,d=I");
    let send = frame.find("\x1b_Ga=T,");
    delete.is_some() && delete < send.or(Some(usize::MAX))
}

/// The ids `update` deletes, and those it sends after the first delete.
fn deleted_and_sent(update: &str) -> (Vec<String>, Vec<String>) {
    let ids = |marker: &str, from: &str| -> Vec<String> {
        (from.split(marker).skip(1))
            .filter_map(|rest| {
                let rest = rest.split("i=").nth(1)?;
                Some(rest.chars().take_while(char::is_ascii_digit).collect())
            })
            .collect()
    };
    let first = update.find("a=d,d=I").unwrap_or(update.len());
    let deleted = ids("a=d,d=I", &update[first..]);
    let sent = ids("\x1b_Ga=T,", &update[first..]);
    (deleted, sent)
}

/// The screen after each of `frames`, as [`Fake::screens`] gives them.
fn replay(frames: &[String]) -> Vec<Vec<String>> {
    crate::frontend::sim::screen::replay(frames)
}

/// `screen`'s rows one under the other.
fn screen_text(screen: &[String]) -> String {
    screen.join("\n")
}

/// The text on the top row of `screen`, without styles, trimmed.
fn top_row_of(screen: &[String]) -> String {
    unstyled(&screen[0]).trim().to_owned()
}

/// Whether `screen` shows `line` on its top row, in any style.
fn at_top_of(screen: &[String], line: &str) -> bool {
    let top = unstyled(&screen[0]);
    top.strip_prefix(&format!("  {line}"))
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('\x1b'))
}

/// Row `row`, from 1, of `screen`.
fn screen_row(screen: &[String], row: u16) -> &str {
    &screen[usize::from(row) - 1]
}

/// The rows of `screen` above row `row`, joined.
fn screen_above(screen: &[String], row: u16) -> String {
    screen_text(&screen[..screen.len().min(usize::from(row) - 1)])
}

/// The row of `screen` that shows `text`, counted from 1, of the
/// window's `rows`.
fn screen_row_of(screen: &[String], rows: u16, text: &str) -> Option<u16> {
    (1..rows).find(|&row| {
        screen
            .get(usize::from(row) - 1)
            .is_some_and(|shown| unstyled(shown).contains(text))
    })
}

/// The SGR codes before `text` in the row of `screen` that shows it.
fn screen_row_style(screen: &[String], text: &str) -> Vec<String> {
    style_before(&screen_above(screen, 21), text)
}

fn window(columns: u16, rows: u16) -> WindowSize {
    WindowSize {
        columns,
        rows,
        width: 0,
        height: 0,
    }
}

impl Write for Fake {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.out.extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        if let Some(flushed) = &mut self.flushed {
            flushed();
        }
        Ok(())
    }
}

impl Terminal for Fake {
    fn size(&self) -> Option<WindowSize> {
        Some(self.size)
    }

    fn read(&mut self, timeout: Duration) -> io::Result<Vec<u8>> {
        if let Some(hook) = &mut self.hook {
            hook(self.waits.len());
        }
        if let Some(answers) = &mut self.answers {
            let from = self.marks.last().map_or(0, |(at, _)| *at);
            self.keys.clear();
            self.keys
                .extend(answers(self.waits.len(), &self.out[from..], self.clock));
        }
        self.waits.push(timeout);
        self.marks.push((self.out.len(), self.clock));
        if let Some(size) = self.sizes.pop_front().or(self.resized.take()) {
            self.size = size;
        }
        // Out of keys, the reader quits, with Ctrl+C, which also
        // closes a prompt left open.
        let keys = self.keys.pop_front().unwrap_or_else(|| b"\x03".to_vec());
        self.clock += match self.typing {
            Some(typing) if !keys.is_empty() => typing,
            _ => timeout,
        };
        Ok(keys)
    }

    fn moved(&mut self) -> bool {
        let read = self.waits.len().saturating_sub(1);
        let told = self.moves.front() == Some(&read);
        if told {
            self.moves.pop_front();
            self.signalled.set(true);
        }
        told
    }

    fn now(&self) -> Instant {
        self.clock
    }

    /// Notes the work, and writes [`LENT`] where it would run.
    fn lend(&mut self, work: &Work) -> io::Result<Done> {
        self.lent.push(work.clone());
        self.out.extend_from_slice(LENT.as_bytes());
        self.done
            .ok_or_else(|| io::Error::other("the terminal did not come back"))
    }

    fn drew(&mut self, scene: &Scene<'_>, rows: &dyn Fn(&Line) -> u8) {
        self.seen.push(Seen::of(scene, rows));
        if let Some(reads) = &self.reads {
            reads.borrow_mut().push(self.waits.len());
        }
    }

    fn holds(&mut self, images: &Images, copies: &dyn Fn() -> Copies) {
        let copied = copies();
        let held = crate::session::eviction::total(images, &copied, 0);
        self.held.push((self.waits.len(), held));
        self.copied.push(copied);
    }
}

/// What [`Fake`] writes where the work of a lend would run.
const LENT: &str = "[lent]";

fn numbers(count: usize) -> Document {
    let source: String = (1..=count).map(|n| format!("Line {n}\n\n")).collect();
    crate::typeset::parse::parse(&source)
}

/// The settings of a run with nothing chosen.
fn plain_settings() -> crate::config::Settings {
    let choices = crate::config::choose(
        &Default::default(),
        &crate::config::Environment::default(),
        &crate::config::Config::default(),
    );
    choices.with_theme(crate::typeset::theme::Theme::default())
}

/// Runs the pager on `document`, named `notes.md`, with `inputs` and
/// `options`, on `terminal`, with loads of its own, which are stopped and
/// waited for once it returns.
fn run_document(
    document: &Document,
    inputs: &mut Inputs,
    options: Options<'_>,
    terminal: &mut Fake,
) {
    let mut loads = Loads::inline_builds();
    run_document_in(document, inputs, options, &mut loads, terminal);
    loads.halt();
    loads.wait(crate::images::STOPPING);
}

/// [`run_document`], with the reloads' images loading in `loads`, which are
/// left running for the caller.
fn run_document_in(
    document: &Document,
    inputs: &mut Inputs,
    options: Options<'_>,
    loads: &mut Loads,
    terminal: &mut Fake,
) {
    run(
        Content::Document(document),
        None,
        session_for(&options),
        inputs,
        options,
        loads,
        terminal,
    )
    .unwrap();
}

fn show(document: &Document, terminal: &mut Fake) {
    let mut inputs = Inputs::new(Capabilities::ansi(80));
    run_document(
        document,
        &mut inputs,
        Options::new(SearchCase::Smart),
        terminal,
    );
}

/// The frames drawn for `document` in a window of `columns` × `rows`
/// when the terminal gives `keys`.
fn shown(document: &Document, columns: u16, rows: u16, keys: &[&[u8]]) -> Vec<String> {
    let mut terminal = Fake::new(columns, rows, keys);
    show(document, &mut terminal);
    terminal.frames()
}

/// `document` shown with its lines laid out beforehand from `before`,
/// with `caps`.
fn show_laid_out(document: &Document, before: &Document, caps: Capabilities) -> Vec<String> {
    let mut terminal = Fake::new(40, 6, &[b"q"]);
    let mut inputs = Inputs::new(caps);
    let laid = crate::typeset::driver::laid(Content::Document(before), &inputs);
    let options = Options::new(SearchCase::Smart);
    run(
        Content::Document(document),
        Some(laid),
        Session::new(["notes.md"]),
        &mut inputs,
        options,
        &mut Loads::new(),
        &mut terminal,
    )
    .unwrap();
    terminal.frames()
}

/// What the pager gets when it asks for the document again: the
/// outcomes in `then`, one a call, and how many times it asked; and
/// when it looks at the file, what `changes` says, one a call, and
/// unchanged after them: a look as the file had when it was last
/// read, another look, or a file that is gone.
struct Then {
    then: VecDeque<Reloaded>,
    asked: usize,
    changes: VecDeque<Change>,
    /// How the file looks, as `Unchanged` looks.
    read: Look,
    /// What it says to a look at a file, one a call, for a path that has
    /// some left, once it has opened as many files as the first number
    /// says; before `changes` and what is unchanged.
    changes_of: std::collections::HashMap<PathBuf, (usize, VecDeque<Change>)>,
    /// The look that was last given, which the next reload gives as how the
    /// file looked when it was read.
    looked: Look,
    /// The jobs it was given to read again, one a reload.
    jobs: Vec<Reread>,
    /// What it answers when a file is opened, one for each.
    opens: VecDeque<Reloaded>,
    /// The files it was asked to open, with the number of the document.
    opened: Vec<(PathBuf, usize)>,
    /// The files it was asked to look at, in order.
    looked_at: Vec<PathBuf>,
    /// The documents it was told are closed.
    forgotten: Vec<usize>,
    /// What it answers later to a reread it answered with
    /// [`Reloaded::Pending`], one for each: the number of polls of the answer
    /// that pass before it has come, and the outcome.
    later: VecDeque<(usize, Reloaded)>,
    /// The answer that waits now: the polls left and the outcome.
    waiting: Option<(usize, Reloaded)>,
    /// How the file looked when an answer given later read it, if not as
    /// it looked at the last look.
    answer_read: Option<Look>,
    /// How many answers it has given.
    answers: usize,
}

impl Then {
    fn new(then: impl IntoIterator<Item = Reloaded>) -> Self {
        Self {
            then: then.into_iter().collect(),
            asked: 0,
            changes: VecDeque::new(),
            changes_of: Default::default(),
            read: READ,
            looked: READ,
            jobs: Vec::new(),
            opens: VecDeque::new(),
            opened: Vec::new(),
            looked_at: Vec::new(),
            forgotten: Vec::new(),
            later: VecDeque::new(),
            waiting: None,
            answer_read: None,
            answers: 0,
        }
    }

    /// As `self`, answering `later` to the rereads it answered with
    /// [`Reloaded::Pending`], one each.
    fn answering_later(self, later: impl IntoIterator<Item = (usize, Reloaded)>) -> Self {
        Self {
            later: later.into_iter().collect(),
            ..self
        }
    }

    /// As `self`, with the answers given later read from a file that looked
    /// as `read`.
    fn answering_as(self, read: Look) -> Self {
        Self {
            answer_read: Some(read),
            ..self
        }
    }

    /// As `self`, answering `opens` when a file is opened.
    fn opening(self, opens: impl IntoIterator<Item = Reloaded>) -> Self {
        Self {
            opens: opens.into_iter().collect(),
            ..self
        }
    }

    /// As `self`, answering `changes` to looks at the file `path`, from the
    /// time `opens` files have been opened.
    fn changing_at(
        mut self,
        path: &str,
        opens: usize,
        changes: impl IntoIterator<Item = Change>,
    ) -> Self {
        let changes = (opens, changes.into_iter().collect());
        self.changes_of.insert(PathBuf::from(path), changes);
        self
    }

    /// As [`Then::new`], answering `changes` when asked whether the
    /// document changed.
    fn changing(
        then: impl IntoIterator<Item = Reloaded>,
        changes: impl IntoIterator<Item = Change>,
    ) -> Self {
        Self {
            changes: changes.into_iter().collect(),
            ..Self::new(then)
        }
    }
}

impl SourceFiles for Then {
    fn reread(
        &mut self,
        job: &Reread,
        _: Option<&crate::typeset::model::Document>,
        _: &mut Images,
        _: &mut Loads,
        _: &Capabilities,
    ) -> (Option<Look>, Reloaded) {
        self.asked += 1;
        self.jobs.push(job.clone());
        let outcome = self.then.pop_front().expect("an outcome for each reload");
        // A reread asked for gives way to the one before it that waits.
        self.waiting = match outcome {
            Reloaded::Pending => self.later.pop_front(),
            _ => None,
        };
        self.read = self.looked;
        (Some(self.read), outcome)
    }

    fn answer_came(&mut self, _: &mut Loads) -> bool {
        match &mut self.waiting {
            Some((0, _)) => true,
            Some((polls, _)) => {
                *polls -= 1;
                false
            }
            None => false,
        }
    }

    fn answered(
        &mut self,
        job: &Reread,
        _: Option<&crate::typeset::model::Document>,
        _: &mut Images,
        _: &mut Loads,
        _: &Capabilities,
    ) -> (Option<Look>, Reloaded) {
        self.answers += 1;
        self.jobs.push(job.clone());
        let (_, outcome) = self.waiting.take().expect("an answer that came");
        self.read = self.answer_read.unwrap_or(self.looked);
        (Some(self.read), outcome)
    }

    fn open(
        &mut self,
        path: &Path,
        _: Input,
        document: usize,
        _: &mut Images,
        _: &mut Loads,
        _: &Capabilities,
    ) -> (Option<Look>, Reloaded) {
        self.opened.push((path.to_path_buf(), document));
        let outcome = self.opens.pop_front().expect("an outcome for each open");
        (Some(self.read), outcome)
    }

    fn forget(&mut self, document: usize) {
        self.forgotten.push(document);
    }

    fn look(&mut self, path: &Path) -> Result<Look, String> {
        self.looked_at.push(path.to_path_buf());
        let opened = self.opened.len();
        let of_path = (self.changes_of.get_mut(path))
            .filter(|(opens, _)| opened >= *opens)
            .and_then(|(_, changes)| changes.pop_front());
        let look = match of_path
            .or_else(|| self.changes.pop_front())
            .unwrap_or(Change::Unchanged)
        {
            Change::Unchanged => Ok(self.read),
            Change::Changed(look) => Ok(look),
            Change::Gone(why) => Err(why),
        };
        self.looked = look.clone().unwrap_or(self.looked);
        look
    }
}

#[test]
fn a_then_opens_what_it_is_asked_to_and_says_which_files_in_order() {
    let mut then = Then::new([]).opening([
        Reloaded::Document(rows(2)),
        Reloaded::Failed("gone".to_owned()),
    ]);
    let (mut images, mut loads) = (Images::new(), Loads::new());
    let caps = Capabilities::ansi(80);
    let mut open = |path: &str, document| {
        then.open(
            Path::new(path),
            Input::Markdown,
            document,
            &mut images,
            &mut loads,
            &caps,
        )
        .1
    };
    assert!(matches!(open("a/b.md", 1), Reloaded::Document(_)));
    assert!(matches!(open("c.md", 2), Reloaded::Failed(why) if why == "gone"));
    let expected = [(PathBuf::from("a/b.md"), 1), (PathBuf::from("c.md"), 2)];
    assert_eq!(then.opened, expected);
}

/// The background of the SGR codes `codes`, as `r;g;b`.
fn background(codes: &[String]) -> Option<String> {
    let at = codes
        .windows(2)
        .position(|pair| pair[0] == "48" && pair[1] == "2")?;
    Some(codes[at + 2..at + 5].join(";"))
}

/// As [`show_reloading`], on a terminal with `caps`, with `empty`
/// polls without keys after `reads`.
fn reloading_with(
    caps: Capabilities,
    document: &Document,
    then: &mut Then,
    reads: &[&[u8]],
    empty: usize,
) -> Vec<String> {
    reloading_in(6, caps, document, then, reads, empty).frames()
}

/// As [`reloading_with`], in a window of 60 × `rows`, giving the
/// terminal after the reader quit.
fn reloading_in(
    rows: u16,
    caps: Capabilities,
    document: &Document,
    then: &mut Then,
    reads: &[&[u8]],
    empty: usize,
) -> Fake {
    let mut reads = reads.to_vec();
    reads.extend(std::iter::repeat_n(b"".as_slice(), empty));
    let mut terminal = Fake::new(60, rows, &reads);
    let mut inputs = Inputs::new(caps);
    run_document(
        document,
        &mut inputs,
        Options {
            files: Some(then),
            ..Options::new(SearchCase::Smart)
        },
        &mut terminal,
    );
    terminal
}

fn rows(count: usize) -> Document {
    let source: String = (1..=count).map(|n| format!("Row {n}\n\n")).collect();
    crate::typeset::parse::parse(&source)
}

/// The status line of `frame`, on row `row`.
fn status_row(frame: &str, row: u16) -> String {
    let at = format!("\x1b[{row};1H");
    frame[frame.find(&at).unwrap()..].to_owned()
}

/// Whether `frame` shows `line` on its top row, in any style.
fn at_top(frame: &str, line: &str) -> bool {
    unstyled(frame).contains(&format!("\x1b[1;1H  {line}\x1b"))
}

/// `frame` without its SGR sequences.
fn unstyled(frame: &str) -> String {
    let mut rest = frame;
    let mut kept = String::new();
    while let Some(at) = rest.find("\x1b[") {
        kept.push_str(&rest[..at]);
        let after = &rest[at + 2..];
        let parameters = after
            .find(|c: char| !c.is_ascii_digit() && c != ';' && c != ':')
            .unwrap_or(after.len());
        if after[parameters..].starts_with('m') {
            rest = &after[parameters + 1..];
        } else {
            kept.push_str("\x1b[");
            rest = after;
        }
    }
    kept.push_str(rest);
    kept
}

/// The codes of the last SGR sequence before `text` in `frame`; none
/// when there is none.
fn style_before(frame: &str, text: &str) -> Vec<String> {
    let at = frame
        .find(text)
        .unwrap_or_else(|| panic!("{text:?} in {frame:?}"));
    let Some(start) = frame[..at].rfind("\x1b[0") else {
        return Vec::new();
    };
    let start = start + 2;
    let end = start + frame[start..].find('m').unwrap();
    frame[start..end].split(';').map(str::to_owned).collect()
}

/// `frame` without its status line on row `row`.
fn document_part(frame: &str, row: u16) -> &str {
    &frame[..frame.find(&format!("\x1b[{row};1H")).unwrap()]
}

/// The pixels of the image the tests of images show: a square of
/// 20 pixels in `rgba`.
fn square(rgba: [u8; 4]) -> crate::images::Source {
    crate::images::Source::Raster((image::RgbaImage::from_pixel(20, 20, image::Rgba(rgba))).into())
}

/// A document that shows the image `square.png`, and inputs for kitty
/// with its pixels in `rgba`.
fn pictured(rgba: [u8; 4]) -> (Document, Inputs) {
    let document = crate::typeset::parse::parse("Above\n\n![a square](square.png)\n\nBelow\n");
    let mut inputs = Inputs::new(Capabilities::kitty(80));
    inputs.images.insert("square.png", Ok(square(rgba)));
    (document, inputs)
}

/// The ids of the images `out` sends, in order, whether as RGB (`f=24`,
/// for an opaque still) or as RGBA.
fn sent_ids(out: &str) -> Vec<u32> {
    ids_after(
        &out.replace(",f=24,", ",f=32,"),
        "\x1b_Ga=T,U=1,q=2,f=32,o=z,i=",
    )
}

/// The ids of the bands `out` sends, in order.
fn band_ids(out: &str) -> Vec<u32> {
    ids_after(out, "\x1b_Ga=t,q=2,f=32,o=z,i=")
}

/// The ids of the images `out` deletes, in order.
fn deleted_ids(out: &str) -> Vec<u32> {
    ids_after(out, "\x1b_Ga=d,d=I,i=")
}

fn ids_after(out: &str, prefix: &str) -> Vec<u32> {
    (out.split(prefix).skip(1))
        .map(|rest| {
            let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
            digits.parse().unwrap()
        })
        .collect()
}

/// `out` before and after the end of its last frame, where the pager
/// quits.
fn until_quit(out: &str) -> (&str, &str) {
    let end = out.rfind("\x1b[?2026l").unwrap();
    out.split_at(end)
}

fn sorted(mut ids: Vec<u32>) -> Vec<u32> {
    ids.sort_unstable();
    ids.dedup();
    ids
}

/// The terminal colours of the fade tests: grey text on black, with
/// black and yellow in the palette.
fn known_colours() -> Capabilities {
    let mut caps = Capabilities::ansi(80);
    caps.colours = Depth::True;
    caps.foreground = Some(Color::Rgb(200, 200, 200));
    caps.background = Some(Color::Rgb(0, 0, 0));
    caps.palette[0] = Some(Color::Rgb(0, 0, 0));
    caps.palette[3] = Some(Color::Rgb(200, 200, 0));
    caps
}

/// The frames drawn on a terminal with `caps` for `reads`, then
/// `empty` polls without keys.
fn frames_with(caps: Capabilities, reads: &[&[u8]], empty: usize) -> Vec<String> {
    frames_of(&numbers(30), Inputs::new(caps), reads, empty)
}

/// The frames drawn for `document` with `inputs` for `reads`, then
/// `empty` polls without keys.
fn frames_of(
    document: &Document,
    mut inputs: Inputs,
    reads: &[&[u8]],
    empty: usize,
) -> Vec<String> {
    let mut reads = reads.to_vec();
    reads.extend(std::iter::repeat_n(b"".as_slice(), empty));
    let mut terminal = Fake::new(60, 6, &reads);
    run_document(
        document,
        &mut inputs,
        Options::new(SearchCase::Smart),
        &mut terminal,
    );
    terminal.frames()
}

#[test]
fn screens_keep_the_rows_a_frame_does_not_write() {
    let mut fake = Fake::new(10, 3, &[]);
    fake.out = concat!(
        "\x1b[?2026h\x1b[0m\x1b[H\x1b[2J\x1b[1;1Ha\x1b[2;1Hb\x1b[?2026l",
        "\x1b[?2026h\x1b_Ga=d,d=I,i=7,q=2\x1b\\\x1b[2;1H\x1b[2K\x1b[2;1Hc\x1b[2;4Hd\x1b[?2026l",
    )
    .as_bytes()
    .to_vec();
    assert_eq!(fake.screens(), [vec!["a", "b"], vec!["a", "cd"]]);
}
