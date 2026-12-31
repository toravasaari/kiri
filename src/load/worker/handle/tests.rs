use std::collections::HashMap;
use std::path::Path;
use std::sync::mpsc::{self, Receiver};

use image::RgbaImage;

use super::super::pool::WorkerPool;
use super::*;
use crate::testing::{Scratch, arranged, comes_true, group_runs, timing_off};

/// The longest a test waits for anything.
const WAIT: Duration = Duration::from_secs(10);

/// Draws page `$a`, `$b` pixels wide and `$a` tall.
const DRAW: &str = r#"n=$((4*a*b)); printf 'RGBA %d %d %d\n' $n $b $a; head -c $n /dev/zero"#;

/// The limit of a request that a fake worker answers, and so does not run
/// out in a passing test. It is below [`WAIT`], so that the owner hears
/// `Slow` before the test's own wait ends.
const LIMIT: Duration = Duration::from_secs(8);

/// The limit of a request that a test leaves hanging on purpose, as the
/// 2 s that [`LIMIT`] replaced: the test takes as long as it did, and a
/// request that is not answered in time still reads as `Slow`.
const HUNG: Duration = Duration::from_secs(2);

/// The rules of a fake worker: long limits, so that a slow machine does not
/// fail a request that kiri handles right, and no mark.
fn rules() -> Rules {
    Rules {
        open: LIMIT,
        page: LIMIT,
        outline: LIMIT,
        text: LIMIT,
        slow_text: Duration::from_millis(100),
        unwanted: Duration::from_millis(200),
        mark: usize::MAX,
    }
}

/// A limit past [`WAIT`]: a request kept to it is not heard of while the test
/// waits for it, and no test that passes waits it out.
const UNHEARD: Duration = Duration::from_secs(20);

/// The rules of a test of one short limit, which it sets: every other limit is
/// [`UNHEARD`], so that a request kept to another one fails the test. A bound
/// on the time `Slow` takes would not tell as much: a limit counts the time
/// kiri ran, which a stalled machine stretches.
fn unheard() -> Rules {
    Rules {
        open: UNHEARD,
        page: UNHEARD,
        outline: UNHEARD,
        text: UNHEARD,
        ..rules()
    }
}

/// Fails when a request asked at `start` was given up before its `limit`. A
/// limit counts no more than the time that passed, so no machine is too slow
/// for this.
fn not_before(start: Instant, limit: Duration) {
    let took = start.elapsed();
    assert!(took >= limit, "given up {took:?} into a limit of {limit:?}");
}

/// A seat in a pool of its own, as the handle of a lone document has.
fn alone() -> Seat {
    WorkerPool::default().seat(0)
}

/// Defines the shell function `mark`, which makes a file in the directory
/// `$dir`, with its argument in the name and no process started: the time the
/// file changed is the time of the mark.
const MARK: &str = r#"marked=0
        mark() { marked=$((marked + 1)); : > "$dir/mark-$1-$$-$marked"; }"#;

/// The script of a fake worker in `dir`: it notes its process id in `pids`
/// and the words of each request in `log`, opens any document as two pages
/// (as many as the file `pages` says, when there is one, or claims 10^9 of
/// them when it says `huge`), and does `page`
/// for a page, with the page's number in `$a` and its width in `$b`. It makes a
/// mark ([`MARK`]) once it has answered an open.
fn script(dir: &Path, page: &str) -> String {
    let dir = dir.display();
    format!(
        r#"dir='{dir}'; {MARK}
        echo $$ >> '{dir}/pids'
        while read -r w a b; do
          echo "$w $a" >> '{dir}/log'
          case $w in
            open)
              dd bs=1 count=$b of=/dev/null 2>/dev/null
              inode=$(cat '{dir}/ident' 2>/dev/null)
              if [ -n "$inode" ]; then printf 'FILE 0 1 %s 100 1 0\n' "$inode"; fi
              if [ "$(cat '{dir}/pages' 2>/dev/null)" = 3 ]; then
                printf 'PAGES 12 3\n1 1\n1 1\n1 1\n'
              elif [ "$(cat '{dir}/pages' 2>/dev/null)" = huge ]; then
                printf 'PAGES 0 1000000000\n'
              else
                printf 'PAGES 8 2\n1 1\n1 1\n'
              fi
              mark opened ;;
            page) {page} ;;
          esac
        done"#
    )
}

/// A handle of fake workers, and the directory they note in.
struct Fake {
    handle: Option<Handle>,
    dir: Scratch,
}

impl Fake {
    /// A fake that does `page` for a page, as [`script`] says.
    fn new(page: &str) -> Fake {
        Fake::with(page, rules(), Order::default())
    }

    fn with(page: &str, rules: Rules, order: Order) -> Fake {
        let dir = Scratch::new("worker-handle");
        let spawn = spawn::script(&script(&dir, page));
        Fake::of(dir, spawn, rules, order)
    }

    /// A fake of the workers `spawn` starts, which note in `dir`.
    fn of(dir: Scratch, spawn: Spawn, rules: Rules, order: Order) -> Fake {
        Fake::seated(dir, spawn, rules, (alone(), order))
    }

    /// [`Fake::of`], with a seat in a pool.
    fn seated(dir: Scratch, spawn: Spawn, rules: Rules, (seat, order): (Seat, Order)) -> Fake {
        let source = Source::Path("a.pdf".into());
        let handle = Handle::start_with(source, spawn, rules, seat, order).unwrap();
        Fake {
            handle: Some(handle),
            dir,
        }
    }

    fn handle(&self) -> &Handle {
        self.handle.as_ref().unwrap()
    }

    /// Asks for page `number` as the picture `p<number>`, stopped by
    /// `stop`, and gives what came on the receiver.
    fn ask(&self, number: usize, stop: &Arc<AtomicBool>) -> Receiver<Result<Drawn, Failure>> {
        let (sender, receiver) = mpsc::channel();
        let page = Page {
            number,
            width: 1,
            tallest: 100,
        };
        let key = ImageKey::from(format!("p{number}"));
        self.handle()
            .page(key, page, Arc::clone(stop), move |result| {
                let _ = sender.send(result);
            });
        receiver
    }

    /// Page `number`, or why there is none.
    fn page(&self, number: usize) -> Result<RgbaImage, Failure> {
        self.came(number).map(|page| page.image)
    }

    /// Page `number` as the handle gives it, or why there is none.
    fn came(&self, number: usize) -> Result<Drawn, Failure> {
        self.ask(number, &Arc::default())
            .recv_timeout(WAIT)
            .unwrap()
    }

    /// The pages of the document, or why there are none; those that came are
    /// shown from then on, as the pager shows them.
    fn open(&self) -> Result<Pages, Failure> {
        let opened = self.open_unshown();
        self.show(&opened);
        opened
    }

