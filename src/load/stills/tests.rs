use std::sync::atomic::AtomicUsize;

use image::RgbaImage;

use super::*;
use crate::images::{ImageKey, Loads};
use crate::present::adapter::{Cells, Identity, PreparedStill};
use crate::typeset::caps::Effort;
use crate::typeset::images::size::{Shows, Size};

/// A maker of stills that counts what it makes, and sets the stop flag
/// `stop` as it makes the first, when given.
#[derive(Debug, Default)]
struct Counting {
    calls: AtomicUsize,
    stop: Option<Arc<AtomicBool>>,
}

impl PrepareStill for Counting {
    fn prepare(&self, canvas: &RgbaImage, _: Effort) -> io::Result<PreparedStill> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        if let Some(stop) = &self.stop {
            stop.store(true, Ordering::SeqCst);
        }
        let (width, height) = canvas.dimensions();
        Ok(PreparedStill {
            width,
            height,
            opaque: true,
            payload: b"made".to_vec(),
        })
    }
}

/// `name` over 2 × 1 cells of 10 × 20 pixels, and the job of its still.
fn still(name: &str) -> (Placement, StillJob) {
    let size = Size {
        width: 20,
        height: 20,
        columns: 2,
        rows: 1,
    };
    let place = Placement::block(ImageKey::from(name), size, Shows::Image);
    let job = StillJob {
        picture: Arc::new(RgbaImage::from_pixel(20, 20, image::Rgba([9, 9, 9, 255]))),
        size,
        at: (0, 0),
        links: Default::default(),
        selected: None,
        cell: (10, 20),
        run: None,
        effort: Effort::DEFAULT,
    };
    (place, job)
}

/// The still that came, which was prepared.
fn ready(still: &Still) -> &ReadyStill {
    match still {
        Still::Ready(ready) => ready,
        Still::Failed(place) => panic!("the still of {place:?} failed"),
    }
}

/// The maker `counting`, as the loads are given it.
fn maker(counting: &Arc<Counting>) -> Option<Arc<dyn PrepareStill>> {
    Some(Arc::clone(counting) as Arc<dyn PrepareStill>)
}

#[test]
fn a_still_prepared_on_the_lane_comes_once_with_the_id_of_its_canvas() {
    let (mut loads, held) = Loads::held_builds();
    let counting = Arc::new(Counting::default());
    let (place, job) = still("a.png");
    let (pixels, _) =
        crate::present::encoder::still(&job, &AtomicBool::new(false)).expect("no stop");
    loads.want_stills(vec![(place.clone(), job.clone())], maker(&counting));
    // Wanted again while under way: it carries on, and is not started twice.
    loads.want_stills(vec![(place.clone(), job.clone())], maker(&counting));
    assert_eq!(held.len(), 1);
    assert!(
        loads.poll_stills().is_empty(),
        "nothing before the lane ran it"
    );
    held.release();
    let came = loads.poll_stills();
    assert_eq!(came.len(), 1);
    let ready = [self::ready(&came[0])];
    let cells = Cells {
        columns: 2,
        rows: 1,
    };
    let id = Identity::of(pixels.as_raw(), 20, 20, cells, None);
    assert_eq!(ready[0].id, id);
    assert_eq!(ready[0].place, place);
    assert!(ready[0].signature == job.signature());
    assert!(loads.poll_stills().is_empty());
    assert_eq!(loads.preparing_stills(), 0);
}

#[test]
fn a_still_no_longer_listed_has_its_task_stopped_and_gives_nothing() {
    let (mut loads, held) = Loads::held_builds();
    let counting = Arc::new(Counting::default());
    let (place, job) = still("a.png");
    loads.want_stills(vec![(place, job)], maker(&counting));
    assert_eq!(loads.preparing_stills(), 1);
    // Sent on the loop, out of the near lines, or evicted: not listed.
    loads.want_stills(Vec::new(), maker(&counting));
    assert_eq!(loads.preparing_stills(), 0);
    held.release();
    assert!(loads.poll_stills().is_empty());
    assert_eq!(counting.calls.load(Ordering::SeqCst), 0, "never made");
}

#[test]
fn a_still_listed_anew_replaces_the_one_under_way() {
    let (mut loads, held) = Loads::held_builds();
    let counting = Arc::new(Counting::default());
    let (place, job) = still("a.png");
    loads.want_stills(vec![(place.clone(), job.clone())], maker(&counting));
    let mut selected = job.clone();
    selected.selected = Some(([1, 2, 3], 0..1));
    loads.want_stills(vec![(place, selected.clone())], maker(&counting));
    held.release();
    let came = loads.poll_stills();
    assert_eq!(came.len(), 1);
    assert!(ready(&came[0]).signature == selected.signature());
    assert_eq!(
        counting.calls.load(Ordering::SeqCst),
        1,
        "the first never made"
    );
}

