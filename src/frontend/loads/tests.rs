use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};

use super::*;
use crate::frontend::sim::Sim;
use crate::load::loads::Wanted;
use crate::load::runner::{Done, Queued, Runner};
use crate::load::testing::Expecting;
use crate::load::worker::share::Share;

/// `loads`, running nothing, with the images `names` loading, and what
/// brings each of them.
fn expecting(names: &[&str]) -> (Loads, Vec<crate::load::testing::Arrival>) {
    let runner = Expecting::default();
    let mut loads = Loads::with(Box::new(runner.clone()));
    loads.reconcile(
        (names.iter())
            .map(|name| Wanted::Missing(crate::images::Job::named(*name)))
            .collect(),
    );
    let arrivals = names.iter().map(|_| runner.take().1).collect();
    (loads, arrivals)
}

fn square() -> Result<Source, ImageError> {
    Ok(Source::Raster((image::RgbaImage::new(2, 2)).into()))
}

#[test]
fn a_quiet_wait_gives_each_image_as_it_comes_and_ends_when_nothing_loads() {
    let (mut loads, arrivals) = expecting(&["a.png", "b.png"]);
    let producer = std::thread::spawn(move || {
        for arrival in arrivals {
            arrival.come(square());
        }
    });
    let mut came = HashSet::new();
    let over = wait(
        (std::io::sink(), DELAY),
        &mut Waiting,
        &mut loads,
        |key, image| {
            assert!(image.is_ok());
            came.insert(key);
        },
        Line::Quiet,
        || None,
    );
    producer.join().unwrap();
    assert!(matches!(over, Over::Done));
    let names: HashSet<ImageKey> = ["a.png", "b.png"].into_iter().map(Into::into).collect();
    assert_eq!(came, names);
    assert!(loads.is_empty());
}

#[test]
fn a_wait_ends_by_the_signal_and_stops_nothing() {
    let (mut loads, arrivals) = expecting(&["a.png"]);
    let over = wait(
        (std::io::sink(), DELAY),
        &mut Waiting,
        &mut loads,
        |_, _| {},
        Line::Quiet,
        || Some(2),
    );
    assert!(matches!(over, Over::Signal(2)));
    assert!(!loads.is_empty());
    assert!(!arrivals[0].stopped());
}

#[test]
fn what_came_before_the_signal_is_given_before_the_wait_ends() {
    let (mut loads, mut arrivals) = expecting(&["a.png", "b.png"]);
    arrivals.remove(0).come(square());
    let mut came = Vec::new();
    let over = wait(
        (std::io::sink(), DELAY),
        &mut Waiting,
        &mut loads,
        |key, _| came.push(key),
        Line::Quiet,
        || Some(15),
    );
    assert!(matches!(over, Over::Signal(15)));
    assert_eq!(came, [ImageKey::from("a.png")]);
    assert!(loads.loading(&"b.png".into()));
}

#[test]
fn the_line_of_a_wait_on_a_terminal_is_due_after_kiris_delay() {
    let pause = pausing(false).expect("a wait for the loads");
    assert_eq!(pause.delay(), DELAY);
}

#[test]
fn a_wait_with_nothing_loading_ends_at_once() {
    let mut loads = Loads::new();
    let over = wait(
        (std::io::sink(), DELAY),
        &mut Waiting,
        &mut loads,
        |_, _| {},
        Line::Quiet,
        || None,
    );
    assert!(matches!(over, Over::Done));
}

#[test]
fn the_line_of_a_wait_for_diagrams_counts_only_them() {
    let (mut loads, mut arrivals) = expecting(&["picture.png", "diagram"]);
    let diagram = arrivals.pop().unwrap();
    let picture = arrivals.pop().unwrap();
    picture.come(square());
    let mut diagram = Some(diagram);
    let mut out = Vec::new();
    let line = Line::Diagrams(HashSet::from([ImageKey::from("diagram")]));
    let over = wait(
        (&mut out, Duration::ZERO),
        &mut Waiting,
        &mut loads,
        // The diagram comes after the picture has been given, so that the
        // line shows the picture's arrival, and not the diagram's.
        |key, _| {
            if key == ImageKey::from("picture.png") {
                diagram.take().unwrap().come(square());
            }
        },
        line,
        || None,
    );
    assert!(matches!(over, Over::Done));
    let line = crate::term::progress::line(0, 1);
    assert_eq!(
        String::from_utf8(out).unwrap(),
        format!("\r\x1b[2K{line}\r\x1b[2K")
    );
}

