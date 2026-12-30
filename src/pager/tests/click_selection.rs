//! The selection a click makes: it lasts as long as the message of its copy.

use std::ops::Range;

use proptest::prelude::*;

use super::code_clicks::{box_of, checks, with_icons};
use super::following::look;
use super::sidebar::click;
use super::*;
use crate::session::fade::{FADE_OUT, STAY};
use crate::session::step::harness::Harness;
use crate::testing::props_config;

/// A window that shows all three blocks, so that no key scrolls.
const SIZE: (u16, u16) = (80, 40);

/// The height of a window made smaller, which does not show them all.
const SMALL: u16 = 8;

const THREE: &str =
    "```\nalpha\n```\n\nBetween.\n\n```\nbeta\n```\n\nBetween.\n\n```\ngamma\n```\n";

const CODE: [&str; 3] = ["alpha", "beta", "gamma"];

/// What the reader does.
#[derive(Debug, Clone, Copy)]
enum Event {
    Click(usize),
    /// A click where no block is.
    ClickBeside,
    Tab,
    BackTab,
    Enter,
    Copy,
    Escape,
    /// A key that has nothing to do with the selection.
    Other,
    /// The window is made smaller, or as large as at the start.
    Resize {
        small: bool,
    },
    /// Time in which the message stays, or is fading.
    Wait,
    /// Time in which the message goes.
    Fade,
}

fn event() -> impl Strategy<Value = Event> {
    prop_oneof![
        3 => (0..3usize).prop_map(Event::Click),
        1 => Just(Event::ClickBeside),
        2 => Just(Event::Tab),
        1 => Just(Event::BackTab),
        1 => Just(Event::Enter),
        1 => Just(Event::Copy),
        1 => Just(Event::Escape),
        1 => Just(Event::Other),
        2 => any::<bool>().prop_map(|small| Event::Resize { small }),
        1 => Just(Event::Wait),
        2 => Just(Event::Fade),
    ]
}

/// Which lines the window shows, and which lines each block's box is on.
struct Sight {
    visible: Range<usize>,
    boxes: [Range<usize>; 3],
}

impl Sight {
    fn of(harness: &mut Harness) -> Self {
        let visible = harness.view().uncovered();
        let boxes = [0, 2, 4].map(|block| box_of(harness, block).0);
        Self { visible, boxes }
    }

    fn shows(&self, block: usize) -> bool {
        let rows = &self.boxes[block];
        rows.start < self.visible.end && self.visible.start < rows.end
    }

    /// The first block of which a row is in the window.
    fn first(&self) -> Option<usize> {
        (0..3).find(|&block| self.shows(block))
    }

    /// The block Tab selects when none is selected, or Shift+Tab when `back`.
    fn entered(&self, back: bool) -> usize {
        match back {
            false => (self.first())
                .or_else(|| (0..3).find(|&n| self.boxes[n].start >= self.visible.end))
                .unwrap_or(0),
            true => ((0..3).rev().find(|&n| self.shows(n)))
                .or_else(|| {
                    (0..3)
                        .rev()
                        .find(|&n| self.boxes[n].start < self.visible.start)
                })
                .unwrap_or(2),
        }
    }

    /// The bytes of a click on the first row of `block` in the window.
    fn click_on(&self, block: usize, column: usize) -> Option<Vec<u8>> {
        let line = self.boxes[block].start.max(self.visible.start);
        self.shows(block)
            .then(|| click(column, line - self.visible.start + 1))
    }

    /// The bytes of a click on a row that no box is on.
    fn click_beside(&self) -> Vec<u8> {
        let line = (self.visible.clone())
            .find(|line| !self.boxes.iter().any(|rows| rows.contains(line)))
            .expect("a row between the blocks");
        click(1, line - self.visible.start + 1)
    }
}

/// What a message on the status line reports.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Message {
    of_click: bool,
    /// It reports a copy of a block.
    copied: bool,
    /// How long it has been there, in halves of its whole time.
    halves: u32,
}

/// What the rule says is selected and shown.
#[derive(Debug, Default)]
struct Model {
    /// The selected block, and whether a click selected it.
    selected: Option<(usize, bool)>,
    message: Option<Message>,
    copied: Vec<&'static str>,
}

impl Model {
    fn take_message(&mut self) {
        self.message = None;
        if matches!(self.selected, Some((_, true))) {
            self.selected = None;
        }
    }

    fn say(&mut self, of_click: bool, copied: bool) {
        self.message = Some(Message {
            of_click,
            copied,
            halves: 0,
        });
    }