    /// Takes in what an open came to, as the pager does: it shows pages that
    /// came, and refuses a document of none.
    fn show(&self, opened: &Result<Pages, Failure>) -> bool {
        let listed = opened.as_ref().ok().filter(|pages| !pages.sizes.is_empty());
        if let Some(pages) = listed {
            self.handle().adopt(pages.clone());
        }
        listed.is_some()
    }

    /// What an open came to, which nobody shows yet.
    fn open_unshown(&self) -> Result<Pages, Failure> {
        let (sender, receiver) = mpsc::channel();
        self.handle().open(move |result| {
            let _ = sender.send(result);
        });
        receiver.recv_timeout(WAIT).unwrap()
    }

    fn lines(&self, name: &str) -> Vec<String> {
        let text = std::fs::read_to_string(self.dir.join(name)).unwrap_or_default();
        text.lines().map(str::to_owned).collect()
    }

    /// The process ids of the workers started, in order.
    fn pids(&self) -> Vec<String> {
        self.lines("pids")
    }

    /// The requests the workers were sent, in order.
    fn log(&self) -> Vec<String> {
        self.lines("log")
    }

    /// Waits until the workers have been sent `count` requests.
    fn until_sent(&self, count: usize) {
        let sent = comes_true(|| self.log().len() >= count);
        assert!(sent, "{:?}", self.log());
    }

    /// Whether the machine was quick enough for a test of a short `limit`, by
    /// the marks of the workers and one made now: half of the limit passed
    /// between no two that follow each other, but after a worker that marked
    /// that it hangs on purpose. A request that the machine was too slow to
    /// answer under the limit leaves such a gap. So does a kiri that is itself
    /// slow between two marks, so the error carries what the run `returned`.
    fn in_time(&self, limit: Duration, returned: impl std::fmt::Debug) -> Result<(), String> {
        std::fs::write(self.dir.join("mark-end"), "").unwrap();
        let mut marks: Vec<_> = std::fs::read_dir(&*self.dir)
            .unwrap()
            .map(Result::unwrap)
            .filter_map(|entry| {
                let name = entry.file_name().into_string().unwrap();
                let at = entry.metadata().unwrap().modified().unwrap();
                // The count of the worker's marks orders two of the same time.
                let count = name.rsplit('-').next().and_then(|count| count.parse().ok());
                name.starts_with("mark-")
                    .then_some((at, count.unwrap_or(usize::MAX), name))
            })
            .collect();
        marks.sort();
        for pair in marks.windows(2) {
            let [(before, _, from), (after, _, to)] = pair else {
                unreachable!("a window of two")
            };
            let gap = after.duration_since(*before).unwrap_or_default();
            if !from.starts_with("mark-hung-") && gap >= limit / 2 {
                return Err(format!(
                    "{gap:?} from {from} to {to}, under a limit of {limit:?}; \
                     the run returned {returned:?}"
                ));
            }
        }
        Ok(())
    }

    /// Ends the handle, and checks that no process of any of its workers is
    /// left.
    fn end(mut self) {
        drop(self.handle.take());
        for pid in self.pids() {
            assert!(gone(&pid), "a process of the worker {pid} runs");
        }
    }
}

/// Whether no process of the group `group` runs, waiting a moment for
/// those killed to end: one that is not the group's leader is reaped by
/// init.
fn gone(group: &str) -> bool {
    comes_true(|| !group_runs(group))
}

/// How tall a page that came is, which the fake makes its number.
fn height(page: Result<RgbaImage, Failure>) -> u32 {
    page.unwrap().height()
}

#[test]
fn two_requests_are_answered_in_order_by_one_worker() {
    let fake = Fake::new(DRAW);
    assert_eq!(height(fake.page(1)), 1);
    assert_eq!(height(fake.page(2)), 2);
    assert_eq!(fake.log(), ["open path", "page 1", "page 2"]);
    assert_eq!(fake.pids().len(), 1);
    fake.end();
}

/// What a fake worker does for `then`, once the file `go` is in `dir`.
fn until_released(dir: &Path, then: &str) -> String {
    let go = dir.join("go");
    format!(
        "while [ ! -e '{}' ]; do sleep 0.01; done; {then}",
        go.display()
    )
}

/// Makes the file that [`until_released`] waits for in `dir`.
fn release(dir: &Path) {
    std::fs::write(dir.join("go"), "").unwrap();
}

/// Asks for page 1 of `fake` with a reply that holds the handle's thread
/// until the sender given back is dropped or sent to, once the page is
/// drawn.
fn held(fake: &Fake, done: &mpsc::Sender<usize>) -> mpsc::Sender<()> {
    let (gate, held) = mpsc::channel::<()>();
    let (started, start) = mpsc::channel();
    let done = done.clone();
    let page = Page {
        number: 1,
        width: 1,
        tallest: 100,
    };
    fake.handle()
        .page("p1".into(), page, Arc::default(), move |result| {
            let _ = started.send(());
            let _ = held.recv_timeout(WAIT);
            let _ = done.send(result.map_or(0, |page| page.image.height() as usize));
        });
    start.recv_timeout(WAIT).unwrap();
    gate
}

#[test]
fn the_page_the_view_wants_first_goes_before_those_that_came_first() {
    let order = Order::default();
    let fake = Fake::with(DRAW, rules(), order.clone());
    let place = |(at, name): (usize, &&str)| (ImageKey::from(*name), at);
    order.set(
        ["p3", "p2"]
            .iter()
            .enumerate()
            .map(place)
            .collect::<HashMap<_, _>>(),
    );
    let (done, drawn) = mpsc::channel();
    let gate = held(&fake, &done);
    let replies: Vec<_> = [4, 2, 3].map(|n| fake.ask(n, &Arc::default())).into();
    drop(gate);
    for reply in replies {
        reply.recv_timeout(WAIT).unwrap().unwrap();
    }
    assert_eq!(drawn.recv_timeout(WAIT).unwrap(), 1);
    assert_eq!(
        fake.log(),
        ["open path", "page 1", "page 3", "page 2", "page 4"]
    );
    fake.end();
}

#[test]
fn a_stopped_request_is_not_sent_and_its_owner_is_told() {
    let fake = Fake::new(DRAW);
    let (done, _) = mpsc::channel();
    let gate = held(&fake, &done);
    let stop = Arc::new(AtomicBool::new(false));
    let stopped = fake.ask(2, &stop);
    stop.store(true, Ordering::SeqCst);
    let third = fake.ask(3, &Arc::default());
    drop(gate);
    assert_eq!(stopped.recv_timeout(WAIT).unwrap(), Err(Failure::Stopped));
    assert_eq!(
        height(third.recv_timeout(WAIT).unwrap().map(|page| page.image)),
        3
    );
    assert_eq!(fake.log(), ["open path", "page 1", "page 3"]);
    fake.end();
}

