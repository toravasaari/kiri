use super::*;
use crate::load::worker::protocol::{Request, Size, Source};
use crate::load::worker::serve::{Limit, Opened, Work};

fn words(line: &str) -> Vec<String> {
    line.split(' ').map(str::to_owned).collect()
}

#[test]
fn a_worker_of_another_protocol_is_refused() {
    let other = PROTOCOL + 1;
    for line in [&*format!("{other}"), "1", "02", "+2", "", "1 10 100"] {
        let refused = arguments(&words(line)).unwrap_err();
        let first = line.split(' ').next().unwrap();
        let said = format!("uses protocol {PROTOCOL}, not \"{first}\"");
        assert!(refused.contains(&said), "{refused}");
    }
    assert!(arguments(&[]).is_err());
}

#[test]
fn the_limits_not_given_are_the_defaults() {
    let limits = |cpu, heap| Ok(Limits { cpu, heap });
    let words = |rest: &str| words(&format!("{PROTOCOL}{rest}"));
    assert_eq!(arguments(&words("")), limits(limits::CPU, limits::HEAP));
    assert_eq!(arguments(&words(" 3")), limits(3, limits::HEAP));
    assert_eq!(arguments(&words(" 3 1048576")), limits(3, 1 << 20));
}

#[test]
fn limits_that_are_not_numbers_are_refused() {
    for rest in [" 0", " x", " -1", " 3 0", " 3 1k", " 3 4 5"] {
        let line = format!("{PROTOCOL}{rest}");
        assert!(arguments(&words(&line)).is_err(), "{line}");
    }
}

/// A work that panics when it draws a page.
struct Panicking;

impl Work for Panicking {
    fn open(&mut self, _: Source) -> Result<Opened, String> {
        let size = Size {
            width: 1.0,
            height: 1.0,
        };
        Ok(Opened {
            sizes: vec![size],
            file: None,
        })
    }

    fn page(&mut self, _: usize, _: u32) -> Result<protocol::Drawn, String> {
        panic!("a work that panics")
    }

    fn outline(
        &mut self,
        _: usize,
        _: std::time::Duration,
    ) -> Result<crate::typeset::images::bookmarks::Bookmarks, String> {
        panic!("a work that panics")
    }

    fn text(
        &mut self,
        _: std::ops::Range<usize>,
    ) -> Result<Vec<Option<crate::typeset::images::page_text::PageText>>, String> {
        panic!("a work that panics")
    }
}

/// Limits that limit nothing.
struct Unlimited;

impl Limit for Unlimited {
    fn arm(&mut self) -> Result<(), String> {
        Ok(())
    }

    fn room(&mut self, _: usize) {}
}

#[test]
fn a_work_that_panics_ends_the_worker_with_101() {
    let mut requests = Request::Open(Source::Bytes(b"%PDF".to_vec())).to_bytes();
    requests.extend_from_slice(b"page 1 10\n");
    let work = move || {
        let mut answers = Vec::new();
        serve(
            &mut Panicking,
            &mut &requests[..],
            &mut answers,
            &mut Unlimited,
        )
    };
    let ended = joined(spawn(work).unwrap());
    assert!(matches!(ended, Err(Ended::Panicked)), "{ended:?}");
    assert_eq!(code(ended), ExitCode::from(101));
}

#[test]
fn a_worker_that_ends_at_its_input_or_is_refused_exits_so() {
    let ended = joined(spawn(|| Ok(())).unwrap());
    assert_eq!(code(ended), ExitCode::SUCCESS);
    let ended = joined(spawn(|| Err("not a request".into())).unwrap());
    assert!(matches!(&ended, Err(Ended::Refused(why)) if why == "not a request"));
    assert_eq!(code(ended), ExitCode::FAILURE);
}
