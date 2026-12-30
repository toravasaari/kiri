use super::*;
use crate::images::{Images, Source};
use crate::load::jobs::What;
use crate::load::testing::{Gated, context, diagram, diagrams};

/// What `loads` has come to, polled until `count` images have, for at
/// most two seconds.
fn arrivals(loads: &mut Loads, count: usize) -> Vec<Arrived> {
    let start = Instant::now();
    let mut arrived = Vec::new();
    while arrived.len() < count && start.elapsed() < Duration::from_secs(2) {
        arrived.extend(loads.poll());
        std::thread::sleep(Duration::from_millis(5));
    }
    arrived
}

/// The number of the load of the image `key`, which is under way.
fn id_of(loads: &Loads, key: &str) -> u64 {
    loads.running[&ImageKey::from(key)].id
}

#[test]
fn reconciling_keeps_what_is_kept_and_stops_the_load_that_no_entry_names() {
    let mut loads = Loads::new();
    let a = loads.expect("a.png");
    let b = loads.expect("b.png");
    let id = id_of(&loads, "a.png");
    loads.reconcile(vec![Wanted::Kept("a.png".into())]);
    assert!(!a.stopped());
    assert!(b.stopped());
    assert!(loads.loading(&"a.png".into()));
    assert!(!loads.loading(&"b.png".into()));
    assert_eq!(id_of(&loads, "a.png"), id);
    assert_eq!(loads.progress(), Some((0, 1)));
    // What the load that stopped brings is dropped.
    b.come(square());
    assert!(loads.poll().is_empty());
    a.come(square());
    assert_eq!(loads.poll().len(), 1);
    assert_eq!(loads.progress(), None);
}

#[test]
fn wanting_keeps_loads_under_way_starts_the_missing_and_stops_the_rest() {
    let mut loads = Loads::new();
    let (under_way, other, gone) = (
        loads.expect("under-way.png"),
        loads.expect("other.png"),
        loads.expect("gone.png"),
    );
    let id = id_of(&loads, "under-way.png");
    let jobs = [
        Job::file("held.png"),
        Job::file("under-way.png"),
        Job::file("new.png"),
        Job::file("other.png"),
    ];
    let wanted = vec![
        (0, Need::Kept),
        (1, Need::Missing),
        (2, Need::Missing),
        (3, Need::Kept),
    ];
    loads.want(&jobs, wanted);
    // A load under way carries on whether it is kept or missing, with
    // the number it had; the one that nothing names stops.
    assert!(!under_way.stopped() && !other.stopped());
    assert!(gone.stopped());
    assert_eq!(id_of(&loads, "under-way.png"), id);
    assert!(loads.loading(&"other.png".into()));
    assert!(!loads.loading(&"gone.png".into()));
    // What is kept and not under way does not start; what is missing
    // does.
    assert!(!loads.loading(&"held.png".into()));
    assert!(loads.loading(&"new.png".into()));
    assert_eq!(loads.progress(), Some((0, 3)));
}

#[test]
fn wanting_nothing_stops_every_load() {
    let mut loads = Loads::new();
    let a = loads.expect("a.png");
    loads.want(&[Job::file("a.png")], Vec::new());
    assert!(a.stopped());
    assert!(loads.is_empty());
}

#[test]
fn a_held_want_starts_and_stops_nothing_and_the_next_one_does() {
    let mut loads = Loads::new();
    let under_way = loads.expect("under-way.png");
    let jobs = [Job::file("under-way.png"), Job::file("new.png")];
    loads.hold(true);
    loads.want(&jobs, vec![(1, Need::Missing)]);
    // The load that nothing names does not stop, and the missing one waits.
    assert!(!under_way.stopped());
    assert!(!loads.loading(&"new.png".into()));
    loads.hold(false);
    loads.want(&jobs, vec![(1, Need::Missing)]);
    assert!(under_way.stopped());
    assert!(loads.loading(&"new.png".into()));
}

#[test]
fn a_missing_image_loads_unless_a_load_of_it_is_under_way() {
    let mut loads = Loads::new();
    let a = loads.expect("a.png");
    let id = id_of(&loads, "a.png");
    let wanted = vec![
        Wanted::Missing(Job::file("a.png")),
        Wanted::Missing(Job::file("m.png")),
    ];
    loads.reconcile(wanted);
    // The load under way carries on, as the same one.
    assert!(!a.stopped());
    assert_eq!(id_of(&loads, "a.png"), id);
    assert!(loads.loading(&"m.png".into()));
    assert_eq!(loads.progress(), Some((0, 2)));
    a.come(square());
    let arrived = arrivals(&mut loads, 2);
    assert_eq!(arrived.len(), 2, "{arrived:?}");
    let by = |key: &str| arrived.iter().find(|came| came.key == ImageKey::from(key));
    assert!(
        matches!(by("a.png"), Some(Arrived { image: Ok(_), .. })),
        "{arrived:?}"
    );
    assert!(
        matches!(by("m.png"), Some(Arrived { image: Err(_), .. })),
        "{arrived:?}"
    );
    assert!(loads.is_empty());
}

#[test]
fn an_image_to_load_again_replaces_the_load_under_way_and_drops_what_it_brings() {
    let mut loads = Loads::new();
    let old = loads.expect("a.png");
    let id = id_of(&loads, "a.png");
    loads.reconcile(vec![Wanted::Again(Job::file("a.png"))]);
    assert!(old.stopped());
    assert_ne!(id_of(&loads, "a.png"), id);
    assert_eq!(loads.progress(), Some((0, 1)));
    // The older result is dropped; the file's, which is missing, comes.
    old.come(square());
    let arrived = arrivals(&mut loads, 1);
    assert!(
        matches!(&arrived[..], [Arrived { image: Err(_), .. }]),
        "{arrived:?}"
    );
    assert!(loads.is_empty());
}

/// The entries as (kind, key), to compare lists with.
fn shape(wanted: &[Wanted]) -> Vec<(&'static str, String)> {
    let kind = |entry: &Wanted| match entry {
        Wanted::Kept(_) => "kept",
        Wanted::Missing(_) => "missing",
        Wanted::Again(_) => "again",
    };
    (wanted.iter())
        .map(|entry| (kind(entry), entry.key().to_string()))
        .collect()
}