#[test]
fn a_worker_that_hangs_is_killed_at_the_time_limit_and_the_next_request_starts_a_new_one() {
    // Page 2 as `DRAW` draws it, but with no process to start: the new
    // worker has the same short limit for it.
    let drawn = r"printf 'RGBA 8 1 2\n\000\000\000\000\000\000\000\000'";
    let page = format!("if [ $a = 1 ]; then mark hung; sleep 30; else {drawn}; mark done; fi");
    let limit = Duration::from_millis(500);
    let rules = Rules {
        page: limit,
        ..unheard()
    };
    // The situation: page 2 was answered well within the limit.
    let (fake, hung, next) = arranged(|_| {
        let fake = Fake::with(&page, rules, Order::default());
        let start = Instant::now();
        let hung = fake.page(1);
        not_before(start, limit);
        let first = fake.pids()[0].clone();
        assert!(gone(&first), "the hung worker {first} runs");
        let next = fake.page(2);
        let height = next.as_ref().map(RgbaImage::height);
        fake.in_time(limit, (&hung, height))?;
        Ok((fake, hung, next))
    });
    assert_eq!(hung, Err(Failure::Slow));
    assert_eq!(height(next), 2);
    assert_eq!(fake.pids().len(), 2);
    fake.end();
}

#[test]
#[ignore = "slow"]
fn a_page_larger_than_a_pipe_that_comes_while_kiri_is_stopped_is_not_late() {
    // The stop is a SIGSTOP of the whole process, which would freeze the
    // other tests of a `cargo test` run, so the test runs in a process of
    // its own.
    crate::testing::passes_alone(
        &std::env::current_exe().unwrap(),
        "load::worker::handle::tests::the_page_that_comes_while_kiri_is_stopped_is_not_late__child",
    );
}

#[test]
#[ignore = "run by a_page_larger_than_a_pipe_that_comes_while_kiri_is_stopped_is_not_late"]
fn the_page_that_comes_while_kiri_is_stopped_is_not_late__child() {
    if timing_off() {
        return;
    }
    // The worker stops kiri, then writes 400,000 bytes into a pipe of 64 KiB,
    // so it waits for kiri to read. kiri is continued 1.5 s after the stop:
    // longer than the page's limit of one second. The time it was stopped is
    // not the time the page took, so the page still comes.
    let dir = Scratch::new("worker-stopped");
    let pid = std::process::id();
    let stopped = dir.join("stopped");
    let page = format!(
        "kill -STOP {pid} && : > '{}'; \
         n=$((4*b*100)); printf 'RGBA %d %d 100\\n' $n $b; head -c $n /dev/zero",
        stopped.display()
    );
    let rules = Rules {
        page: Duration::from_secs(1),
        ..rules()
    };
    let spawn = spawn::script(&script(&dir, &page));
    let fake = Fake::of(dir, spawn, rules, Order::default());
    assert!(fake.open().is_ok());
    // A process of its own continues kiri, once the worker has stopped it.
    let mut wake = std::process::Command::new("sh")
        .arg("-c")
        .arg(format!(
            "i=0; while [ ! -e '{}' ] && [ $i -lt 1000 ]; do sleep 0.01; i=$((i+1)); done; \
             sleep 1.5; kill -CONT {pid}",
            stopped.display()
        ))
        .spawn()
        .unwrap();
    let (sender, receiver) = mpsc::channel();
    let key = ImageKey::from(String::from("wide"));
    let page = Page {
        number: 1,
        width: 1000,
        tallest: 100,
    };
    fake.handle()
        .page(key, page, Arc::default(), move |result| {
            let _ = sender.send(result);
        });
    let came = receiver.recv_timeout(WAIT).unwrap();
    assert!(wake.wait().unwrap().success());
    // Without the stop the page is not late, and nothing is tested.
    assert!(stopped.exists(), "kiri was not stopped");
    assert_eq!(came.map(|drawn| drawn.image.dimensions()), Ok((1000, 100)));
    fake.end();
}

#[test]
fn a_worker_ended_by_a_signal_is_told_by_it_and_the_next_page_starts_a_new_one() {
    let cases = [
        // A fresh worker killed is told at once: it was not there before.
        (KILL, Failure::Killed(9)),
        ("kill -XCPU $$", Failure::Cpu),
        (ABORT, Failure::Heap),
        (
            "printf 'ERROR 9\\nencrypted'",
            Failure::Undrawn("encrypted".into()),
        ),
        (
            "printf 'RGBA 4 2 1\\n'",
            Failure::Protocol("a page 2 pixels wide, asked 1".into()),
        ),
    ];
    for (dies, told) in cases {
        let page = format!("if [ $a = 1 ]; then {dies}; else {DRAW}; fi");
        let fake = Fake::new(&page);
        assert_eq!(fake.page(1), Err(told.clone()), "{dies}");
        assert_eq!(height(fake.page(2)), 2, "{dies}");
        // An error answer leaves the worker as it was.
        let workers = if matches!(told, Failure::Undrawn(ref why) if why == "encrypted") {
            1
        } else {
            2
        };
        assert_eq!(fake.pids().len(), workers, "{dies}");
        fake.end();
    }
}

#[test]
fn a_worker_ended_by_sigbus_leaves_the_file_changed_until_a_reload() {
    let fake = Fake::new(&format!(
        "if [ $a = 1 ]; then kill -BUS $$; else {DRAW}; fi"
    ));
    assert_eq!(fake.page(1), Err(Failure::Changed));
    assert_eq!(fake.page(2), Err(Failure::Changed));
    assert_eq!(fake.pids().len(), 1);
    assert!(fake.handle().reload());
    assert_eq!(height(fake.page(2)), 2);
    assert_eq!(fake.pids().len(), 2);
    fake.end();
}

#[test]
fn a_worker_that_ended_while_idle_gives_way_to_a_new_one() {
    let page =
        format!("{DRAW}; if [ $a = 1 ]; then (sleep 0.2; kill -KILL $$) >/dev/null 2>&1 & fi");
    let fake = Fake::new(&page);
    assert_eq!(height(fake.page(1)), 1);
    let first = fake.pids()[0].clone();
    assert!(gone(&first), "the worker {first} runs");
    assert_eq!(height(fake.page(2)), 2);
    assert_eq!(fake.pids().len(), 2);
    fake.end();
}

/// Aborts as at the heap limit.
const ABORT: &str = "echo 'memory allocation of 8 bytes failed' >&2; kill -ABRT $$";

/// Killed from outside, as by the user or the out-of-memory killer.
const KILL: &str = "kill -KILL $$";

/// Crashes its worker, which is not asked again.
const CRASH: &str = "kill -SEGV $$";

/// How a page whose worker crashed is told.
fn crashed() -> Result<u32, Failure> {
    Err(Failure::Undrawn("the worker ended by signal 11".into()))
}

