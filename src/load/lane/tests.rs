use std::collections::HashMap;
use std::sync::atomic::AtomicUsize;
use std::sync::mpsc;
use std::sync::{Condvar, Mutex};
use std::time::Duration;

use super::*;
use crate::present::adapter::{Identity, Made, Piece, RowSlices};
use crate::typeset::images::animation::{Animation, Frame, Plays};

/// The names of the pictures that pieces were done for, in order.
type Log = Arc<Mutex<Vec<&'static str>>>;

fn log(log: &Log) -> Vec<&'static str> {
    log.lock().unwrap().clone()
}

fn first(order: &[&str]) -> HashMap<ImageKey, usize> {
    (order.iter().enumerate())
        .map(|(at, name)| (ImageKey::from(*name), at))
        .collect()
}

/// A task for the picture `name` of `pieces` pieces, each noted in `log`.
fn noting(name: &'static str, pieces: usize, log: &Log) -> (Task, Arc<AtomicBool>) {
    let (log, stop, mut left) = (Arc::clone(log), Arc::new(AtomicBool::new(false)), pieces);
    let task = Task::new(ImageKey::from(name), Arc::clone(&stop), move || {
        log.lock().unwrap().push(name);
        left -= 1;
        if left == 0 { Step::Done } else { Step::More }
    });
    (task, stop)
}

#[test]
fn work_that_waits_goes_in_the_order_the_loads_prefer_and_then_as_it_came() {
    let (lane, noted) = (Lane::new(0, Order::default()), Log::default());
    lane.order.set(first(&["near", "next"]));
    for name in ["far", "next", "other", "near", "next"] {
        lane.add(noting(name, 1, &noted).0);
    }
    lane.work_here();
    // `far` and `other` have no place in the order: last, as they came.
    assert_eq!(
        log(&noted),
        ["near", "next", "next", "far", "other"],
        "a picture's place in the order, and then the order they came in"
    );
}

#[test]
fn work_that_goes_ahead_is_done_before_what_the_loads_prefer_and_as_it_came() {
    let (lane, noted) = (Lane::new(0, Order::default()), Log::default());
    lane.order.set(first(&["near"]));
    for name in ["far", "near"] {
        lane.add(noting(name, 1, &noted).0);
    }
    for name in ["open", "again"] {
        lane.add(noting(name, 1, &noted).0.ahead());
    }
    lane.work_here();
    assert_eq!(log(&noted), ["open", "again", "near", "far"]);
}

#[test]
fn work_that_goes_behind_is_done_after_all_else_and_as_it_came() {
    let (lane, noted) = (Lane::new(0, Order::default()), Log::default());
    // Its place in the order is nothing to it.
    lane.order.set(first(&["text", "near"]));
    for name in ["text", "more"] {
        lane.add(noting(name, 1, &noted).0.behind());
    }
    for name in ["far", "near"] {
        lane.add(noting(name, 1, &noted).0);
    }
    lane.add(noting("open", 1, &noted).0.ahead());
    lane.work_here();
    assert_eq!(log(&noted), ["open", "near", "far", "text", "more"]);
}

#[test]
fn work_that_waits_is_pressing_only_when_it_was_said_and_until_it_is_stopped() {
    let (lane, noted) = (Lane::new(0, Order::default()), Log::default());
    lane.add(noting("adopt", 1, &noted).0.ahead());
    assert!(lane.waits().any() && !lane.waits().pressing());
    let (page, stop) = noting("page", 1, &noted);
    lane.add(page.pressing());
    assert!(lane.waits().pressing());
    stop.store(true, Ordering::SeqCst);
    assert!(!lane.waits().pressing());
}

#[test]
fn a_long_build_does_not_hold_a_nearer_one_for_more_than_a_piece() {
    let (lane, noted) = (Arc::new(Lane::new(0, Order::default())), Log::default());
    lane.order.set(first(&["near", "long"]));
    let (near, _) = noting("near", 1, &noted);
    let (again, mut near) = (Arc::clone(&lane), Some(near));
    let (long_log, mut pieces) = (Arc::clone(&noted), 0);
    // The nearer build comes while the long one is at its first piece.
    let long = Task::new(
        ImageKey::from("long"),
        Arc::new(AtomicBool::new(false)),
        move || {
            long_log.lock().unwrap().push("long");
            pieces += 1;
            if let Some(near) = near.take() {
                again.add(near);
            }
            if pieces == 4 { Step::Done } else { Step::More }
        },
    );
    lane.add(long);
    lane.work_here();
    assert_eq!(log(&noted), ["long", "near", "long", "long", "long"]);
}

