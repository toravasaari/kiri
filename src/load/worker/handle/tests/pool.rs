//! The handles of several documents with one pool of workers: how many live at
//! once, which request goes first, and what a request that waits is told.

use proptest::prelude::*;
use rustix::process::{Pid, test_kill_process};

use super::super::super::pool::MOST_ALIVE;
use super::*;
use crate::testing::props_config;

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
        let start = Instant::now();
        while self.pool.waiting() != count && start.elapsed() < WAIT {
            std::thread::sleep(Duration::from_millis(2));
        }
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
    // The slice looks again at how far it is within a slice of its wait.
    std::thread::sleep(3 * SLICE);
    release(&busy[0]);
    let _ = came(&read);
    assert!(came(&first).is_ok() && came(&second).is_ok());
    assert_eq!(run.started()[0], 1);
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

/// Asks for a page of a fifth document while four others have a page at work
/// that never answers, or an open for it if `opens`, and checks that it is
/// drawn once those pages are stopped.
fn a_page_behind_four_that_never_answer(opens: bool) {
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
    let wanted = fifth.ask(2, &Arc::default());
    run.until_waiting(1);
    // While they are wanted, none is ended for it.
    std::thread::sleep(2 * run.rules.unwanted);
    assert_eq!(run.pool.waiting(), 1);
    stop.store(true, Ordering::SeqCst);
    let drawn = wanted
        .recv_timeout(WAIT)
        .map(|page| height(page.map(|page| page.image)));
    assert_eq!(drawn, Ok(2), "the page of the fifth, behind stopped ones");
    assert_eq!(run.most(), MOST_ALIVE);
    hung.into_iter().for_each(Fake::end);
    fifth.end();
}

#[test]
fn four_stopped_pages_that_never_answer_do_not_hold_up_a_page_of_a_fifth_document() {
    a_page_behind_four_that_never_answer(false);
}

#[test]
fn four_opens_that_never_answer_for_stopped_pages_do_not_hold_up_a_page_of_a_fifth_document() {
    a_page_behind_four_that_never_answer(true);
}