#[test]
fn the_last_entry_of_a_key_stays_at_its_own_place() {
    let wanted = vec![
        Wanted::Missing(Job::file("a.png")),
        Wanted::Missing(Job::file("b.png")),
        Wanted::Again(Job::file("a.png")),
        Wanted::Kept("c.png".into()),
    ];
    let kept = last_per_key(wanted);
    assert_eq!(
        shape(&kept),
        [
            ("missing", "b.png".to_string()),
            ("again", "a.png".to_string()),
            ("kept", "c.png".to_string()),
        ]
    );
}

#[test]
fn a_list_without_a_key_twice_is_left_as_it_is() {
    let wanted = vec![
        Wanted::Kept("b.png".into()),
        Wanted::Missing(Job::file("a.png")),
    ];
    let kept = last_per_key(wanted);
    assert_eq!(
        shape(&kept),
        [
            ("kept", "b.png".to_string()),
            ("missing", "a.png".to_string()),
        ]
    );
}

#[cfg(debug_assertions)]
#[test]
#[should_panic(expected = "twice")]
fn reconciling_a_list_that_names_a_key_twice_is_a_mistake_of_the_caller() {
    let mut loads = Loads::new();
    loads.reconcile(vec![
        Wanted::Missing(Job::file("a.png")),
        Wanted::Missing(Job::file("a.png")),
    ]);
}

#[test]
fn expecting_an_image_counts_from_nothing_when_it_empties_the_loads_as_reconciling_does() {
    let count = |again: bool| {
        let mut loads = Loads::new();
        let a = loads.expect("a.png");
        let b = loads.expect("b.png");
        b.come(square());
        assert_eq!(loads.poll().len(), 1);
        assert_eq!(loads.progress(), Some((1, 2)));
        // The only load left is replaced by a new one.
        let _new = match again {
            true => {
                loads.reconcile(loads.adding(vec![Wanted::Again(Job::file("a.png"))]));
                None
            }
            false => Some(loads.expect("a.png")),
        };
        assert!(a.stopped());
        loads.progress()
    };
    assert_eq!(count(true), Some((0, 1)));
    assert_eq!(count(false), Some((0, 1)));
}

#[test]
fn the_total_follows_what_reconciling_starts_and_stops() {
    let mut loads = Loads::new();
    let a = loads.expect("a.png");
    let b = loads.expect("b.png");
    assert_eq!(loads.progress(), Some((0, 2)));
    let wanted = vec![
        Wanted::Kept("a.png".into()),
        Wanted::Again(Job::file("b.png")),
        Wanted::Missing(Job::file("c.png")),
    ];
    loads.reconcile(wanted);
    assert!(b.stopped());
    assert!(!a.stopped());
    assert_eq!(loads.progress(), Some((0, 3)));
    loads.reconcile(vec![Wanted::Kept("a.png".into())]);
    assert_eq!(loads.progress(), Some((0, 1)));
    loads.reconcile(Vec::new());
    assert!(a.stopped());
    assert!(loads.is_empty());
    assert_eq!(loads.progress(), None);
}

#[test]
fn reconciling_nothing_stops_every_load_and_starts_none() {
    let gated = Gated::default();
    let mut loads = Loads::new();
    let a = loads.expect("a.png");
    loads.gated(&["x"], &gated, 0);
    assert_eq!(gated.until(1), ["x"]);
    loads.reconcile(Vec::new());
    assert!(a.stopped());
    assert!(loads.is_empty());
    assert_eq!(loads.progress(), None);
    // Nothing is left to start.
    loads.reconcile(Vec::new());
    assert_eq!(gated.started(), ["x"]);
}

#[test]
fn adding_names_the_loads_under_way_so_that_reconciling_stops_none_of_them() {
    let mut loads = Loads::new();
    let a = loads.expect("a.png");
    let b = loads.expect("b.png");
    let wanted = loads.adding(vec![Wanted::Again(Job::file("a.png"))]);
    // `a.png` is named already.
    assert_eq!(wanted.len(), 2);
    loads.reconcile(wanted);
    assert!(a.stopped());
    assert!(!b.stopped());
    assert_eq!(loads.progress(), Some((0, 2)));
    let wanted = loads.adding(vec![Wanted::Missing(Job::file("m.png"))]);
    loads.reconcile(wanted);
    assert!(!b.stopped());
    assert_eq!(loads.progress(), Some((0, 3)));
}

/// A runner that runs nothing, and keeps what it is told.
#[derive(Debug, Default, Clone)]
struct Recorder {
    told: Arc<Mutex<Vec<String>>>,
    jobs: Arc<Mutex<Vec<Queued>>>,
    done: Arc<Mutex<Option<Sender<Done>>>>,
}

impl Recorder {
    fn told(&self) -> Vec<String> {
        self.told.lock().unwrap().clone()
    }
}

impl Runner for Recorder {
    fn run(&mut self, jobs: Vec<Queued>, done: &Sender<Done>) {
        let keys: Vec<String> = jobs.iter().map(|queued| queued.key().to_string()).collect();
        self.told
            .lock()
            .unwrap()
            .push(format!("run {}", keys.join(" ")));
        self.jobs.lock().unwrap().extend(jobs);
        *self.done.lock().unwrap() = Some(done.clone());
    }

    fn prefer(&mut self, first: HashMap<ImageKey, usize>) {
        let mut first: Vec<_> = first.into_iter().map(|(key, at)| (at, key)).collect();
        first.sort_by_key(|(at, _)| *at);
        let keys: Vec<String> = first.iter().map(|(_, key)| key.to_string()).collect();
        self.told
            .lock()
            .unwrap()
            .push(format!("prefer {}", keys.join(" ")));
    }

    fn wait(&self, _: Duration) -> bool {
        self.told.lock().unwrap().push("wait".to_owned());
        true
    }
}

