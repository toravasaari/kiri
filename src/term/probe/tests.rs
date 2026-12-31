use std::net::Shutdown;
use std::os::unix::net::UnixStream;

use super::*;
use crate::present::answers::interpret;
use crate::term::testing::LONG;

#[test]
fn a_process_group_other_than_the_foreground_one_is_in_the_background() {
    let pid = |raw| rustix::process::Pid::from_raw(raw).unwrap();
    assert!(in_background(Some(pid(10)), pid(20)));
    assert!(!in_background(Some(pid(20)), pid(20)));
    // A terminal that is not the controlling one has no foreground
    // process group to compare with.
    assert!(!in_background(None, pid(20)));
}

#[test]
fn sends_the_queries_in_order() {
    assert_eq!(
        queries(false, GraphicsQuery::Plain),
        [
            "\r\x1b[6n\x1b]66;w=2; \x1b\\\x1b[6n\x1b]66;s=2; \x1b\\\x1b[6n\
                 \x1b_Gi=31,s=1,v=1,a=q,t=d,f=24;AAAA\x1b\\\
                 \x1b_Gi=32,a=q,U=1,s=1,v=1,f=24,t=d;AAAA\x1b\\\x1b]10;?\x1b\\\x1b]11;?\x1b\\",
            &(0..16)
                .map(|index| format!("\x1b]4;{index};?\x1b\\"))
                .collect::<String>(),
            "\x1b[>q\x1b[38;2;1;2;3m\x1bP$qm\x1b\\\x1b[m\x1b[c",
        ]
        .concat()
    );
}

#[test]
fn sends_the_graphics_query_wrapped_for_tmux() {
    let plain = queries(false, GraphicsQuery::Plain);
    let wrapped = "\x1bPtmux;\x1b\x1b_Gi=31,s=1,v=1,a=q,t=d,f=24;AAAA\x1b\x1b\\\x1b\\";
    // tmux answers the device attributes itself, at once; kitty's
    // answer to the wrapped ones comes after its graphics answer.
    let expected = plain.replace(GRAPHICS_AND_PLACEHOLDERS, wrapped) + "\x1bPtmux;\x1b\x1b[c\x1b\\";
    assert_eq!(queries(false, GraphicsQuery::Wrapped), expected);
}

#[test]
fn behind_tmux_the_cell_size_is_asked_from_the_terminal_outside() {
    // tmux answers it itself, from a pixel size it may not know.
    let plain = queries(false, GraphicsQuery::Plain);
    let wrapped = "\x1bPtmux;\x1b\x1b_Gi=31,s=1,v=1,a=q,t=d,f=24;AAAA\x1b\x1b\\\x1b\\";
    let expected = plain.replace(GRAPHICS_AND_PLACEHOLDERS, wrapped)
        + "\x1bPtmux;\x1b\x1b[16t\x1b\\\x1bPtmux;\x1b\x1b[c\x1b\\";
    assert_eq!(queries(true, GraphicsQuery::Wrapped), expected);
}

#[test]
fn skips_the_graphics_query_when_told() {
    let plain = queries(true, GraphicsQuery::Plain);
    let expected = plain.replace(GRAPHICS_AND_PLACEHOLDERS, "");
    assert_eq!(queries(true, GraphicsQuery::Skip), expected);
}

/// The graphics query and the placeholder query right after it, as the
/// probe sends them to a terminal that is not behind tmux.
const GRAPHICS_AND_PLACEHOLDERS: &str = concat!(
    "\x1b_Gi=31,s=1,v=1,a=q,t=d,f=24;AAAA\x1b\\",
    "\x1b_Gi=32,a=q,U=1,s=1,v=1,f=24,t=d;AAAA\x1b\\",
);

#[test]
fn asks_for_placeholders_right_after_the_graphics_query() {
    let sent = queries(true, GraphicsQuery::Plain);
    assert_eq!(sent.matches(query::PLACEHOLDERS).count(), 1, "{sent:?}");
    assert!(sent.contains(GRAPHICS_AND_PLACEHOLDERS), "{sent:?}");
    // Before the device attributes, whose answer ends the reading.
    let at = sent.find(query::PLACEHOLDERS).unwrap();
    assert!(at < sent.find(DEVICE_ATTRIBUTES).unwrap(), "{sent:?}");
}