#[test]
fn a_build_far_from_the_view_runs_when_the_nearer_ones_are_done() {
    let (lane, noted) = (Lane::new(0, Order::default()), Log::default());
    lane.order.set(first(&["near"]));
    lane.add(noting("far", 2, &noted).0);
    lane.add(noting("near", 2, &noted).0);
    lane.work_here();
    assert_eq!(log(&noted), ["near", "near", "far", "far"]);
}

#[test]
fn work_that_was_stopped_is_not_run_nor_carried_on() {
    let (lane, noted) = (Lane::new(0, Order::default()), Log::default());
    let (kept, _) = noting("kept", 1, &noted);
    let (stopped, stop) = noting("stopped", 1, &noted);
    stop.store(true, Ordering::SeqCst);
    // Stopped by its own first piece: it does not go on to a second.
    let half_stop = Arc::new(AtomicBool::new(false));
    let (flag, half_log) = (Arc::clone(&half_stop), Arc::clone(&noted));
    let half = Task::new(ImageKey::from("half"), half_stop, move || {
        half_log.lock().unwrap().push("half");
        flag.store(true, Ordering::SeqCst);
        Step::More
    });
    for task in [kept, stopped, half] {
        lane.add(task);
    }
    lane.work_here();
    assert_eq!(log(&noted), ["kept", "half"]);
    assert!(lock(&lane.shared).tasks.is_empty());
}

#[test]
fn finishing_does_every_piece_unless_the_work_was_stopped() {
    let noted = Log::default();
    let (task, _) = noting("a", 3, &noted);
    task.finish();
    assert_eq!(log(&noted), ["a", "a", "a"]);
    let (task, stop) = noting("b", 3, &noted);
    stop.store(true, Ordering::SeqCst);
    task.finish();
    assert_eq!(log(&noted).len(), 3, "a stopped task does no piece");
}

/// A gate that holds the pieces that run until a test opens it.
#[derive(Clone, Default)]
struct Gate(Arc<(Mutex<bool>, Condvar)>);

impl Gate {
    fn wait(&self) {
        let (open, changed) = &*self.0;
        let guard = open.lock().unwrap();
        let _ = changed
            .wait_timeout_while(guard, Duration::from_secs(10), |open| !*open)
            .unwrap();
    }

    fn open(&self) {
        *self.0.0.lock().unwrap() = true;
        self.0.1.notify_all();
    }
}

#[test]
fn no_more_than_two_threads_work_at_once() {
    let lane = Lane::new(THREADS, Order::default());
    let (gate, running, most): (_, Arc<AtomicUsize>, Arc<AtomicUsize>) = (
        Gate::default(),
        Arc::new(AtomicUsize::new(0)),
        Arc::default(),
    );
    let (sender, done) = mpsc::channel();
    let started = Arc::new((Mutex::new(0), Condvar::new()));
    for number in 0..6 {
        let (gate, running, most, sender) = (
            gate.clone(),
            Arc::clone(&running),
            Arc::clone(&most),
            sender.clone(),
        );
        let started = Arc::clone(&started);
        let task = Task::new(
            ImageKey::from(format!("{number}.gif")),
            Arc::new(AtomicBool::new(false)),
            move || {
                let now = running.fetch_add(1, Ordering::SeqCst) + 1;
                most.fetch_max(now, Ordering::SeqCst);
                *started.0.lock().unwrap() += 1;
                started.1.notify_all();
                gate.wait();
                running.fetch_sub(1, Ordering::SeqCst);
                let _ = sender.send(());
                Step::Done
            },
        );
        lane.add(task);
    }
    // Two threads are at work, each held at the gate; four tasks wait.
    {
        let (count, changed) = &*started;
        let guard = count.lock().unwrap();
        let (guard, _) = changed
            .wait_timeout_while(guard, Duration::from_secs(10), |count| *count < 2)
            .unwrap();
        assert_eq!(*guard, 2);
    }
    {
        let waiting = lock(&lane.shared);
        assert_eq!((waiting.workers, waiting.tasks.len()), (2, 4));
    }
    gate.open();
    for _ in 0..6 {
        done.recv_timeout(Duration::from_secs(10))
            .expect("a task done");
    }
    assert_eq!(most.load(Ordering::SeqCst), 2);
}