    fn copy(&mut self, block: usize, of_click: bool) {
        self.copied.push(CODE[block]);
        self.selected = Some((block, of_click));
        self.say(of_click, true);
    }

    /// Takes `event`, which came when the window showed `sight`.
    fn takes(&mut self, event: Event, sight: &Sight) {
        let chosen = self.selected.map(|(block, _)| block);
        let on_screen = chosen.filter(|&block| sight.shows(block));
        match event {
            // A block outside the window cannot be clicked.
            Event::Click(block) if sight.shows(block) => self.copy(block, true),
            Event::Click(_) | Event::ClickBeside | Event::Resize { .. } => {}
            Event::Tab | Event::BackTab => {
                self.message = None;
                let back = matches!(event, Event::BackTab);
                let next = match chosen {
                    Some(block) => (block + if back { 2 } else { 1 }) % 3,
                    None => sight.entered(back),
                };
                self.selected = Some((next, false));
            }
            Event::Enter => match on_screen {
                Some(block) => self.copy(block, false),
                // Enter goes down a line, as a key that leaves the block does.
                None => self.take_message(),
            },
            Event::Copy => match on_screen {
                Some(block) => self.copy(block, false),
                None => {
                    self.take_message();
                    match sight.first() {
                        Some(block) => self.copy(block, false),
                        None => self.say(false, false),
                    }
                }
            },
            Event::Escape => {
                self.message = None;
                self.selected = None;
            }
            Event::Other => self.take_message(),
            Event::Wait => {
                if let Some(message) = &mut self.message {
                    message.halves += 1;
                    // Two of these are still short of its whole time.
                    if message.halves > 2 {
                        self.take_message();
                    }
                }
            }
            Event::Fade => self.take_message(),
        }
    }
}

/// The text between the ends of the selected stop.
fn selected(harness: &mut Harness) -> Option<String> {
    let document = harness.state().document();
    let edition = document.edition.as_ref().expect("an edition");
    let range = (document.stop_selection.selected.as_ref()).and_then(|held| held.get(edition));
    range.map(|range| edition.text.text(range))
}

fn run(events: &[Event], in_pages: bool) -> Result<(), TestCaseError> {
    let mut harness = with_icons(THREE, SIZE, in_pages);
    let columns = [0, 2, 4].map(|block| box_of(&mut harness, block).1[0].start + 2);
    let mut model = Model::default();
    for (number, &event) in events.iter().enumerate() {
        let sight = Sight::of(&mut harness);
        match event {
            Event::Click(block) => match sight.click_on(block, columns[block]) {
                Some(bytes) => harness.keys(&bytes),
                None => &mut harness,
            },
            Event::ClickBeside => harness.keys(&sight.click_beside()),
            Event::Tab => harness.keys(b"\t"),
            Event::BackTab => harness.keys(b"\x1b[Z"),
            Event::Enter => harness.keys(b"\r"),
            Event::Copy => harness.keys(b"c"),
            Event::Escape => harness.keys(b"\x1b").idle(),
            Event::Other => harness.keys(b"x"),
            Event::Resize { small } => {
                let rows = if small { SMALL } else { SIZE.1 };
                harness.resize(SIZE.0, rows).idle()
            }
            // Just under half of the time it stays and fades.
            Event::Wait => harness.pass((STAY + FADE_OUT) * 2 / 5).idle(),
            Event::Fade => harness.pass(STAY + FADE_OUT).idle(),
        };
        model.takes(event, &sight);
        let so_far = &events[..=number];
        let now = selected(&mut harness);
        prop_assert_eq!(
            now.as_deref(),
            model.selected.map(|(block, _)| CODE[block]),
            "{} {:?}",
            in_pages,
            so_far
        );
        prop_assert_eq!(harness.copied(), &model.copied, "{:?}", so_far);
        // The check mark: the message reports the copy of the selected
        // block. It is on the block's top row; with that row scrolled out
        // and others in the window, the icon may show in part.
        let sight = Sight::of(&mut harness);
        let reported = model.message.is_some_and(|message| message.copied);
        let marked = match model.selected {
            Some((block, _)) if reported && sight.shows(block) => {
                let top = sight.visible.contains(&sight.boxes[block].start);
                top.then_some(1)
            }
            _ => Some(0),
        };
        if let Some(marked) = marked {
            prop_assert_eq!(checks(&mut harness, in_pages), marked, "{:?}", so_far);
        }
    }
    Ok(())
}

proptest! {
    #![proptest_config(proptest::test_runner::Config {
        cases: props_config().cases,
        ..props_config()
    })]

    #[test]
    #[ignore = "slow"]
    fn a_click_s_selection_lasts_as_long_as_its_message(
        events in prop::collection::vec(event(), 1..12),
        in_pages in any::<bool>(),
    ) {
        run(&events, in_pages)?;
    }
}

