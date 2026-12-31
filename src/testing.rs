//! Helpers the tests share: scratch directories, counters of calls, the
//! documents and processes they look at, timing, text to lay out, and a
//! test run again in a process of its own.

use std::path::{Path, PathBuf};
use std::time::Duration;

/// A directory of its own for one test, removed when the test ends.
pub(crate) struct Scratch(PathBuf);

impl Scratch {
    /// A new, empty directory named after `name`. Tests that run at the
    /// same time in one process, as under `cargo test`, may use the same
    /// name: each gets a directory of its own.
    pub(crate) fn new(name: &str) -> Self {
        Self::in_dir(&std::env::temp_dir(), name)
    }

    /// `new`, in the directory `parent` rather than the temporary one.
    pub(crate) fn in_dir(parent: &Path, name: &str) -> Self {
        let base = format!("kiri-{}-{name}", std::process::id());
        for n in 1.. {
            let dir = match n {
                1 => parent.join(&base),
                _ => parent.join(format!("{base}-{n}")),
            };
            // Creating the directory, and not removing what is there,
            // claims a name no other test holds.
            match std::fs::create_dir(&dir) {
                Ok(()) => return Self(dir),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(e) => panic!("{}: {e}", dir.display()),
            }
        }
        unreachable!("the names ran out")
    }
}

impl std::ops::Deref for Scratch {
    type Target = Path;