#[test]
fn work_is_done_here_where_no_thread_can_be_had() {
    let (lane, noted) = (Lane::new(2, Order::default()), Log::default());
    lane.add_with(noting("a", 2, &noted).0, |work| {
        drop(work);
        Err(io::Error::other("no thread"))
    });
    assert_eq!(log(&noted), ["a", "a"]);
    // The thread that failed to start is not counted among those at work.
    assert_eq!(lock(&lane.shared).workers, 0);
}

fn animation(frames: usize) -> Arc<Animation> {
    let frame = Frame {
        image: image::RgbaImage::new(10, 10),
        gap: Duration::from_millis(100),
    };
    Arc::new(Animation {
        frames: vec![frame; frames],
        plays: Plays::Forever,
        over_budget: false,
    })
}

/// A job of `frames` frames on a canvas of 1000 × 1000 pixels: two frames
/// to a piece.
fn job(frames: usize) -> FramesJob {
    FramesJob::Image {
        animation: animation(frames),
        from: 0,
        canvas: (1000, 1000),
        at: (0, 0),
        size: (10, 10),
        selected: None,
    }
}

/// Frame `n` of [`job`], as it is made on its own.
fn made(n: usize) -> RgbaImage {
    crate::typeset::images::build::frame(&job(5), n)
}

#[test]
fn a_frame_build_gives_its_frames_a_piece_at_a_time_in_order() {
    let (sender, came) = mpsc::channel();
    let mut task = Task::frames(
        "a.gif".into(),
        Arc::new(AtomicBool::new(false)),
        job(5),
        None,
        move |handed| sender.send(handed).unwrap(),
    );
    assert_eq!((task.piece)(), Step::More);
    assert_eq!(
        came.try_recv().unwrap(),
        Handed::More(vec![made(0), made(1)].into())
    );
    assert_eq!((task.piece)(), Step::More);
    assert_eq!(
        came.try_recv().unwrap(),
        Handed::More(vec![made(2), made(3)].into())
    );
    assert_eq!((task.piece)(), Step::Done);
    assert_eq!(came.try_recv().unwrap(), Handed::Last(vec![made(4)].into()));
    assert!(came.try_recv().is_err(), "told once");
}

#[test]
fn a_frame_build_that_starts_at_a_frame_gives_the_frames_from_there() {
    let (sender, came) = mpsc::channel();
    let FramesJob::Image { animation, .. } = job(5) else {
        unreachable!()
    };
    let from = |from| FramesJob::Image {
        animation: Arc::clone(&animation),
        from,
        canvas: (1000, 1000),
        at: (0, 0),
        size: (10, 10),
        selected: None,
    };
    let mut task = Task::frames("a.gif".into(), Arc::default(), from(3), None, {
        let sender = sender.clone();
        move |handed| sender.send(handed).unwrap()
    });
    assert_eq!((task.piece)(), Step::Done);
    assert_eq!(
        came.try_recv().unwrap(),
        Handed::Last(vec![made(3), made(4)].into())
    );
    // From the end there is nothing to build, and the build says it is done.
    let mut task = Task::frames("a.gif".into(), Arc::default(), from(5), None, {
        move |handed| sender.send(handed).unwrap()
    });
    assert_eq!((task.piece)(), Step::Done);
    assert_eq!(came.try_recv().unwrap(), Handed::Last(Vec::new().into()));
}

#[test]
fn a_frame_build_that_is_stopped_or_too_large_comes_as_failed() {
    let (sender, came) = mpsc::channel();
    let stop = Arc::new(AtomicBool::new(false));
    let mut task = Task::frames("a.gif".into(), Arc::clone(&stop), job(5), None, {
        let sender = sender.clone();
        move |handed| sender.send(handed).unwrap()
    });
    assert_eq!((task.piece)(), Step::More);
    assert_eq!(
        came.try_recv().unwrap(),
        Handed::More(vec![made(0), made(1)].into())
    );
    stop.store(true, Ordering::SeqCst);
    assert_eq!((task.piece)(), Step::Done);
    assert_eq!(came.try_recv().unwrap(), Handed::Failed);
    // 5 frames of 4000 × 4000 pixels are over the budget.
    let big = FramesJob::Image {
        animation: animation(5),
        from: 0,
        canvas: (4000, 4000),
        at: (0, 0),
        size: (10, 10),
        selected: None,
    };
    let mut task = Task::frames("big.gif".into(), Arc::default(), big, None, move |handed| {
        sender.send(handed).unwrap()
    });
    assert_eq!((task.piece)(), Step::Done);
    assert_eq!(came.try_recv().unwrap(), Handed::Failed);
}