/// A page that does `first` the first time page 2 is asked of any worker,
/// as a marker file in `dir` notes, `then` each time after, and draws any
/// other page.
fn at_page_2(dir: &Scratch, first: &str, then: &str) -> String {
    let marker = dir.join("asked");
    let marker = marker.display();
    format!(
        "if [ $a != 2 ]; then {DRAW}; elif [ ! -e '{marker}' ]; then touch '{marker}'; {first}; else {then}; fi"
    )
}

#[test]
fn a_page_past_the_heap_limit_after_others_is_asked_once_more_of_a_new_worker() {
    let dir = Scratch::new("worker-heap-once");
    let fake = Fake::new(&at_page_2(&dir, ABORT, DRAW));
    assert_eq!(height(fake.page(1)), 1);
    assert_eq!(height(fake.page(2)), 2);
    assert_eq!(
        fake.log(),
        ["open path", "page 1", "page 2", "open path", "page 2"]
    );
    assert_eq!(fake.pids().len(), 2);
    fake.end();
}

#[test]
fn a_page_whose_worker_was_killed_after_others_is_asked_once_more_of_a_new_worker() {
    for kill in [KILL, "kill -TERM $$"] {
        let dir = Scratch::new("worker-killed-once");
        let fake = Fake::new(&at_page_2(&dir, kill, DRAW));
        assert_eq!(fake.page(1).map(|page| page.height()), Ok(1), "{kill}");
        assert_eq!(fake.page(2).map(|page| page.height()), Ok(2), "{kill}");
        assert_eq!(
            fake.log(),
            ["open path", "page 1", "page 2", "open path", "page 2"],
            "{kill}"
        );
        assert_eq!(fake.pids().len(), 2, "{kill}");
        fake.end();
    }
}

#[test]
fn a_page_whose_worker_is_killed_again_is_told() {
    let fake = Fake::new(&format!("if [ $a = 2 ]; then {KILL}; else {DRAW}; fi"));
    assert_eq!(fake.page(1).map(|page| page.height()), Ok(1));
    assert_eq!(
        fake.page(2).map(|page| page.height()),
        Err(Failure::Killed(9))
    );
    assert_eq!(
        fake.log(),
        ["open path", "page 1", "page 2", "open path", "page 2"]
    );
    assert_eq!(fake.pids().len(), 2);
    fake.end();
}

#[test]
fn a_page_that_crashes_its_worker_after_others_is_told_at_once() {
    let fake = Fake::new(&format!("if [ $a = 2 ]; then {CRASH}; else {DRAW}; fi"));
    assert_eq!(fake.page(1).map(|page| page.height()), Ok(1));
    assert_eq!(fake.page(2).map(|page| page.height()), crashed());
    assert_eq!(fake.log(), ["open path", "page 1", "page 2"]);
    assert_eq!(fake.pids().len(), 1);
    fake.end();
}

#[test]
#[ignore = "slow"]
fn a_worker_that_closed_its_output_and_stayed_is_killed_and_its_page_asked_again() {
    // Takes about a second: `Living::end` gives the worker `GRACE` to end by
    // itself before it kills it.
    let dir = Scratch::new("worker-closed-once");
    let fake = Fake::new(&at_page_2(&dir, "exec >&-; sleep 30", DRAW));
    assert_eq!(fake.page(1).map(|page| page.height()), Ok(1));
    assert_eq!(fake.page(2).map(|page| page.height()), Ok(2));
    assert_eq!(
        fake.log(),
        ["open path", "page 1", "page 2", "open path", "page 2"]
    );
    assert_eq!(fake.pids().len(), 2);
    fake.end();
}

#[test]
fn a_heap_abort_and_a_kill_of_one_page_are_one_retry_in_all() {
    // The heap first, then a kill of the new worker: the kill is told.
    let dir = Scratch::new("worker-heap-then-killed");
    let fake = Fake::new(&at_page_2(&dir, ABORT, KILL));
    assert_eq!(fake.page(1).map(|page| page.height()), Ok(1));
    assert_eq!(
        fake.page(2).map(|page| page.height()),
        Err(Failure::Killed(9))
    );
    assert_eq!(fake.pids().len(), 2);
    fake.end();
    // A kill first, then the heap in the new worker: the heap is told.
    let dir = Scratch::new("worker-killed-then-heap");
    let fake = Fake::new(&at_page_2(&dir, KILL, ABORT));
    assert_eq!(fake.page(1).map(|page| page.height()), Ok(1));
    assert_eq!(fake.page(2).map(|page| page.height()), Err(Failure::Heap));
    assert_eq!(fake.pids().len(), 2);
    fake.end();
}

#[test]
fn a_heap_abort_is_told_after_earlier_pages_said_much_on_standard_error() {
    let page =
        format!("if [ $a = 2 ]; then {ABORT}; else head -c 100000 /dev/zero >&2; {DRAW}; fi");
    let fake = Fake::new(&page);
    assert_eq!(height(fake.page(1)), 1);
    assert_eq!(fake.page(2), Err(Failure::Heap));
    assert_eq!(
        fake.log(),
        ["open path", "page 1", "page 2", "open path", "page 2"]
    );
    fake.end();
}

#[test]
fn a_page_past_the_heap_limit_is_asked_again_only_once() {
    let fake = Fake::new(&format!("if [ $a = 2 ]; then {ABORT}; else {DRAW}; fi"));
    assert_eq!(height(fake.page(1)), 1);
    assert_eq!(fake.page(2), Err(Failure::Heap));
    assert_eq!(fake.pids().len(), 2);
    fake.end();
}

#[test]
fn a_fresh_worker_past_the_heap_limit_is_told_at_once() {
    let fake = Fake::new(ABORT);
    assert_eq!(fake.page(1), Err(Failure::Heap));
    assert_eq!(fake.pids().len(), 1);
    fake.end();
}

#[test]
fn a_worker_whose_pages_pass_the_mark_gives_way_to_a_new_one() {
    let rules = Rules { mark: 8, ..rules() };
    let fake = Fake::with(DRAW, rules, Order::default());
    // Four bytes, under the mark; then eight more, past it.
    assert_eq!(height(fake.page(1)), 1);
    assert_eq!(height(fake.page(2)), 2);
    assert_eq!(fake.pids().len(), 1);
    assert_eq!(height(fake.page(1)), 1);
    assert_eq!(fake.pids().len(), 2);
    fake.end();
}

#[test]
fn an_unwanted_page_at_work_gives_way_to_a_wanted_one_after_a_while() {
    let page = format!("if [ $a = 1 ]; then sleep 30; else {DRAW}; fi");
    let rules = Rules {
        page: WAIT,
        ..rules()
    };
    let fake = Fake::with(&page, rules, Order::default());
    let stop = Arc::new(AtomicBool::new(false));
    let unwanted = fake.ask(1, &stop);
    fake.until_sent(2);
    stop.store(true, Ordering::SeqCst);
    let wanted = fake.ask(2, &Arc::default());
    assert_eq!(unwanted.recv_timeout(WAIT).unwrap(), Err(Failure::Stopped));
    assert_eq!(
        height(wanted.recv_timeout(WAIT).unwrap().map(|page| page.image)),
        2
    );
    assert_eq!(fake.pids().len(), 2);
    fake.end();
}