#[test]
fn the_runner_gets_the_new_jobs_in_the_order_of_the_list_and_never_none() {
    let recorder = Recorder::default();
    let mut loads = Loads::with(Box::new(recorder.clone()));
    let wanted = vec![
        Wanted::Missing(Job::file("b.png")),
        Wanted::Again(Job::file("a.png")),
        Wanted::Kept("k.png".into()),
    ];
    loads.reconcile(wanted);
    // The order of the list is told before the jobs run.
    assert_eq!(
        recorder.told(),
        ["prefer b.png a.png k.png", "run b.png a.png"]
    );
    assert!(loads.loading(&"b.png".into()));
    assert_eq!(loads.progress(), Some((0, 2)));
    // Nothing new: the loads under way carry on, and halting is not
    // a job.
    loads.reconcile(vec![Wanted::Missing(Job::file("b.png"))]);
    loads.halt();
    let told = recorder.told();
    assert_eq!(told[2..], ["prefer b.png", "prefer "], "{told:?}");
    assert_eq!(
        told.iter().filter(|told| told.starts_with("run")).count(),
        1
    );
    assert!(loads.is_empty());
}

#[test]
fn the_runner_is_told_the_order_of_a_list_with_its_kept_images_and_to_wait() {
    let recorder = Recorder::default();
    let mut loads = Loads::with(Box::new(recorder.clone()));
    let wanted = vec![
        Wanted::Kept("c.png".into()),
        Wanted::Missing(Job::file("a.png")),
    ];
    loads.reconcile(wanted);
    assert!(loads.wait(Duration::ZERO));
    assert_eq!(recorder.told(), ["prefer c.png a.png", "run a.png", "wait"]);
}

#[test]
fn a_result_of_a_load_the_runner_ran_comes_only_while_the_load_is_wanted() {
    let recorder = Recorder::default();
    let mut loads = Loads::with(Box::new(recorder.clone()));
    loads.reconcile(vec![Wanted::Missing(Job::file("a.png"))]);
    loads.reconcile(vec![Wanted::Again(Job::file("a.png"))]);
    let jobs = recorder.jobs.lock().unwrap();
    let [old, new] = &jobs[..] else {
        panic!("{jobs:?}")
    };
    // The runner is given a stop flag of each, and the old one is set.
    assert!(old.stop.load(Ordering::SeqCst));
    assert!(!new.stop.load(Ordering::SeqCst));
    assert_ne!(old.id, new.id);
    let done = recorder.done.lock().unwrap().clone().expect("a sender");
    let send = |queued: &Queued, image: Result<Source, ImageError>| {
        let key = queued.job.key.clone();
        let id = queued.id;
        done.send(Done {
            id,
            key,
            image: image.map(Loaded::Pixels),
            look: None,
        })
        .unwrap();
    };
    send(
        old,
        Ok(Source::Raster((image::RgbaImage::new(9, 9)).into())),
    );
    send(new, square());
    let came = loads.poll();
    assert!(
        matches!(&came[..], [Arrived { image: Ok(image), .. }] if image.size() == (2, 2)),
        "{came:?}"
    );
    assert!(loads.is_empty());
}

#[test]
fn a_file_s_image_arrives_with_the_look_of_the_file() {
    let scratch = crate::testing::Scratch::new("queue-look");
    let png = || {
        let mut png = std::io::Cursor::new(Vec::new());
        let image = image::RgbaImage::from_pixel(3, 2, image::Rgba([255, 0, 0, 255]));
        image.write_to(&mut png, image::ImageFormat::Png).unwrap();
        png.into_inner()
    };
    std::fs::write(scratch.join("a.png"), png()).unwrap();
    let time = std::time::UNIX_EPOCH + Duration::from_secs(1234);
    let file = std::fs::File::options()
        .write(true)
        .open(scratch.join("a.png"))
        .unwrap();
    file.set_modified(time).unwrap();
    let length = std::fs::metadata(scratch.join("a.png")).unwrap().len();
    let mut loads = Loads::new();
    loads.reconcile(vec![Wanted::Missing(Job::image("a.png", &scratch))]);
    let arrived = arrivals(&mut loads, 1);
    let [Arrived { image, look, .. }] = &arrived[..] else {
        panic!("{arrived:?}")
    };
    assert!(image.is_ok(), "{arrived:?}");
    assert_eq!(
        *look,
        Some(Look {
            modified: Some(time),
            length
        })
    );
}

#[test]
fn what_reads_no_file_arrives_without_a_look() {
    let bytes = {
        let mut png = std::io::Cursor::new(Vec::new());
        let image = image::RgbaImage::from_pixel(3, 2, image::Rgba([255, 0, 0, 255]));
        image.write_to(&mut png, image::ImageFormat::Png).unwrap();
        png.into_inner()
    };
    let data = {
        use base64::Engine;
        let encoded = base64::engine::general_purpose::STANDARD.encode(&bytes);
        format!("data:image/png;base64,{encoded}")
    };
    let mut loads = Loads::new();
    let gated = Gated::default();
    gated.open.store(true, Ordering::SeqCst);
    loads.gated(&["x"], &gated, 0);
    let wanted = vec![
        Wanted::Missing(Job::file(&data)),
        Wanted::Missing(Job::file("missing.png")),
    ];
    loads.reconcile(loads.adding(wanted));
    let arrived = arrivals(&mut loads, 3);
    assert_eq!(arrived.len(), 3, "{arrived:?}");
    let data_image = arrived
        .iter()
        .find(|came| came.key == ImageKey::from(data.as_str()));
    assert!(
        matches!(
            data_image,
            Some(Arrived {
                image: Ok(_),
                look: None,
                ..
            })
        ),
        "{arrived:?}"
    );
    assert!(
        arrived.iter().all(|came| came.look.is_none()),
        "{arrived:?}"
    );
}

/// Starts `jobs` in `loads`, each giving way to a load of its image
/// under way, and stopping no other load.
fn start(loads: &mut Loads, jobs: Vec<Job>) {
    let jobs = jobs.into_iter().map(Wanted::Again).collect();
    loads.reconcile(loads.adding(jobs));
}