    fn deref(&self) -> &Path {
        &self.0
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A number that a test reads back, kept for one thread: a count of the
/// calls that the test counts, or a value that the code noted. Declare one
/// with `thread_local!` and `const { Counter::new() }`.
pub(crate) struct Counter(std::cell::Cell<usize>);

impl Counter {
    /// A counter at zero.
    pub(crate) const fn new() -> Self {
        Self(std::cell::Cell::new(0))
    }

    /// Counts one more.
    pub(crate) fn bump(&self) {
        self.add(1);
    }

    /// Counts `n` more.
    pub(crate) fn add(&self, n: usize) {
        self.0.set(self.0.get() + n);
    }

    /// Sets the number to `n`.
    pub(crate) fn set(&self, n: usize) {
        self.0.set(n);
    }

    /// The number.
    pub(crate) fn get(&self) -> usize {
        self.0.get()
    }

    /// Sets the number back to zero.
    pub(crate) fn reset(&self) {
        self.0.set(0);
    }
}

/// The Markdown documents the tests run on: the examples' (`S*.md`) and
/// the fixtures', by path.
pub(crate) fn documents() -> Vec<PathBuf> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut found = Vec::new();
    for (dir, prefix) in [("examples", "S"), ("tests/fixtures", "")] {
        for entry in std::fs::read_dir(root.join(dir)).unwrap() {
            let path = entry.unwrap().path();
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            if name.starts_with(prefix) && name.ends_with(".md") {
                found.push(path);
            }
        }
    }
    found.sort();
    found
}

/// The place of `path` in [`documents`], the list of all of them. A document's
/// place in a sample may differ from its place here, so a test that depends on
/// a place takes it from here, and one document run alone is tested as in the
/// full run.
pub(crate) fn place_in_documents(path: &Path) -> usize {
    position_in(&documents(), path)
}

/// The document after `path` in [`documents`], going round at the end.
pub(crate) fn next_in_documents(path: &Path) -> PathBuf {
    let all = documents();
    all[(position_in(&all, path) + 1) % all.len()].clone()
}

fn position_in(all: &[PathBuf], path: &Path) -> usize {
    all.iter()
        .position(|one| one == path)
        .unwrap_or_else(|| panic!("{}: not one of the documents", path.display()))
}

/// The documents the tests that take a sample read: every one when
/// `KIRI_DOCS` is unset or empty, and the sample it names otherwise (see
/// [`select`]). Whether they are all of them comes with them. A sample is
/// named on stderr, so that a failure can be run again with its one file.
pub(crate) fn sampled_documents() -> (Vec<PathBuf>, bool) {
    let spec = std::env::var("KIRI_DOCS").ok();
    let (sample, complete) = select(&documents(), spec.as_deref());
    if !complete {
        let names: Vec<String> = sample.iter().map(|path| file_name(path)).collect();
        eprintln!("KIRI_DOCS: sample of {}", names.join(" "));
    }
    (sample, complete)
}

/// The documents `spec` picks out of `all`, sorted as `all` is, and whether
/// they are all of them. No spec, or an empty one, picks all. `<n>:<word>`
/// picks the `n` documents with the lowest FNV-1a hash of the word, a zero
/// byte and the file name: a hash that does not change with the Rust
/// release, as `DefaultHasher`'s may. A file name picks that document.
fn select(all: &[PathBuf], spec: Option<&str>) -> (Vec<PathBuf>, bool) {
    let spec = match spec {
        None | Some("") => return (all.to_vec(), true),
        Some(spec) => spec,
    };
    let mut sample = match spec.split_once(':') {
        Some((n, word)) => {
            let n: usize = n
                .parse()
                .unwrap_or_else(|_| panic!("KIRI_DOCS={spec}: no number before the colon"));
            assert!(
                n > 0,
                "KIRI_DOCS={spec}: a sample of no documents tests nothing"
            );
            let mut ranked: Vec<(u64, String, &PathBuf)> = all
                .iter()
                .map(|path| {
                    let name = file_name(path);
                    let hash = fnv1a(format!("{word}\0{name}").as_bytes());
                    (hash, name, path)
                })
                .collect();
            ranked.sort();
            ranked
                .into_iter()
                .take(n)
                .map(|(_, _, path)| path.clone())
                .collect::<Vec<_>>()
        }
        None => {
            let picked: Vec<PathBuf> = all
                .iter()
                .filter(|path| file_name(path) == spec)
                .cloned()
                .collect();
            assert!(
                !picked.is_empty(),
                "KIRI_DOCS={spec}: no document of that name"
            );
            picked
        }
    };
    sample.sort();
    let complete = sample.len() == all.len();
    (sample, complete)
}

/// The file name of `path`, as text.
fn file_name(path: &Path) -> String {
    path.file_name().unwrap().to_string_lossy().into_owned()
}

/// The 64-bit FNV-1a hash of `bytes`.
fn fnv1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// Whether the process `pid` runs. A zombie does not: it ends once its
/// parent, or init for an orphan, reaps it.
pub(crate) fn runs(pid: &str) -> bool {
    if cfg!(target_os = "linux") {
        // From /proc, since not every container has ps.
        let stat = Path::new("/proc").join(pid).join("stat");
        std::fs::read_to_string(stat).is_ok_and(|stat| {
            stat.rsplit_once(") ")
                .is_some_and(|(_, state)| !state.starts_with('Z'))
        })
    } else {
        // macOS, for one, has no /proc.
        let out = std::process::Command::new("ps")
            .args(["-o", "stat=", "-p", pid])
            .output()
            .expect("ps runs");
        let state = String::from_utf8_lossy(&out.stdout);
        let state = state.trim();
        // ps fails, and prints nothing, when there is no such process.
        assert!(out.status.success() || state.is_empty(), "{out:?}");
        !state.is_empty() && !state.starts_with('Z')
    }
}

/// Whether the process `pid`, as a program noted it, ends: waiting as
/// [`comes_true`] does, for init reaps one whose parent has ended.
pub(crate) fn gone(pid: &str) -> bool {
    comes_true(|| !runs(pid.trim()))
}

/// The longest [`comes_true`] waits: a passing test does not wait it out.
/// It is as long as a test waits for a reply.
const COMES_TRUE: Duration = Duration::from_secs(10);

/// Whether `what` comes true within ten seconds, asked again every 5 ms.
/// A test that waits for something kiri does uses it, so that a busy
/// machine that is slow does not fail it. A check that something does not
/// happen waits a short time of its own instead.
pub(crate) fn comes_true(what: impl FnMut() -> bool) -> bool {
    comes_true_within(COMES_TRUE, what)
}

/// [`comes_true`] with a limit of the caller's own.
pub(crate) fn comes_true_within(limit: Duration, mut what: impl FnMut() -> bool) -> bool {
    let start = std::time::Instant::now();
    loop {
        if what() {
            return true;
        }
        if start.elapsed() >= limit {
            return false;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// The most times [`arranged`] sets a situation up.
const TRIES: usize = 5;

/// What a test that needs the real clock does, once the situation it needs
/// has come about. `attempt`, given the number of the try from 0, sets the
/// situation up, runs what is tested, and checks by itself, not by the result,
/// that the situation came about: it gives what it saw, or why the situation
/// did not come about, and then it is run again, five times at most. The
/// caller asserts the result of what it is given, and a panic in `attempt` is
/// not tried again, so a wrong result is never taken for a slow machine.
#[track_caller]
pub(crate) fn arranged<T>(mut attempt: impl FnMut(usize) -> Result<T, String>) -> T {
    let mut why = String::new();
    for number in 0..TRIES {
        match attempt(number) {
            Ok(seen) => return seen,
            Err(not) => why = not,
        }
    }
    panic!("the situation could not be arranged: {why}");
}

/// Whether a process of the process group `group` runs, zombies left out,
/// as [`runs`] tells.
pub(crate) fn group_runs(group: &str) -> bool {
    if cfg!(target_os = "linux") {
        let Ok(entries) = std::fs::read_dir("/proc") else {
            return false;
        };
        entries.flatten().any(|entry| {
            let stat = std::fs::read_to_string(entry.path().join("stat"));
            // `pid (name) state ppid pgrp ...`, the name in parentheses.
            stat.is_ok_and(|stat| {
                let Some((_, rest)) = stat.rsplit_once(") ") else {
                    return false;
                };
                let fields: Vec<&str> = rest.split(' ').collect();
                fields.first().is_some_and(|state| *state != "Z") && fields.get(2) == Some(&group)
            })
        })
    } else {
        let out = std::process::Command::new("ps")
            .args(["-A", "-o", "pgid=,stat="])
            .output()
            .expect("ps runs");
        String::from_utf8_lossy(&out.stdout).lines().any(|line| {
            let mut words = line.split_whitespace();
            words.next() == Some(group) && words.next().is_some_and(|state| !state.starts_with('Z'))
        })
    }
}

/// The configuration of every property test: `PROPTEST_CASES` cases when
/// that is set, as `make props` does for a deep run, and a few otherwise,
/// so that `make check` stays quick. A property test must use this and not
/// `ProptestConfig::with_cases`, which would override the variable.
pub(crate) fn props_config() -> proptest::test_runner::Config {
    let cases = std::env::var("PROPTEST_CASES")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(48);
    proptest::test_runner::Config {
        cases,
        ..proptest::test_runner::Config::default()
    }
}

/// Whether the tests that compare times are left out here: `KIRI_NO_TIMING`
/// is set, as it is in the containers of agents, where many builds share
/// the machine. `make check` on the host runs them.
pub(crate) fn timing_off() -> bool {
    std::env::var_os("KIRI_NO_TIMING").is_some()
}

/// The processor time of this thread that `run` takes. Unlike the wall clock,
/// it does not count the time a call waits, for a sleep or for a core that
/// another thread holds, so a limit on it holds under load. Work that `run`
/// hands to another thread does not count either: see [`growth`].
pub(crate) fn cpu_of(run: impl FnOnce()) -> Duration {
    let before = thread_cpu();
    run();
    thread_cpu().saturating_sub(before)
}

/// The processor time that this thread has used so far.
fn thread_cpu() -> Duration {
    duration_of(rustix::time::clock_gettime(
        rustix::time::ClockId::ThreadCPUTime,
    ))
}

/// The time that a clock reading `time` shows, as a `Duration`. The thread
/// and process clocks of the tests both read through it.
pub(crate) fn duration_of(time: rustix::time::Timespec) -> Duration {
    Duration::new(time.tv_sec as u64, time.tv_nsec as u32)
}

/// The least processor time that the large size of [`growth`] may take. Work
/// that moves to another thread leaves this thread's time near zero, which
/// would pass every limit. The smallest test takes 20 ms in a debug build and
/// 2 ms in a release one.
const GROWTH_FLOOR: Duration = Duration::from_micros(200);

/// How the processor time of `run(&make(n))` grows from `n` to eight times
/// `n`: the least of five runs at each size, the larger over the smaller.
/// Linear growth is about eight; the square of `n` would be about
/// sixty-four. The large size must take at least [`GROWTH_FLOOR`], so that
/// work moved to another thread fails here. With [`timing_off`] it is 0,
/// which passes every limit.
pub(crate) fn growth(run: impl Fn(&str), make: impl Fn(usize) -> String, n: usize) -> f64 {
    if timing_off() {
        return 0.0;
    }
    let least = |source: &str| {
        (0..5)
            .map(|_| cpu_of(|| run(std::hint::black_box(source))))
            .fold(Duration::MAX, Duration::min)
    };
    let (small, large) = (make(n), make(8 * n));
    let large = least(&large);
    assert!(
        large >= GROWTH_FLOOR,
        "the large size took {large:?} of processor time, under {GROWTH_FLOOR:?}: \
         the work may have moved to another thread"
    );
    large.as_secs_f64() / least(&small).as_secs_f64().max(1e-3)
}

/// A PNG whose header gives `width` × `height` pixels, with none in it.
pub(crate) fn png_header(width: u32, height: u32) -> Vec<u8> {
    let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
    for (kind, data) in [
        (
            b"IHDR",
            [
                &width.to_be_bytes()[..],
                &height.to_be_bytes(),
                &[1, 0, 0, 0, 0],
            ]
            .concat(),
        ),
        (b"IDAT", Vec::new()),
        (b"IEND", Vec::new()),
    ] {
        let body = [&kind[..], &data].concat();
        png.extend((data.len() as u32).to_be_bytes());
        png.extend(&body);
        let mut crc = flate2::Crc::new();
        crc.update(&body);
        png.extend(crc.sum().to_be_bytes());
    }
    png
}

/// `count` lines of Rust, long enough for a large code block.
pub(crate) fn rust(count: usize) -> String {
    (0..count)
        .map(|n| format!("fn f{n}() {{ let x = {n}; }}\n"))
        .collect()
}

/// Eight lines of Rust in which a block comment and a string go on over
/// several lines, so that the colours of a line depend on the lines before
/// it. Tests that cut a block of them where they like repeat the unit.
pub(crate) const RUST_OVER_LINES: [&str; 8] = [
    "/* a comment that",
    "   goes on for",
    "   three lines */",
    "fn f() -> &'static str {",
    "    let s = \"a string that",
    "goes on\";",
    "\ts",
    "}",
];

/// `count` paragraphs, a few rows each, so that a document of some thousands
/// is many pages of reading mode (a page ends after 3000 rows).
pub(crate) fn long(count: usize) -> String {
    (0..count)
        .map(|n| format!("Paragraph {n} of a long document, with words to wrap.\n\n"))
        .collect()
}

/// Runs the ignored test `test` (its full path, as `cargo test` names it)
/// of `program` in a process of its own, so that it shares none with the
/// other tests, and returns what the process wrote and how it ended.
pub(crate) fn run_alone(program: &Path, test: &str) -> std::process::Output {
    use std::process::{Command, Stdio};

    Command::new(program)
        .args(["--exact", test])
        .args(["--ignored", "--test-threads", "1"])
        .stdin(Stdio::null())
        .output()
        .unwrap()
}

/// [`run_alone`], asserting that the test ran and passed.
#[track_caller]
pub(crate) fn passes_alone(program: &Path, test: &str) {
    let output = run_alone(program, test);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("running 1 test"), "{stdout}");
    assert!(output.status.success(), "{:?}: {stdout}", output.status);
}

/// A process id that no process has now.
pub(crate) fn ended_process() -> u32 {
    let mut child = std::process::Command::new("true").spawn().unwrap();
    let ended = child.id();
    child.wait().unwrap();
    ended
}

#[cfg(test)]
mod tests {
    use super::{
        Scratch, arranged, cpu_of, documents, next_in_documents, place_in_documents, select,
    };
    use std::panic::{AssertUnwindSafe, catch_unwind};
    use std::path::PathBuf;

    /// The message of the panic of `run`.
    fn panic_of(run: impl FnOnce()) -> String {
        let payload = catch_unwind(AssertUnwindSafe(run)).expect_err("no panic");
        let text = payload.downcast_ref::<String>().map(String::as_str);
        text.or_else(|| payload.downcast_ref::<&str>().copied())
            .unwrap_or_default()
            .to_owned()
    }

    #[test]
    fn a_situation_that_comes_on_the_third_try_is_taken_then() {
        let mut tried = Vec::new();
        let seen = arranged(|number| {
            tried.push(number);
            match number {
                2 => Ok("came"),
                _ => Err("not yet".to_owned()),
            }
        });
        assert_eq!((seen, tried), ("came", vec![0, 1, 2]));
    }

    #[test]
    fn a_situation_that_never_comes_fails_after_five_tries() {
        let mut tries = 0;
        let message = panic_of(|| {
            arranged::<()>(|number| {
                tries += 1;
                Err(format!("try {number}"))
            });
        });
        assert_eq!(tries, 5);
        assert_eq!(message, "the situation could not be arranged: try 4");
    }

    #[test]
    fn a_wrong_result_is_not_tried_again() {
        let mut tries = 0;
        let message = panic_of(|| {
            arranged::<()>(|_| {
                tries += 1;
                panic!("a wrong result")
            });
        });
        assert_eq!((tries, message.as_str()), (1, "a wrong result"));
    }

    #[test]
    fn a_call_that_sleeps_takes_no_processor_time() {
        let took = cpu_of(|| std::thread::sleep(std::time::Duration::from_millis(50)));
        assert!(took < std::time::Duration::from_millis(5), "{took:?}");
    }

    #[test]
    fn growth_refuses_work_that_runs_on_another_thread() {
        if super::timing_off() {
            return;
        }
        let moved = |source: &str| {
            let owned = source.to_owned();
            std::thread::spawn(move || std::hint::black_box(owned.len()))
                .join()
                .unwrap();
        };
        let result = std::panic::catch_unwind(|| super::growth(moved, |n| "a ".repeat(n), 1000));
        assert!(result.is_err());
    }

    #[test]
    fn a_document_place_is_its_index_and_the_next_of_the_last_is_the_first() {
        let all = documents();
        for (index, path) in all.iter().enumerate() {
            assert_eq!(place_in_documents(path), index, "{}", path.display());
        }
        let last = all.last().unwrap();
        assert_eq!(next_in_documents(last), all[0]);
        assert_eq!(next_in_documents(&all[0]), all[1]);
    }

    #[test]
    fn scratches_of_one_name_get_directories_of_their_own() {
        let first = Scratch::new("scratch-twice");
        std::fs::write(first.join("kept"), "").unwrap();
        let second = Scratch::new("scratch-twice");
        assert_ne!(*first, *second);
        assert!(first.join("kept").exists());
        assert!(second.is_dir());
    }

    /// The names of the documents in `sample`.
    fn names(sample: &[std::path::PathBuf]) -> Vec<String> {
        sample
            .iter()
            .map(|path| path.file_name().unwrap().to_string_lossy().into_owned())
            .collect()
    }

    #[test]
    fn the_sample_of_a_word_is_the_same_twice() {
        let all = documents();
        assert_eq!(select(&all, Some("4:aaa")), select(&all, Some("4:aaa")));
    }

    #[test]
    fn the_sample_of_a_word_is_four_documents_pinned_by_file_name() {
        let fixed: Vec<PathBuf> = [
            "a.md", "b.md", "c.md", "d.md", "e.md", "f.md", "g.md", "h.md",
        ]
        .iter()
        .map(|name| PathBuf::from(format!("docs/{name}")))
        .collect();
        let (sample, complete) = select(&fixed, Some("4:aaa"));
        assert!(!complete);
        assert_eq!(names(&sample), ["b.md", "d.md", "f.md", "g.md"]);
    }

    #[test]
    fn every_document_comes_up_among_the_first_hundred_words() {
        let all = documents();
        let mut seen = std::collections::BTreeSet::new();
        for n in 0..100 {
            let (sample, _) = select(&all, Some(&format!("4:w{n}")));
            seen.extend(names(&sample));
        }
        assert_eq!(seen.len(), all.len(), "{seen:?}");
    }

    #[test]
    fn a_file_name_gives_that_one_document() {
        let (sample, complete) = select(&documents(), Some("S09-reading-mode.md"));
        assert!(!complete);
        assert_eq!(names(&sample), ["S09-reading-mode.md"]);
    }

    #[test]
    #[should_panic(expected = "no-such-document.md")]
    fn a_file_name_that_is_no_document_panics() {
        select(&documents(), Some("no-such-document.md"));
    }

    #[test]
    #[should_panic(expected = "KIRI_DOCS=0:x")]
    fn a_sample_of_no_documents_panics() {
        select(&documents(), Some("0:x"));
    }
}