#[test]
fn an_unwanted_page_at_work_is_waited_for_when_nothing_wanted_waits() {
    let page = format!("if [ $a = 1 ]; then sleep 0.5; fi; {DRAW}");
    let fake = Fake::new(&page);
    let stop = Arc::new(AtomicBool::new(false));
    let unwanted = fake.ask(1, &stop);
    fake.until_sent(2);
    stop.store(true, Ordering::SeqCst);
    assert_eq!(
        height(unwanted.recv_timeout(WAIT).unwrap().map(|page| page.image)),
        1
    );
    assert_eq!(height(fake.page(2)), 2);
    assert_eq!(fake.pids().len(), 1);
    fake.end();
}

#[test]
fn what_a_worker_says_on_standard_error_does_not_hold_it_up() {
    let page = format!("head -c 300000 /dev/zero >&2; {DRAW}");
    let fake = Fake::new(&page);
    assert_eq!(height(fake.page(1)), 1);
    assert_eq!(height(fake.page(2)), 2);
    fake.end();
}

#[test]
fn reloading_ends_the_worker_and_the_new_one_s_pages_are_the_baseline() {
    let fake = Fake::new(DRAW);
    assert_eq!(fake.open().unwrap().sizes.len(), 2);
    std::fs::write(fake.dir.join("pages"), "3").unwrap();
    // The worker that lives has the document open as it was.
    assert_eq!(fake.open().unwrap().sizes.len(), 2);
    assert!(fake.handle().reload());
    assert_eq!(fake.open().unwrap().sizes.len(), 3);
    assert_eq!(height(fake.page(3)), 3);
    assert_eq!(fake.pids().len(), 2);
    let first = fake.pids()[0].clone();
    assert!(gone(&first), "the old worker {first} runs");
    fake.end();
}

#[test]
fn a_reload_claiming_more_pages_than_the_ceiling_is_refused() {
    let fake = Fake::new(DRAW);
    assert_eq!(fake.open().unwrap().sizes.len(), 2);
    std::fs::write(fake.dir.join("pages"), "huge").unwrap();
    assert!(fake.handle().reload());
    let said = "an open claiming 1000000000 pages, more than 100000";
    assert_eq!(fake.open(), Err(Failure::Protocol(said.into())));
    fake.end();
}

#[test]
fn a_new_worker_that_finds_other_pages_tells_that_the_file_changed() {
    let fake = Fake::new(&format!(
        "if [ $a = 1 ]; then kill -KILL $$; else {DRAW}; fi"
    ));
    assert_eq!(fake.open().unwrap().sizes.len(), 2);
    assert!(fake.page(1).is_err());
    std::fs::write(fake.dir.join("pages"), "3").unwrap();
    assert_eq!(fake.page(2), Err(Failure::Changed));
    assert_eq!(fake.pids().len(), 2);
    // Remembered: no worker starts to find it again.
    assert_eq!(fake.page(2), Err(Failure::Changed));
    assert_eq!(fake.pids().len(), 2);
    assert!(fake.handle().reload());
    assert_eq!(fake.open().unwrap().sizes.len(), 3);
    assert_eq!(height(fake.page(2)), 2);
    assert_eq!(fake.pids().len(), 3);
    fake.end();
}

#[test]
fn a_new_worker_that_finds_another_file_tells_that_the_file_changed() {
    let fake = Fake::new(&format!(
        "if [ $a = 1 ]; then kill -KILL $$; else {DRAW}; fi"
    ));
    std::fs::write(fake.dir.join("ident"), "7").unwrap();
    assert_eq!(fake.open().unwrap().sizes.len(), 2);
    assert!(fake.page(1).is_err());
    // The same pages in another file: the identity alone tells.
    std::fs::write(fake.dir.join("ident"), "8").unwrap();
    assert_eq!(fake.page(2), Err(Failure::Changed));
    fake.end();
}

#[test]
fn a_file_that_cannot_be_opened_and_is_the_same_says_its_own_reason() {
    // As after `chmod 000`: a real file, whose identity the open tells.
    let dir = Scratch::new("worker-same-file");
    let file = dir.join("a.pdf");
    std::fs::write(&file, "%PDF-1.7").unwrap();
    let FileIdentity {
        device,
        inode,
        size,
        modified: (seconds, nanoseconds),
    } = FileIdentity::of(&std::fs::metadata(&file).unwrap());
    let script = format!(
        r#"echo $$ >> '{at}/pids'
        while read -r w a b; do
          if [ $w = page ]; then {CRASH}; fi
          dd bs=1 count=$b of=/dev/null 2>/dev/null
          if [ -e '{at}/denied' ]; then
            printf 'ERROR 20\ncannot open the file'
          else
            printf 'FILE 0 {device} {inode} {size} {seconds} {nanoseconds}\n'
            printf 'PAGES 8 2\n1 1\n1 1\n'
          fi
        done"#,
        at = dir.display()
    );
    let (source, spawn) = (Source::Path(file.clone()), spawn::script(&script));
    let handle = Handle::start_with(source, spawn, rules(), alone(), Order::default()).unwrap();
    let fake = Fake {
        handle: Some(handle),
        dir,
    };
    fake.open().unwrap();
    std::fs::write(fake.dir.join("denied"), "").unwrap();
    assert_eq!(fake.page(1).map(|page| page.height()), crashed());
    let denied = Err(Failure::Undrawn("cannot open the file".into()));
    assert_eq!(fake.page(2), denied);
    // Its reason, and not a change that would stop every page until `r`.
    std::fs::remove_file(fake.dir.join("denied")).unwrap();
    assert_eq!(fake.page(2).map(|page| page.height()), crashed());
    // Another file at the path is a change.
    std::fs::write(fake.dir.join("denied"), "").unwrap();
    std::fs::write(&file, "%PDF-1.7 and more").unwrap();
    assert_eq!(fake.page(2), Err(Failure::Changed));
    fake.end();
}

#[test]
fn a_document_from_standard_input_is_not_reloaded() {
    let dir = Scratch::new("worker-stdin");
    let spawn = spawn::script(&script(&dir, DRAW));
    let source = Source::Bytes(b"%PDF-1.7".to_vec());
    let handle = Handle::start_with(source, spawn, rules(), alone(), Order::default()).unwrap();
    assert!(!handle.reload());
    let (sender, receiver) = mpsc::channel();
    handle.open(move |result| {
        let _ = sender.send(result);
    });
    assert_eq!(receiver.recv_timeout(WAIT).unwrap().unwrap().sizes.len(), 2);
    drop(handle);
    let log = std::fs::read_to_string(dir.join("log")).unwrap();
    assert_eq!(log, "open bytes\n");
}