/// Polls `loads` until the image `key` comes, for at most two
/// seconds; whether it came.
fn came(loads: &mut Loads, key: &ImageKey) -> bool {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(2) {
        if loads.poll().iter().any(|came| came.key == *key) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    false
}

#[test]
fn an_image_file_passes_diagrams_waiting_for_a_program() {
    let gated = Gated::default();
    let mut loads = Loads::new();
    let context = Arc::new(context(gated.clone()));
    let programs = |names: &[&str]| {
        (names.iter())
            .map(|name| diagram(name, true, &context))
            .collect()
    };
    start(&mut loads, programs(&["a1", "a2", "a3", "a4"]));
    assert_eq!(gated.until(4).len(), 4);
    // A reload while the four draw, as many as may at once.
    let file = Job {
        context: Arc::clone(&context),
        ..Job::file("missing.png")
    };
    let mut jobs: Vec<Job> = programs(&["b1", "b2", "b3", "b4"]);
    jobs.push(file);
    start(&mut loads, jobs);
    assert!(came(&mut loads, &"missing.png".into()));
    assert_eq!(gated.started().len(), 4);
    gated.open.store(true, Ordering::SeqCst);
    assert_eq!(gated.until(8).len(), 8);
}

fn keys(names: &[&str]) -> Vec<ImageKey> {
    let key = |name: &&str| ImageKey::rendered("mermaid", &format!("{name}\n"));
    names.iter().map(key).collect()
}

/// Wants the diagrams `names` of `jobs`, in that order, those that
/// are under way staying as they are.
fn want_in_order(loads: &mut Loads, jobs: &[Job], names: &[&str]) {
    let place = |key: ImageKey| jobs.iter().position(|job| job.key == key).unwrap();
    let wanted = keys(names)
        .into_iter()
        .map(|key| (place(key), Need::Missing));
    loads.want(jobs, wanted.collect());
}

#[test]
fn the_jobs_of_a_list_load_in_its_order() {
    let gated = Gated::default();
    gated.open.store(true, Ordering::SeqCst);
    let mut loads = Loads::new();
    let jobs = diagrams(&gated, &["a", "b", "c", "d"]);
    want_in_order(&mut loads, &jobs, &["c", "a", "b", "d"]);
    assert_eq!(gated.until(4), ["c", "a", "b", "d"]);
}

#[test]
fn wanting_again_in_another_order_reorders_what_waits_and_not_what_runs() {
    let gated = Gated::default();
    let mut loads = Loads::new();
    let jobs = diagrams(&gated, &["a", "b", "c", "d"]);
    want_in_order(&mut loads, &jobs, &["b", "a", "c", "d"]);
    assert_eq!(gated.until(1), ["b"]);
    // As the view moves on.
    want_in_order(&mut loads, &jobs, &["b", "d", "c", "a"]);
    gated.open.store(true, Ordering::SeqCst);
    assert_eq!(gated.until(4), ["b", "d", "c", "a"]);
}

#[test]
fn wanting_what_is_there_does_no_work_on_the_caller_s_thread() {
    let gated = Gated::default();
    let mut loads = Loads::new();
    // One draws, and one waits for the thread.
    let jobs = diagrams(&gated, &["a", "b"]);
    want_in_order(&mut loads, &jobs, &["a", "b"]);
    assert_eq!(gated.until(1), ["a"]);
    // A reconcile that starts nothing.
    let open = gated.clone();
    let opener = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(700));
        open.open.store(true, Ordering::SeqCst);
    });
    let start = Instant::now();
    want_in_order(&mut loads, &jobs, &["a", "b"]);
    let elapsed = start.elapsed();
    opener.join().unwrap();
    assert!(elapsed < Duration::from_millis(300), "{elapsed:?}");
}

#[test]
fn jobs_stopped_while_they_wait_never_start() {
    let gated = Gated::default();
    let mut loads = Loads::new();
    let jobs = diagrams(&gated, &["a", "b"]);
    want_in_order(&mut loads, &jobs, &["a", "b"]);
    assert_eq!(gated.until(1), ["a"]);
    loads.halt();
    assert!(loads.is_empty());
    gated.open.store(true, Ordering::SeqCst);
    assert!(loads.wait(Duration::ZERO));
    // A later load starts at once; the one that waited never did.
    loads.gated(&["c"], &gated, 0);
    assert!(came(&mut loads, &keys(&["c"])[0]));
    assert_eq!(gated.started(), ["a", "c"]);
}

/// A runner that runs nothing, and notes how many flags it is given to
/// set at once, and whether they were all unset.
#[derive(Debug, Default, Clone)]
struct Stops(Arc<Mutex<Vec<(usize, bool)>>>);

impl Runner for Stops {
    fn run(&mut self, _: Vec<Queued>, _: &Sender<Done>) {}

    fn stop(&mut self, flags: &[Arc<AtomicBool>]) {
        let unset = flags.iter().all(|flag| !flag.load(Ordering::SeqCst));
        self.0.lock().unwrap().push((flags.len(), unset));
        for flag in flags {
            flag.store(true, Ordering::SeqCst);
        }
    }

    fn prefer(&mut self, _: HashMap<ImageKey, usize>) {}

    fn wait(&self, _: Duration) -> bool {
        true
    }
}

#[test]
fn halting_has_the_runner_stop_every_load_in_one_go() {
    let stops = Stops::default();
    let mut loads = Loads::with(Box::new(stops.clone()));
    let jobs = ["a.png", "b.png", "c.png"].map(Job::file);
    loads.reconcile(jobs.iter().cloned().map(Wanted::Missing).collect());
    loads.halt();
    assert!(loads.is_empty());
    // The runner is also told when nothing stops.
    assert_eq!(*stops.0.lock().unwrap(), [(0, true), (3, true)]);
}

#[test]
fn a_test_s_program_draws_when_it_returns() {
    let mut loads = Loads::new();
    let start = Instant::now();
    loads.program(ImageKey::rendered("mermaid", "slow\n"), Duration::ZERO);
    assert!(
        start.elapsed() < Duration::from_secs(1),
        "{:?}",
        start.elapsed()
    );
    assert!(!loads.wait(Duration::ZERO));
}

