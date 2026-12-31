use std::os::unix::process::CommandExt;
use std::process::{Command, Stdio};
use std::time::Instant;

use image::RgbaImage;

use super::*;

const LONG: Duration = Duration::from_secs(10);

/// A fake worker: `sh -c script`, in a group of its own, that keeps at most
/// `most` bytes of an answer.
fn fake_most(script: &str, most: usize) -> Living {
    let child = Command::new("sh")
        .args(["-c", script])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0)
        .spawn()
        .unwrap();
    Living::new(child, most).unwrap()
}

fn fake(script: &str) -> Living {
    fake_most(script, 1 << 20)
}

const PAGE: Request = Request::Page { page: 1, width: 1 };

fn refused(asked: Result<Answer, Asked>) -> String {
    match asked {
        Err(Asked::Refused(why)) => why,
        other => panic!("not refused: {other:?}"),
    }
}

#[test]
fn a_page_is_read_as_the_answer_to_its_request() {
    // It answers only the request it expects.
    let mut worker = fake(
        r#"read l; [ "$l" = "page 1 1" ] || exit 3
        printf 'RGBA 8 1 2\n\001\002\003\004\005\006\007\010'; exec sleep 60"#,
    );
    let pixels = (1..=8).collect();
    let page = RgbaImage::from_raw(1, 2, pixels).unwrap();
    assert_eq!(
        ask(&mut worker, &PAGE, 10, LONG).unwrap(),
        Answer::Page(page.into())
    );
}

#[test]
fn a_worker_that_answers_two_requests_and_then_hangs_times_out_on_the_third() {
    let mut worker = fake(
        r"read l; printf 'ERROR 3\none'; read l; printf 'ERROR 3\ntwo'
        read l; exec sleep 60",
    );
    let error = |why: &str| Answer::Error(why.into());
    assert_eq!(ask(&mut worker, &PAGE, 10, LONG).unwrap(), error("one"));
    assert_eq!(ask(&mut worker, &PAGE, 10, LONG).unwrap(), error("two"));
    let start = Instant::now();
    let third = ask(&mut worker, &PAGE, 10, Duration::from_millis(300));
    assert!(matches!(third, Err(Asked::TimedOut)), "{third:?}");
    if !crate::testing::timing_off() {
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "{:?}",
            start.elapsed()
        );
    }
}

#[test]
fn an_answer_of_an_unknown_kind_is_skipped() {
    let mut worker = fake(r"read l; printf 'MARKS 6 7\nab\ncd\nERROR 2\nno'; exec sleep 60");
    let answer = ask(&mut worker, &PAGE, 10, LONG).unwrap();
    assert_eq!(answer, Answer::Error("no".into()));
}

#[test]
fn a_lying_header_is_refused_without_waiting_for_its_body() {
    let start = Instant::now();
    // Nine bytes for a page of one by two pixels.
    let mut worker = fake(r"read l; printf 'RGBA 9 1 2\n'; exec sleep 60");
    let why = refused(ask(&mut worker, &PAGE, 10, LONG));
    assert!(why.contains("1 × 2 pixels in 9 bytes"), "{why}");
    // A page of another width, or taller than allowed.
    let mut worker = fake(r"read l; printf 'RGBA 16 2 2\n'; exec sleep 60");
    let why = refused(ask(&mut worker, &PAGE, 10, LONG));
    assert!(why.contains("2 pixels wide, asked 1"), "{why}");
    let mut worker = fake(r"read l; printf 'RGBA 44 1 11\n'; exec sleep 60");
    let why = refused(ask(&mut worker, &PAGE, 10, LONG));
    assert!(why.contains("11 pixels tall, at most 10"), "{why}");
    if !crate::testing::timing_off() {
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "{:?}",
            start.elapsed()
        );
    }
}

#[test]
fn a_short_answer_is_closed_or_times_out() {
    let mut worker = fake(r"read l; printf 'RGBA 8 1 2\n\001\002\003'");
    let short = ask(&mut worker, &PAGE, 10, LONG);
    assert!(matches!(short, Err(Asked::Closed)), "{short:?}");
    let mut worker = fake(r"read l; printf 'RGBA 8 1 2\n\001\002\003'; exec sleep 60");
    // The header and part of the picture are waited for, and left, before the
    // short limit starts, so that it ends a wait for the rest however slow sh
    // is.
    tell(&mut worker, &PAGE.to_bytes(), LONG).unwrap();
    let part: &[u8] = b"RGBA 8 1 2\n\x01\x02\x03";
    worker
        .answer(LONG, |heard| Ok((heard == part).then_some(0)))
        .unwrap();
    let short = hear(&mut worker, PAGE.expect(10), Duration::from_millis(300));
    assert!(matches!(short, Err(Asked::TimedOut)), "{short:?}");
}

#[test]
fn an_answer_past_the_most_bytes_kept_is_too_much() {
    // The header allows it; the bytes kept do not.
    let mut worker = fake_most(
        r"read l; printf 'RGBA 400 1 100\n'; head -c 400 /dev/zero; exec sleep 60",
        100,
    );
    let asked = ask(&mut worker, &PAGE, 1000, LONG);
    assert!(matches!(asked, Err(Asked::TooMuch)), "{asked:?}");
}

#[test]
fn an_answer_written_before_the_worker_ended_is_still_read() {
    let mut worker = fake(r"printf 'ERROR 5\nwrong'; exit 1");
    // It has ended before the request is written, most likely.
    std::thread::sleep(Duration::from_millis(100));
    let answer = ask(&mut worker, &PAGE, 10, LONG).unwrap();
    assert_eq!(answer, Answer::Error("wrong".into()));
}