#[test]
fn stopping_a_guard_stops_the_loads_and_gives_the_signal_as_the_failure() {
    let (mut loads, arrivals) = expecting(&["a.png", "b.png"]);
    let guard = Guard::default();
    let failure = guard.stop(&mut loads, 2);
    assert!(matches!(failure, Failure::Signal(2)), "{failure:?}");
    assert!(arrivals.iter().all(|arrival| arrival.stopped()));
    assert!(loads.is_empty());
}

#[test]
fn a_guard_that_catches_nothing_has_no_signal_to_give_and_nothing_to_release() {
    let mut guard = Guard::default();
    assert_eq!(guard.signal(), None);
    assert_eq!(guard.release(), None);
    // The screen's catching it is no harm either.
    guard.caught();
    assert_eq!(guard.signal(), None);
}

/// Run on its own by [`a_signal_after_a_finished_wait_ends_kiri`]: a wait
/// that finished releases the guard, so a later SIGHUP ends the process.
#[test]
#[ignore = "run in a process of its own"]
fn sighup_after_finish_loading__child() {
    let (loads, arrivals) = expecting(&["a.png"]);
    let mut guard = Guard::default();
    guard.catch(crate::term::Interrupt::catch());
    for arrival in arrivals {
        arrival.come(square());
    }
    let mut images = Images::new();
    assert!(finish_loading(&mut Waiting, loads, &mut images, &mut guard).is_ok());
    signal_hook::low_level::raise(signal_hook::consts::SIGHUP).unwrap();
}

#[test]
fn a_signal_after_a_finished_wait_ends_kiri() {
    use std::os::unix::process::ExitStatusExt;

    // A process of its own, as the signals reach the whole test binary.
    let output = crate::testing::run_alone(
        &std::env::current_exe().unwrap(),
        "frontend::loads::tests::sighup_after_finish_loading__child",
    );
    // A name that finds no test runs nothing, and is not killed by anything.
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("running 1 test"), "{stdout}");
    assert_eq!(output.status.signal(), Some(libc::SIGHUP), "{output:?}");
}

/// Run on its own by
/// [`a_signal_before_the_wait_is_the_failure_and_the_next_ends_kiri`]: the
/// signal is caught before the wait, and its first look finds it.
#[test]
#[ignore = "run in a process of its own"]
fn sighup_before_finish_loading__child() {
    let (loads, _arrivals) = expecting(&["a.png"]);
    let mut guard = Guard::default();
    guard.catch(crate::term::Interrupt::catch());
    signal_hook::low_level::raise(signal_hook::consts::SIGHUP).unwrap();
    let mut images = Images::new();
    let failure = finish_loading(&mut Waiting, loads, &mut images, &mut guard).unwrap_err();
    assert!(matches!(failure, Failure::Signal(1)), "{failure:?}");
    // Released by the stop, so the next one ends the process.
    signal_hook::low_level::raise(signal_hook::consts::SIGHUP).unwrap();
}

#[test]
fn a_signal_before_the_wait_is_the_failure_and_the_next_ends_kiri() {
    use std::os::unix::process::ExitStatusExt;

    let output = crate::testing::run_alone(
        &std::env::current_exe().unwrap(),
        "frontend::loads::tests::sighup_before_finish_loading__child",
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("running 1 test"), "{stdout}");
    assert_eq!(output.status.signal(), Some(libc::SIGHUP), "{output:?}");
}

#[test]
fn a_key_typed_ahead_does_not_skip_a_wait_with_nothing_to_load() {
    // As the old wait looked at the loads before it read a key: what the
    // reader typed before the wait started is flushed with the keys, not
    // taken for a skip of work that is over.
    let (keys, _terminal) = WaitKeys::typed_ahead(b" ");
    let mut loads = Loads::new();
    let out = (std::io::sink(), DELAY);
    let over = wait(
        out,
        &mut Reading(keys),
        &mut loads,
        |_, _| {},
        Line::Skippable,
        || None,
    );
    assert!(matches!(over, Over::Done));
}

