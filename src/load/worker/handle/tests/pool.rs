//! The handles of several documents with one pool of workers: how many live at
//! once, which request goes first, and what a request that waits is told.

use rustix::process::{Pid, test_kill_process};

use super::super::super::pool::{MOST_ALIVE, Rank};
use super::*;

/// What the documents of a run started.
#[derive(Default)]
struct Started {
    /// The workers that lived at the last start.
    alive: Vec<Pid>,
    /// The most that lived at once.
    most: usize,
    /// The number of the document of each start, in order.
    order: Vec<usize>,
}

/// The documents of a run: fakes that share a pool and an order of loads.
struct Run {
    pool: WorkerPool,
    order: Order,
    started: Arc<Mutex<Started>>,
    rules: Rules,
}

impl Run {
    fn new(rules: Rules) -> Run {
        Run {
            pool: WorkerPool::default(),
            order: Order::default(),
            started: Arc::default(),
            rules,
        }
    }

    /// The document of the file numbered `file`, whose worker does `page` for
    /// a page, or reads the outline after `outline)` in it.
    fn document(&self, file: usize, page: &str) -> Fake {
        let dir = Scratch::new("worker-pool");
        let script = script(&dir, page);
        self.document_of(dir, file, &script)
    }

    /// The document of the file numbered `file`, whose worker is `script` and
    /// notes in `dir`.
    fn document_of(&self, dir: Scratch, file: usize, script: &str) -> Fake {
        let fake = spawn::script(script);
        let started = Arc::clone(&self.started);
        let spawn: Spawn = Arc::new(move || {
            // One start at a time, so that the count is right.
            let mut started = lock(&started);
            started.alive.retain(|&pid| test_kill_process(pid).is_ok());
            let living = fake()?;
            (started.alive).extend(i32::try_from(living.id()).ok().and_then(Pid::from_raw));
            started.most = started.most.max(started.alive.len());
            started.order.push(file);
            Ok(living)
        });
        let seat = (self.pool.seat(file), self.order.clone());
        Fake::seated(dir, spawn, self.rules, seat)
    }

    /// As many documents as there are places, each with page 1 at work, which
    /// goes on until [`release`].
    fn full(&self) -> Vec<Fake> {
        let page = |fake: &Fake| fake.ask(1, &Arc::default());
        let busy: Vec<Fake> = (100..100 + MOST_ALIVE)
            .map(|file| {
                let dir = Scratch::new("worker-pool-busy");
                let script = script(&dir, &until_released(&dir));
                self.document_of(dir, file, &script)
            })
            .collect();
        busy.iter().for_each(|fake| drop(page(fake)));
        busy.iter().for_each(|fake| fake.until_sent(2));
        lock(&self.started).order.clear();
        busy
    }

    /// Waits until `count` requests wait for a place.
    fn until_waiting(&self, count: usize) {
        comes_true(|| self.pool.waiting() == count);
        assert_eq!(self.pool.waiting(), count);
    }

    /// Has the loads want `pages` first, in this order.
    fn prefer(&self, pages: &[usize]) {
        let place = |(at, page): (usize, &usize)| (ImageKey::from(format!("p{page}")), at);
        self.order
            .set(pages.iter().enumerate().map(place).collect());
    }

    fn started(&self) -> Vec<usize> {
        lock(&self.started).order.clone()
    }

    fn most(&self) -> usize {
        lock(&self.started).most
    }
}

/// A page that is drawn once the file `go` is in `dir`.
fn until_released(dir: &Path) -> String {
    let go = dir.join("go");
    format!(
        "while [ ! -e '{}' ]; do sleep 0.01; done; {DRAW}",
        go.display()
    )
}

/// Has the page at work of `fake` drawn, by [`until_released`].
fn release(fake: &Fake) {
    std::fs::write(fake.dir.join("go"), "").unwrap();
}

fn opening(fake: &Fake) -> Receiver<Result<Pages, Failure>> {
    let (sender, receiver) = mpsc::channel();
    fake.handle().open(move |opened| drop(sender.send(opened)));
    receiver
}