/// Waits a moment for the page `number` to be sent to the worker of `fake`,
/// which it is not while another request is at work or no place is free.
fn until_at_work(fake: &Fake, number: usize) {
    let start = Instant::now();
    let sent = format!("page {number}");
    while !fake.log().contains(&sent) && start.elapsed() < Duration::from_millis(30) {
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// What happens to the documents of a run, one after the other.
#[derive(Clone, Copy, Debug)]
enum Event {
    /// The document `.0` is asked for the page `.1`.
    Page(usize, usize),
    /// It is opened.
    Open(usize),
    /// Its page asked last is stopped.
    Stop(usize),
    /// It is asked for a page that never answers, which is then stopped.
    Hang(usize),
    /// Its worker ends at a page.
    Fatal(usize),
    /// It is read again.
    Reload(usize),
    /// Its handle ends.
    Drop(usize),
    /// What was asked first and not heard yet is waited for.
    Hear,
}

const DOCUMENTS: usize = 10;

/// The page that ends its worker: by an exit, since a crash waits for the
/// system to take its core dump, which may take longer than a page may.
const FATAL: usize = 9;

/// The page that never answers.
const HANG: usize = 8;

fn event() -> impl Strategy<Value = Event> {
    let of = || 0..DOCUMENTS;
    prop_oneof![
        10 => (of(), 1usize..=4).prop_map(|(of, page)| Event::Page(of, page)),
        4 => of().prop_map(Event::Open),
        3 => of().prop_map(Event::Stop),
        2 => of().prop_map(Event::Hang),
        1 => of().prop_map(Event::Fatal),
        1 => of().prop_map(Event::Reload),
        1 => of().prop_map(Event::Drop),
        2 => Just(Event::Hear),
    ]
}

/// A page that was asked for: of which document, what it is told, its stop,
/// and whether it may come to nothing.
struct Asked {
    of: usize,
    number: usize,
    told: Receiver<Result<Drawn, Failure>>,
    stop: Arc<AtomicBool>,
    /// Whether it was stopped, or its document reloaded or ended.
    given_up: bool,
}

/// Waits for `asked` and checks what it is told.
fn heard(asked: &Asked) -> Result<(), TestCaseError> {
    let told = came(&asked.told).map(|page| page.image.height() as usize);
    match told {
        Ok(height) => prop_assert_eq!(height, asked.number),
        Err(Failure::Stopped) => prop_assert!(asked.given_up),
        Err(Failure::Slow) => prop_assert_eq!(asked.number, HANG),
        Err(why) => prop_assert!(asked.number == FATAL, "page {}: {why:?}", asked.number),
    }
    Ok(())
}

proptest! {
    #![proptest_config(props_config())]

    #[test]
    fn every_request_of_ten_documents_is_told_with_four_workers_alive_at_most(
        events in prop::collection::vec(event(), 1..=20),
    ) {
        // A stopped page that never answers holds up what is no page, such as
        // an open, until its time is up.
        let run = Run::new(Rules {
            unwanted: Duration::from_millis(20),
            ..rules()
        });
        let page = format!(
            "case $a in {FATAL}) exit 3 ;; {HANG}) sleep 100 ;; esac; {DRAW}"
        );
        let mut documents: Vec<Option<Fake>> = (0..DOCUMENTS)
            .map(|file| Some(run.document(file, &page)))
            .collect();
        run.prefer(&[2, 3, 1]);
        let (mut pages, mut hung, mut opens) = (Vec::<Asked>::new(), Vec::new(), Vec::new());
        // Few enough that no document reaches the limit on ended workers.
        let mut fatal = [0; DOCUMENTS];
        for event in events {
            match event {
                Event::Page(of, _) | Event::Hang(of) | Event::Fatal(of) => {
                    let number = match event {
                        Event::Page(_, number) => number,
                        Event::Hang(_) => HANG,
                        _ => FATAL,
                    };
                    fatal[of] += usize::from(number >= HANG);
                    if let Some(fake) = &documents[of]
                        && (number < HANG || fatal[of] < MOST_ENDED)
                    {
                        let stop = Arc::default();
                        let told = fake.ask(number, &stop);
                        let given_up = number == HANG;
                        if given_up {
                            until_at_work(fake, HANG);
                            stop.store(true, Ordering::SeqCst);
                        }
                        let asked = Asked { of, number, told, stop, given_up };
                        // One that never answers is heard last, since it goes on
                        // until its time is up when nothing waits for it.
                        match number {
                            HANG => hung.push(asked),
                            _ => pages.push(asked),
                        }
                    }
                }
                Event::Open(of) => opens.extend(documents[of].as_ref().map(|fake| (of, false, opening(fake)))),
                Event::Stop(of) => {
                    if let Some(asked) = pages.iter_mut().rfind(|asked| asked.of == of) {
                        asked.stop.store(true, Ordering::SeqCst);
                        asked.given_up = true;
                    }
                }
                Event::Reload(of) | Event::Drop(of) => {
                    let ends = matches!(event, Event::Drop(_));
                    for asked in pages.iter_mut().filter(|asked| asked.of == of) {
                        asked.given_up = true;
                    }
                    for (_, given_up, _) in opens.iter_mut().filter(|(asked, ..)| *asked == of) {
                        *given_up = true;
                    }
                    if ends && let Some(fake) = documents[of].take() {
                        fake.end();
                    } else if let Some(fake) = &documents[of] {
                        fake.handle().reload();
                    }
                }
                Event::Hear => {
                    if !pages.is_empty() {
                        heard(&pages.remove(0))?;
                    }
                }
            }
        }
        for asked in &pages {
            heard(asked)?;
        }
        for (_, given_up, opened) in &opens {
            let opened = came(opened);
            prop_assert!(opened.is_ok() || *given_up, "{opened:?}");
        }
        prop_assert!(run.most() <= MOST_ALIVE, "{} workers at once", run.most());
        documents.into_iter().flatten().for_each(Fake::end);
        for asked in &hung {
            heard(asked)?;
        }
        prop_assert_eq!(run.pool.waiting(), 0);
    }
}
