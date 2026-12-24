//! The versions of a file under one handle: every page drawn is of the
//! version whose pages the last open that succeeded listed, whatever the
//! file is meanwhile.

use proptest::prelude::*;

use super::*;
use crate::testing::props_config;

/// What the file at the document's path is.
#[derive(Clone, Copy, Debug, PartialEq)]
enum File {
    /// A whole document, of this version.
    Version(u32),
    /// Half written: the open answers with an error.
    Damaged,
    /// Not there.
    Gone,
    /// One whose open ends the worker.
    Crashes,
}

impl File {
    fn word(self) -> String {
        match self {
            File::Version(version) => version.to_string(),
            File::Damaged => "damaged".into(),
            File::Gone => "gone".into(),
            File::Crashes => "crashes".into(),
        }
    }
}

/// The pages of `version`: three, or two when it is even.
fn count(version: u32) -> usize {
    2 + version as usize % 2
}

/// The page that ends its worker, of any version.
const FATAL: usize = 9;

/// A fake whose file is `file`. A page of version `v` numbered `n` is
/// `10 * v + n` pixels tall, and one is told that the file changed when it is
/// no longer the version its worker opened, as the real worker tells it.
fn on_file(file: File) -> Fake {
    let dir = Scratch::new("worker-versions");
    std::fs::write(dir.join("file"), file.word() + "\n").unwrap();
    let at = dir.display();
    let script = format!(
        r#"echo $$ >> '{at}/pids'
        while read -r w a b; do
          echo "$w $a" >> '{at}/log'
          read -r now < '{at}/file'
          case $w in
            open)
              dd bs=1 count=$b of=/dev/null 2>/dev/null
              opened=$now
              case $now in
                damaged) printf 'ERROR 18\nthe PDF is damaged' ;;
                gone) printf 'ERROR 20\ncannot open the file' ;;
                crashes) {CRASH} ;;
                *)
                  printf 'FILE 0 1 %s 100 1 0\n' "$now"
                  if [ $((now % 2)) = 1 ]; then
                    printf 'PAGES 12 3\n1 1\n1 1\n1 1\n'
                  else
                    printf 'PAGES 8 2\n1 1\n1 1\n'
                  fi ;;
              esac ;;
            page)
              if [ $a = {FATAL} ]; then {CRASH}; fi
              if [ "$now" != "$opened" ]; then
                printf 'ERROR 16\nthe file changed'
              else
                a=$((10 * opened + a)); {DRAW}
              fi ;;
          esac
        done"#
    );
    Fake::of(dir, spawn::script(&script), rules(), Order::default())
}

impl Fake {
    fn becomes(&self, file: File) {
        std::fs::write(self.dir.join("file"), file.word() + "\n").unwrap();
    }

    /// Reads the document again, as `r` does.
    fn reopen(&self) -> Result<Pages, Failure> {
        assert!(self.handle().reload());
        self.open()
    }

    fn drawn(&self, number: usize) -> Result<u32, Failure> {
        self.page(number).map(|page| page.height())
    }
}

#[test]
fn a_page_after_a_reload_that_failed_is_not_of_a_newer_version() {
    for failing in [File::Damaged, File::Gone, File::Crashes] {
        let fake = on_file(File::Version(1));
        assert_eq!(fake.open().unwrap().sizes.len(), 3);
        fake.becomes(failing);
        assert!(fake.reopen().is_err(), "{failing:?}");
        // The file is whole again, but the pages listed are the first's.
        fake.becomes(File::Version(2));
        assert_eq!(fake.drawn(2), Err(Failure::Changed), "{failing:?}");
        assert_eq!(fake.drawn(3), Err(Failure::Changed), "{failing:?}");
        // The first open, the one that failed, and one that found the change.
        assert_eq!(fake.pids().len(), 3, "{failing:?}");
        assert_eq!(fake.reopen().unwrap().sizes.len(), 2, "{failing:?}");
        assert_eq!(fake.drawn(2), Ok(22), "{failing:?}");
        fake.end();
    }
}

#[test]
fn a_page_whose_file_is_gone_or_damaged_says_it_changed_and_starts_no_more_workers() {
    for (failing, reload) in [
        (File::Gone, true),
        (File::Damaged, true),
        (File::Crashes, true),
        (File::Gone, false),
        (File::Damaged, false),
        (File::Crashes, false),
    ] {
        let fake = on_file(File::Version(1));
        fake.open().unwrap();
        fake.becomes(failing);
        // The worker ends by a reload that fails, or by a page.
        match reload {
            true => assert!(fake.reopen().is_err()),
            false => assert_eq!(fake.drawn(FATAL), crashed()),
        }
        let before = fake.pids().len();
        for number in 1..=2 * MOST_ENDED {
            let told = fake.drawn(number);
            assert_eq!(told, Err(Failure::Changed), "{failing:?} {reload}");
        }
        assert_eq!(fake.pids().len(), before + 1, "{failing:?} {reload}");
        fake.end();
    }
}