fn slice(fake: &Fake) -> Receiver<Result<Bookmarks, Failure>> {
    let (sender, receiver) = mpsc::channel();
    let slice = Slice {
        from: 0,
        most: Duration::from_millis(100),
    };
    let key = ImageKey::from("outline".to_owned());
    (fake.handle()).outline(key, slice, Arc::default(), move |read| {
        drop(sender.send(read));
    });
    receiver
}

fn came<T>(heard: &Receiver<T>) -> T {
    heard.recv_timeout(WAIT).unwrap()
}

#[test]
fn ten_documents_open_with_four_workers_alive_at_most() {
    let run = Run::new(rules());
    let documents: Vec<Fake> = (0..10).map(|file| run.document(file, DRAW)).collect();
    let opened: Vec<_> = documents.iter().map(opening).collect();
    for opened in &opened {
        assert_eq!(came(opened).unwrap().sizes.len(), 2);
    }
    // And each draws, those whose worker was ended with a new one.
    for fake in &documents {
        assert_eq!(height(fake.page(2)), 2);
    }
    assert_eq!(run.most(), MOST_ALIVE);
    documents.into_iter().for_each(Fake::end);
}

#[test]
#[ignore = "slow"]
fn the_worker_idle_the_longest_is_ended_for_another_document() {
    let run = Run::new(rules());
    let documents: Vec<Fake> = (0..=MOST_ALIVE)
        .map(|file| run.document(file, DRAW))
        .collect();
    for fake in &documents[..MOST_ALIVE] {
        assert_eq!(height(fake.page(1)), 1);
    }
    // The first is used again, and the second is then idle the longest.
    assert_eq!(height(documents[0].page(2)), 2);
    assert_eq!(height(documents[MOST_ALIVE].page(1)), 1);
    let ended: Vec<bool> = (documents.iter())
        .map(|fake| !group_runs(&fake.pids()[0]))
        .collect();
    assert_eq!(ended, [false, true, false, false, false]);
    // It is no failure of the document whose worker it was.
    for _ in 0..=MOST_ENDED {
        assert_eq!(height(documents[1].page(1)), 1);
        for fake in &documents[2..] {
            assert_eq!(height(fake.page(1)), 1);
        }
        assert_eq!(height(documents[0].page(1)), 1);
    }
    documents.into_iter().for_each(Fake::end);
}

#[test]
fn a_freed_place_goes_to_the_page_wanted_first_then_to_opens_by_file_then_to_an_outline() {
    let run = Run::new(Rules {
        page: WAIT,
        ..rules()
    });
    let busy = run.full();
    let page = format!(r"{DRAW} ;; outline) printf 'OUTLINE 0 0 whole\n'");
    let [outline, late, early, second, first] = [1, 9, 3, 4, 5].map(|n| run.document(n, &page));
    run.prefer(&[7, 6]);
    // Asked with the last to go first.
    let read = slice(&outline);
    run.until_waiting(1);
    let opened = [opening(&late), opening(&early)];
    run.until_waiting(3);
    let drawn = [6, 7].map(|page| {
        let fake = if page == 6 { &second } else { &first };
        fake.ask(page, &Arc::default())
    });
    run.until_waiting(5);
    release(&busy[0]);
    let _ = came(&read);
    assert!(opened.iter().all(|opened| came(opened).is_ok()));
    assert!(drawn.iter().all(|drawn| came(drawn).is_ok()));
    assert_eq!(run.started(), [5, 4, 3, 9, 1]);
    assert_eq!(run.most(), MOST_ALIVE);
}

#[test]
fn a_request_that_holds_up_a_wanted_page_of_its_document_waits_by_that_page() {
    let run = Run::new(Rules {
        page: WAIT,
        ..rules()
    });
    let busy = run.full();
    let page = format!(r"{DRAW} ;; outline) printf 'OUTLINE 0 0 whole\n'");
    let [holding, other] = [1, 2].map(|file| run.document(file, &page));
    run.prefer(&[7, 6]);
    let read = slice(&holding);
    run.until_waiting(1);
    let first = holding.ask(7, &Arc::default());
    let second = other.ask(6, &Arc::default());
    run.until_waiting(2);
    // The slice waits by its page from its next look on.
    assert!(comes_true(|| run.pool.ranks().contains(&Rank::Page(0))));
    release(&busy[0]);
    let _ = came(&read);
    assert!(came(&first).is_ok() && came(&second).is_ok());
    assert_eq!(run.started()[0], 1);
}

