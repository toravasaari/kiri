//! A property of a reread that waits for its answer: whatever the order of
//! the changes of the file, the pictures that come, the answers and the
//! reader's keys, the pager ends at the last version of the file.

use std::cell::Cell;
use std::rc::Rc;

use proptest::prelude::*;

use super::loading::{Coming, filled, run_coming};
use super::*;
use crate::testing::props_config;

/// A file whose version a test changes, each reread of which answers after
/// `polls` polls with the version the file had when it was asked for.
struct Versions {
    now: Rc<Cell<u64>>,
    polls: usize,
    /// The version of the answer that waits, and the polls left.
    waiting: Option<(u64, usize)>,
}

/// How the file looks at `version`.
fn look_of(version: u64) -> Look {
    Look {
        modified: None,
        length: version,
    }
}

fn text_of(version: u64) -> String {
    format!("Version {version}")
}

impl SourceFiles for Versions {
    fn look(&mut self, _: &Path) -> Result<Look, String> {
        Ok(look_of(self.now.get()))
    }

    fn reread(
        &mut self,
        _: &Reread,
        _: Option<&Document>,
        _: &mut Images,
        _: &mut Loads,
        _: &Capabilities,
    ) -> (Option<Look>, Reloaded) {
        self.waiting = Some((self.now.get(), self.polls));
        (Some(look_of(self.now.get())), Reloaded::Pending)
    }

    fn answer_came(&mut self, _: &mut Loads) -> bool {
        match &mut self.waiting {
            Some((_, 0)) => true,
            Some((_, polls)) => {
                *polls -= 1;
                false
            }
            None => false,
        }
    }

    fn answered(
        &mut self,
        _: &Reread,
        _: Option<&Document>,
        _: &mut Images,
        _: &mut Loads,
        _: &Capabilities,
    ) -> (Option<Look>, Reloaded) {
        let (version, _) = self.waiting.take().expect("an answer that came");
        let document = crate::typeset::parse::parse(&text_of(version));
        (Some(look_of(version)), Reloaded::Document(document))
    }
}

/// What happens before a read of keys.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Event {
    Nothing,
    /// The file changes.
    Change,
    /// A picture that loads comes, which ends the layout by itself.
    Picture,
    /// The reader presses `r`.
    Reload,
    /// The reader presses a key that moves the view.
    Down,
    /// The window changes its width.
    Resize,
}

/// The top row of the last screen after `events`, a read each, when a
/// reread answers after `polls` polls, and the text of the file's last
/// version. Without `follow` the reader presses `r` once more at the end.
fn ends_at(events: &[Event], polls: usize, follow: bool) -> (String, String) {
    let now = Rc::new(Cell::new(0));
    let mut files = Versions {
        now: Rc::clone(&now),
        polls,
        waiting: None,
    };
    let coming = Coming::default();
    for at in 0..events.iter().filter(|e| **e == Event::Picture).count() {
        let key = ImageKey::from(format!("{at}.png"));
        coming.planned.borrow_mut().push(key.clone());
        let picture = filled(20, 20, [255, 0, 0, 255]);
        coming.outcomes.borrow_mut().insert(key, Ok(picture));
    }
    let mut reads: Vec<&[u8]> = (events.iter())
        .map(|event| match event {
            Event::Reload => b"r".as_slice(),
            Event::Down => b"j",
            _ => b"",
        })
        .collect();
    if !follow {
        reads.push(b"r");
    }
    // Time for a last change to be seen twice, read and answered, with an
    // answer that was under way dropped.
    reads.extend(std::iter::repeat_n(b"".as_slice(), 40));
    let mut terminal = Fake::new(60, 12, &reads);
    let mut columns = 60;
    terminal.sizes = (events.iter())
        .map(|event| {
            columns ^= u16::from(*event == Event::Resize);
            window(columns, 12)
        })
        .collect();
    let (happens, bringing, version) = (events.to_vec(), coming.clone(), Rc::clone(&now));
    terminal.hook = Some(Box::new(move |read| match happens.get(read) {
        Some(Event::Change) => version.set(version.get() + 1),
        Some(Event::Picture) => bringing.bring(),
        _ => {}
    }));
    let follow = match follow {
        true => settings::Follow::On,
        false => settings::Follow::Off,
    };
    let options = Options {
        pager: PagerSettings {
            follow,
            ..PagerSettings::new(SearchCase::Smart)
        },
        files: Some(&mut files),
        ..Options::new(SearchCase::Smart)
    };
    let document = crate::typeset::parse::parse(&text_of(0));
    let mut inputs = Inputs::new(screen_caps(80));
    run_coming(&document, &mut inputs, options, &coming, &mut terminal);
    let screens = replay(&terminal.frames());
    let last = top_row_of(screens.last().expect("a frame"));
    (last, text_of(now.get()))
}

#[test]
fn a_change_seen_as_an_older_answer_waits_behind_a_picture_is_not_lost() {
    // A case the property found. The reread of the first change is answered
    // in the turn the picture comes in, which ends the layout: the answer
    // waits for the next one. The first turn of that layout finds the second
    // change for the second time, and calls for a reread.
    let events = [Event::Change, Event::Picture, Event::Change];
    let (shown, last) = ends_at(&events, 0, true);
    assert_eq!(shown, last);
}

#[test]
fn r_after_the_answer_came_behind_a_picture_reads_the_file_as_it_is_now() {
    // Nothing is followed: `r`, and then the answer and a picture in one
    // turn, a change of the file, and `r` again in the next.
    use Event::{Change, Nothing, Picture, Reload};
    let mut old = Vec::new();
    for polls in 0..4 {
        for wait in 0..4 {
            let mut events = vec![Nothing, Change, Reload, Change];
            events.extend(std::iter::repeat_n(Nothing, wait));
            events.push(Picture);
            let (shown, last) = ends_at(&events, polls, false);
            if shown != last {
                old.push((polls, wait, shown));
            }
        }
    }
    assert_eq!(old, [], "(polls, wait, shown at the end)");
}

fn event() -> impl Strategy<Value = Event> {
    prop_oneof![
        3 => Just(Event::Nothing),
        3 => Just(Event::Change),
        3 => Just(Event::Picture),
        1 => Just(Event::Reload),
        1 => Just(Event::Down),
        1 => Just(Event::Resize),
    ]
}

proptest! {
    #![proptest_config(props_config())]

    #[test]
    fn the_pager_ends_at_the_last_version_of_the_file(
        events in prop::collection::vec(event(), 1..=20),
        polls in 0usize..10,
        follow in any::<bool>(),
    ) {
        let (shown, last) = ends_at(&events, polls, follow);
        prop_assert_eq!(shown, last);
    }
}