#[test]
fn behind_tmux_the_placeholder_query_is_not_sent() {
    for graphics in [GraphicsQuery::Wrapped, GraphicsQuery::Skip] {
        let sent = queries(true, graphics);
        assert!(!sent.contains("i=32"), "{graphics:?}: {sent:?}");
    }
}

#[test]
fn asks_for_the_cell_size_only_when_told() {
    let without = queries(false, GraphicsQuery::Plain);
    let end = without.len() - DEVICE_ATTRIBUTES.len();
    assert_eq!(
        queries(true, GraphicsQuery::Plain),
        [&without[..end], "\x1b[16t", DEVICE_ATTRIBUTES].concat()
    );
}

/// `last` and then what the probe writes after its rounds, which the fake
/// terminal sees too.
fn then_erased(last: &str) -> String {
    format!("{last}{}", query::erase_text_sizing_tests())
}

/// Runs [`exchange`] on a stream on which `answers` wait already, so that no
/// answer has to come within the timeout: only a round without one waits it
/// out. Returns the queries that were sent and what the probe read.
fn answered_ahead(
    answers: &str,
    graphics: GraphicsQuery,
    always_ask_limits: bool,
) -> (String, Option<Vec<u8>>) {
    let (mut tty, mut terminal) = UnixStream::pair().unwrap();
    terminal.write_all(answers.as_bytes()).unwrap();
    let read = exchange(&mut tty, false, graphics, always_ask_limits, TIMEOUT);
    tty.shutdown(Shutdown::Write).unwrap();
    let mut seen = String::new();
    terminal.read_to_string(&mut seen).unwrap();
    (seen, read)
}

#[test]
fn a_terminal_that_answers_the_sixel_and_colour_queries_is_heard() {
    use crate::term::testing::with_xterm;
    let (seen, answers) = with_xterm(|tty| ask(tty, false, GraphicsQuery::Plain, false, LONG));
    assert!(seen.contains(SIXEL_GEOMETRY), "{seen:?}");
    assert!(seen.contains(SIXEL_REGISTERS), "{seen:?}");
    assert!(seen.contains(TRUECOLOR_ASK), "{seen:?}");
    let probe = interpret(&answers.unwrap());
    assert!(probe.sixel);
    assert_eq!(probe.sixel_max_width, Some(1000));
    assert_eq!(probe.sixel_registers, Some(256));
    assert!(probe.truecolor);
}

/// Runs the probe on a pseudo-terminal whose other side answers
/// like a kitty with cells of 9 × 19 pixels. Returns the queries the
/// terminal saw and what the probe read.
fn ask_kitty(ask_cell_size: bool) -> (String, Option<Vec<u8>>) {
    use crate::term::testing::{size, with_kitty};
    with_kitty(size(80, 24, 0, 0), |tty| {
        ask(tty, ask_cell_size, GraphicsQuery::Plain, false, LONG)
    })
}

#[test]
fn behind_tmux_the_probe_waits_for_kittys_answers() {
    use crate::term::testing::with_tmux;
    let (seen, answers) = with_tmux(|tty| ask(tty, false, GraphicsQuery::Wrapped, false, LONG));
    assert!(seen.contains("\x1bPtmux;\x1b\x1b_G"), "{seen:?}");
    let probe = interpret(&answers.unwrap());
    assert!(probe.kitty_graphics);
}

#[test]
fn behind_tmux_tmuxs_own_answers_count_when_kitty_does_not_answer() {
    use crate::term::testing::TMUX_3_8;
    let (_, answers) = answered_ahead(TMUX_3_8, GraphicsQuery::Wrapped, false);
    let answers = String::from_utf8(answers.unwrap()).unwrap();
    assert!(answers.contains("\x1bP>|tmux 3.8"), "{answers:?}");
    assert!(!interpret(answers.as_bytes()).kitty_graphics);
}