#[test]
#[ignore = "slow"]
fn halting_does_not_wait_for_the_programs_and_waiting_does() {
    let mut loads = Loads::new();
    loads.program(
        ImageKey::rendered("mermaid", "slow\n"),
        Duration::from_secs(2),
    );
    let start = Instant::now();
    loads.halt();
    assert!(loads.is_empty());
    assert!(start.elapsed() < Duration::from_millis(200));
    assert!(!loads.wait(Duration::ZERO));
    assert!(loads.wait(Duration::from_secs(5)));
}

#[test]
fn dropping_the_loads_stops_them_without_waiting() {
    let mut loads = Loads::new();
    loads.program(
        ImageKey::rendered("mermaid", "slow\n"),
        Duration::from_secs(2),
    );
    let start = Instant::now();
    drop(loads);
    assert!(
        start.elapsed() < Duration::from_millis(500),
        "{:?}",
        start.elapsed()
    );
}

fn square() -> Result<Source, ImageError> {
    Ok(Source::Raster((image::RgbaImage::new(2, 2)).into()))
}

#[test]
fn counts_what_came_until_nothing_is_loading() {
    let mut loads = Loads::new();
    let a = loads.expect("a.png");
    let b = loads.expect("b.png");
    assert_eq!(loads.progress(), Some((0, 2)));
    a.come(square());
    assert_eq!(loads.poll().len(), 1);
    assert_eq!(loads.progress(), Some((1, 2)));
    let c = loads.expect("c.png");
    assert_eq!(loads.progress(), Some((1, 3)));
    // A load no longer wanted no longer counts.
    let rest = (loads
        .keys()
        .filter(|key| **key != ImageKey::from("c.png"))
        .cloned())
    .collect::<Vec<_>>();
    loads.reconcile(rest.into_iter().map(Wanted::Kept).collect());
    assert_eq!(loads.progress(), Some((1, 2)));
    c.come(square());
    b.come(square());
    let came = loads.poll();
    assert_eq!(came.len(), 1);
    assert_eq!(came[0].key, ImageKey::from("b.png"));
    assert_eq!(loads.progress(), None);
    // Counted from nothing again.
    let _d = loads.expect("d.png");
    assert_eq!(loads.progress(), Some((0, 1)));
}

#[test]
fn an_older_load_of_an_image_gives_way_to_a_newer_one() {
    let mut loads = Loads::new();
    let old = loads.expect("a.png");
    let new = loads.expect("a.png");
    old.come(square());
    assert!(loads.poll().is_empty());
    assert!(loads.loading(&"a.png".into()));
    new.come(square());
    assert_eq!(loads.poll().len(), 1);
    assert!(loads.is_empty());
}

/// Draws Mermaid, as a program would, by panicking, once it has
/// noted that it started.
struct Panicking(Arc<AtomicBool>);

impl Renderer for Panicking {
    fn draws(&self, _: &str) -> bool {
        true
    }

    fn render(&self, _: &Request) -> Result<crate::diagrams::Drawn, crate::diagrams::DiagramError> {
        self.0.store(true, Ordering::SeqCst);
        panic!("a renderer that panics");
    }
}