#[test]
fn dropping_the_handle_kills_its_worker_at_work_and_tells_the_owner() {
    let fake = Fake::new("sleep 30 & wait");
    let at_work = fake.ask(1, &Arc::default());
    let waiting = fake.ask(2, &Arc::default());
    fake.until_sent(2);
    let pids = fake.pids();
    // The owner is told `Stopped` below, so the drop came before the limit.
    fake.end();
    assert_eq!(at_work.recv_timeout(WAIT).unwrap(), Err(Failure::Stopped));
    assert_eq!(waiting.recv_timeout(WAIT).unwrap(), Err(Failure::Stopped));
    assert_eq!(pids.len(), 1);
}

#[test]
fn a_request_whose_work_panics_is_told_and_the_next_is_done() {
    let dir = Scratch::new("worker-panic");
    let fake = spawn::script(&script(&dir, DRAW));
    let first = AtomicBool::new(true);
    let spawn: Spawn = Arc::new(move || {
        assert!(!first.swap(false, Ordering::SeqCst), "a spawn that panics");
        fake()
    });
    let fake = Fake::of(dir, spawn, rules(), Order::default());
    let why = Failure::Undrawn("kiri's handle of the worker failed".into());
    assert_eq!(fake.page(1), Err(why));
    assert_eq!(height(fake.page(2)), 2);
    fake.end();
}

#[test]
fn a_document_from_standard_input_is_started_with_the_heap_limit_of_the_setting() {
    let limits = Limits { cpu: 3, heap: 1000 };
    let mut seen = None;
    let handle = Handle::start_spawning(
        Source::Bytes(vec![0; 24]),
        limits,
        alone(),
        Order::default(),
        |made| {
            seen = Some(made);
            Arc::new(|| Err(std::io::Error::other("no worker is started here")))
        },
    )
    .unwrap();
    drop(handle);
    assert_eq!(seen, Some(Limits { cpu: 3, heap: 1000 }));
}

#[test]
fn kiri_s_own_program_is_started_as_the_worker() {
    // In a test that program is the test's, which refuses `--worker`: its
    // open is told why, and nothing is left running.
    let source = Source::Path("a.pdf".into());
    let limits = Limits {
        cpu: 1,
        heap: 1 << 20,
    };
    let handle = Handle::start(source, limits, alone(), Order::default()).unwrap();
    let (sender, receiver) = mpsc::channel();
    handle.open(move |result| {
        let _ = sender.send(result);
    });
    let opened = receiver.recv_timeout(WAIT).unwrap();
    assert!(matches!(opened, Err(Failure::Undrawn(_))), "{opened:?}");
}

#[test]
fn the_last_job_that_holds_the_handle_in_its_context_ends_the_worker() {
    use crate::load::jobs::Job;
    use crate::load::testing::context;

    let mut fake = Fake::new(DRAW);
    assert_eq!(height(fake.page(1)), 1);
    let worker = crate::load::worker::share::Share::new(fake.handle.take().unwrap());
    let context = Arc::new(crate::load::jobs::Context {
        workers: crate::load::worker::workers::PdfWorkers::one(0, worker),
        ..context(crate::diagrams::NoRenderer)
    });
    let job = |name: &str| Job {
        context: Arc::clone(&context),
        ..Job::named(name)
    };
    let (first, second) = (job("p1"), job("p2"));
    drop(context);
    let pid = fake.pids()[0].clone();
    drop(first);
    assert!(group_runs(&pid), "the worker {pid} ended with a job left");
    drop(second);
    assert!(gone(&pid), "the worker {pid} runs with no job left");
    fake.end();
}

#[test]
fn the_limit_holds_for_the_counts_it_is_made_of() {
    let state = |ended, drawn_pages| State {
        ends: Ends {
            page: ended,
            ..Ends::default()
        },
        drawn_pages,
        ..State::default()
    };
    assert!(!state(MOST_ENDED - 1, 0).at_limit());
    assert!(state(MOST_ENDED, 0).at_limit());
    assert!(state(MOST_ENDED, PAGES_PER_END - 1).at_limit());
    assert!(!state(MOST_ENDED, PAGES_PER_END).at_limit());
    assert!(state(MOST_ENDED + 1, PAGES_PER_END).at_limit());
    assert!(!state(MOST_ENDED + 9, 10 * PAGES_PER_END).at_limit());
}

#[test]
fn the_ends_are_counted_by_the_kind_of_the_request() {
    let key = ImageKey::from("p1".to_owned());
    let kinds = [For::Open, For::Page(&key), For::Outline, For::Text];
    let mut state = State::default();
    for (times, what) in (1..).zip(kinds) {
        for _ in 0..times {
            state.note_failure(what, &Failed::from(Failure::Slow));
        }
    }
    assert_eq!(kinds.map(|what| *state.ends.count(what)), [1, 2, 3, 4]);
    // The texts are apart.
    assert_eq!(state.ends.drawing(), 6);
    assert!(state.at_limit());
}

#[test]
fn a_document_whose_every_worker_ends_starts_no_more_than_the_limit() {
    let fake = Fake::new(CRASH);
    for number in 1..=12 {
        let told = fake.page(number).map(|page| page.height());
        match number <= MOST_ENDED {
            true => assert_eq!(told, crashed(), "page {number}"),
            false => assert_eq!(told, Err(Failure::NotTried), "page {number}"),
        }
    }
    assert_eq!(fake.pids().len(), MOST_ENDED);
    fake.end();
}

#[test]
fn a_document_that_alternates_drawn_pages_and_ended_workers_is_stopped() {
    // A drawn page, then one whose worker is killed, also when it is asked
    // again of a new worker: two workers a pair.
    let fake = Fake::new(&format!(
        "if [ $((a % 2)) = 1 ]; then {DRAW}; else {KILL}; fi"
    ));
    // The pairs until the limit: after `pairs`, as many ended and drawn.
    let pairs = (1..)
        .find(|&pairs| pairs >= MOST_ENDED + pairs / PAGES_PER_END)
        .unwrap();
    for number in 1..=200 {
        let told = fake.page(number).map(|page| page.height());
        let expected = match number {
            _ if number > 2 * pairs => Err(Failure::NotTried),
            _ if number % 2 == 1 => Ok(u32::try_from(number).unwrap()),
            _ => Err(Failure::Killed(9)),
        };
        assert_eq!(told, expected, "page {number}");
    }
    assert_eq!(fake.pids().len(), 2 * pairs);
    fake.end();
}