#[test]
fn a_terminal_that_lists_sixel_is_asked_for_the_limits_in_a_second_round() {
    use crate::term::testing::with_xterm;
    let (seen, answers) = with_xterm(|tty| ask(tty, false, GraphicsQuery::Plain, false, LONG));
    let limits = sixel_limits(false);
    assert!(seen.ends_with(&then_erased(&limits)), "{seen:?}");
    assert_eq!(seen.matches(SIXEL_GEOMETRY).count(), 1, "{seen:?}");
    assert!(seen.contains(&format!("\x1b[m{DEVICE_ATTRIBUTES}{limits}")));
    assert_eq!(device_attributes(&answers.unwrap()), 2);
}

#[test]
fn behind_tmux_the_second_round_goes_through_the_passthrough_to_the_terminal() {
    use crate::term::testing::with_tmux_and_sixel;
    let (seen, answers) =
        with_tmux_and_sixel(|tty| ask(tty, false, GraphicsQuery::Wrapped, false, LONG));
    let wrapped: String = [SIXEL_GEOMETRY, SIXEL_REGISTERS, DEVICE_ATTRIBUTES]
        .into_iter()
        .map(tmux::passthrough)
        .collect();
    assert!(seen.ends_with(&then_erased(&wrapped)), "{seen:?}");
    assert_eq!(seen.matches(SIXEL_GEOMETRY).count(), 1, "{seen:?}");
    let answers = answers.unwrap();
    // tmux's and the terminal's to the first round, the terminal's to the
    // second.
    assert_eq!(device_attributes(&answers), 3);
    let probe = interpret(&answers);
    assert!(probe.sixel);
    // The limits are the terminal's own, not tmux's.
    assert_eq!(
        (probe.sixel_max_width, probe.sixel_registers),
        (Some(1000), Some(256))
    );
}

#[test]
fn behind_tmux_a_second_round_nobody_answers_falls_back_to_the_defaults() {
    use crate::term::testing::{SIXEL_FOOT_BEHIND_TMUX, TMUX_3_8};
    // Passthrough is on for the first round but the terminal says nothing
    // to the second: no limits, and not tmux's.
    let first = [TMUX_3_8, SIXEL_FOOT_BEHIND_TMUX].concat();
    let (seen, answers) = answered_ahead(&first, GraphicsQuery::Wrapped, false);
    assert!(seen.ends_with(&sixel_limits(true)), "{seen:?}");
    let probe = interpret(&answers.unwrap());
    assert!(probe.sixel);
    assert_eq!((probe.sixel_max_width, probe.sixel_registers), (None, None));
}

#[test]
fn behind_tmux_with_passthrough_off_the_second_round_is_not_sent() {
    use crate::term::testing::TMUX_3_8;
    // Only tmux answered the first round, so wrapped queries would not
    // be answered either.
    let (seen, answers) = answered_ahead(TMUX_3_8, GraphicsQuery::Wrapped, true);
    assert!(!seen.contains(SIXEL_GEOMETRY), "{seen:?}");
    let probe = interpret(&answers.unwrap());
    assert_eq!((probe.sixel_max_width, probe.sixel_registers), (None, None));
}

#[test]
fn behind_tmux_without_sixel_in_both_answers_there_is_no_second_round() {
    use crate::term::testing::with_tmux;
    let (seen, answers) = with_tmux(|tty| ask(tty, false, GraphicsQuery::Wrapped, false, LONG));
    assert!(!seen.contains(SIXEL_GEOMETRY), "{seen:?}");
    assert_eq!(device_attributes(&answers.unwrap()), 2);
}

#[test]
fn a_terminal_that_lists_sixel_and_ignores_the_limits_does_not_hold_up_startup() {
    use crate::term::testing::XTERM_407_FIRST_ROUND;
    let start = Instant::now();
    let (seen, answers) = answered_ahead(XTERM_407_FIRST_ROUND, GraphicsQuery::Plain, false);
    // The first round's answers wait already, so this is the second's wait.
    let waited = start.elapsed();
    assert!(seen.contains(SIXEL_GEOMETRY), "{seen:?}");
    // A wait cannot run short on a busy machine.
    assert!(waited >= TIMEOUT, "{waited:?}");
    // Room for a busy machine: a doubled wait is not told apart, one of many
    // seconds is.
    if !crate::testing::timing_off() {
        assert!(waited < Duration::from_secs(5), "{waited:?}");
    }
    let probe = interpret(&answers.unwrap());
    assert!(probe.sixel);
    assert_eq!((probe.sixel_max_width, probe.sixel_registers), (None, None));
}