/// Four places at work, one of them on page 1 of the document `first`, which
/// `stops` or is drawn, with the page wanted first behind it; a page wanted
/// after that one waits, of the document `other`. The reply to page 1 holds up
/// the thread of its handle until the test lets it go, so that the other has
/// the time to look.
fn a_page_queued_behind_one_that(stops: bool) {
    let run = Run::new(Rules {
        page: Duration::from_secs(60),
        ..rules()
    });
    let mut busy = run.full();
    busy.pop().unwrap().end();
    let dir = Scratch::new("worker-pool-queued");
    let script = script(&dir, &until_page_1_released(&dir));
    let first = run.document_of(dir, 1, &script);
    run.prefer(&[7, 6]);
    let (stop, page) = (
        Arc::new(AtomicBool::new(false)),
        Page {
            number: 1,
            width: 1,
            tallest: 100,
        },
    );
    let (gate, replied) = held_reply(&first, page, &stop);
    first.until_sent(2);
    let other = run.document(2, DRAW);
    let after = other.ask(6, &Arc::default());
    run.until_waiting(1);
    let before = first.ask(7, &Arc::default());
    match stops {
        true => stop.store(true, Ordering::SeqCst),
        false => release(&first),
    }
    came(&replied);
    // Nothing is to happen: the other has a few looks to take the place.
    std::thread::sleep(3 * SLICE);
    assert_eq!(run.started(), [1]);
    drop(gate);
    assert!(came(&before).is_ok() && came(&after).is_ok());
    let started = match stops {
        // Its worker was ended, and it has the next one.
        true => vec![1, 1, 2],
        false => vec![1, 2],
    };
    assert_eq!(run.started(), started);
}

#[test]
fn a_page_queued_behind_one_that_gives_up_waiting_has_the_place_before_a_page_wanted_later() {
    let run = Run::new(Rules {
        page: Duration::from_secs(60),
        ..rules()
    });
    let busy = run.full();
    run.prefer(&[7, 6]);
    let [first, other] = [1, 2].map(|file| run.document(file, DRAW));
    let (stop, page) = (
        Arc::new(AtomicBool::new(false)),
        Page {
            number: 1,
            width: 1,
            tallest: 100,
        },
    );
    let (gate, stopped) = held_reply(&first, page, &stop);
    run.until_waiting(1);
    let before = first.ask(7, &Arc::default());
    let after = other.ask(6, &Arc::default());
    run.until_waiting(2);
    stop.store(true, Ordering::SeqCst);
    came(&stopped);
    release(&busy[0]);
    // The place that is freed is for page 7, whose handle is held up. Nothing
    // is to happen: the other has a few looks to take it.
    assert!(comes_true(|| run.pool.any() || !run.started().is_empty()));
    std::thread::sleep(3 * SLICE);
    assert!(run.started().is_empty());
    drop(gate);
    assert!(came(&before).is_ok() && came(&after).is_ok());
    assert_eq!(run.started(), [1, 2]);
}

/// Asks `fake` for `page` with a reply that tells on the receiver that it
/// came, and then holds up the thread of the handle until the sender is
/// dropped, [`WAIT`] at most.
fn held_reply(fake: &Fake, page: Page, stop: &Arc<AtomicBool>) -> (mpsc::Sender<()>, Receiver<()>) {
    let (gate, held) = mpsc::channel::<()>();
    let (tell, replied) = mpsc::channel();
    (fake.handle()).page("p1".into(), page, Arc::clone(stop), move |_| {
        let _ = tell.send(());
        let _ = held.recv_timeout(WAIT);
    });
    (gate, replied)
}

/// Page 1 as [`until_released`], and any other drawn at once.
fn until_page_1_released(dir: &Path) -> String {
    format!(
        "if [ $a = 1 ]; then {}; else {DRAW}; fi",
        until_released(dir)
    )
}

