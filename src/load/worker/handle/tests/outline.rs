//! The outline that a handle asks its worker for: the first slice with the
//! open, later ones behind the pages, and what a slice that ends its worker
//! costs.

use super::*;
use crate::typeset::contents::Given;

/// A worker that draws pages, and answers a slice of the outline from entry
/// `$a` with `outline`.
fn reading(outline: &str) -> Fake {
    reading_by(outline, rules())
}

/// [`reading`] kept to `rules`.
fn reading_by(outline: &str, rules: Rules) -> Fake {
    Fake::with(
        &format!("{DRAW} ;; outline) {outline}"),
        rules,
        Order::default(),
    )
}

/// An answer of one entry, called by the number of the slice's first entry,
/// of page 1, after which the outline goes on.
const NAMED: &str = r#"t="1 open 1 $a"; printf 'OUTLINE %d 1 more\n%s\n' $((${#t} + 1)) "$t""#;

fn entry(text: &str, page: Option<usize>) -> Given {
    Given {
        level: 1,
        text: text.to_owned(),
        page,
        folded: false,
    }
}

type Heard = (
    Receiver<Result<Pages, Failure>>,
    Receiver<Result<Bookmarks, Failure>>,
);

/// Opens the document of `fake` with its outline: what tells the pages and
/// what tells the slice.
fn opening(fake: &Fake) -> Heard {
    let ((tell, pages), (tell_outline, outline)) = (mpsc::channel(), mpsc::channel());
    fake.handle().open_with_outline(
        Duration::from_millis(200),
        move |opened| drop(tell.send(opened)),
        move |read| drop(tell_outline.send(read)),
    );
    (pages, outline)
}

/// Asks for the slice from the entry `from`.
fn slice(fake: &Fake, from: usize) -> Receiver<Result<Bookmarks, Failure>> {
    slice_until(fake, from, &Arc::default())
}

/// [`slice`] stopped by `stop`.
fn slice_until(
    fake: &Fake,
    from: usize,
    stop: &Arc<AtomicBool>,
) -> Receiver<Result<Bookmarks, Failure>> {
    let (tell, outline) = mpsc::channel();
    let slice = Slice {
        from,
        most: Duration::from_millis(500),
    };
    let key = ImageKey::from("outline".to_owned());
    fake.handle()
        .outline(key, slice, Arc::clone(stop), move |read| {
            drop(tell.send(read));
        });
    outline
}

fn came<T>(heard: &Receiver<T>) -> T {
    heard.recv_timeout(WAIT).unwrap()
}

#[test]
fn the_first_slice_comes_after_the_pages_from_the_worker_that_opened_them() {
    let fake = reading(NAMED);
    let (pages, outline) = opening(&fake);
    assert_eq!(came(&pages).unwrap().sizes.len(), 2);
    let read = came(&outline).unwrap();
    assert_eq!((read.entries, read.more), (vec![entry("0", Some(0))], true));
    assert_eq!(fake.log(), ["open path", "outline 0"]);
    assert_eq!(fake.pids().len(), 1);
    fake.end();
}

#[test]
fn an_open_that_fails_has_no_outline() {
    let fake = Fake::of(
        Scratch::new("worker-handle"),
        spawn::script("cat >/dev/null & printf 'ERROR 9\\nencrypted'; wait"),
        rules(),
        Order::default(),
    );
    let (pages, outline) = opening(&fake);
    let why = came(&pages).unwrap_err();
    assert_eq!(came(&outline).unwrap_err(), why);
    fake.end();
}

#[test]
fn a_slice_goes_on_from_its_entry_also_in_a_new_worker() {
    let fake = reading(NAMED);
    fake.open().unwrap();
    assert_eq!(
        came(&slice(&fake, 7)).unwrap().entries,
        [entry("7", Some(0))]
    );
    let first = fake.pids()[0].clone();
    let pid = rustix::process::Pid::from_raw(first.parse().unwrap()).unwrap();
    rustix::process::kill_process(pid, rustix::process::Signal::KILL).unwrap();
    assert!(gone(&first), "the worker {first} runs");
    assert_eq!(
        came(&slice(&fake, 8)).unwrap().entries,
        [entry("8", Some(0))]
    );
    assert_eq!(fake.pids().len(), 2);
    fake.end();
}

#[test]
fn a_slice_asked_for_while_a_stopped_one_is_at_work_comes_from_the_same_worker() {
    let gate = Scratch::new("worker-outline");
    let go = gate.join("go");
    let held = format!("while [ ! -e '{}' ]; do sleep 0.01; done", go.display());
    let rules = Rules {
        outline: WAIT,
        unwanted: WAIT,
        ..rules()
    };
    let fake = reading_by(&format!("{held}; {NAMED}"), rules);
    let stop = Arc::new(AtomicBool::new(false));
    let _stopped = slice_until(&fake, 0, &stop);
    fake.until_sent(2);
    stop.store(true, Ordering::SeqCst);
    let next = slice(&fake, 2);
    std::fs::write(&go, "").unwrap();
    assert_eq!(came(&next).unwrap().entries, [entry("2", Some(0))]);
    assert_eq!(fake.log(), ["open path", "outline 0", "outline 2"]);
    assert_eq!(fake.pids().len(), 1);
    fake.end();
}