/// A terminal whose writes fail after the first one: the queries of
/// the first round go through, those of the second do not.
struct FailsAfterTheFirstWrite<'a> {
    tty: &'a File,
    writes: usize,
}

impl Read for FailsAfterTheFirstWrite<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        self.tty.read(buffer)
    }
}

impl Write for FailsAfterTheFirstWrite<'_> {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.writes += 1;
        if self.writes > 1 {
            return Err(std::io::ErrorKind::BrokenPipe.into());
        }
        self.tty.write(bytes)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.tty.flush()
    }
}

impl AsFd for FailsAfterTheFirstWrite<'_> {
    fn as_fd(&self) -> std::os::fd::BorrowedFd<'_> {
        self.tty.as_fd()
    }
}

#[test]
fn an_error_in_the_second_round_keeps_the_answers_of_the_first() {
    use crate::term::testing::with_xterm;
    let (seen, answers) = with_xterm(|tty| {
        let _raw = RawMode::enter(tty).unwrap();
        let mut broken = FailsAfterTheFirstWrite { tty, writes: 0 };
        exchange(&mut broken, false, GraphicsQuery::Plain, false, LONG)
    });
    assert!(!seen.contains(SIXEL_GEOMETRY), "{seen:?}");
    assert!(
        answers.is_some(),
        "the first round's answers are lost: {seen:?}"
    );
    let probe = interpret(&answers.unwrap());
    assert!(probe.sixel);
    assert!(probe.truecolor);
    assert_eq!((probe.sixel_max_width, probe.sixel_registers), (None, None));
}

#[test]
fn a_terminal_without_sixel_is_not_asked_for_sixel_limits() {
    let (seen, answers) = ask_kitty(false);
    assert!(!seen.contains(SIXEL_GEOMETRY), "{seen:?}");
    assert!(!seen.contains(SIXEL_REGISTERS), "{seen:?}");
    assert!(!interpret(&answers.unwrap()).sixel);
}

#[test]
fn forced_sixel_asks_for_the_limits_of_a_terminal_that_does_not_list_sixel() {
    use crate::term::testing::{XTERM_407_LIMITS, with_unlisted_sixel_terminal};
    let (seen, answers) = with_unlisted_sixel_terminal(XTERM_407_LIMITS, |tty| {
        ask(tty, false, GraphicsQuery::Plain, true, LONG)
    });
    assert!(
        seen.ends_with(&then_erased(&sixel_limits(false))),
        "{seen:?}"
    );
    assert_eq!(seen.matches(SIXEL_GEOMETRY).count(), 1, "{seen:?}");
    let answers = answers.unwrap();
    assert_eq!(device_attributes(&answers), 2);
    let probe = interpret(&answers);
    assert!(!probe.sixel);
    assert_eq!(probe.sixel_max_width, Some(1000));
    assert_eq!(probe.sixel_registers, Some(256));
}

#[test]
fn a_terminal_that_hangs_up_ends_the_reading_at_once() {
    // poll reports a stream at its end as readable, and a read then
    // returns no bytes, as it does from a hung-up terminal.
    let mut ended = File::open("/dev/null").unwrap();
    let mut answers = b"\x1b[?62;c".to_vec();
    let start = Instant::now();
    let result = read_until(&mut ended, &mut answers, 2, LONG);
    let waited = start.elapsed();
    assert!(waited < LONG / 2, "{waited:?}");
    // The answers heard stay, as after a timeout.
    assert_eq!(result, Some(()));
    assert_eq!(answers, b"\x1b[?62;c");
}

#[test]
fn a_terminal_that_does_not_list_sixel_is_not_asked_unless_forced() {
    use crate::term::testing::{XTERM_407_LIMITS, with_unlisted_sixel_terminal};
    let (seen, answers) = with_unlisted_sixel_terminal(XTERM_407_LIMITS, |tty| {
        ask(tty, false, GraphicsQuery::Plain, false, LONG)
    });
    assert!(!seen.contains(SIXEL_GEOMETRY), "{seen:?}");
    assert_eq!(device_attributes(&answers.unwrap()), 1);
}