#[test]
fn a_load_that_panics_gives_its_program_s_place_back() {
    let mut loads = Loads::new();
    let started = Arc::new(AtomicBool::new(false));
    let job = Job {
        key: ImageKey::rendered("mermaid", "x\n"),
        fetch: None,
        compute: What::Diagram {
            language: "mermaid".to_owned(),
            source: "x\n".to_owned(),
            line: 1,
            by_line: true,
        },
        program: true,
        in_text: false,
        context: Arc::new(context(Panicking(Arc::clone(&started)))),
    };
    start(&mut loads, vec![job]);
    let start = Instant::now();
    while !started.load(Ordering::SeqCst) && start.elapsed() < Duration::from_secs(2) {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(started.load(Ordering::SeqCst));
    // The thread unwinds after the renderer panicked.
    assert!(loads.wait(Duration::from_secs(2)));
}

/// Panics on a diagram that says `boom`, and draws others as an empty
/// SVG.
struct Boom;

impl Renderer for Boom {
    fn draws(&self, _: &str) -> bool {
        true
    }

    fn render(
        &self,
        request: &Request,
    ) -> Result<crate::diagrams::Drawn, crate::diagrams::DiagramError> {
        if request.source.starts_with("boom") {
            panic!("boom");
        }
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="8" height="8"/>"#;
        Ok(crate::diagrams::Drawn::svg(svg, request.theme, None))
    }
}

#[test]
fn a_load_that_panics_fails_and_the_others_still_load() {
    let mut loads = Loads::new();
    let context = Arc::new(context(Boom));
    let job = |source: &str| Job {
        key: ImageKey::rendered("mermaid", source),
        fetch: None,
        compute: What::Diagram {
            language: "mermaid".to_owned(),
            source: source.to_owned(),
            line: 3,
            by_line: true,
        },
        program: false,
        in_text: false,
        context: Arc::clone(&context),
    };
    // One thread, as no program draws: the second job waits for it.
    start(&mut loads, vec![job("boom\n"), job("fine\n")]);
    let mut came = Vec::new();
    let start = Instant::now();
    while came.len() < 2 && start.elapsed() < Duration::from_secs(5) {
        came.extend(loads.poll());
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(came.len(), 2, "{came:?}");
    assert_eq!(came[0].key, ImageKey::rendered("mermaid", "boom\n"));
    match &came[0].image {
        Err(ImageError::Diagram { name, reason }) => {
            assert_eq!(name, "mermaid diagram on line 3");
            assert_eq!(reason.to_string(), "the renderer crashed: boom");
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(came[1].key, ImageKey::rendered("mermaid", "fine\n"));
    assert!(came[1].image.is_ok(), "{came:?}");
    assert!(loads.is_empty());
}

#[test]
fn a_load_that_comes_wakes_the_wait_well_before_its_deadline_and_poll_gives_it() {
    let mut loads = Loads::new();
    let a = loads.expect("a.png");
    let start = Instant::now();
    let producer = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(20));
        a.come(square());
    });
    let came = loads.wait_by(start + Duration::from_secs(10));
    let waited = start.elapsed();
    producer.join().unwrap();
    assert!(came);
    assert!(waited < Duration::from_secs(5), "{waited:?}");
    let arrived = loads.poll();
    assert!(
        matches!(&arrived[..], [Arrived { key, image: Ok(_), .. }] if *key == "a.png".into()),
        "{arrived:?}"
    );
    assert!(loads.is_empty());
    assert!(loads.poll().is_empty());
}

#[test]
fn a_wait_with_nothing_coming_ends_at_its_deadline() {
    let mut loads = Loads::new();
    let _a = loads.expect("a.png");
    let wait = Duration::from_millis(60);
    let start = Instant::now();
    assert!(!loads.wait_by(start + wait));
    assert!(start.elapsed() >= wait, "{:?}", start.elapsed());
    // What is still loading stays so.
    assert!(loads.loading(&"a.png".into()));
    assert!(loads.poll().is_empty());
}

#[test]
fn a_load_that_came_before_the_wait_ends_it_at_once_and_a_deadline_gone_still_looks() {
    let mut loads = Loads::new();
    let a = loads.expect("a.png");
    a.come(square());
    let gone = Instant::now();
    assert!(loads.wait_by(gone));
    // Asked again before `poll`, what came is still there.
    assert!(loads.wait_by(gone));
    assert_eq!(loads.poll().len(), 1);
    assert!(!loads.wait_by(gone));
}

#[test]
fn the_result_of_a_load_that_was_stopped_wakes_the_wait_and_poll_drops_it() {
    let mut loads = Loads::new();
    let a = loads.expect("a.png");
    loads.reconcile(Vec::new());
    assert!(a.stopped());
    a.come(square());
    assert!(loads.wait_by(Instant::now() + Duration::from_secs(10)));
    assert!(loads.poll().is_empty());
    assert!(loads.is_empty());
}

#[test]
fn a_measuring_job_comes_as_a_size_and_a_failed_one_as_the_failure_a_decode_gives() {
    let base = crate::load::tests::fixtures().join("images");
    let twin = |url: &str| Job::image(url, &base).measuring().expect("it may go");
    let mut loads = Loads::new();
    loads.reconcile(vec![
        Wanted::Missing(twin("pattern.png")),
        Wanted::Missing(twin("not-an-image.png")),
    ]);
    // A measure is a load like another: it counts while it runs.
    assert_eq!(loads.progress(), Some((0, 2)));
    let arrived = arrivals(&mut loads, 2);
    let by = |key: &str| arrived.iter().find(|came| came.key == ImageKey::from(key));
    let Some(Arrived {
        image: Ok(Loaded::Size(size)),
        ..
    }) = by("pattern.png")
    else {
        panic!("a size: {arrived:?}");
    };
    assert_eq!((size.size, size.bytes), ((320, 240), 320 * 240 * 4));
    assert!(
        matches!(by("not-an-image.png"), Some(Arrived { image: Err(_), .. })),
        "{arrived:?}"
    );
    assert!(loads.is_empty());
}

#[test]
fn what_came_as_a_size_goes_into_the_store_as_a_note_and_not_as_a_late_outcome() {
    let mut images = Images::new();
    let (size, pixels, failed) = (
        ImageKey::from("size.png"),
        ImageKey::from("pixels.png"),
        ImageKey::from("failed.png"),
    );
    let measured = crate::images::decode::Measured {
        size: (8, 6),
        unit: crate::typeset::images::size::Unit::Pixel,
        bytes: 192,
        print: None,
    };
    Loaded::record(&mut images, size.clone(), Ok(Loaded::Size(measured)), true);
    Loaded::record(
        &mut images,
        pixels.clone(),
        square().map(Loaded::Pixels),
        true,
    );
    Loaded::record(
        &mut images,
        failed.clone(),
        Err(ImageError::UnknownFormat),
        true,
    );
    assert!(images.is_evicted(&size) && images.get(&size).is_none());
    assert_eq!(images.evicted_size(&size), Some((8, 6)));
    assert!(images.get(&pixels).is_some_and(|image| image.is_ok()));
    assert!(images.get(&failed).is_some_and(|image| image.is_err()));
    // Pixels and a failure that came late are told of; a size is not.
    assert!(images.late.contains(&pixels) && images.late.contains(&failed));
    assert!(!images.late.contains(&size));
}

/// The keys of the loads `runner` was given, each with whether it measures.
fn kinds(runner: &crate::load::testing::Expecting) -> Vec<(String, bool)> {
    (runner.0.borrow().iter())
        .map(|(key, arrival)| (key.to_string(), arrival.measures()))
        .collect()
}

#[test]
fn a_picture_to_measure_starts_its_measuring_twin_and_a_missing_one_its_decode() {
    let runner = crate::load::testing::Expecting::default();
    let mut loads = Loads::with(Box::new(runner.clone()));
    let jobs = [Job::file("measured.png"), Job::file("decoded.png")];
    loads.want(&jobs, vec![(0, Need::Measure), (1, Need::Missing)]);
    assert_eq!(
        kinds(&runner),
        [
            ("measured.png".to_owned(), true),
            ("decoded.png".to_owned(), false)
        ]
    );
}

#[test]
fn a_key_never_has_a_measure_and_a_decode_under_way_at_once() {
    let runner = crate::load::testing::Expecting::default();
    let mut loads = Loads::with(Box::new(runner.clone()));
    let jobs = [Job::file("a.png"), Job::file("b.png")];
    loads.want(&jobs, vec![(0, Need::Measure), (1, Need::Missing)]);
    // Each is wanted the other way while its load runs: both carry on.
    loads.want(&jobs, vec![(0, Need::Missing), (1, Need::Measure)]);
    assert_eq!(runner.0.borrow().len(), 2);
    assert!(
        runner
            .0
            .borrow()
            .iter()
            .all(|(_, arrival)| !arrival.stopped())
    );
    // The measure comes: a decode of it then starts.
    let (key, arrival) = runner.take();
    assert_eq!(key, ImageKey::from("a.png"));
    arrival.come(square());
    assert!(matches!(
        loads.poll()[..],
        [Arrived {
            image: Ok(Loaded::Size(_)),
            ..
        }]
    ));
    loads.want(&jobs, vec![(0, Need::Missing), (1, Need::Measure)]);
    assert_eq!(kinds(&runner)[1..], [("a.png".to_owned(), false)]);
}

#[test]
fn a_job_that_may_not_go_and_is_to_be_measured_is_decoded() {
    let runner = crate::load::testing::Expecting::default();
    let mut loads = Loads::with(Box::new(runner.clone()));
    let in_text = Job {
        in_text: true,
        ..Job::file("in-text.png")
    };
    loads.want(&[in_text], vec![(0, Need::Measure)]);
    assert_eq!(kinds(&runner), [("in-text.png".to_owned(), false)]);
}

#[test]
fn the_measures_count_while_they_run_but_not_among_the_images_rendering() {
    let runner = crate::load::testing::Expecting::default();
    let mut loads = Loads::with(Box::new(runner.clone()));
    let jobs = [Job::file("m1.png"), Job::file("m2.png"), Job::file("d.png")];
    let wanted = || vec![(0, Need::Measure), (1, Need::Measure), (2, Need::Missing)];
    loads.want(&jobs, wanted());
    assert_eq!(loads.progress(), Some((0, 3)));
    assert_eq!(loads.rendering(), Some((0, 1)));
    let (_, m1) = runner.take();
    m1.come(square());
    assert_eq!(loads.poll().len(), 1);
    assert_eq!(loads.progress(), Some((1, 3)));
    assert_eq!(loads.rendering(), Some((0, 1)));
    let (_, _m2) = runner.take();
    let (_, d) = runner.take();
    d.come(square());
    assert_eq!(loads.poll().len(), 1);
    // A measure still runs: the wait would go on, and the status line counts
    // nothing rendering. The wait's count does not go back.
    assert_eq!(loads.progress(), Some((2, 3)));
    assert_eq!(loads.rendering(), None);
    // A decode that starts now is counted from nothing by the status line,
    // and adds to the wait's count.
    let more = [Job::file("m2.png"), Job::file("e.png")];
    loads.want(&more, vec![(0, Need::Measure), (1, Need::Missing)]);
    assert_eq!(loads.rendering(), Some((0, 1)));
    assert_eq!(loads.progress(), Some((2, 4)));
}

#[test]
fn the_progress_of_the_wait_never_goes_back_while_a_load_runs() {
    let runner = crate::load::testing::Expecting::default();
    let mut loads = Loads::with(Box::new(runner.clone()));
    let jobs = [Job::file("m1.png"), Job::file("m2.png"), Job::file("d.png")];
    loads.want(
        &jobs,
        vec![(0, Need::Measure), (1, Need::Measure), (2, Need::Missing)],
    );
    let (_, m1) = runner.take();
    let (_, m2) = runner.take();
    let (_, _d) = runner.take();
    m1.come(square());
    m2.come(square());
    assert_eq!(loads.poll().len(), 2);
    // Both measures came; the decode runs: 2 of 3, not 0 of 1.
    assert_eq!(loads.progress(), Some((2, 3)));
}

/// What a test's work that is no image shares with the test: the gate that
/// lets it answer, and whether it saw its stop flag set.
#[derive(Default, Clone)]
struct Gate {
    open: Arc<AtomicBool>,
    saw_stop: Arc<AtomicBool>,
    started: Arc<AtomicBool>,
}

impl Gate {
    /// Work that waits until the gate opens or it is stopped, and then
    /// answers `value`.
    fn ask(&self, value: u32) -> Ask {
        let gate = self.clone();
        Ask::new(move |stop| {
            gate.started.store(true, Ordering::SeqCst);
            while !gate.open.load(Ordering::SeqCst) {
                if stop.load(Ordering::SeqCst) {
                    gate.saw_stop.store(true, Ordering::SeqCst);
                    break;
                }
                std::thread::sleep(Duration::from_millis(2));
            }
            Ok(Answer::new(value))
        })
    }

    fn open(&self) {
        self.open.store(true, Ordering::SeqCst);
    }

    /// Waits until the work runs, as work stopped while it waits for a thread
    /// never does.
    fn started(&self) {
        let start = Instant::now();
        while !self.started.load(Ordering::SeqCst) && start.elapsed() < Duration::from_secs(2) {
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(self.started.load(Ordering::SeqCst), "the work started");
    }

    fn saw_stop(&self) -> bool {
        // The work notices its flag within a few milliseconds.
        let start = Instant::now();
        while !self.saw_stop.load(Ordering::SeqCst) && start.elapsed() < Duration::from_secs(2) {
            std::thread::sleep(Duration::from_millis(2));
        }
        self.saw_stop.load(Ordering::SeqCst)
    }
}

/// The key of the work `name` of the first document.
fn named_answer(name: &str) -> ImageKey {
    ImageKey::Answer {
        document: 0,
        name: name.to_owned(),
    }
}

/// The job of `ask` under the key `name`.
fn asked(name: &str, ask: Ask) -> Job {
    let context = Arc::new(context(crate::diagrams::NoRenderer));
    Job::asking(named_answer(name), ask, false, context)
}

/// The answers `loads` has come to, polled until `count` have, for at most
/// two seconds.
fn answers(loads: &mut Loads, count: usize) -> Vec<Answered> {
    let start = Instant::now();
    let mut came = Vec::new();
    while came.len() < count && start.elapsed() < Duration::from_secs(2) {
        came.extend(loads.poll_answers());
        std::thread::sleep(Duration::from_millis(5));
    }
    came
}

/// The number an answer holds.
fn number(answered: &Answered) -> u32 {
    let answer = answered.answer.as_ref().expect("an answer");
    *answer.get::<u32>().expect("a number")
}

#[test]
fn work_that_is_no_image_is_delivered_when_it_answers_and_no_picture_comes_of_it() {
    let (mut loads, gate) = (Loads::new(), Gate::default());
    loads.ask(asked("open", gate.ask(7)));
    assert!(loads.asking(&named_answer("open")));
    assert!(loads.poll_answers().is_empty());
    gate.open();
    let came = answers(&mut loads, 1);
    assert_eq!(came.len(), 1);
    assert_eq!(came[0].key, named_answer("open"));
    assert_eq!(number(&came[0]), 7);
    assert!(!loads.asking(&named_answer("open")));
    // It is given once, and it is no picture, no load and no progress.
    assert!(loads.poll_answers().is_empty());
    assert!(loads.poll().is_empty());
    assert!(loads.is_empty());
    assert_eq!(loads.progress(), None);
}

#[test]
fn the_wants_of_the_images_do_not_stop_the_work_that_is_no_image() {
    let (mut loads, gate) = (Loads::new(), Gate::default());
    loads.ask(asked("open", gate.ask(1)));
    loads.reconcile(Vec::new());
    loads.want(&[], Vec::new());
    assert!(loads.asking(&named_answer("open")));
    gate.open();
    assert_eq!(answers(&mut loads, 1).len(), 1);
}

#[test]
fn an_answer_that_comes_while_the_images_are_polled_is_kept_for_its_poll() {
    let (mut loads, gate) = (Loads::new(), Gate::default());
    loads.ask(asked("open", gate.ask(3)));
    gate.open();
    let start = Instant::now();
    while !loads.wait_by(Instant::now() + Duration::from_millis(20))
        && start.elapsed() < Duration::from_secs(2)
    {}
    // Polling the images takes the answer from the channel, not away.
    assert!(loads.poll().is_empty());
    let came = loads.poll_answers();
    assert_eq!(came.len(), 1);
    assert_eq!(number(&came[0]), 3);
}

#[test]
fn halting_stops_the_work_that_is_no_image_and_drops_what_it_brings() {
    let (mut loads, gate) = (Loads::new(), Gate::default());
    loads.ask(asked("open", gate.ask(1)));
    gate.started();
    loads.halt();
    assert!(!loads.asking(&named_answer("open")));
    assert!(gate.saw_stop(), "the work was told to stop");
    gate.open();
    std::thread::sleep(Duration::from_millis(50));
    assert!(loads.poll_answers().is_empty());
}

#[test]
fn dropping_the_loads_stops_the_work_that_is_no_image() {
    let (mut loads, gate) = (Loads::new(), Gate::default());
    loads.ask(asked("open", gate.ask(1)));
    gate.started();
    drop(loads);
    assert!(gate.saw_stop());
}

#[test]
fn work_that_is_no_longer_wanted_is_stopped_and_what_it_brings_is_dropped() {
    let (mut loads, gate) = (Loads::new(), Gate::default());
    loads.ask(asked("open", gate.ask(1)));
    gate.started();
    loads.forget(&named_answer("open"));
    assert!(!loads.asking(&named_answer("open")));
    assert!(gate.saw_stop());
    gate.open();
    std::thread::sleep(Duration::from_millis(50));
    assert!(loads.poll_answers().is_empty());
    // A key that is not under way is forgotten without a word.
    loads.forget(&named_answer("open"));
}

#[test]
fn work_asked_again_under_a_key_gives_way_and_only_the_newer_answers() {
    let (mut loads, (old, new)) = (Loads::new(), (Gate::default(), Gate::default()));
    loads.ask(asked("open", old.ask(1)));
    old.started();
    loads.ask(asked("open", new.ask(2)));
    assert!(old.saw_stop(), "the older work was told to stop");
    old.open();
    new.open();
    let came = answers(&mut loads, 1);
    assert_eq!(came.len(), 1, "{came:?}");
    assert_eq!(number(&came[0]), 2);
    // The older work's answer does not follow.
    std::thread::sleep(Duration::from_millis(50));
    assert!(loads.poll_answers().is_empty());
}

#[test]
fn work_that_panics_answers_with_why() {
    let mut loads = Loads::new();
    loads.ask(asked("open", Ask::new(|_| panic!("no pages"))));
    let came = answers(&mut loads, 1);
    assert_eq!(came.len(), 1);
    let why = came[0].answer.as_ref().expect_err("a failure").to_string();
    assert!(why.contains("the work crashed: no pages"), "{why}");
}

#[test]
fn an_answer_that_came_but_was_not_taken_is_dropped_when_the_work_is_asked_again() {
    let (mut loads, (old, new)) = (Loads::new(), (Gate::default(), Gate::default()));
    loads.ask(asked("open", old.ask(1)));
    old.open();
    let start = Instant::now();
    while !loads.wait_by(Instant::now() + Duration::from_millis(20))
        && start.elapsed() < Duration::from_secs(2)
    {}
    // Polling the images sorts the older answer away, untaken.
    assert!(loads.poll().is_empty());
    loads.ask(asked("open", new.ask(2)));
    let came = loads.poll_answers();
    assert!(
        came.is_empty(),
        "the older answer is given for the newer ask: {came:?}"
    );
    new.open();
    let came = answers(&mut loads, 1);
    assert_eq!(came.len(), 1);
    assert_eq!(number(&came[0]), 2);
}

#[test]
fn the_links_that_came_with_a_page_go_into_the_store_with_its_picture() {
    use crate::typeset::images::page_links::{LinkTarget, PageLink, Piece};

    let piece = Piece {
        left: 1.0,
        top: 2.0,
        right: 3.0,
        bottom: 4.0,
    };
    let links = vec![PageLink {
        pieces: vec![piece],
        target: LinkTarget::Page(2),
        spot: 0,
        frame: None,
    }];
    for late in [false, true] {
        let mut images = Images::new();
        let key = ImageKey::Page {
            document: 1,
            number: 4,
            width: 10,
        };
        let picture = square().expect("a picture");
        let came = Loaded::Page {
            picture,
            links: links.clone(),
        };
        Loaded::record(&mut images, key.clone(), Ok(came), late);
        assert!(images.get(&key).is_some_and(|image| image.is_ok()));
        assert_eq!(images.late.contains(&key), late);
        assert_eq!(images.page_links(1, 4), links);
    }
}