#[test]
fn the_parts_of_an_opened_view_are_numbered_from_its_first_and_look_beside_their_own_files() {
    let (one, two) = (
        crate::typeset::parse::parse("![a](a.png)\n"),
        crate::typeset::parse::parse("![b](b.png)\n"),
    );
    let files = [
        crate::typeset::model::File {
            name: "a.md".to_owned(),
            document: one.into(),
        },
        crate::typeset::model::File {
            name: "b.md".to_owned(),
            document: two.into(),
        },
    ];
    let paths = vec![Some(Path::new("muu/a.md")), None];
    let parts = parts_of_view(Content::Files(&files), 4, paths);
    let seen: Vec<_> = parts.iter().map(|part| (part.number, part.base)).collect();
    assert_eq!(seen, [(4, Path::new("muu")), (5, Path::new(""))]);
    let document = crate::typeset::parse::parse("x\n");
    let lone = parts_of_view(
        Content::Document(&document),
        1,
        vec![Some(Path::new("x/b.md"))],
    );
    assert_eq!(lone.len(), 1);
    assert_eq!((lone[0].number, lone[0].base), (1, Path::new("x")));
}

/// A runner that runs nothing, and notes at each stop whether a reload of
/// `share` is asked already, which the handle's thread takes later.
#[derive(Debug)]
struct Noting {
    share: Share,
    asked: std::rc::Rc<std::cell::RefCell<Vec<bool>>>,
}

impl Runner for Noting {
    fn run(&mut self, _: Vec<Queued>, _: &std::sync::mpsc::Sender<Done>) {}

    fn stop(&mut self, flags: &[Arc<AtomicBool>]) {
        self.asked.borrow_mut().push(self.share.reload_asked());
        for flag in flags {
            flag.store(true, Ordering::SeqCst);
        }
    }

    fn prefer(&mut self, _: HashMap<crate::typeset::images::ImageKey, usize>) {}

    fn wait(&self, _: Duration) -> bool {
        true
    }
}

/// What `r` asks the files to read again of the PDF `doc.pdf`.
fn doc_pdf() -> crate::session::sources::Reread {
    let session = crate::session::sources::Session::new(["doc.pdf"]);
    crate::session::sources::Reread {
        source: session.sources()[0].id(),
        path: PathBuf::from("doc.pdf"),
        input: crate::typeset::input::Input::Pdf,
        document: 1,
    }
}

/// Reads the PDF `source` again through the files, as `r` does, with a
/// runner that notes each stop: what the reread answered, and for each stop
/// whether the reload was asked before it.
fn reread_noting(source: crate::load::worker::protocol::Source) -> (Reloaded, Vec<bool>) {
    use crate::load::worker::handle::Rules;
    use crate::load::worker::limits::Limits;

    Sim::new(40, 10)
        .file("doc.pdf", "%PDF-1.4")
        .with_files(|files, caps| {
            let rules = Rules::of(Limits { cpu: 1, heap: 1 });
            let share = Share::fake(source, "true", rules).expect("a handle");
            let asked = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
            let runner = Noting {
                share: share.clone(),
                asked: std::rc::Rc::clone(&asked),
            };
            let mut loads = Loads::with(Box::new(runner));
            files.pdfs.draws(1, share);
            let mut images = crate::images::Images::new();
            let (_, reloaded) = files.reread(&doc_pdf(), None, &mut images, &mut loads, caps);
            let asked = asked.borrow().clone();
            (reloaded, asked)
        })
}

#[test]
fn a_reread_pdf_stops_its_pages_before_the_worker_is_reloaded() {
    let path = PathBuf::from("doc.pdf");
    let (reloaded, asked) = reread_noting(crate::load::worker::protocol::Source::Path(path));
    assert!(matches!(reloaded, Reloaded::Pending));
    // The first stop is the pages' own, and the reload is not asked yet.
    assert_eq!(asked.first(), Some(&false), "stops noted: {asked:?}");
}

#[test]
fn a_pdf_from_standard_input_that_cannot_be_read_again_has_its_pages_stopped_too() {
    let bytes = b"%PDF-1.4".to_vec();
    let source = crate::load::worker::protocol::Source::Bytes(bytes);
    let (reloaded, asked) = reread_noting(source);
    assert!(matches!(reloaded, Reloaded::Failed(_)));
    assert_eq!(asked.first(), Some(&false), "stops noted: {asked:?}");
}