/// A job whose first piece panics: a picture of no size cannot be scaled.
fn panicking_job() -> FramesJob {
    FramesJob::Image {
        animation: animation(2),
        from: 0,
        canvas: (10, 10),
        at: (0, 0),
        size: (0, 0),
        selected: None,
    }
}

/// Runs the thread work that `Lane::add_with` was given, on a thread of
/// its own, and waits for it to end: whether it ended without a panic.
fn run_on_a_thread(work: Box<dyn FnOnce() + Send>) -> bool {
    std::thread::spawn(work).join().is_ok()
}

#[test]
fn a_frame_build_whose_piece_panics_comes_as_none_and_the_lane_goes_on() {
    let lane = Lane::new(1, Order::default());
    let (sender, came) = mpsc::channel();
    let tell = |name: &'static str| {
        let sender = sender.clone();
        // What each build ends with.
        move |handed: Handed| match handed {
            Handed::More(_) => {}
            handed => sender.send((name, handed != Handed::Failed)).unwrap(),
        }
    };
    let (kept, flag) = (Arc::new(Mutex::new(None)), Arc::new(AtomicBool::new(false)));
    let (to_keep, noted) = (Arc::clone(&kept), Log::default());
    // The thread is made but not started, so that both tasks wait for it.
    lane.add_with(
        Task::frames(
            "bad.gif".into(),
            Arc::clone(&flag),
            panicking_job(),
            None,
            tell("bad"),
        ),
        move |work| {
            *to_keep.lock().unwrap() = Some(work);
            Ok(())
        },
    );
    lane.add_with(
        Task::frames("good.gif".into(), flag, job(3), None, tell("good")),
        |_| unreachable!("the thread is there"),
    );
    lane.add_with(noting("after", 1, &noted).0, |_| {
        unreachable!("the thread is there")
    });
    let work = kept.lock().unwrap().take().expect("a thread made");
    assert!(run_on_a_thread(work), "the panic was caught in the piece");
    let told: Vec<_> = came.try_iter().collect();
    assert_eq!(told, [("bad", false), ("good", true)]);
    assert_eq!(log(&noted), ["after"], "the thread went on to the rest");
    let waiting = lock(&lane.shared);
    assert_eq!((waiting.workers, waiting.tasks.len()), (0, 0));
}

#[test]
fn a_thread_that_ends_by_a_panic_is_not_counted_and_the_lane_starts_another() {
    let lane = Lane::new(1, Order::default());
    let kept = Arc::new(Mutex::new(None));
    let to_keep = Arc::clone(&kept);
    let bad = Task::new(
        ImageKey::from("bad"),
        Arc::new(AtomicBool::new(false)),
        || panic!("a piece nobody caught"),
    );
    lane.add_with(bad, move |work| {
        *to_keep.lock().unwrap() = Some(work);
        Ok(())
    });
    assert_eq!(lock(&lane.shared).workers, 1);
    let work = kept.lock().unwrap().take().expect("a thread made");
    assert!(!run_on_a_thread(work), "the thread ended by the panic");
    assert_eq!(lock(&lane.shared).workers, 0, "no longer counted");
    // Work that comes now gets a thread again.
    let (made, noted) = (Arc::new(AtomicUsize::new(0)), Log::default());
    let counter = Arc::clone(&made);
    lane.add_with(noting("next", 1, &noted).0, move |work| {
        counter.fetch_add(1, Ordering::SeqCst);
        drop(work);
        Ok(())
    });
    assert_eq!(made.load(Ordering::SeqCst), 1);
}

/// A `Prepare` that makes a slice of one byte for each frame it is given,
/// by the number of the call, and notes the `spent` it was told.
#[derive(Debug, Default)]
struct Counting {
    calls: AtomicUsize,
    spent: Mutex<Vec<usize>>,
    /// Frames after this many are declined.
    only: Option<usize>,
    /// The stop flag to set at the call whose number is the first.
    stop: Option<(usize, Arc<AtomicBool>)>,
}