#[test]
#[ignore = "slow"]
fn a_document_mostly_drawn_is_drawn_to_the_end() {
    // A crash after every nine pages drawn, one more than the limit alone
    // would allow: the page after each needs a new worker.
    let fake = Fake::new(&format!(
        "if [ $((a % 10)) = 0 ]; then {CRASH}; else {DRAW}; fi"
    ));
    for number in 1..=10 * (MOST_ENDED + 1) + 1 {
        let told = fake.page(number).map(|page| page.height());
        match number % 10 {
            0 => assert_eq!(told, crashed(), "page {number}"),
            _ => assert_eq!(told, Ok(u32::try_from(number).unwrap()), "page {number}"),
        }
    }
    assert_eq!(fake.pids().len(), MOST_ENDED + 2);
    fake.end();
}

#[test]
fn a_worker_that_cannot_start_counts_to_the_limit() {
    let dir = Scratch::new("worker-cannot-start");
    let started = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let tries = Arc::clone(&started);
    let spawn: Spawn = Arc::new(move || {
        tries.fetch_add(1, Ordering::SeqCst);
        Err(std::io::Error::other("no such program"))
    });
    let fake = Fake::of(dir, spawn, rules(), Order::default());
    let why = Failure::Undrawn("the worker cannot start: no such program".into());
    for number in 1..=MOST_ENDED {
        assert_eq!(fake.page(number), Err(why.clone()), "page {number}");
    }
    assert_eq!(fake.page(MOST_ENDED + 1), Err(Failure::NotTried));
    assert_eq!(fake.open(), Err(Failure::NotTried));
    assert_eq!(started.load(Ordering::SeqCst), MOST_ENDED);
    fake.end();
}

#[test]
fn an_open_that_fails_or_is_answered_wrongly_counts_to_the_limit() {
    let cases = [
        // Ends at the open.
        (
            "exit 3",
            Failure::Undrawn("the worker ended with status 3".into()),
        ),
        // An error answer, and then the worker is not kept.
        (
            "printf 'ERROR 9\\nencrypted'; cat >/dev/null",
            Failure::Undrawn("encrypted".into()),
        ),
        // A page in answer to an open.
        (
            "printf 'RGBA 4 1 1\\n'; head -c 4 /dev/zero; cat >/dev/null",
            Failure::Protocol("an answer RGBA to an open".into()),
        ),
    ];
    for (open, told) in cases {
        let dir = Scratch::new("worker-open-fails");
        let script = format!(
            "echo $$ >> '{}/pids'; read -r w a b; dd bs=1 count=$b of=/dev/null 2>/dev/null; {open}",
            dir.display()
        );
        let fake = Fake::of(dir, spawn::script(&script), rules(), Order::default());
        for _ in 0..MOST_ENDED {
            assert_eq!(fake.open(), Err(told.clone()), "{open}");
        }
        assert_eq!(fake.open(), Err(Failure::NotTried), "{open}");
        assert_eq!(fake.page(1), Err(Failure::NotTried), "{open}");
        assert_eq!(fake.pids().len(), MOST_ENDED, "{open}");
        fake.end();
    }
}

#[test]
fn pages_in_answer_to_a_page_count_to_the_limit() {
    let fake = Fake::new(r"printf 'PAGES 8 2\n1 1\n1 1\n'");
    for number in 1..=MOST_ENDED {
        let told = fake.page(number);
        assert!(matches!(told, Err(Failure::Protocol(_))), "{told:?}");
    }
    assert_eq!(fake.page(MOST_ENDED + 1), Err(Failure::NotTried));
    assert_eq!(fake.pids().len(), MOST_ENDED);
    fake.end();
}

#[test]
#[ignore = "slow"]
fn a_reload_after_the_limit_starts_workers_again_from_none_ended() {
    let fake = Fake::new(CRASH);
    for number in 1..=MOST_ENDED {
        assert_eq!(fake.page(number).map(|page| page.height()), crashed());
    }
    assert_eq!(fake.page(1), Err(Failure::NotTried));
    assert!(fake.handle().reload());
    for number in 1..=MOST_ENDED {
        assert_eq!(fake.page(number).map(|page| page.height()), crashed());
    }
    assert_eq!(fake.page(1), Err(Failure::NotTried));
    assert_eq!(fake.pids().len(), 2 * MOST_ENDED);
    fake.end();
}

// Pins: what does not count.

#[test]
fn an_error_answer_of_a_worker_that_lives_does_not_count() {
    let fake = Fake::new("printf 'ERROR 9\\nencrypted'");
    for number in 1..=2 * MOST_ENDED {
        let told = fake.page(number);
        assert_eq!(
            told,
            Err(Failure::Undrawn("encrypted".into())),
            "page {number}"
        );
    }
    assert_eq!(fake.pids().len(), 1);
    fake.end();
}

#[test]
#[ignore = "slow"]
fn a_request_stopped_at_work_does_not_count() {
    // Each page but 2 takes long; each is stopped while at work, with the
    // next one waiting, and its worker killed.
    let page = format!("if [ $a = 2 ]; then {DRAW}; else sleep 30; fi");
    let rules = Rules {
        page: WAIT,
        ..rules()
    };
    let fake = Fake::with(&page, rules, Order::default());
    let mut stop = Arc::new(AtomicBool::new(false));
    let mut at_work = fake.ask(10, &stop);
    for stopped in 1..=MOST_ENDED + 1 {
        // Each worker is sent its open and its page.
        fake.until_sent(2 * stopped);
        stop.store(true, Ordering::SeqCst);
        let next = Arc::new(AtomicBool::new(false));
        let number = match stopped {
            _ if stopped == MOST_ENDED + 1 => 2,
            _ => 10 + stopped,
        };
        let waiting = fake.ask(number, &next);
        assert_eq!(at_work.recv_timeout(WAIT).unwrap(), Err(Failure::Stopped));
        (stop, at_work) = (next, waiting);
    }
    assert_eq!(
        height(at_work.recv_timeout(WAIT).unwrap().map(|page| page.image)),
        2
    );
    assert_eq!(fake.pids().len(), MOST_ENDED + 2);
    fake.end();
}

#[test]
fn a_page_asked_once_more_of_a_new_worker_counts_once() {
    // Page 1 draws; page 2 is killed in its worker and again in a new one,
    // two workers and one end; each page after is killed in a fresh worker,
    // and is not asked again.
    let fake = Fake::new(&format!("if [ $a = 1 ]; then {DRAW}; else {KILL}; fi"));
    assert_eq!(height(fake.page(1)), 1);
    for number in 2..=MOST_ENDED + 1 {
        let told = fake.page(number).map(|page| page.height());
        assert_eq!(told, Err(Failure::Killed(9)), "page {number}");
    }
    assert_eq!(fake.page(MOST_ENDED + 2), Err(Failure::NotTried));
    assert_eq!(fake.pids().len(), MOST_ENDED + 1);
    fake.end();
}