#[test]
fn a_page_after_a_reload_that_failed_is_drawn_when_the_file_is_the_one_listed() {
    let fake = on_file(File::Version(1));
    fake.open().unwrap();
    fake.becomes(File::Gone);
    assert!(fake.reopen().is_err());
    fake.becomes(File::Version(1));
    assert_eq!(fake.drawn(3), Ok(13));
    fake.end();
}

#[test]
fn an_open_after_a_reload_lists_the_new_pages_also_when_a_page_found_the_change_first() {
    let fake = on_file(File::Version(1));
    fake.open().unwrap();
    fake.becomes(File::Version(2));
    assert!(fake.handle().reload());
    assert_eq!(fake.drawn(1), Err(Failure::Changed));
    assert_eq!(fake.open().unwrap().sizes.len(), 2);
    assert_eq!(fake.drawn(1), Ok(21));
    fake.end();
}

#[test]
fn an_open_after_a_reload_is_not_answered_by_a_worker_that_a_page_started_before_a_change() {
    let fake = on_file(File::Version(1));
    fake.open().unwrap();
    assert!(fake.handle().reload());
    assert_eq!(fake.drawn(1), Ok(11));
    fake.becomes(File::Version(2));
    assert_eq!(fake.open().unwrap().sizes.len(), 2);
    assert_eq!(fake.drawn(1), Ok(21));
    fake.end();
}

/// What happens to a document, one after the other.
#[derive(Clone, Copy, Debug)]
enum Event {
    /// The file becomes this one.
    Becomes(File),
    /// It is read again.
    Reopen,
    /// This page is asked for.
    Page(usize),
    /// A page ends its worker.
    Fatal,
}

fn event() -> impl Strategy<Value = Event> {
    let file = prop_oneof![
        4 => (1u32..=4).prop_map(File::Version),
        1 => Just(File::Damaged),
        1 => Just(File::Gone),
        1 => Just(File::Crashes),
    ];
    prop_oneof![
        3 => file.prop_map(Event::Becomes),
        2 => Just(Event::Reopen),
        4 => (1usize..=3).prop_map(Event::Page),
        2 => Just(Event::Fatal),
    ]
}

/// Does `events` to a document of version 1 and checks each answer.
fn check(fake: &Fake, events: &[Event]) -> Result<(), TestCaseError> {
    // The version listed, the file, the workers that ended since the last
    // reload, and how many there were when a page was told of a change.
    let (mut listed, mut file, mut ended) = (1, File::Version(1), 0);
    let mut told: Option<usize> = None;
    prop_assert_eq!(fake.open().map(|pages| pages.sizes.len()), Ok(count(1)));
    for (at, event) in events.iter().enumerate() {
        match *event {
            Event::Becomes(new) => {
                file = new;
                fake.becomes(new);
            }
            Event::Reopen => {
                (ended, told) = (0, None);
                let opened = fake.reopen().map(|pages| pages.sizes.len());
                match file {
                    File::Version(version) => {
                        listed = version;
                        prop_assert_eq!(opened, Ok(count(version)), "event {}", at);
                    }
                    _ => {
                        prop_assert!(opened.is_err(), "event {}", at);
                        ended += 1;
                    }
                }
            }
            Event::Page(number) if number > count(listed) => {}
            Event::Page(number) => {
                let page = fake.drawn(number);
                let same = file == File::Version(listed);
                let right = Ok(10 * listed + number as u32);
                match &page {
                    Ok(_) => prop_assert!(same && page == right, "event {at}: {page:?}"),
                    Err(Failure::NotTried) => prop_assert!(ended >= MOST_ENDED, "event {at}"),
                    Err(Failure::Changed) => {
                        prop_assert!(!same || told.is_some(), "event {at}: {page:?}");
                        told.get_or_insert(fake.pids().len());
                    }
                    Err(why) => prop_assert!(false, "event {at}: {why:?}"),
                }
            }
            Event::Fatal => {
                match fake.drawn(FATAL) {
                    // Its new worker found the change before it drew.
                    Err(Failure::Changed) => _ = told.get_or_insert(fake.pids().len()),
                    Err(_) => ended += 1,
                    Ok(_) => prop_assert!(false, "event {at}"),
                }
            }
        }
        if let Some(workers) = told {
            prop_assert_eq!(fake.pids().len(), workers, "a worker after event {}", at);
        }
    }
    Ok(())
}

proptest! {
    #![proptest_config(props_config())]

    #[test]
    fn every_page_drawn_is_of_the_version_listed(
        events in prop::collection::vec(event(), 1..=10),
    ) {
        let fake = on_file(File::Version(1));
        check(&fake, &events)?;
        fake.end();
    }
}