impl Prepare for Counting {
    fn prepare(&self, _frame: &RgbaImage, spent: usize) -> Option<Slices> {
        let n = self.calls.fetch_add(1, Ordering::SeqCst);
        self.spent.lock().unwrap().push(spent);
        if let Some((at, flag)) = &self.stop
            && n == *at
        {
            flag.store(true, Ordering::SeqCst);
        }
        if self.only.is_some_and(|only| n >= only) {
            return None;
        }
        Some(Slices {
            image: Identity::new(n as u32 + 1),
            made: Made::Rows(vec![RowSlices {
                row: 0,
                columns: 0..1,
                background: None,
                pieces: vec![Piece {
                    offset: 0,
                    bytes: vec![0; 4],
                }],
            }]),
        })
    }
}

fn images_of(slices: &[Slices]) -> Vec<u32> {
    slices.iter().map(|slices| slices.image.value()).collect()
}

#[test]
fn a_frame_build_that_prepares_hands_over_each_pieces_slices_with_its_frames() {
    let (sender, came) = mpsc::channel();
    let counting = Arc::new(Counting::default());
    let mut task = Task::frames(
        "a.gif".into(),
        Arc::new(AtomicBool::new(false)),
        job(5),
        Some(Arc::clone(&counting) as Arc<dyn Prepare>),
        move |handed| sender.send(handed).unwrap(),
    );
    let mut piece = || {
        let step = (task.piece)();
        match came.try_recv().unwrap() {
            Handed::More(handover) | Handed::Last(handover) => (step, handover),
            Handed::Failed => panic!("failed"),
        }
    };
    let (step, handover) = piece();
    assert_eq!(step, Step::More);
    assert_eq!(handover.frames, vec![made(0), made(1)]);
    assert_eq!(images_of(&handover.slices), [1, 2], "one for each frame");
    let (_, handover) = piece();
    assert_eq!(images_of(&handover.slices), [3, 4]);
    let (step, handover) = piece();
    assert_eq!((step, handover.frames.len()), (Step::Done, 1));
    assert_eq!(images_of(&handover.slices), [5]);
    // Each was told how much the frames before it came to: 4 bytes each
    // and 16 more, as a slice's weight is.
    assert_eq!(*counting.spent.lock().unwrap(), [0, 20, 40, 60, 80]);
}

#[test]
fn a_build_stops_preparing_at_the_first_frame_that_is_declined() {
    let (sender, came) = mpsc::channel();
    let counting = Arc::new(Counting {
        only: Some(3),
        ..Counting::default()
    });
    let mut task = Task::frames(
        "a.gif".into(),
        Arc::new(AtomicBool::new(false)),
        job(5),
        Some(Arc::clone(&counting) as Arc<dyn Prepare>),
        move |handed| sender.send(handed).unwrap(),
    );
    let mut slices = Vec::new();
    let mut frames = 0;
    loop {
        let step = (task.piece)();
        let (Handed::More(handover) | Handed::Last(handover)) = came.try_recv().unwrap() else {
            panic!("failed");
        };
        frames += handover.frames.len();
        slices.extend(handover.slices);
        if step == Step::Done {
            break;
        }
    }
    assert_eq!(frames, 5, "every frame is handed over");
    assert_eq!(images_of(&slices), [1, 2, 3], "three are prepared");
    assert_eq!(
        counting.calls.load(Ordering::SeqCst),
        4,
        "the fourth was asked and declined; the fifth was not asked"
    );
}

#[test]
fn a_build_stopped_while_preparing_hands_over_nothing_of_the_piece() {
    let (sender, came) = mpsc::channel();
    let stop = Arc::new(AtomicBool::new(false));
    let counting = Arc::new(Counting {
        stop: Some((3, Arc::clone(&stop))),
        ..Counting::default()
    });
    let mut task = Task::frames(
        "a.gif".into(),
        Arc::clone(&stop),
        job(5),
        Some(counting as Arc<dyn Prepare>),
        move |handed| sender.send(handed).unwrap(),
    );
    assert_eq!((task.piece)(), Step::More);
    let Handed::More(first) = came.try_recv().unwrap() else {
        panic!("the first piece comes")
    };
    assert_eq!(first.frames.len(), 2);
    // The stop comes at the second piece's second frame: neither its frames
    // nor its one slice are handed over.
    assert_eq!((task.piece)(), Step::Done);
    assert_eq!(came.try_recv().unwrap(), Handed::Failed);
    assert!(came.try_recv().is_err());
}