#[test]
fn a_task_stopped_while_it_runs_gives_nothing() {
    let (mut loads, held) = Loads::held_builds();
    let stop = Arc::new(AtomicBool::new(false));
    let (place, job) = still("a.png");
    let (sender, receiver) = mpsc::channel();
    let counting: Arc<dyn PrepareStill> = Arc::new(Counting {
        stop: Some(Arc::clone(&stop)),
        ..Counting::default()
    });
    let task = task(1, place, job, counting, stop, sender).expect("a picture's task");
    task.finish();
    assert!(receiver.try_recv().is_err());
    // And through the loads: a stop before the lane runs it.
    let (place, job) = still("b.png");
    let counting = Arc::new(Counting::default());
    loads.want_stills(vec![(place, job)], maker(&counting));
    loads.halt();
    held.release();
    assert!(loads.poll_stills().is_empty());
    assert_eq!(counting.calls.load(Ordering::SeqCst), 0);
}

#[test]
fn without_a_maker_no_still_is_prepared() {
    let (mut loads, held) = Loads::held_builds();
    let counting = Arc::new(Counting::default());
    let (place, job) = still("a.png");
    loads.want_stills(vec![(place.clone(), job.clone())], maker(&counting));
    loads.want_stills(vec![(place, job)], None);
    assert_eq!(loads.preparing_stills(), 0);
    held.release();
    assert!(loads.poll_stills().is_empty());
}

#[test]
fn a_still_of_a_task_that_was_replaced_is_refused_when_it_comes() {
    let mut stills = Stills::default();
    let (place, job) = still("a.png");
    let running = Running {
        id: 2,
        stop: Arc::new(AtomicBool::new(false)),
        signature: job.signature(),
    };
    stills.running.insert(place.clone(), running);
    let sender = stills.sender.clone();
    let came = |id| {
        let made = prepared(&place, &job, &Counting::default(), &AtomicBool::new(false));
        let ready = made.unwrap().expect("not stopped");
        let (place, ready) = (place.clone(), Some(ready));
        sender.send(Came { id, place, ready }).unwrap();
    };
    // The still of task 1, which task 2 replaced, came all the same.
    came(1);
    assert!(stills.poll().is_empty(), "the old task's still");
    assert_eq!(stills.running(), 1, "task 2 is still under way");
    came(2);
    assert_eq!(stills.poll().len(), 1);
    assert_eq!(stills.running(), 0);
}

/// A maker of stills that fails, or panics when `panics`.
#[derive(Debug)]
struct Failing {
    panics: bool,
}

impl PrepareStill for Failing {
    fn prepare(&self, _: &RgbaImage, _: Effort) -> io::Result<PreparedStill> {
        if self.panics {
            panic!("a maker that panics");
        }
        Err(io::Error::other("a maker that fails"))
    }
}

#[test]
fn a_still_that_fails_or_panics_comes_as_failed_and_is_no_longer_under_way() {
    for panics in [false, true] {
        let (mut loads, held) = Loads::held_builds();
        let (place, job) = still("a.png");
        let maker: Arc<dyn PrepareStill> = Arc::new(Failing { panics });
        loads.want_stills(vec![(place.clone(), job)], Some(maker));
        held.release();
        let came = loads.poll_stills();
        assert!(
            matches!(&came[..], [Still::Failed(failed)] if *failed == place),
            "panics {panics}: {came:?}"
        );
        assert_eq!(loads.preparing_stills(), 0, "panics {panics}");
    }
}

#[test]
fn a_still_whose_task_is_dropped_unstarted_comes_as_failed_unless_it_was_stopped() {
    for stopped in [false, true] {
        let (place, job) = still("a.png");
        let (sender, receiver) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(stopped));
        let maker: Arc<dyn PrepareStill> = Arc::new(Counting::default());
        drop(task(3, place.clone(), job, maker, stop, sender));
        let came = receiver.try_recv().ok();
        match stopped {
            true => assert!(came.is_none(), "a stopped task owes nothing"),
            false => {
                let came = came.expect("the failure of a task never run");
                assert_eq!((came.id, &came.place), (3, &place));
                assert!(came.ready.is_none());
            }
        }
    }
}