#[test]
fn a_block_looks_as_before_the_click_once_the_message_has_gone() {
    for in_pages in [false, true] {
        let mut harness = with_icons(THREE, SIZE, in_pages);
        let before = harness.frame().lines.clone();
        let (rows, columns) = box_of(&mut harness, 2);
        harness.keys(&click(columns[0].start + 2, rows.start + 2));
        assert_ne!(harness.frame().lines, before, "{in_pages}: selected");
        harness.pass(STAY + FADE_OUT).idle();
        assert_eq!(harness.frame().lines, before, "{in_pages}: faded");
    }
}

/// A file read again as kiri follows it takes the message, with no key.
#[test]
fn a_reload_that_takes_the_message_takes_a_click_s_selection() {
    let document = crate::typeset::parse::parse(THREE);
    // The top row of the block `beta`, seen again on two polls in a row,
    // then Enter, which would copy the block once more were it selected.
    let changes = [Change::Unchanged, look(1), look(1)];
    let mut then = Then::changing([Reloaded::Document(document.clone())], changes);
    let beta = click(5, 7);
    let reads: [&[u8]; 6] = [&beta, b"", b"", b"", b"", b"\r"];
    let mut terminal = Fake::new(60, 24, &reads);
    let mut inputs = Inputs::new(Capabilities::kitty(60));
    let pager = PagerSettings {
        follow: settings::Follow::On,
        ..PagerSettings::new(SearchCase::Smart)
    };
    let options = Options {
        pager,
        files: Some(&mut then),
        ..Options::new(SearchCase::Smart)
    };
    run_document(&document, &mut inputs, options, &mut terminal);
    let out = String::from_utf8_lossy(&terminal.out).into_owned();
    assert_eq!(then.asked, 1, "{out:?}");
    assert!(out.contains("reloaded"), "{out:?}");
    assert_eq!(out.matches("\x1b]52;c;").count(), 1, "{out:?}");
}

/// Enter and `c` do not use a block that is below a window made smaller: it
/// is let go, and `c` takes the first block on the screen.
#[test]
fn a_key_that_leaves_a_clicked_block_below_the_window_lets_it_go() {
    for in_pages in [false, true] {
        for (key, after) in [(b"\r", None), (b"c", Some("alpha"))] {
            let mut harness = with_icons(THREE, SIZE, in_pages);
            let (rows, columns) = box_of(&mut harness, 4);
            harness.keys(&click(columns[0].start + 2, rows.start + 2));
            harness.resize(SIZE.0, SMALL).idle().keys(key);
            assert_eq!(
                selected(&mut harness).as_deref(),
                after,
                "{in_pages} {key:?}"
            );
        }
    }
}

/// A link selected by a click is not the click's selection of a block.
#[test]
fn a_link_clicked_after_a_block_stays_selected() {
    let source = "```\nalpha\n```\n\n[link](https://one.example/)\n";
    for in_pages in [false, true] {
        let mut harness = with_icons(source, SIZE, in_pages);
        let (rows, columns) = box_of(&mut harness, 0);
        harness.keys(&click(columns[0].start + 2, rows.start + 2));
        let laid = harness.laid();
        // The link begins its row, so the first place a click hits is on it.
        let (line, column) = (rows.end..usize::from(SIZE.1))
            .flat_map(|line| (0..usize::from(SIZE.0)).map(move |column| (line, column)))
            .find(|&(line, column)| laid.map().link_hit(laid.lines(), line, column).is_some())
            .expect("the link");
        harness.keys(&click(column + 1, line + 1));
        assert_eq!(harness.copied().len(), 2, "{in_pages}");
        assert_eq!(selected(&mut harness).as_deref(), Some("link"));
        harness.pass(STAY + FADE_OUT).idle();
        assert_eq!(selected(&mut harness).as_deref(), Some("link"));
    }
}

/// The message of a text too long to copy does not fade, and the selection
/// lasts as long as it does.
#[test]
fn a_clicked_block_too_long_to_copy_stays_selected_until_the_next_key() {
    let code = "a line of code\n".repeat(40_000);
    let mut harness = with_icons(&format!("```\n{code}```\n"), SIZE, false);
    harness.keys(&click(5, 2));
    harness.pass(STAY + FADE_OUT).idle();
    assert!(harness.copied().is_empty());
    assert!(selected(&mut harness).is_some());
    harness.keys(b"x");
    assert_eq!(selected(&mut harness), None);
}
