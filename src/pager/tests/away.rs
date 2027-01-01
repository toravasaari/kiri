//! Asking kitty about images behind tmux: only while tmux says that the
//! answer would reach kiri, and again when none came. [`Tmux`] stands for
//! tmux and the kitty behind it, and answers what kiri asks.

use std::cell::{Cell, RefCell};
use std::collections::{HashSet, VecDeque};
use std::rc::Rc;

use super::images::{CHECK, answer, before_quitting};
use super::*;
use crate::typeset::caps::{Carrier, PanePlace, PaneView};

/// What happens before a read.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Event {
    /// The reader types in kiri's pane, when it gets keys.
    Key(&'static [u8]),
    /// The reader types, and the key comes before the answers of its read.
    KeyFirst(&'static [u8]),
    /// The reader turns the wheel over kiri's pane, active or not.
    Wheel,
    /// A pane beside kiri's is made the active one, as a split does.
    Beside,
    /// Kiri's pane is the active one again.
    Back,
    /// The window of kiri's pane gets so many columns, as with a split.
    Columns(u16),
    /// kitty's font changes, which gives the pane other columns too, but
    /// tells kiri nothing of the cells.
    Font((u16, u16)),
    /// The client shows another window of tmux, or kiri's again.
    Elsewhere(bool),
    /// Copy mode starts or ends in kiri's pane.
    Copy(bool),
    /// A popup opens over the window, or closes.
    Popup(bool),
    /// tmux swallows what kiri asks, as under its command prompt, or no
    /// longer.
    Swallows(bool),
    /// tmux does not answer when asked about the pane, or does again.
    Hangs(bool),
    /// What kitty answers kiri is read only once this ends.
    Delays(bool),
    /// The answers that are not read yet are typed elsewhere after all, as
    /// when the pane changes between a question and its answer.
    Strays,
    /// The file is saved with another picture in it.
    Save,
}

/// A question that reached kitty or was swallowed.
#[derive(Debug, Clone, Copy)]
pub(super) struct Asked {
    pub(super) image: u32,
    /// When, in milliseconds from the start.
    pub(super) at: u128,
    /// Whether the answer would reach kiri's pane.
    pub(super) reaches: bool,
    /// Whether kiri had deleted the image.
    pub(super) deleted: bool,
}

/// How kiri runs in tmux.
#[derive(Debug, Clone, Copy)]
pub(super) struct Setup {
    /// Whether tmux reports the focus of panes, `focus-events`. It reports
    /// that of a popup with it off too.
    pub(super) focus_events: bool,
    /// Whether a GIF that kiri plays itself is beside the picture.
    pub(super) gif: bool,
    /// Whether kiri has a pane to ask tmux about, which it has not in a
    /// popup.
    pub(super) pane: bool,
    /// Whether tmux knows the pixels of kitty's cells.
    pub(super) knows_cells: bool,
}

impl Default for Setup {
    fn default() -> Self {
        Self {
            focus_events: true,
            gif: false,
            pane: true,
            knows_cells: true,
        }
    }
}

/// tmux with kiri's pane in it, and kitty behind it.
pub(super) struct Tmux {
    setup: Setup,
    active: bool,
    elsewhere: bool,
    copy: bool,
    popup: bool,
    swallows: bool,
    hangs: bool,
    delays: bool,
    /// kitty's answers that are not read yet.
    delayed: Vec<u8>,
    /// The images kitty holds.
    pub(super) holds: HashSet<u32>,
    deleted: HashSet<u32>,
    pub(super) asked: Vec<Asked>,
    /// The pixels of kitty's cells.
    pub(super) font: (u16, u16),
    /// The questions to kitty about its cells: whether each answer would
    /// reach kiri's pane.
    pub(super) asked_cells: Vec<bool>,
    /// When each was asked, in milliseconds from the start.
    pub(super) asked_cells_at: Vec<u128>,
    /// The pixels of the cells kiri had in use as it quit.
    pub(super) used: Option<(u16, u16)>,
    /// How many answers were typed into the pane beside kiri's or the popup.
    pub(super) beside: usize,
    /// How many times tmux was asked about the pane.
    pub(super) calls: usize,
    /// What the next read gives.
    coming: Vec<u8>,
    start: Option<Instant>,
    resized: Rc<Cell<Option<WindowSize>>>,
    /// The colour of the picture in the file.
    saved: Rc<Cell<u8>>,
}

impl Tmux {
    /// Whether what is typed or answered now reaches kiri.
    fn reaches(&self) -> bool {
        self.active && !self.elsewhere && !self.copy && !self.popup
    }

    /// What tmux says of kiri's pane.
    fn view(&mut self) -> Option<PaneView> {
        self.calls += 1;
        (!self.hangs).then(|| PaneView {
            active: self.active && !self.elsewhere && !self.copy,
            cells: self.setup.knows_cells.then_some(self.font),
            ..PanePlace { row: 1, column: 1 }.into()
        })
    }

    fn report(&mut self, focus_in: bool) {
        (self.coming).extend_from_slice(if focus_in { b"\x1b[I" } else { b"\x1b[O" });
    }

    /// kitty answers kiri, which reads it now or later.
    fn answers(&mut self, answer: &[u8]) {
        match self.delays {
            true => self.delayed.extend_from_slice(answer),
            false => self.coming.extend_from_slice(answer),
        }
    }

    pub(super) fn happens(&mut self, event: Event) {
        match event {
            Event::Key(key) if self.reaches() => self.coming.extend_from_slice(key),
            Event::KeyFirst(key) if self.reaches() => {
                self.coming.splice(..0, key.iter().copied());
            }
            Event::Wheel if !self.elsewhere && !self.popup && !self.copy => {
                self.coming.extend_from_slice(b"\x1b[<65;5;5M");
            }
            Event::Key(_) | Event::KeyFirst(_) | Event::Wheel => {}
            Event::Beside | Event::Back => {
                let back = event == Event::Back;
                // No focus leaves a pane that does not have it.
                let has = !self.elsewhere && !self.popup;
                if self.active != back && self.setup.focus_events && has {
                    self.report(back);
                }
                self.active = back;
            }
            Event::Elsewhere(on) => {
                let has = self.active && !self.popup;
                if self.elsewhere != on && self.setup.focus_events && has {
                    self.report(!on);
                }
                self.elsewhere = on;
            }
            Event::Columns(columns) => self.resized.set(Some(guessed(columns))),
            Event::Font(cell) => {
                self.font = cell;
                let size = guessed(600 / cell.0);
                // tmux guesses anew too, and wrong.
                self.resized.set(Some(WindowSize {
                    height: size.height * 2,
                    ..size
                }));
            }
            Event::Copy(on) => self.copy = on,
            Event::Popup(on) => {
                if self.popup != on && self.active && !self.elsewhere {
                    self.report(!on);
                }
                self.popup = on;
            }
            Event::Swallows(on) => self.swallows = on,
            Event::Hangs(on) => self.hangs = on,
            Event::Delays(on) => {
                self.delays = on;
                if !on {
                    let delayed = std::mem::take(&mut self.delayed);
                    self.answers(&delayed);
                }
            }
            Event::Strays => self.delayed.clear(),
            Event::Save => self.saved.set(self.saved.get() + 1),
        }
    }

    /// Takes what kiri wrote by `now`, in its order.
    fn takes(&mut self, written: &[u8], now: Instant) {
        let at = now.duration_since(*self.start.get_or_insert(now));
        let written = String::from_utf8_lossy(written);
        // tmux itself answers where the cursor is, to the pane that asked.
        for _ in written.matches("\x1b[6n") {
            self.coming.extend_from_slice(b"\x1b[1;1R");
        }
        // tmux passes nothing of a pane in copy mode, or in a window that is
        // not shown, to the terminal.
        let passes = !self.elsewhere && !self.copy && !self.swallows;
        for _ in written.matches("\x1b[16t") {
            let reaches = self.reaches();
            self.asked_cells.push(reaches);
            self.asked_cells_at.push(at.as_millis());
            if passes && reaches {
                let (width, height) = self.font;
                self.answers(format!("\x1b[6;{height};{width}t").as_bytes());
            } else if passes {
                self.beside += 1;
            }
        }
        for command in written.split("\x1b_G").skip(1) {
            let keys = command.split([';', '\x1b']).next().unwrap();
            let id = (keys.split(',').find_map(|key| key.strip_prefix("i=")))
                .and_then(|id| id.parse::<u32>().ok());
            let Some(image) = id else { continue };
            if keys.starts_with("a=T,") {
                self.deleted.remove(&image);
                if passes {
                    self.holds.insert(image);
                }
            } else if keys.starts_with("a=d,d=I,") {
                self.deleted.insert(image);
                if passes {
                    self.holds.remove(&image);
                }
            } else if keys.starts_with(&CHECK[3..CHECK.len() - 3]) {
                let reaches = self.reaches();
                self.asked.push(Asked {
                    image,
                    at: at.as_millis(),
                    reaches,
                    deleted: self.deleted.contains(&image),
                });
                if !passes {
                    continue;
                }
                if reaches {
                    let held = self.holds.contains(&image);
                    self.answers(&answer(image, held));
                } else {
                    self.beside += 1;
                }
            }
        }
    }
}

/// The window of kiri's pane with so many `columns`, in pixels as tmux guesses
/// them for a terminal that does not tell.
fn guessed(columns: u16) -> WindowSize {
    WindowSize {
        columns,
        rows: 12,
        width: columns * 16,
        height: 12 * 32,
    }
}

/// The file `notes.md`, whose picture is of the colour saved last.
struct Saved {
    document: Document,
    colour: Rc<Cell<u8>>,
}

fn colour(n: u8) -> [u8; 4] {
    [n.wrapping_mul(40), 255 - n, 90, 255]
}

impl SourceFiles for Saved {
    fn reread(
        &mut self,
        _: &Reread,
        _: Option<&crate::typeset::model::Document>,
        images: &mut Images,
        _: &mut Loads,
        _: &Capabilities,
    ) -> (Option<Look>, Reloaded) {
        let colour = colour(self.colour.get());
        images.insert("square.png", Ok(square(colour)));
        let look = self.look(Path::new("notes.md")).ok();
        (look, Reloaded::Document(self.document.clone()))
    }

    fn look(&mut self, _: &Path) -> Result<Look, String> {
        Ok(Look {
            modified: None,
            length: u64::from(self.colour.get()),
        })
    }
}

/// kiri following a file with a picture, `square.png`, in a pane of tmux with
/// `focus_events` on or not, for `reads` reads: each of `events` happens
/// before the read of its number. A GIF that kiri plays itself is beside the
/// picture when `gif`.
pub(super) fn run_in_tmux(
    focus_events: bool,
    gif: bool,
    reads: usize,
    events: &[(usize, Event)],
) -> (Tmux, Fake) {
    let setup = Setup {
        focus_events,
        gif,
        ..Setup::default()
    };
    run_with(setup, reads, events)
}

/// [`run_in_tmux`] with `setup`.
pub(super) fn run_with(setup: Setup, reads: usize, events: &[(usize, Event)]) -> (Tmux, Fake) {
    let Setup { gif, pane, .. } = setup;
    let source = match gif {
        true => "![an animation](anim.gif)\n\n![a](square.png)\n",
        false => "Above\n\n![a](square.png)\n\nBelow\n",
    };
    let document = crate::typeset::parse::parse(source);
    let (_, mut inputs) = match gif {
        true => super::animations::ghostty_animated(),
        false => pictured(colour(0)),
    };
    inputs.images.insert("square.png", Ok(square(colour(0))));
    inputs.caps.carrier = Carrier::tmux();
    inputs.caps.cell_pixels = Some((10, 20));
    let mut terminal = Fake::new(60, 12, &[]);
    terminal.size = guessed(60);
    let saved = Rc::new(Cell::new(0));
    let tmux = Rc::new(RefCell::new(Tmux {
        setup,
        active: true,
        elsewhere: false,
        copy: false,
        popup: false,
        swallows: false,
        hangs: false,
        delays: false,
        delayed: Vec::new(),
        holds: HashSet::new(),
        deleted: HashSet::new(),
        asked: Vec::new(),
        font: (10, 20),
        asked_cells: Vec::new(),
        asked_cells_at: Vec::new(),
        used: None,
        resized: Rc::clone(&terminal.resized),
        beside: 0,
        calls: 0,
        coming: Vec::new(),
        start: None,
        saved: Rc::clone(&saved),
    }));
    let mut events: VecDeque<(usize, Event)> = events.iter().copied().collect();
    let world = Rc::clone(&tmux);
    terminal.answers = Some(Box::new(move |read, written, now| {
        let mut tmux = world.borrow_mut();
        tmux.takes(written, now);
        while let Some((_, event)) = events.pop_front_if(|(at, _)| *at <= read) {
            tmux.happens(event);
        }
        (read < reads).then(|| std::mem::take(&mut tmux.coming))
    }));
    let mut files = Saved {
        document: document.clone(),
        colour: saved,
    };
    let options = Options {
        pager: PagerSettings {
            follow: settings::Follow::On,
            ..PagerSettings::new(SearchCase::Smart)
        },
        files: Some(&mut files),
        place: pane.then(|| {
            Box::new(|soon: bool| {
                assert!(soon, "the pager does not stand still for it");
                tmux.borrow_mut().view()
            }) as PaneAsk
        }),
        ..Options::new(SearchCase::Smart)
    };
    run_document(&document, &mut inputs, options, &mut terminal);
    terminal.answers = None;
    let tmux = Rc::into_inner(tmux).expect("the pager is done");
    let mut tmux = tmux.into_inner();
    tmux.used = inputs.caps.cell_pixels;
    (tmux, terminal)
}

/// The images asked about, in order.
fn asked(tmux: &Tmux) -> Vec<u32> {
    tmux.asked.iter().map(|asked| asked.image).collect()
}

/// The images the run sent.
fn sent(terminal: &Fake) -> Vec<u32> {
    sent_ids(&String::from_utf8_lossy(&terminal.out))
}

#[test]
fn an_image_is_asked_about_once_at_rest_when_the_pane_is_active() {
    let (tmux, terminal) = run_in_tmux(true, false, 90, &[]);
    assert_eq!(asked(&tmux), sent(&terminal));
    assert_eq!(asked(&tmux).len(), 1);
    // One look at the pane for it, and none once nothing waits.
    assert_eq!(tmux.calls, 1);
}

#[test]
fn nothing_is_asked_after_a_split_or_a_save_until_the_pane_is_active_again() {
    for focus_events in [true, false] {
        // The split comes before the reader has rested, and the save, which
        // sends another picture, while the pane beside is active.
        let away = [(1, Event::Beside), (10, Event::Save)];
        let (tmux, terminal) = run_in_tmux(focus_events, false, 90, &away);
        assert_eq!(sent(&terminal).len(), 2, "{focus_events}");
        assert_eq!(asked(&tmux), [0; 0], "{focus_events}");
        assert_eq!(tmux.beside, 0, "{focus_events}");
        // Back in the pane, with a key where no focus is reported.
        let back = [&away[..], &[(20, Event::Back), (21, Event::Key(b"x"))]].concat();
        let (tmux, terminal) = run_in_tmux(focus_events, false, 90, &back);
        let shown = *sent(&terminal).last().unwrap();
        assert!(asked(&tmux).contains(&shown), "{focus_events}");
        assert!((tmux.asked.iter()).all(|asked| asked.reaches && !asked.deleted));
        assert!(tmux.holds.contains(&shown) || tmux.deleted.contains(&shown));
    }
}

#[test]
fn a_picture_replaced_while_the_pane_beside_is_active_goes_without_a_question_to_kitty() {
    let away = [(1, Event::Beside), (10, Event::Save)];
    let (tmux, terminal) = run_in_tmux(false, false, 40, &away);
    let [old, new] = sent(&terminal)[..] else {
        panic!("two pictures: {:?}", sent(&terminal))
    };
    let out = before_quitting(&terminal);
    assert_eq!(deleted_ids(&out), [old]);
    assert_eq!(asked(&tmux), [0; 0]);
    // Not in the update that shows the new one: tmux passes the delete on at
    // once and draws the cells of the update only after it.
    let shown = out.find(&format!("i={new},")).unwrap();
    let ended = shown + out[shown..].find("\x1b[?2026l").unwrap();
    assert!(out.find("\x1b_Ga=d,d=I,").unwrap() > ended, "{out:?}");
}

#[test]
fn a_picture_replaced_while_tmux_passes_nothing_on_is_deleted_again_once_it_does() {
    // tmux answers where the cursor is in copy mode too, and drops the delete.
    let copy = [(8, Event::Copy(true)), (10, Event::Save)];
    let (tmux, terminal) = run_in_tmux(true, false, 15, &copy);
    let old = sent(&terminal)[0];
    assert!(tmux.holds.contains(&old), "the delete was dropped");
    let back = [
        &copy[..],
        &[(20, Event::Copy(false)), (21, Event::Key(b"x"))],
    ]
    .concat();
    let (tmux, terminal) = run_in_tmux(true, false, 60, &back);
    let out = before_quitting(&terminal);
    assert_eq!(deleted_ids(&out), [old, old]);
    assert!(!tmux.holds.contains(&old));
    assert!(tmux.holds.contains(sent(&terminal).last().unwrap()));
}

#[test]
fn nothing_is_asked_in_copy_mode() {
    // No focus is reported as it starts and ends.
    let copy = [(1, Event::Copy(true)), (10, Event::Copy(false))];
    let (tmux, _) = run_in_tmux(true, false, 9, &copy);
    assert_eq!(asked(&tmux), [0; 0]);
    let typed = [&copy[..], &[(12, Event::Key(b"x"))]].concat();
    let (tmux, _) = run_in_tmux(true, false, 40, &typed);
    assert_eq!(tmux.asked.len(), 1);
    assert!(tmux.asked[0].reaches);
}

#[test]
fn nothing_is_asked_under_a_popup_and_tmux_is_not_either_as_it_calls_the_pane_active() {
    let popup = [(1, Event::Popup(true)), (10, Event::Save)];
    let (tmux, _) = run_in_tmux(false, false, 60, &popup);
    assert_eq!((asked(&tmux).len(), tmux.beside, tmux.calls), (0, 0, 0));
    let closed = [&popup[..], &[(20, Event::Popup(false))]].concat();
    let (tmux, _) = run_in_tmux(false, false, 60, &closed);
    assert!(!tmux.asked.is_empty());
    assert_eq!(tmux.beside, 0);
}

#[test]
fn a_key_ends_a_focus_that_never_comes_back() {
    // The popup picked another pane, so that it leaves kiri's without the
    // focus, and without `focus-events` nothing tells of the return.
    let events = [
        (1, Event::Popup(true)),
        (5, Event::Beside),
        (6, Event::Popup(false)),
        (10, Event::Back),
    ];
    let (tmux, _) = run_in_tmux(false, false, 40, &events);
    assert_eq!(asked(&tmux), [0; 0]);
    let typed = [&events[..], &[(20, Event::Key(b"x"))]].concat();
    let (tmux, _) = run_in_tmux(false, false, 40, &typed);
    assert_eq!(tmux.asked.len(), 1);
}

#[test]
fn a_question_nobody_answers_is_asked_three_times_and_again_after_a_key() {
    let swallowed = [(0, Event::Swallows(true))];
    let (tmux, _) = run_in_tmux(true, false, 400, &swallowed);
    let times: Vec<u128> = tmux.asked.iter().map(|asked| asked.at).collect();
    assert_eq!(times.len(), 3, "{times:?}");
    // Each waits for the answer for 5 s.
    assert!(
        times.windows(2).all(|two| two[1] - two[0] > 5000),
        "{times:?}"
    );
    assert!(times[2] < 12_000, "{times:?}");
    let typed = [
        swallowed[0],
        (250, Event::Swallows(false)),
        (300, Event::Key(b"x")),
    ];
    let (tmux, _) = run_in_tmux(true, false, 400, &typed);
    assert_eq!(tmux.asked.len(), 4);
}

#[test]
fn a_focus_that_comes_back_gives_three_more_questions() {
    let events = [
        (0, Event::Swallows(true)),
        (200, Event::Beside),
        (210, Event::Back),
    ];
    let (tmux, _) = run_in_tmux(true, false, 199, &events);
    assert_eq!(tmux.asked.len(), 3);
    let (tmux, _) = run_in_tmux(true, false, 400, &events);
    assert_eq!(tmux.asked.len(), 6);
}

#[test]
fn a_focus_that_goes_in_the_read_of_a_key_that_ends_the_layout_is_known() {
    // A popup, which tmux does not tell about when asked of the pane.
    let events = [(1, Event::Key(b"W")), (1, Event::Popup(true))];
    let (tmux, _) = run_in_tmux(true, false, 60, &events);
    assert_eq!((asked(&tmux).len(), tmux.beside), (0, 0));
}

#[test]
fn the_wheel_does_not_tell_that_the_reader_is_back() {
    // It reaches a pane that is not the active one.
    let events = [(1, Event::Beside), (20, Event::Wheel)];
    let (tmux, _) = run_in_tmux(true, false, 60, &events);
    assert_eq!((asked(&tmux).len(), tmux.calls), (0, 0));
}

#[test]
fn without_a_pane_to_ask_about_the_focus_alone_decides() {
    // As kiri in a popup of its own.
    let setup = Setup {
        pane: false,
        ..Setup::default()
    };
    let (tmux, _) = run_with(setup, 60, &[]);
    assert_eq!((tmux.asked.len(), tmux.calls), (1, 0));
    let away = [(1, Event::Popup(true))];
    let (tmux, _) = run_with(setup, 60, &away);
    assert_eq!(tmux.asked.len(), 0);
}

#[test]
fn answers_that_went_to_another_pane_are_asked_for_again() {
    // The pane changes between the questions and their answers.
    let setup = Setup {
        knows_cells: false,
        ..Setup::default()
    };
    let events = [
        (0, Event::Delays(true)),
        (1, Event::Font((12, 24))),
        (8, Event::Strays),
        (8, Event::Delays(false)),
    ];
    let (tmux, _) = run_with(setup, 90, &events);
    // The picture, and then the one for the cells that were answered.
    let [first, again, other] = asked(&tmux)[..] else {
        panic!("three questions: {:?}", tmux.asked)
    };
    assert!(first == again && first != other, "{:?}", tmux.asked);
    assert_eq!(tmux.asked_cells, [true, true]);
    assert_eq!(tmux.used, Some((12, 24)));
}

#[test]
fn a_gif_that_sends_at_each_frame_does_not_put_off_the_question_or_repeat_it_for_the_stills() {
    let (tmux, terminal) = run_in_tmux(true, true, 90, &[(0, Event::Key(b"\tp"))]);
    let stills = sent(&terminal);
    assert!(stills.len() > 3, "the frames were sent: {stills:?}");
    // The first question goes out while the frames come.
    assert!(tmux.asked[0].at <= 500, "{:?}", tmux.asked);
    let once: HashSet<u32> = asked(&tmux).into_iter().collect();
    assert_eq!(once.len(), tmux.asked.len(), "{:?}", tmux.asked);
}

#[test]
fn a_tmux_that_hangs_is_asked_again_only_when_something_happens() {
    let hangs = [(0, Event::Hangs(true))];
    let (tmux, _) = run_in_tmux(true, false, 90, &hangs);
    assert_eq!((asked(&tmux).len(), tmux.calls), (0, 1));
    let typed = [hangs[0], (20, Event::Hangs(false)), (21, Event::Key(b"x"))];
    let (tmux, _) = run_in_tmux(true, false, 90, &typed);
    assert_eq!((tmux.asked.len(), tmux.calls), (1, 2));
}

/// A split beside kiri's pane, which is then not the active one.
const SPLIT: [(usize, Event); 2] = [(5, Event::Beside), (5, Event::Columns(30))];

#[test]
fn the_cells_come_from_tmux_whichever_pane_is_active() {
    for beside in [true, false] {
        let font = [(5, Event::Beside), (8, Event::Font((12, 24)))];
        let (tmux, _) = run_in_tmux(true, false, 40, &font[usize::from(!beside)..]);
        assert_eq!(tmux.asked_cells, [false; 0], "{beside}");
        assert_eq!(tmux.used, Some((12, 24)), "{beside}");
    }
}

#[test]
fn cells_tmux_does_not_know_are_asked_of_kitty_once_the_answer_arrives() {
    for focus_events in [true, false] {
        let setup = Setup {
            focus_events,
            knows_cells: false,
            ..Setup::default()
        };
        // At once when kiri's pane is the active one.
        let font = [(8, Event::Font((12, 24)))];
        let (tmux, _) = run_with(setup, 12, &font);
        assert_eq!(tmux.asked_cells, [true], "{focus_events}");
        let (tmux, _) = run_with(setup, 90, &font);
        assert_eq!(tmux.asked_cells, [true], "once: {focus_events}");
        assert_eq!(tmux.used, Some((12, 24)), "{focus_events}");
        // Not after a split, until the pane is the active one again.
        let split = [&SPLIT[..], &font].concat();
        let (tmux, _) = run_with(setup, 60, &split);
        assert_eq!(tmux.asked_cells, [false; 0], "{focus_events}");
        let back = [&split[..], &[(20, Event::Back), (21, Event::Key(b"x"))]].concat();
        let (tmux, _) = run_with(setup, 60, &back);
        assert_eq!(tmux.asked_cells, [true], "{focus_events}");
        assert_eq!((tmux.used, tmux.beside), (Some((12, 24)), 0));
    }
}

#[test]
fn an_answer_about_the_cells_counts_in_the_read_of_a_key_that_ends_the_layout() {
    let setup = Setup {
        knows_cells: false,
        ..Setup::default()
    };
    // The answer comes with the read after the question, behind the key.
    let events = [(8, Event::Font((12, 24))), (9, Event::KeyFirst(b"W"))];
    let (tmux, _) = run_with(setup, 90, &events);
    assert_eq!(tmux.asked_cells, [true]);
    assert_eq!(tmux.used, Some((12, 24)));
}

#[test]
fn an_answer_about_the_cells_before_does_not_end_a_question_that_waits() {
    let setup = Setup {
        knows_cells: false,
        ..Setup::default()
    };
    // The second font comes before the answer about the first, with another
    // pane active. The answer was typed before that, so it is kiri's.
    let events = [
        (7, Event::Delays(true)),
        (8, Event::Font((12, 24))),
        (10, Event::Font((8, 18))),
        (10, Event::Beside),
        (12, Event::Delays(false)),
    ];
    let (tmux, _) = run_with(setup, 40, &events);
    assert_eq!(tmux.asked_cells, [true]);
    let back = [&events[..], &[(20, Event::Back), (21, Event::Key(b"x"))]].concat();
    let (tmux, _) = run_with(setup, 60, &back);
    assert_eq!(tmux.asked_cells, [true, true]);
    assert_eq!(tmux.used, Some((8, 18)));
}

#[test]
fn an_answer_about_the_cells_does_not_end_a_question_asked_after_its_own() {
    let setup = Setup {
        knows_cells: false,
        ..Setup::default()
    };
    // tmux swallows the second question, and the first answer is read after.
    let events = [
        (7, Event::Delays(true)),
        (8, Event::Font((12, 24))),
        (10, Event::Swallows(true)),
        (10, Event::Font((8, 18))),
        (12, Event::Swallows(false)),
        (12, Event::Delays(false)),
    ];
    let (tmux, _) = run_with(setup, 90, &events);
    assert_eq!(tmux.asked_cells, [true; 3]);
    assert_eq!(tmux.used, Some((8, 18)));
}

#[test]
fn without_a_pane_to_ask_about_the_cells_are_asked_of_kitty_when_the_focus_is_in() {
    let setup = Setup {
        pane: false,
        ..Setup::default()
    };
    let font = [(8, Event::Font((12, 24)))];
    let (tmux, _) = run_with(setup, 40, &font);
    assert_eq!((tmux.asked_cells, tmux.used), (vec![true], Some((12, 24))));
    let away = [(5, Event::Beside), font[0]];
    let (tmux, _) = run_with(setup, 40, &away);
    assert_eq!(tmux.asked_cells, [false; 0]);
}

#[test]
fn a_question_about_the_cells_that_nobody_answers_is_asked_three_times() {
    let setup = Setup {
        knows_cells: false,
        ..Setup::default()
    };
    let events = [(6, Event::Swallows(true)), (8, Event::Font((12, 24)))];
    let (tmux, _) = run_with(setup, 400, &events);
    assert_eq!(tmux.asked_cells.len(), 3);
    let typed = [
        &events[..],
        &[(250, Event::Swallows(false)), (300, Event::Key(b"x"))],
    ]
    .concat();
    let (tmux, _) = run_with(setup, 400, &typed);
    assert_eq!(tmux.asked_cells.len(), 4);
    assert_eq!(tmux.used, Some((12, 24)));
}

#[test]
fn a_tmux_that_knows_the_cells_later_is_taken_at_its_word() {
    // It hangs as the font changes: asked again when the reader has rested.
    let events = [
        (7, Event::Hangs(true)),
        (8, Event::Font((12, 24))),
        (9, Event::Hangs(false)),
    ];
    let (tmux, _) = run_in_tmux(true, false, 60, &events);
    assert_eq!(tmux.asked_cells, [false; 0]);
    assert_eq!(tmux.used, Some((12, 24)));
}

#[test]
fn a_move_has_an_image_asked_about_again_before_the_answer_is_given_up() {
    let events = [
        (0, Event::Swallows(true)),
        (10, Event::Swallows(false)),
        (11, Event::Columns(50)),
    ];
    let (tmux, _) = run_in_tmux(true, false, 25, &events);
    let first = tmux.asked[0].image;
    assert_eq!(asked(&tmux), [first, first]);
    assert!(tmux.asked[1].at < 5000, "{:?}", tmux.asked);
}