#[test]
fn a_reread_pdf_lets_go_of_the_slice_of_its_outline_that_is_under_way() {
    use crate::load::testing::Expecting;
    use crate::load::worker::handle::Rules;
    use crate::load::worker::limits::Limits;

    let sim = Sim::new(40, 10).file("doc.pdf", "%PDF-1.4");
    sim.with_files(|files, caps| {
        let source = crate::load::worker::protocol::Source::Path(PathBuf::from("doc.pdf"));
        let rules = Rules::of(Limits { cpu: 1, heap: 1 });
        let share = Share::fake(source, "true", rules).expect("a handle");
        files.pdfs.draws(1, share);
        // Nothing runs, so the slice stays under way.
        let mut loads = Loads::with(Box::new(Expecting::default()));
        let mut images = crate::images::Images::new();
        files.read_outline(1, 2, &mut loads);
        assert!(loads.asking(&pdf::outline_key(1)));
        let (_, reloaded) = files.reread(&doc_pdf(), None, &mut images, &mut loads, caps);
        assert!(matches!(reloaded, Reloaded::Pending));
        assert!(!loads.asking(&pdf::outline_key(1)), "still under way");
        // The new outline can be asked for.
        files.read_outline(1, 2, &mut loads);
        assert!(loads.asking(&pdf::outline_key(1)), "not asked for");
    });
}

#[test]
fn a_reread_pdf_lets_go_of_the_texts_that_are_under_way() {
    use crate::load::jobs::{Answer, Loaded};
    use crate::load::worker::handle::Rules;
    use crate::load::worker::limits::Limits;

    let sim = Sim::new(40, 10).file("doc.pdf", "%PDF-1.4");
    sim.with_files(|files, caps| {
        let source = crate::load::worker::protocol::Source::Path(PathBuf::from("doc.pdf"));
        let rules = Rules::of(Limits { cpu: 1, heap: 1 });
        let share = Share::fake(source, "true", rules).expect("a handle");
        files.pdfs.draws(1, share);
        let runner = Expecting::default();
        let mut loads = Loads::with(Box::new(runner.clone()));
        let mut images = crate::images::Images::new();
        let texts = |from| Texts {
            file: 1,
            from,
            most: 5,
        };
        let came = |from| {
            let read = Err(Unread::Stopped);
            Ok(Loaded::Answer(Answer::new(TextsCame { from, read })))
        };
        files.read_texts(texts(2), &mut loads);
        let old = runner.take().1;
        // One slice at a time.
        files.read_texts(texts(7), &mut loads);
        assert!(runner.0.borrow().is_empty(), "two slices at once");
        let (_, reloaded) = files.reread(&doc_pdf(), None, &mut images, &mut loads, caps);
        assert!(matches!(reloaded, Reloaded::Pending));
        assert!(!loads.asking(&pdf::text_key(1)), "still under way");
        old.come_as(came(2));
        assert!(files.texts_came(&mut loads).is_none(), "the older texts");
        // Those of the new version can be asked for.
        files.read_texts(texts(0), &mut loads);
        assert!(loads.asking(&pdf::text_key(1)), "not asked for");
    });
}

#[test]
fn texts_that_no_worker_can_read_are_answered_as_lost() {
    Sim::new(40, 10).with_files(|files, _| {
        let mut loads = Loads::with(Box::new(Expecting::default()));
        let texts = Texts {
            file: 3,
            from: 4,
            most: 5,
        };
        files.read_texts(texts, &mut loads);
        let (file, came) = files.texts_came(&mut loads).expect("an answer");
        assert_eq!((file, came.from), (3, 4));
        assert!(matches!(came.read, Err(Unread::Lost(_))), "{came:?}");
    });
}

#[test]
fn texts_whose_work_crashed_are_answered_as_lost() {
    use crate::load::worker::handle::Rules;
    use crate::load::worker::limits::Limits;

    Sim::new(40, 10).with_files(|files, _| {
        let source = crate::load::worker::protocol::Source::Path(PathBuf::from("doc.pdf"));
        let rules = Rules::of(Limits { cpu: 1, heap: 1 });
        let share = Share::fake(source, "true", rules).expect("a handle");
        files.pdfs.draws(1, share);
        let runner = Expecting::default();
        let mut loads = Loads::with(Box::new(runner.clone()));
        let texts = Texts {
            file: 1,
            from: 4,
            most: 5,
        };
        files.read_texts(texts, &mut loads);
        (runner.take().1).come_as(Err(ImageError::Corrupt(
            "it crashed\nat \x1b[31mred".to_owned(),
        )));
        let (file, came) = files.texts_came(&mut loads).expect("an answer");
        assert_eq!(file, 1);
        let Err(Unread::Lost(why)) = came.read else {
            panic!("the same texts would be asked for again: {came:?}");
        };
        // The status line shows it: a crash may quote the text of the PDF.
        assert!(why.ends_with("it crashed at \u{fffd}[31mred"), "{why:?}");
    });
}