#[test]
fn a_preparing_that_panics_fails_its_build_alone() {
    #[derive(Debug)]
    struct Panics;
    impl Prepare for Panics {
        fn prepare(&self, _: &RgbaImage, _: usize) -> Option<Slices> {
            panic!("a frame that cannot be sliced")
        }
    }
    let (sender, came) = mpsc::channel();
    let mut task = Task::frames(
        "a.gif".into(),
        Arc::new(AtomicBool::new(false)),
        job(5),
        Some(Arc::new(Panics) as Arc<dyn Prepare>),
        move |handed| sender.send(handed).unwrap(),
    );
    assert_eq!((task.piece)(), Step::Done);
    assert_eq!(came.try_recv().unwrap(), Handed::Failed);
}

#[test]
fn a_thread_of_the_lane_ends_when_the_queue_is_empty_and_is_no_longer_counted() {
    let (lane, noted) = (Lane::new(2, Order::default()), Log::default());
    let kept = Arc::new(Mutex::new(None));
    let to_keep = Arc::clone(&kept);
    lane.add_with(noting("a", 1, &noted).0, move |work| {
        *to_keep.lock().unwrap() = Some(work);
        Ok(())
    });
    assert_eq!(lock(&lane.shared).workers, 1);
    let work = kept.lock().unwrap().take().expect("a thread made");
    assert!(run_on_a_thread(work), "the thread ended by itself");
    assert_eq!(log(&noted), ["a"]);
    assert_eq!(lock(&lane.shared).workers, 0);
}

#[test]
fn a_consumer_lives_on_an_empty_queue_takes_by_the_order_and_ends_when_told() {
    let (lane, noted) = (Lane::new(0, Order::default()), Log::default());
    lane.order.set(first(&["hold", "near"]));
    let (consumer, ender) = lane.consumer();
    let thread = std::thread::spawn(move || consumer.run(|| {}));
    std::thread::sleep(Duration::from_millis(100));
    assert!(!thread.is_finished(), "it waits while the queue is empty");
    let gate = Gate::default();
    // The first task holds the consumer until the others are waiting.
    let (held, hold) = (Arc::clone(&noted), gate.clone());
    lane.add(Task::new(
        ImageKey::from("hold"),
        Arc::default(),
        move || {
            held.lock().unwrap().push("hold");
            hold.wait();
            Step::Done
        },
    ));
    let (stopped, stop) = noting("stopped", 1, &noted);
    stop.store(true, Ordering::SeqCst);
    for task in [
        noting("far", 1, &noted).0,
        stopped,
        noting("near", 1, &noted).0,
    ] {
        lane.add(task);
    }
    gate.open();
    // Wait for the three that may run: the stopped one never does.
    for _ in 0..1000 {
        if log(&noted).len() >= 3 {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    drop(ender);
    thread.join().unwrap();
    assert_eq!(
        log(&noted),
        ["hold", "near", "far"],
        "by the order; the stopped one dropped"
    );
    assert!(lock(&lane.shared).tasks.is_empty());
}

#[test]
fn a_consumer_whose_piece_panics_drops_that_task_and_goes_on() {
    let (lane, noted) = (Lane::new(0, Order::default()), Log::default());
    lane.order.set(first(&["bad", "good"]));
    let (consumer, ender) = lane.consumer();
    let bad = Task::new(ImageKey::from("bad"), Arc::default(), || {
        panic!("a piece nobody asked about")
    });
    lane.add(bad);
    lane.add(noting("good", 1, &noted).0);
    let thread = std::thread::spawn(move || consumer.run(|| {}));
    for _ in 0..1000 {
        if !log(&noted).is_empty() || thread.is_finished() {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(log(&noted), ["good"], "the task after the panic ran");
    assert!(!thread.is_finished(), "the consumer's thread lives on");
    drop(ender);
    thread.join().unwrap();
}

#[test]
fn a_consumer_that_finds_nothing_to_do_tells_it_with_the_queue_locked() {
    let lane = Lane::new(0, Order::default());
    let (consumer, ender) = lane.consumer();
    let queue = Arc::clone(&lane.shared);
    let (sender, rests) = std::sync::mpsc::channel();
    let thread = std::thread::spawn(move || {
        consumer.run(|| {
            let _ = sender.send(queue.try_lock().is_err());
        });
    });
    assert_eq!(rests.recv_timeout(Duration::from_secs(10)), Ok(true));
    drop(ender);
    thread.join().unwrap();
}