#[test]
fn a_page_queued_behind_one_that_is_drawn_keeps_its_worker_from_a_page_wanted_later() {
    a_page_queued_behind_one_that(false);
}

#[test]
fn a_page_queued_behind_one_that_is_stopped_has_the_place_before_a_page_wanted_later() {
    a_page_queued_behind_one_that(true);
}

#[test]
fn a_page_that_is_stopped_reloaded_or_whose_handle_ends_waits_no_longer() {
    let run = Run::new(Rules {
        page: WAIT,
        ..rules()
    });
    let _busy = run.full();
    let [stopped, reloaded, ended] = [1, 2, 3].map(|file| run.document(file, DRAW));
    let stop = Arc::new(AtomicBool::new(false));
    let told = [
        stopped.ask(1, &stop),
        reloaded.ask(1, &Arc::default()),
        ended.ask(1, &Arc::default()),
    ];
    run.until_waiting(3);
    stop.store(true, Ordering::SeqCst);
    assert_eq!(came(&told[0]), Err(Failure::Stopped));
    assert!(reloaded.handle().reload());
    assert_eq!(came(&told[1]), Err(Failure::Stopped));
    ended.end();
    assert_eq!(came(&told[2]), Err(Failure::Stopped));
    assert_eq!(run.pool.waiting(), 0);
    assert!(run.started().is_empty());
}

/// Has `ask` ask a fifth document for something while four others have a page
/// at work that never answers, or an open for it if `opens`, and checks that
/// it comes once those pages are stopped.
fn behind_four_that_never_answer<T, D>(opens: bool, ask: impl Fn(&Fake) -> Receiver<T>, came: D)
where
    D: Fn(Result<T, mpsc::RecvTimeoutError>),
{
    let run = Run::new(Rules {
        page: Duration::from_secs(60),
        open: Duration::from_secs(60),
        ..rules()
    });
    let stop = Arc::new(AtomicBool::new(false));
    let hung: Vec<Fake> = (0..MOST_ALIVE)
        .map(|file| {
            let dir = Scratch::new("worker-pool-hung");
            let mut script = script(&dir, "sleep 100");
            if opens {
                script = script.replacen("open)", "open) sleep 100 ;; never)", 1);
            }
            run.document_of(dir, file, &script)
        })
        .collect();
    let _told: Vec<_> = hung.iter().map(|fake| fake.ask(1, &stop)).collect();
    let sent = if opens { 1 } else { 2 };
    hung.iter().for_each(|fake| fake.until_sent(sent));
    let fifth = run.document(MOST_ALIVE, DRAW);
    let wanted = ask(&fifth);
    run.until_waiting(1);
    // While they are wanted, none is ended for it.
    std::thread::sleep(2 * run.rules.unwanted);
    assert_eq!(run.pool.waiting(), 1);
    stop.store(true, Ordering::SeqCst);
    came(wanted.recv_timeout(WAIT));
    assert_eq!(run.most(), MOST_ALIVE);
    hung.into_iter().for_each(Fake::end);
    fifth.end();
}

/// The same, for a page of the fifth.
fn a_page_behind_four_that_never_answer(opens: bool) {
    let ask = |fifth: &Fake| fifth.ask(2, &Arc::default());
    behind_four_that_never_answer(opens, ask, |page| {
        let drawn = page.map(|page| height(page.map(|page| page.image)));
        assert_eq!(drawn, Ok(2), "the page of the fifth, behind stopped ones");
    });
}

#[test]
fn four_stopped_pages_that_never_answer_do_not_hold_up_a_page_of_a_fifth_document() {
    a_page_behind_four_that_never_answer(false);
}

#[test]
fn four_opens_that_never_answer_for_stopped_pages_do_not_hold_up_a_page_of_a_fifth_document() {
    a_page_behind_four_that_never_answer(true);
}

#[test]
fn four_stopped_pages_that_never_answer_do_not_hold_up_the_open_of_a_fifth_document() {
    behind_four_that_never_answer(false, opening, |opened| {
        let opened = opened.map(|opened| opened.map(|pages| pages.sizes.len()));
        assert_eq!(
            opened,
            Ok(Ok(2)),
            "the open of the fifth, behind stopped pages"
        );
    });
}

mod props;
