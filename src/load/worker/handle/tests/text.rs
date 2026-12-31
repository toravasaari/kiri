//! The texts that a handle asks its worker for: behind the pages, given up
//! for them, a page at a time after a slice that ended its worker, and apart
//! from the drawing in what they cost.

use super::super::text::{LEFT_BY_PAGE, LEFT_BY_TEXT, Read, Texts};
use super::*;
use crate::load::worker::pool::MOST_ALIVE;
use crate::typeset::images::page_text::PageText;

/// The pages of the document of [`Reading`].
const PAGES: usize = 200;

/// The pages the fake worker reads for one answer, at most.
const SLICE_OF: usize = 10;

/// The most pages a test asks for.
const MANY: usize = 1000;

/// Answers the texts of the pages from `$a` to `$e`, each its number. It
/// starts no process, so that an answer under a short limit does not wait for
/// one to start on a busy machine. A page is a line with the length of its
/// text and its number of lines, the text, and then 4 bytes for each
/// character of it and 8 for the line.
const TEXT: &str = r#"
    n=0; p=$a
    while [ $p -le $e ]; do
      h=$((${#p} + 1)); n=$((n + ${#h} + 3 + h + 4 * h + 8)); p=$((p + 1))
    done
    printf 'TEXT %d %d\n' $n $((e - a + 1)); p=$a
    while [ $p -le $e ]; do
      h=$((${#p} + 1)); printf '%d 1\n%d\n' $h $p; z=$((4 * h + 8))
      while [ $z -gt 0 ]; do printf '\000\000\000\000'; z=$((z - 4)); done
      p=$((p + 1))
    done"#;

/// The script of a worker in `dir` of a document of [`PAGES`] pages, which
/// draws pages by `page` and reads texts by `text`: the pages asked for are from
/// `$a` to `$e`, and [`SLICE_OF`] at most. `$dir` is `dir`. When there is a
/// file `held-open`, an open goes on once there is a file `go` too. It makes a
/// mark ([`MARK`]) once it has answered an open.
fn reading_script(dir: &Path, page: &str, text: &str) -> String {
    let at = dir.display();
    let sizes = r"1 1\n".repeat(PAGES);
    let length = 4 * PAGES;
    format!(
        r#"dir='{at}'; {MARK}
        echo $$ >> "$dir/pids"
        while read -r w a b; do
          echo "$w $a" >> "$dir/log"
          case $w in
            open) while [ -e "$dir/held-open" ] && [ ! -e "$dir/go" ]; do sleep 0.01; done
              dd bs=1 count=$b of=/dev/null 2>/dev/null
              printf 'PAGES {length} {PAGES}\n{sizes}'
              mark opened ;;
            page) {page} ;;
            text) echo "$a $b" >> "$dir/texts"
              if [ $b -gt {SLICE_OF} ]; then b={SLICE_OF}; fi
              e=$((a + b - 1)); if [ $e -gt {PAGES} ]; then e={PAGES}; fi
              {text} ;;
          esac
        done"#
    )
}

/// A fake that draws by `page` and reads by `text`, kept to `rules`, with
/// `seat` in a pool.
fn seated(page: &str, text: &str, rules: Rules, seat: Seat) -> Fake {
    let dir = Scratch::new("worker-texts");
    let spawn = spawn::script(&reading_script(&dir, page, text));
    Fake::seated(dir, spawn, rules, (seat, Order::default()))
}

fn reading(page: &str, text: &str) -> Fake {
    seated(page, text, rules(), alone())
}

/// Asks `fake` for the texts of at most `most` pages from `from`.
fn ask(fake: &Fake, from: usize, most: usize) -> Receiver<Result<Read, Failure>> {
    ask_stopped_by(fake, from, most, &Arc::default())
}

fn ask_stopped_by(
    fake: &Fake,
    from: usize,
    most: usize,
    stop: &Arc<AtomicBool>,
) -> Receiver<Result<Read, Failure>> {
    let (tell, told) = mpsc::channel();
    let pages = Texts { from, most };
    fake.handle()
        .text("text".into(), pages, Arc::clone(stop), move |read| {
            drop(tell.send(read));
        });
    told
}

fn came<T>(heard: &Receiver<T>) -> T {
    heard.recv_timeout(WAIT).unwrap()
}

/// The text of each page of `read`, without its line break.
fn words(read: &Read) -> Vec<Option<&str>> {
    let word = |page: &PageText| -> usize { page.text.trim_end().len() };
    (read.iter())
        .map(|page| page.as_ref().map(|page| &page.text[..word(page)]))
        .collect()
}

/// The texts of `fake` from page `from` to page `to`, asked for as the pager
/// does: on from the last page that came, whatever came of it. Those that could
/// not be read are given.
fn unread(fake: &Fake, from: usize, to: usize) -> Result<Vec<usize>, Failure> {
    let mut next = from;
    let mut unread = Vec::new();
    while next <= to {
        let read = came(&ask(fake, next, to + 1 - next))?;
        assert!(!read.is_empty());
        for word in words(&read) {
            match word {
                Some(word) => assert_eq!(word, next.to_string()),
                None => unread.push(next),
            }
            next += 1;
        }
    }
    assert_eq!(next, to + 1);
    Ok(unread)
}

/// Waits until the workers of `fake` have been asked for `count` texts.
fn until_reading(fake: &Fake, count: usize) {
    assert!(comes_true(|| fake.lines("texts").len() >= count));
}

/// `text`, but `at` when the page `page` is among those asked for.
fn at_page(page: usize, at: &str) -> String {
    format!("if [ $a -le {page} ] && [ $e -ge {page} ]; then {at}; else {TEXT}; fi")
}

#[test]
fn the_texts_from_a_page_on_come_as_many_as_the_worker_reads() {
    let fake = reading(DRAW, TEXT);
    let read = came(&ask(&fake, 7, 3)).unwrap();
    assert_eq!(words(&read), [Some("7"), Some("8"), Some("9")]);
    assert_eq!(came(&ask(&fake, 7, MANY)).unwrap().len(), SLICE_OF);
    assert_eq!(came(&ask(&fake, PAGES - 1, MANY)).unwrap().len(), 2);
    assert_eq!(unread(&fake, 1, PAGES), Ok(vec![]));
    assert_eq!(fake.pids().len(), 1);
    fake.end();
}

#[test]
fn a_page_asked_for_during_a_search_goes_before_the_texts_asked_first() {
    let fake = reading(DRAW, TEXT);
    fake.open().unwrap();
    // The first page keeps the worker at work while the others come.
    let busy = lock(&fake.handle().shared.state);
    let first = fake.ask(1, &Arc::default());
    let texts = ask(&fake, 1, 1);
    // A page with no place in the order of the loads too.
    let second = fake.ask(2, &Arc::default());
    drop(busy);
    assert!(came(&first).is_ok() && came(&second).is_ok());
    assert!(came(&texts).is_ok());
    assert_eq!(fake.log()[1..], ["page 1", "page 2", "text 1"]);
    fake.end();
}

#[test]
fn a_page_that_comes_while_a_worker_is_opened_for_texts_goes_before_them() {
    let fake = reading(DRAW, TEXT);
    std::fs::write(fake.dir.join("held-open"), "").unwrap();
    let texts = ask(&fake, 1, MANY);
    fake.until_sent(1);
    let page = fake.ask(2, &Arc::default());
    std::fs::write(fake.dir.join("go"), "").unwrap();
    assert_eq!(came(&texts).map(|read| read.len()), Err(Failure::Stopped));
    assert_eq!(height(came(&page).map(|page| page.image)), 2);
    // By the worker that was opened for the texts.
    assert_eq!(fake.log(), ["open path", "page 2"]);
    assert_eq!(fake.pids().len(), 1);
    fake.end();
}

#[test]
fn a_slow_text_gives_way_to_a_page_and_may_be_asked_for_again() {
    // The first time only, as the note of the first says.
    let slow = format!("if [ $(wc -l < \"$dir/texts\") = 1 ]; then sleep 30; else {TEXT}; fi");
    let rules = Rules {
        text: WAIT,
        ..rules()
    };
    let fake = seated(DRAW, &slow, rules, alone());
    fake.open().unwrap();
    let texts = ask(&fake, 5, MANY);
    until_reading(&fake, 1);
    let page = fake.ask(2, &Arc::default());
    // The page comes only once the text has given way, so `Stopped` and the
    // page show that it was not kept waiting for the text's limit.
    assert_eq!(came(&texts).unwrap_err(), Failure::Stopped);
    assert_eq!(height(came(&page).map(|page| page.image)), 2);
    assert_eq!(fake.pids().len(), 2);
    // It is nobody's fault: nothing is counted, and a slice is asked for.
    assert_eq!(lock(&fake.handle().shared.state).ends.text, 0);
    assert_eq!(came(&ask(&fake, 5, MANY)).unwrap().len(), SLICE_OF);
    fake.end();
}

#[test]
fn a_slow_text_is_waited_for_when_only_an_outline_or_nothing_waits() {
    let slow = format!("sleep 0.5; {TEXT} ;; outline) printf 'OUTLINE 0 0 whole\\n'");
    let fake = reading(DRAW, &slow);
    fake.open().unwrap();
    let texts = ask(&fake, 1, 1);
    until_reading(&fake, 1);
    let (tell, outline) = mpsc::channel();
    let slice = Slice {
        from: 0,
        most: Duration::from_millis(1),
    };
    (fake.handle()).outline("outline".into(), slice, Arc::default(), move |read| {
        drop(tell.send(read));
    });
    assert!(came(&texts).is_ok());
    assert!(came(&outline).is_ok());
    assert_eq!(fake.pids().len(), 1);
    fake.end();
}

#[test]
fn a_text_stopped_before_its_turn_is_not_asked_for() {
    let fake = reading(DRAW, TEXT);
    fake.open().unwrap();
    let busy = lock(&fake.handle().shared.state);
    let first = fake.ask(1, &Arc::default());
    let stop = Arc::default();
    let texts = ask_stopped_by(&fake, 1, 1, &stop);
    stop.store(true, Ordering::SeqCst);
    drop(busy);
    assert_eq!(came(&texts).unwrap_err(), Failure::Stopped);
    assert!(came(&first).is_ok());
    assert_eq!(fake.lines("texts").len(), 0);
    fake.end();
}

#[test]
fn two_documents_read_their_texts_with_one_pool() {
    let pool = WorkerPool::default();
    let fakes = [0, 1].map(|file| seated(DRAW, TEXT, rules(), pool.seat(file)));
    // Asked for in turns, so that both are at work at once.
    for from in (1..=PAGES).step_by(SLICE_OF) {
        let asked = [0, 1].map(|of| ask(&fakes[of], from, SLICE_OF));
        for told in asked {
            let read = came(&told).unwrap();
            assert_eq!(words(&read)[0], Some(&*from.to_string()));
            assert_eq!(read.len(), SLICE_OF);
        }
    }
    for fake in fakes {
        assert_eq!(fake.pids().len(), 1);
        fake.end();
    }
}

#[test]
fn slow_texts_give_way_to_a_page_of_another_document_that_has_no_place() {
    let pool = WorkerPool::default();
    let rules = Rules {
        text: WAIT,
        ..rules()
    };
    let readers: Vec<Fake> = (0..MOST_ALIVE)
        .map(|file| seated(DRAW, "sleep 30", rules, pool.seat(file)))
        .collect();
    let asked: Vec<_> = readers.iter().map(|fake| ask(fake, 1, MANY)).collect();
    for fake in &readers {
        until_reading(fake, 1);
    }
    let drawn = seated(DRAW, TEXT, rules, pool.seat(MOST_ALIVE));
    assert_eq!(height(drawn.page(3)), 3);
    // One of them, and no more, ended for it.
    // The reply to the text that gave way may come after the page: each
    // reader is on a thread of its own.
    let mut told = Vec::new();
    let replies = || asked.iter().filter_map(|told| told.try_recv().ok());
    comes_true(|| {
        told.extend(replies());
        !told.is_empty()
    });
    told.extend(replies());
    let told: Vec<_> = told.into_iter().map(Result::unwrap_err).collect();
    assert_eq!(told, [Failure::Stopped]);
    for fake in readers {
        fake.end();
    }
    drawn.end();
}

#[test]
fn a_page_that_ends_its_worker_is_found_and_skipped() {
    let fake = reading(DRAW, &at_page(25, CRASH));
    assert_eq!(unread(&fake, 1, PAGES), Ok(vec![25]));
    // The slice from 21 ended one worker and page 25 alone another; the pages
    // between were read one at a time.
    assert_eq!(fake.pids().len(), 3);
    let asked = fake.lines("texts");
    let from = asked.iter().position(|asked| asked.starts_with("21 "));
    let alone = &asked[from.unwrap() + 1..];
    assert_eq!(alone[..5], ["21 1", "22 1", "23 1", "24 1", "25 1"]);
    // And slices after it.
    assert!(
        alone[5].starts_with("26 ") && alone[5] != "26 1",
        "{asked:?}"
    );
    fake.end();
}

#[test]
fn a_document_with_a_bad_page_in_fifty_is_read_to_its_end() {
    // An exit, since a crash waits for the system to take its core dump.
    let bad = "for p in $(seq $a $e); do if [ $((p % 50)) = 0 ]; then exit 3; fi; done";
    let fake = reading(DRAW, &format!("{bad}; {TEXT}"));
    assert_eq!(unread(&fake, 1, PAGES), Ok(vec![50, 100, 150, 200]));
    fake.end();
}

#[test]
fn a_page_past_its_time_is_skipped_as_one_that_ends_its_worker() {
    let limit = Duration::from_millis(300);
    let rules = Rules {
        text: limit,
        ..unheard()
    };
    let text = format!("{}; mark done", at_page(3, "mark hung; sleep 30"));
    // The situation: the pages without page 3 were read well within the limit.
    let (fake, unread) = arranged(|_| {
        let fake = seated(DRAW, &text, rules, alone());
        let start = Instant::now();
        let unread = unread(&fake, 1, 20);
        // Page 3 hangs among others and then alone.
        not_before(start, 2 * limit);
        fake.in_time(limit, &unread)?;
        Ok((fake, unread))
    });
    assert_eq!(unread, Ok(vec![3]));
    assert_eq!(fake.pids().len(), 3);
    fake.end();
}

#[test]
fn a_page_past_the_heap_limit_after_others_is_read_once_more_by_a_new_worker() {
    // It passes the limit in a worker that read before it, and not in a new one.
    let heap = format!(
        "if [ $e -ge 3 ] && [ -e \"$dir/read$$\" ]; then {ABORT}; else touch \"$dir/read$$\"; {TEXT}; fi"
    );
    let fake = reading(DRAW, &heap);
    assert_eq!(unread(&fake, 1, 2), Ok(vec![]));
    assert_eq!(came(&ask(&fake, 3, 1)).map(|read| read.len()), Ok(1));
    assert_eq!(words(&came(&ask(&fake, 2, 1)).unwrap()), [Some("2")]);
    assert_eq!(fake.pids().len(), 2);
    assert_eq!(lock(&fake.handle().shared.state).ends.text, 0);
    fake.end();
    // One that passes it in every worker is not read a third time.
    let fake = reading(DRAW, &at_page(3, ABORT));
    assert_eq!(unread(&fake, 1, 2), Ok(vec![]));
    assert_eq!(words(&came(&ask(&fake, 3, 1)).unwrap()), [None]);
    assert_eq!(fake.pids().len(), 2);
    fake.end();
}

#[test]
fn a_worker_whose_texts_pass_the_mark_gives_way_to_a_new_one() {
    // A page of 8,000 characters on a line, and the bytes of it and its places.
    let long = r#"printf 'TEXT 40015 1\n8000 1\n'
        head -c 7999 /dev/zero | tr '\0' a; echo; head -c 32008 /dev/zero"#;
    let bytes = 8000 + 4 * 8000 + 8;
    // Little text and none: a page counts for something by itself.
    for (text, each) in [
        (long, bytes * LEFT_BY_TEXT),
        (TEXT, LEFT_BY_PAGE),
        (r"printf 'TEXT 4 1\n0 0\n'", LEFT_BY_PAGE),
        (r"printf 'TEXT 2 1\n-\n'", LEFT_BY_PAGE),
    ] {
        let rules = Rules {
            mark: 2 * each,
            ..rules()
        };
        let fake = seated(DRAW, text, rules, alone());
        for (from, workers) in [(1, 1), (2, 1), (3, 2), (4, 2), (5, 3)] {
            assert!(came(&ask(&fake, from, 1)).is_ok());
            assert_eq!(fake.pids().len(), workers, "page {from}: {text}");
        }
        assert_eq!(lock(&fake.handle().shared.state).ends.text, 0);
        fake.end();
    }
}

#[test]
fn a_hostile_answer_is_refused_and_its_worker_ended() {
    let answers = [
        // A text whose places are not there.
        r"printf 'TEXT 6 1\n2 1\na\n'",
        // An escape sequence.
        r"printf 'TEXT 22 1\n2 1\n\033\n'; head -c 16 /dev/zero",
        // More pages than were asked for.
        r"printf 'TEXT 8 2\n0 0\n0 0\n'",
        r"printf 'PAGES 0 0\n'",
        r"printf 'TEXT 100000000 1\n'",
    ];
    for answer in answers {
        let fake = reading(DRAW, answer);
        assert_eq!(words(&came(&ask(&fake, 1, 1)).unwrap()), [None], "{answer}");
        assert_eq!(height(fake.page(2)), 2, "{answer}");
        assert_eq!(fake.pids().len(), 2, "{answer}");
        fake.end();
    }
    // Pages that the document does not have, after its last.
    let past = r"printf 'TEXT 8 2\n0 0\n0 0\n'";
    let fake = reading(DRAW, past);
    assert_eq!(words(&came(&ask(&fake, PAGES, 9)).unwrap()), [None]);
    fake.end();
}

#[test]
fn an_error_answer_is_told_and_its_worker_lives() {
    let fake = reading(DRAW, r"printf 'ERROR 2\nno'");
    let why = Failure::Undrawn("no".into());
    assert_eq!(came(&ask(&fake, 1, 1)).unwrap_err(), why);
    assert_eq!(height(fake.page(2)), 2);
    assert_eq!(fake.pids().len(), 1);
    fake.end();
}

#[test]
fn a_file_found_changed_by_a_text_is_told_to_the_pages_too() {
    let fake = reading(DRAW, r"printf 'ERROR 16\nthe file changed'");
    assert_eq!(came(&ask(&fake, 1, 1)).unwrap_err(), Failure::Changed);
    assert!(lock(&fake.handle().shared.state).changed);
    fake.end();
}

#[test]
fn texts_that_end_their_workers_stop_the_texts_and_never_the_drawing() {
    let fake = reading(DRAW, CRASH);
    assert_eq!(unread(&fake, 1, PAGES), Err(Failure::NotTried));
    let ended = fake.pids().len();
    assert_eq!(ended, MOST_ENDED);
    for number in 1..=3 {
        assert_eq!(height(fake.page(number)), u32::try_from(number).unwrap());
    }
    // Not of a worker that lives either, which draws.
    let sent = fake.lines("texts").len();
    assert_eq!(came(&ask(&fake, 1, 1)).unwrap_err(), Failure::NotTried);
    assert_eq!(fake.lines("texts").len(), sent);
    assert_eq!(height(fake.page(4)), 4);
    assert_eq!(fake.pids().len(), ended + 1);
    fake.end();
}

#[test]
fn a_document_at_the_limit_of_its_drawing_gives_no_texts() {
    let page = format!("if [ $a = 9 ]; then {DRAW}; else {CRASH}; fi");
    let fake = reading(&page, TEXT);
    for number in 1..MOST_ENDED {
        assert_eq!(fake.page(number).map(|page| page.height()), crashed());
    }
    assert!(came(&ask(&fake, 1, 1)).is_ok());
    // Ends the worker that read it, and is the last that may.
    assert_eq!(fake.page(MOST_ENDED).map(|page| page.height()), crashed());
    assert_eq!(came(&ask(&fake, 1, 1)).unwrap_err(), Failure::NotTried);
    assert!(fake.handle().reload());
    assert!(came(&ask(&fake, 1, 1)).is_ok());
    fake.end();
}

#[test]
fn the_limits_of_texts_and_of_drawing_grow_each_by_their_own_pages() {
    let state = |text, texts_read, drawn_pages| State {
        ends: Ends {
            text,
            ..Ends::default()
        },
        texts_read,
        drawn_pages,
        ..State::default()
    };
    assert!(!state(MOST_ENDED - 1, 0, 0).no_texts());
    assert!(state(MOST_ENDED, TEXTS_PER_END - 1, 1000).no_texts());
    assert!(!state(MOST_ENDED, TEXTS_PER_END, 0).no_texts());
    assert!(!state(1000, 0, 0).at_limit());
    let drawn = State {
        ends: Ends {
            page: MOST_ENDED,
            ..Ends::default()
        },
        texts_read: 100 * TEXTS_PER_END,
        ..State::default()
    };
    assert!(drawn.at_limit() && drawn.no_texts());
}
