//! The selection a click makes: it lasts as long as the message of its copy.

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
        1 => Just(Event::Wait),
        2 => Just(Event::Fade),
    ]
}

/// What a message on the status line reports.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Message {
    of_click: bool,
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

    fn copy(&mut self, block: usize, of_click: bool) {
        self.copied.push(CODE[block]);
        self.selected = Some((block, of_click));
        self.message = Some(Message {
            of_click,
            halves: 0,
        });
    }

    fn takes(&mut self, event: Event) {
        let chosen = self.selected.map(|(block, _)| block);
        match event {
            Event::Click(block) => self.copy(block, true),
            Event::ClickBeside => {}
            Event::Tab | Event::BackTab => {
                self.message = None;
                let next = match (event, chosen) {
                    (Event::Tab, None) => 0,
                    (Event::Tab, Some(block)) => (block + 1) % 3,
                    (_, None) => 2,
                    (_, Some(block)) => (block + 2) % 3,
                };
                self.selected = Some((next, false));
            }
            Event::Enter => {
                self.message = None;
                if let Some(block) = chosen {
                    self.copy(block, false);
                }
            }
            Event::Copy => self.copy(chosen.unwrap_or(0), false),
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
    let clicks: Vec<Vec<u8>> = [0, 2, 4]
        .into_iter()
        .map(|block| {
            let (rows, columns) = box_of(&mut harness, block);
            click(columns[0].start + 2, rows.start + 2)
        })
        .collect();
    let beside = click(1, usize::from(SIZE.1) - 2);
    let mut model = Model::default();
    for (number, &event) in events.iter().enumerate() {
        match event {
            Event::Click(block) => harness.keys(&clicks[block]),
            Event::ClickBeside => harness.keys(&beside),
            Event::Tab => harness.keys(b"\t"),
            Event::BackTab => harness.keys(b"\x1b[Z"),
            Event::Enter => harness.keys(b"\r"),
            Event::Copy => harness.keys(b"c"),
            Event::Escape => harness.keys(b"\x1b").idle(),
            Event::Other => harness.keys(b"x"),
            // Just under half of the time it stays and fades.
            Event::Wait => harness.pass((STAY + FADE_OUT) * 2 / 5).idle(),
            Event::Fade => harness.pass(STAY + FADE_OUT).idle(),
        };
        model.takes(event);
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
        // The check mark: the message reports the copy of the selected block.
        let marked = model.message.is_some() && model.selected.is_some();
        prop_assert_eq!(
            checks(&mut harness, in_pages),
            usize::from(marked),
            "{:?}",
            so_far
        );
    }
    Ok(())
}

proptest! {
    #![proptest_config(proptest::test_runner::Config {
        cases: props_config().cases,
        ..props_config()
    })]

    #[test]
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