#[test]
fn forced_sixel_on_kitty_asks_both_limits_and_ends_on_the_device_attributes() {
    use crate::term::testing::with_kitty_and_a_second_round;
    let (seen, (answers, waited)) = with_kitty_and_a_second_round(|tty| {
        let start = Instant::now();
        let answers = ask(tty, false, GraphicsQuery::Plain, true, LONG);
        (answers, start.elapsed())
    });
    // The device attributes end the reading, not the timeout.
    assert!(waited < LONG / 2, "{waited:?}");
    assert!(
        seen.ends_with(&then_erased(&sixel_limits(false))),
        "{seen:?}"
    );
    let answers = answers.unwrap();
    assert_eq!(device_attributes(&answers), 2);
    let probe = interpret(&answers);
    assert!(!probe.sixel);
    assert_eq!((probe.sixel_max_width, probe.sixel_registers), (None, None));
}

#[test]
fn behind_tmux_without_passthrough_forced_sixel_takes_tmuxs_limits_and_counts_its_end() {
    use crate::term::testing::{TMUX_3_8, TMUX_3_8_SECOND_ROUND, size, with_terminal};
    let (seen, answers) = with_terminal(
        size(80, 24, 0, 0),
        "\x1b[c",
        |tty| ask(tty, false, GraphicsQuery::Skip, true, LONG),
        |_| {
            vec![
                vec![(Duration::ZERO, TMUX_3_8.to_owned())],
                vec![(Duration::ZERO, TMUX_3_8_SECOND_ROUND.to_owned())],
            ]
        },
    );
    assert!(
        seen.ends_with(&then_erased(&sixel_limits(false))),
        "{seen:?}"
    );
    let answers = answers.unwrap();
    // tmux's to the first round and tmux's to the second.
    assert_eq!(device_attributes(&answers), 2);
    let probe = interpret(&answers);
    assert_eq!(
        (probe.sixel_max_width, probe.sixel_registers),
        (None, Some(1024))
    );
}

#[test]
fn a_terminal_tells_its_cell_size_when_asked() {
    let (seen, answers) = ask_kitty(true);
    assert!(seen.contains("\x1b[16t"), "{seen:?}");
    let probe = interpret(&answers.unwrap());
    assert_eq!(probe.cell_pixels, Some((9, 19)));
    assert!(probe.kitty_graphics);
}

#[test]
fn the_cell_size_is_not_asked_unless_told() {
    let (seen, answers) = ask_kitty(false);
    assert!(!seen.contains("\x1b[16t"), "{seen:?}");
    assert_eq!(interpret(&answers.unwrap()).cell_pixels, None);
}

#[test]
fn behind_tmux_3_6_without_passthrough_forced_sixel_takes_tmuxs_limits_and_counts_its_end() {
    use crate::term::testing::{TMUX_3_6, TMUX_3_6_SECOND_ROUND, size, with_terminal};
    let (seen, answers) = with_terminal(
        size(80, 24, 0, 0),
        "\x1b[c",
        |tty| ask(tty, false, GraphicsQuery::Skip, true, LONG),
        |_| {
            vec![
                vec![(Duration::ZERO, TMUX_3_6.to_owned())],
                vec![(Duration::ZERO, TMUX_3_6_SECOND_ROUND.to_owned())],
            ]
        },
    );
    assert!(
        seen.ends_with(&then_erased(&sixel_limits(false))),
        "{seen:?}"
    );
    let answers = answers.unwrap();
    // The same two rounds as with tmux 3.8: the DECRQSS answer is not a
    // device attributes answer and does not count.
    assert_eq!(device_attributes(&answers), 2);
    let probe = interpret(&answers);
    assert_eq!(
        (probe.sixel_max_width, probe.sixel_registers),
        (None, Some(1024))
    );
    // The rendition answer of 3.6 is no 24-bit colour kept.
    assert!(!interpret(TMUX_3_6.as_bytes()).truecolor);
    assert_eq!(
        interpret(TMUX_3_6.as_bytes()).carrier.as_deref(),
        Some("tmux 3.6")
    );
}