#[test]
fn a_page_past_the_end_of_the_document_is_no_page() {
    let answer = r"printf 'OUTLINE 25 2 whole\n1 open 2 In\n1 open 3 Out\n'";
    let fake = reading(answer);
    let (_, outline) = opening(&fake);
    let entries = [entry("In", Some(1)), entry("Out", None)];
    assert_eq!(came(&outline).unwrap().entries, entries);
    assert_eq!(came(&slice(&fake, 0)).unwrap().entries, entries);
    fake.end();
}

#[test]
fn a_slice_past_its_time_ends_the_worker_and_the_pages_are_drawn_by_another() {
    let rules = Rules {
        outline: Duration::from_millis(300),
        ..rules()
    };
    let fake = reading_by("sleep 100", rules);
    let (pages, outline) = opening(&fake);
    fake.show(&came(&pages));
    let start = Instant::now();
    assert_eq!(came(&outline).unwrap_err(), Failure::Slow);
    assert!(start.elapsed() < Duration::from_secs(5));
    assert_eq!(height(fake.page(2)), 2);
    assert_eq!(fake.pids().len(), 2);
    fake.end();
}

#[test]
fn the_workers_that_the_outline_ends_count_toward_the_limit() {
    let fake = reading("exit 1");
    fake.open().unwrap();
    for _ in 0..MOST_ENDED {
        let why = came(&slice(&fake, 0)).unwrap_err();
        assert!(!matches!(why, Failure::NotTried), "{why:?}");
    }
    assert_eq!(came(&slice(&fake, 0)).unwrap_err(), Failure::NotTried);
    assert_eq!(fake.pids().len(), MOST_ENDED);
    fake.end();
}

#[test]
fn the_ends_of_pages_and_of_the_outline_add_up_to_one_limit() {
    let fake = Fake::with("exit 1 ;; outline) exit 1", rules(), Order::default());
    fake.open().unwrap();
    for at in 0..MOST_ENDED {
        let why = match at % 2 {
            0 => fake.page(1).unwrap_err(),
            _ => came(&slice(&fake, 0)).unwrap_err(),
        };
        assert!(!matches!(why, Failure::NotTried), "{at}: {why:?}");
    }
    assert_eq!(fake.page(1), Err(Failure::NotTried));
    assert_eq!(came(&slice(&fake, 0)).unwrap_err(), Failure::NotTried);
    assert_eq!(fake.open(), Err(Failure::NotTried));
    assert_eq!(fake.pids().len(), MOST_ENDED);
    fake.end();
}

#[test]
fn a_page_the_view_wants_goes_before_a_slice_asked_first() {
    let fake = reading(NAMED);
    fake.open().unwrap();
    let wanted = [("p1", 0), ("p2", 1)];
    let wanted = wanted.map(|(key, at)| (ImageKey::from(key.to_owned()), at));
    fake.handle().follow(Arc::new(HashMap::from(wanted)));
    // The first page keeps the worker at work while the two others come.
    let busy = lock(&fake.handle().shared.state);
    let first = fake.ask(1, &Arc::default());
    let outline = slice(&fake, 0);
    let second = fake.ask(2, &Arc::default());
    drop(busy);
    assert!(came(&first).is_ok() && came(&second).is_ok() && came(&outline).is_ok());
    assert_eq!(fake.log()[1..], ["page 1", "page 2", "outline 0"]);
    fake.end();
}

#[test]
fn a_reload_reads_the_outline_from_the_worker_of_the_new_version() {
    let fake = reading(NAMED);
    fake.open().unwrap();
    // Three pages now, which the owner does not show when the slice is read.
    std::fs::write(fake.dir.join("pages"), "3").unwrap();
    assert!(fake.handle().reload());
    let (pages, outline) = opening(&fake);
    assert_eq!(came(&pages).unwrap().sizes.len(), 3);
    assert!(came(&outline).is_ok());
    assert_eq!(fake.pids().len(), 2);
    fake.end();
}

#[test]
fn a_reload_gives_up_the_slice_at_work() {
    let rules = Rules {
        outline: Duration::from_secs(100),
        ..rules()
    };
    let page = format!("{DRAW} ;; outline) sleep 100");
    let fake = Fake::with(&page, rules, Order::default());
    fake.open().unwrap();
    let outline = slice(&fake, 0);
    fake.until_sent(2);
    assert!(fake.handle().reload());
    assert_eq!(came(&outline).unwrap_err(), Failure::Stopped);
    fake.end();
}