#[test]
#[ignore = "slow"]
fn a_changed_file_one_end_short_of_the_limit_is_told_and_a_reload_starts_a_worker() {
    // Four ends, then a new worker that finds the file changed.
    let fake = Fake::new(&format!("if [ $a = 1 ]; then {DRAW}; else {CRASH}; fi"));
    assert_eq!(fake.open().unwrap().sizes.len(), 2);
    for number in 2..=MOST_ENDED {
        assert_eq!(fake.page(number).map(|page| page.height()), crashed());
    }
    std::fs::write(fake.dir.join("pages"), "3").unwrap();
    assert_eq!(fake.page(1), Err(Failure::Changed));
    assert_eq!(fake.page(1), Err(Failure::Changed));
    assert_eq!(fake.pids().len(), MOST_ENDED);
    assert!(fake.handle().reload());
    assert_eq!(fake.open().unwrap().sizes.len(), 3);
    assert_eq!(height(fake.page(1)), 1);
    assert_eq!(fake.pids().len(), MOST_ENDED + 1);
    fake.end();
}

/// A fake whose page 1 lacks a Japanese font and page 2 a Korean one, and
/// which does `after` for page 3.
fn lacking(after: &str) -> Fake {
    Fake::new(&format!(
        r#"case $a in
             1) echo 'NOTE 0 Japan1' ;;
             2) echo 'NOTE 0 Korea1' ;;
             3) {after} ;;
           esac
           {DRAW}"#
    ))
}

/// The regions `fake`'s handle tells that text is left out of.
fn missing(fake: &Fake) -> Vec<Region> {
    fake.handle().missing_fonts().into_iter().collect()
}

#[test]
fn the_handle_keeps_the_regions_the_pages_of_the_document_lack() {
    let fake = lacking(":");
    assert_eq!(missing(&fake), []);
    assert_eq!(height(fake.page(1)), 1);
    assert_eq!(missing(&fake), [Region::Japan]);
    assert_eq!(height(fake.page(2)), 2);
    // A page that lacks none takes none away.
    assert_eq!(height(fake.page(3)), 3);
    assert_eq!(missing(&fake), [Region::Japan, Region::Korea]);
}

#[test]
fn a_new_worker_after_a_crash_keeps_the_regions() {
    let fake = lacking("kill -SEGV $$");
    assert_eq!(height(fake.page(1)), 1);
    assert!(fake.page(3).is_err());
    assert_eq!(height(fake.page(2)), 2);
    assert_eq!(fake.pids().len(), 2);
    assert_eq!(missing(&fake), [Region::Japan, Region::Korea]);
}

#[test]
fn a_reload_forgets_the_regions_once_the_new_pages_are_shown() {
    let fake = lacking(":");
    assert_eq!(fake.open().unwrap().sizes.len(), 2);
    assert_eq!(height(fake.page(1)), 1);
    assert_eq!(missing(&fake), [Region::Japan]);
    assert!(fake.handle().reload());
    let opened = fake.open_unshown();
    assert_eq!(missing(&fake), [Region::Japan]);
    assert!(fake.show(&opened));
    // At once: the pages shown now lack nothing known yet.
    assert_eq!(missing(&fake), []);
    assert_eq!(height(fake.page(2)), 2);
    assert_eq!(missing(&fake), [Region::Korea]);
}

#[test]
fn pages_shown_are_noted_before_a_page_that_is_wanted_first() {
    let order = Order::default();
    let fake = Fake::with(DRAW, rules(), order.clone());
    order.set(HashMap::from([("p2".into(), 0)]));
    fake.open().unwrap();
    std::fs::write(fake.dir.join("pages"), "3").unwrap();
    assert!(fake.handle().reload());
    let opened = fake.open_unshown();
    // Held at page 1 of the version before, which finds the change.
    let (done, _) = mpsc::channel();
    let gate = held(&fake, &done);
    assert!(fake.show(&opened));
    let page = fake.ask(2, &Arc::default());
    drop(gate);
    assert_eq!(
        height(page.recv_timeout(WAIT).unwrap().map(|page| page.image)),
        2
    );
    fake.end();
}

#[test]
fn a_reload_that_fails_keeps_the_regions_of_the_pages_shown() {
    let fake = lacking(":");
    assert_eq!(fake.open().unwrap().sizes.len(), 2);
    assert_eq!(height(fake.page(1)), 1);
    std::fs::write(fake.dir.join("pages"), "huge").unwrap();
    assert!(fake.handle().reload());
    assert!(fake.open().is_err());
    assert_eq!(missing(&fake), [Region::Japan]);
    std::fs::write(fake.dir.join("pages"), "2").unwrap();
    assert_eq!(height(fake.page(2)), 2);
    assert_eq!(missing(&fake), [Region::Japan, Region::Korea]);
}

#[test]
fn an_open_that_waits_goes_before_the_pages_that_came_first_and_are_wanted_first() {
    let order = Order::default();
    let fake = Fake::with(DRAW, rules(), order.clone());
    order.set(HashMap::from([("p2".into(), 0), ("p3".into(), 1)]));
    let (done, told) = mpsc::channel();
    let gate = held(&fake, &done);
    let ask = |number: usize| {
        let (done, page) = (
            done.clone(),
            Page {
                number,
                width: 1,
                tallest: 100,
            },
        );
        let key = ImageKey::from(format!("p{number}"));
        fake.handle().page(key, page, Arc::default(), move |_| {
            let _ = done.send(number);
        });
    };
    ask(3);
    ask(4);
    assert!(fake.handle().reload());
    let opened = done.clone();
    fake.handle().open(move |_| {
        let _ = opened.send(0);
    });
    ask(2);
    drop(gate);
    let order: Vec<usize> = (0..5).map(|_| told.recv_timeout(WAIT).unwrap()).collect();
    assert_eq!(order, [1, 0, 2, 3, 4], "0 is the open");
    fake.end();
}

mod outline;
mod pool;
mod text;
mod versions_props;

#[test]
fn the_links_of_a_page_come_with_it() {
    use crate::typeset::images::page_links::LinkTarget;

    let linked = format!(r"printf 'LINKS 21 1\n- 1 1 2 3 4 page 2 0\n'; {DRAW}");
    let fake = Fake::new(&linked);
    fake.open().unwrap();
    let page = fake.came(2).unwrap();
    let targets: Vec<_> = page.links.into_iter().map(|link| link.target).collect();
    assert_eq!(targets, [LinkTarget::Page(2)]);
    assert_eq!(page.image.height(), 2);
}

#[test]
fn a_link_to_a_page_the_document_does_not_have_is_no_link() {
    use crate::typeset::images::page_links::LinkTarget;

    // The fake opens two pages.
    let links = r"- 1 1 2 3 4 page 3 0\n- 1 1 2 3 4 page 2 0\n";
    let linked = format!(r"printf 'LINKS %d 2\n{links}' 42; {DRAW}");
    let fake = Fake::new(&linked);
    fake.open().unwrap();
    let page = fake.came(2).unwrap();
    let targets: Vec<_> = page.links.into_iter().map(|link| link.target).collect();
    assert_eq!(targets, [LinkTarget::Page(2)]);
}