#[test]
fn the_open_of_a_reread_that_gave_way_does_not_answer_the_newer_one() {
    use crate::load::jobs::{Answer, Loaded};
    use crate::load::worker::handle::Rules;
    use crate::load::worker::limits::Limits;

    let sim = Sim::new(40, 10).file("doc.pdf", "%PDF-1.4");
    sim.with_files(|files, caps| {
        let worker = || {
            let source = crate::load::worker::protocol::Source::Path(PathBuf::from("doc.pdf"));
            let rules = Rules::of(Limits { cpu: 1, heap: 1 });
            Share::fake(source, "true", rules).expect("a handle")
        };
        files.pdfs.draws(0, worker());
        files.pdfs.draws(1, worker());
        let runner = Expecting::default();
        let mut loads = Loads::with(Box::new(runner.clone()));
        let mut images = crate::images::Images::new();
        let job = |document| crate::session::sources::Reread {
            document,
            ..doc_pdf()
        };
        for document in [0, 1] {
            files.reread(&job(document), None, &mut images, &mut loads, caps);
        }
        let (older, newer) = (runner.take().1, runner.take().1);
        let open = |why: &str| {
            let reopened: Reopened = Err(why.to_owned());
            Ok(Loaded::Answer(Answer::new(reopened)))
        };
        older.come_as(open("the older"));
        assert!(!files.answer_came(&mut loads), "the older answer is taken");
        newer.come_as(open("the newer"));
        assert!(files.answer_came(&mut loads));
        let (_, reloaded) = files.answered(&job(1), None, &mut images, &mut loads, caps);
        assert!(matches!(&reloaded, Reloaded::Failed(why) if why == "the newer"));
    });
}

#[test]
fn the_reason_of_a_reread_whose_open_crashed_is_one_printable_line() {
    use crate::load::worker::handle::Rules;
    use crate::load::worker::limits::Limits;

    let sim = Sim::new(40, 10).file("doc.pdf", "%PDF-1.4");
    sim.with_files(|files, caps| {
        let source = crate::load::worker::protocol::Source::Path(PathBuf::from("doc.pdf"));
        let rules = Rules::of(Limits { cpu: 1, heap: 1 });
        let share = Share::fake(source, "true", rules).expect("a handle");
        files.pdfs.draws(1, share);
        let runner = Expecting::default();
        let mut loads = Loads::with(Box::new(runner.clone()));
        let mut images = crate::images::Images::new();
        files.reread(&doc_pdf(), None, &mut images, &mut loads, caps);
        let crash = ImageError::Corrupt("it crashed\nat \x1b[31mred".to_owned());
        (runner.take().1).come_as(Err(crash));
        assert!(files.answer_came(&mut loads));
        let (_, reloaded) = files.answered(&doc_pdf(), None, &mut images, &mut loads, caps);
        let Reloaded::Failed(why) = reloaded else {
            panic!("the open crashed");
        };
        assert!(why.ends_with("it crashed at \u{fffd}[31mred"), "{why:?}");
    });
}

/// Run on its own by [`a_guard_that_catches_anew_keeps_a_signal_and_a_held_one_is_not_released`].
#[test]
#[ignore = "run in a process of its own"]
fn sighup_between_two_catches__child() {
    let mut guard = Guard::default();
    guard.catch(crate::term::Interrupt::catch());
    guard.hold(true);
    // Nothing came: held, the signals stay caught.
    assert_eq!(guard.release(), None);
    signal_hook::low_level::raise(signal_hook::consts::SIGHUP).unwrap();
    // A wait for loads catches them for itself.
    guard.catch(crate::term::Interrupt::catch());
    assert_eq!(guard.signal(), Some(1));
    assert_eq!(guard.release(), Some(1));
}

#[test]
fn a_guard_that_catches_anew_keeps_a_signal_and_a_held_one_is_not_released() {
    crate::testing::passes_alone(
        &std::env::current_exe().unwrap(),
        "frontend::loads::tests::sighup_between_two_catches__child",
    );
}
