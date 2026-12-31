//! Ten documents with one pool: every request is told what came of it, and no
//! more than four workers live, whatever happens to the documents in between.

use proptest::prelude::*;

use super::*;
use crate::testing::props_config;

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
    #[ignore = "slow"]
    fn every_request_of_ten_documents_is_told_with_four_workers_alive_at_most(
        events in prop::collection::vec(event(), 1..=20),
    ) {
        // A stopped page that never answers holds up the pages and the opens
        // that wait for this long. The page limit is short, so that the
        // page that hangs on purpose ends as soon as it did before.
        let run = Run::new(Rules {
            unwanted: Duration::from_millis(20),
            page: HUNG,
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
