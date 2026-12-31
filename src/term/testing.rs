//! Pseudo-terminals for the tests.

use std::fs::File;
use std::time::Duration;

use super::{Detection, WindowSize};

pub(crate) use super::pty::pty;

/// The timeout of a probe whose fake terminal answers all of it: long, for
/// a busy machine, and never waited out.
pub(crate) const LONG: Duration = Duration::from_secs(8);

/// The local modes of `termios` that are settings. PENDIN is not: macOS
/// sets it when canonical mode comes back on, until the next read has
/// gone over the input again.
pub(crate) fn local_settings(termios: &rustix::termios::Termios) -> rustix::termios::LocalModes {
    termios.local_modes - rustix::termios::LocalModes::PENDIN
}

/// A window size for [`rustix::termios::tcsetwinsize`].
pub(crate) fn size(columns: u16, rows: u16, width: u16, height: u16) -> rustix::termios::Winsize {
    rustix::termios::Winsize {
        ws_col: columns,
        ws_row: rows,
        ws_xpixel: width,
        ws_ypixel: height,
    }
}

/// What kitty 0.47.1 answers to the probe, one answer after the other as
/// it sends them: the cursor reports of the text sizing tests, the
/// graphics query's `OK`, the colours (foreground and background, and
/// blue of the palette), its name and version, `cell_size` if the probe
/// asked for it, and the device attributes that end the answers. The
/// cells are 9 × 19 pixels.
pub(crate) fn kitty_0_47_1(cell_size: bool) -> String {
    let cell_size = if cell_size { "\x1b[6;19;9t" } else { "" };
    format!(
        "\x1b[5;1R\x1b[5;3R\x1b[5;5R\x1b_Gi=31;OK\x1b\\\
         \x1b]10;rgb:dddd/dddd/dddd\x1b\\\x1b]11;rgb:1e1e/1e1e/2e2e\x1b\\\
         \x1b]4;4;rgb:0000/0000/eeee\x1b\\\
         \x1bP>|kitty(0.47.1)\x1b\\\
         {cell_size}\x1b[?62;c"
    )
}

/// What Ghostty 1.1.3 answers to the probe, in the order it sends them:
/// it ignores the text sizing tests, so each cursor report is the same,
/// and it answers the graphics query. The colours are white on a dark
/// grey, the cells 9 × 20 pixels (told when `cell_size`), and the
/// palette is left out.
pub(crate) fn ghostty_1_1_3(cell_size: bool) -> String {
    let cell_size = if cell_size { "\x1b[6;20;9t" } else { "" };
    format!(
        "\x1b[1;1R\x1b[1;1R\x1b[1;1R\x1b_Gi=31;OK\x1b\\\
         \x1b]10;rgb:ffff/ffff/ffff\x1b\\\x1b]11;rgb:2828/2c2c/3434\x1b\\\
         \x1bP>|ghostty 1.1.3-1.fc43\x1b\\\
         {cell_size}\x1b[?62;22c"
    )
}

/// What xterm 407 started with `-ti vt340` answers to the probe: it ignores
/// the text sizing tests and the graphics query, tells its name, that it
/// keeps a 24-bit colour, and that it has sixel. A Debian build answers no
/// window operation, so not the cell size. Its answer to the limits of
/// sixel comes in the second round, [`XTERM_407_LIMITS`].
macro_rules! xterm_407_first_round {
    () => {
        "\x1b[1;1R\x1b[1;1R\x1b[1;1R\
             \x1b]10;rgb:0000/0000/0000\x07\x1b]11;rgb:ffff/ffff/ffff\x07\
             \x1bP>|XTerm(407)\x1b\\\
             \x1bP1$r0;38:2::1:2:3m\x1b\\\
             \x1b[?63;4;22c"
    };
}

/// xterm 407's answers to the limits of sixel and the device attributes
/// that follow them in the second round.
macro_rules! xterm_407_limits {
    () => {
        "\x1b[?2;0;1000;1000S\x1b[?1;0;256S\x1b[?63;4;22c"
    };
}

pub(crate) const XTERM_407_FIRST_ROUND: &str = xterm_407_first_round!();
pub(crate) const XTERM_407_LIMITS: &str = xterm_407_limits!();

/// All of xterm 407's answers, both rounds.
pub(crate) const XTERM_407: &str = concat!(xterm_407_first_round!(), xterm_407_limits!());

/// What tmux 3.8 answers by itself to the probe: cursor reports, its name
/// and device attributes, and none of the terminal's colours.
pub(crate) const TMUX_3_8: &str = "\x1b[1;1R\x1b[1;1R\x1b[1;1R\x1bP>|tmux 3.8\x1b\\\x1b[?1;2;4c";

/// What a foot behind tmux answers to the queries sent through tmux's
/// passthrough: foot does not know kitty's graphics protocol and answers
/// only the device attributes, which list sixel (4) among foot's features.
/// Measured from foot 1.28.0.
pub(crate) const SIXEL_FOOT_BEHIND_TMUX: &str = "\x1b[?62;4;22;28;52c";

/// What tmux 3.8 answers to the second round of queries when they are not
/// wrapped in its passthrough (`GraphicsQuery::Skip`), measured without
/// a client attached: it answers the limits of sixel itself (the width with
/// status 3, a failure, and 1024 colour registers) and then the device
/// attributes that end the round. Wrapped, the round reaches the terminal
/// outside and these are not heard.
pub(crate) const TMUX_3_8_SECOND_ROUND: &str = "\x1b[?2;3;0S\x1b[?1;0;1024S\x1b[?1;2;4c";

/// What tmux 3.6 answers by itself to the first round of queries, as kiri
/// sends them inside tmux, measured in the container. It answers the same
/// cursor reports, name and device attributes as 3.8. tmux 3.6 also answers
/// the rendition query (DECRQSS) with `0`, no attributes, after the 24-bit
/// colour set before it; `TMUX_3_8` was recorded without it.
pub(crate) const TMUX_3_6: &str =
    "\x1b[1;1R\x1b[1;1R\x1b[1;1R\x1bP>|tmux 3.6\x1b\\\x1bP0$r\x1b\\\x1b[?1;2;4c";

/// tmux 3.6's answers to the second round, the limits of sixel: the same
/// as 3.8's, so it is the same constant.
pub(crate) const TMUX_3_6_SECOND_ROUND: &str = TMUX_3_8_SECOND_ROUND;

/// What kitty 0.47.1 behind tmux answers to the graphics query that came
/// through tmux's passthrough, which reaches the probe after tmux's own
/// answers.
pub(crate) const KITTY_BEHIND_TMUX: &str = "\x1b_Gi=31;OK\x1b\\\x1b[?62;52;c";

/// What terminals answered to kitty's graphics query and to the
/// placeholder query, `query::PLACEHOLDERS`, measured with zellij 0.46.1 on
/// 2026-12-06. The queries were sent one at a time, not as kiri's probe, so
/// each constant holds the answers that were recorded, in the order kiri
/// asks: the graphics answer, the placeholder answer, the name and version,
/// and the device attributes. Cursor reports and colours were not recorded.
pub(crate) mod placeholders {
    /// kitty 0.48.2: placeholders are `OK`.
    pub(crate) const KITTY_0_48_2: &str =
        "\x1b_Gi=31;OK\x1b\\\x1b_Gi=32;OK\x1b\\\x1bP>|kitty(0.48.2)\x1b\\\x1b[?62;52;c";
    /// Ghostty 1.4.0: placeholders are `OK`.
    pub(crate) const GHOSTTY_1_4_0: &str =
        "\x1b_Gi=31;OK\x1b\\\x1b_Gi=32;OK\x1b\\\x1bP>|ghostty 1.4.0\x1b\\\x1b[?62;22;52c";
    /// zellij under kitty 0.48.2: the graphics query is `OK`, placeholders
    /// are not supported. zellij answers both queries itself.
    pub(crate) const ZELLIJ_IN_KITTY: &str = "\x1b_Gi=31;OK\x1b\\\
         \x1b_Gi=32;ENOTSUPPORTED:unicode placeholders are not supported\x1b\\\
         \x1bP>|Zellij(4601)\x1b\\\x1b[?62;52c";
    /// zellij under Ghostty 1.4.0: the same answers as under kitty.
    pub(crate) const ZELLIJ_IN_GHOSTTY: &str = ZELLIJ_IN_KITTY;
    /// zellij under xterm 411: both queries are rejected, as the terminal
    /// outside has no kitty graphics; the device attributes keep xterm's
    /// sixel (4).
    pub(crate) const ZELLIJ_IN_XTERM: &str = "\x1b_Gi=31;ENOTSUPPORTED:kitty graphics not supported by host terminal\x1b\\\
         \x1b_Gi=32;ENOTSUPPORTED:unicode placeholders are not supported\x1b\\\
         \x1bP>|Zellij(4601)\x1b\\\x1b[?62;4;52c";
    /// xterm 411 directly: silence to both queries.
    pub(crate) const XTERM_411: &str = "\x1bP>|XTerm(411)\x1b\\\x1b[?63;1;2;4;6;9;15;17;22;28c";
    /// GNOME Terminal directly, which names itself `VTE(8401)`: silence to
    /// both queries.
    pub(crate) const GNOME_TERMINAL: &str = "\x1bP>|VTE(8401)\x1b\\\x1b[?61;1;21;22;28c";
}

/// A terminal whose answers are recorded here, for a test that wants the
/// capabilities that [`detect`](super::detect::detect) makes of them
/// and not hand-made ones.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Recorded {
    /// kitty 0.47.1, [`kitty_0_47_1`].
    Kitty,
    /// Ghostty 1.1.3, [`ghostty_1_1_3`].
    Ghostty,
    /// xterm 407 with sixel, [`XTERM_407`].
    Xterm,
    /// tmux 3.8 in front of kitty 0.47.1, [`TMUX_3_8`] and
    /// [`KITTY_BEHIND_TMUX`].
    TmuxKitty,
    /// tmux 3.8 in front of foot, which has sixel: [`TMUX_3_8`],
    /// [`SIXEL_FOOT_BEHIND_TMUX`] and, to the second round that goes through
    /// the passthrough, the terminal's limits ([`XTERM_407_LIMITS`] stand for
    /// them).
    TmuxFootSixel,
}

impl Recorded {
    /// All the answers of the probe, the rounds one after the other, as
    /// `detect` asks for them once. `cell_size` is whether the probe asked
    /// for the cells' size, which kitty and Ghostty tell then.
    fn answers(self, cell_size: bool) -> String {
        match self {
            Recorded::Kitty => kitty_0_47_1(cell_size),
            Recorded::Ghostty => ghostty_1_1_3(cell_size),
            Recorded::Xterm => XTERM_407.to_owned(),
            Recorded::TmuxKitty => format!("{TMUX_3_8}{KITTY_BEHIND_TMUX}"),
            Recorded::TmuxFootSixel => {
                format!("{TMUX_3_8}{SIXEL_FOOT_BEHIND_TMUX}{XTERM_407_LIMITS}")
            }
        }
    }

    /// The window of `columns` × `rows` cells that the terminal reports to
    /// the kernel. xterm 407 as recorded tells no cell size, so its window
    /// has pixels, 12 × 23 for a cell as in the recording's window; the
    /// others tell the cells in their answers and report none.
    pub(crate) fn window(self, columns: u16, rows: u16) -> WindowSize {
        let (cell_width, cell_height) = match self {
            Recorded::Xterm => (12, 23),
            _ => (0, 0),
        };
        WindowSize {
            columns,
            rows,
            width: columns * cell_width,
            height: rows * cell_height,
        }
    }

    /// What tmux says of its client, as `prepare` asks: `client_termtype|
    /// allow-passthrough|focus-events|client_termfeatures|client_termname|
    /// pane_top|pane_left|status|status-position`, when the terminal is
    /// behind tmux. The features list no hyperlinks. The pane is at the top
    /// left of a window with its status line at the bottom.
    fn tmux_pane(self) -> Option<&'static str> {
        match self {
            Recorded::TmuxKitty => {
                Some("kitty(0.47.1)|on|1|bpaste,clipboard,focus,title|xterm-kitty|0|0|on|bottom")
            }
            Recorded::TmuxFootSixel => {
                Some("foot|on|1|bpaste,clipboard,focus,title|foot|0|0|on|bottom")
            }
            _ => None,
        }
    }

    /// The environment of a process in this terminal: tmux's variables
    /// when it is behind tmux.
    fn environment(self) -> crate::config::Environment {
        let behind = self.tmux_pane().is_some();
        crate::config::Environment {
            tmux: behind.then(|| "/tmp/tmux-1000/default,1,0".into()),
            tmux_pane: behind.then(|| "%3".into()),
            ..Default::default()
        }
    }

    /// What `detect` makes of the recording in `window`, which is a terminal
    /// if `terminal`, and whether the probe asked for the cell size. The
    /// simulated platform and the pins run this one.
    pub(crate) fn detect(
        self,
        mode: crate::term::Mode,
        width: Option<u16>,
        passthrough: crate::config::Passthrough,
        window: WindowSize,
        terminal: bool,
        colours: Option<crate::typeset::caps::Depth>,
    ) -> (Detection, bool) {
        let asked = std::cell::Cell::new(false);
        // The rounds come as one answer, which `detect` asks for once.
        let ask = |cell_size, _| {
            asked.set(cell_size);
            Some(self.answers(cell_size).into_bytes())
        };
        let run = |args: &[&str]| self.tmux(args);
        let found = crate::term::detect(
            mode,
            width,
            &self.environment(),
            passthrough,
            Some(window),
            terminal,
            ask,
            &run,
            colours,
        );
        (found, asked.get())
    }

    /// [`crate::term::ready_copy`] in the recording's environment, with tmux
    /// as the recording has it.
    pub(crate) fn ready_copy(
        self,
        mode: crate::term::Mode,
        passthrough: crate::config::Passthrough,
    ) -> bool {
        let run = |args: &[&str]| self.tmux(args);
        crate::term::ready_copy_with(mode, &self.environment(), passthrough, &run)
    }

    /// Runs a tmux command as the recording has it: the question about the
    /// client gets its answer, every other command succeeds.
    fn tmux(self, args: &[&str]) -> Option<String> {
        let pane = self.tmux_pane().expect("tmux is run only behind tmux");
        let display = args[0] == "display-message";
        Some(if display { pane } else { "" }.to_owned())
    }
}

/// Runs `probe` on a pseudo-terminal with a window of `window`, whose
/// other side answers like a kitty 0.47.1 with cells of 9 × 19 pixels,
/// and tells the cell size only when asked, as [`kitty_0_47_1`] does.
/// Returns the queries the terminal saw and what `probe` returned. The
/// terminal waits for the queries for 2 s at most, so a probe that sends
/// none fails its test instead of hanging it.
pub(crate) fn with_kitty<T>(
    window: rustix::termios::Winsize,
    probe: impl FnOnce(&File) -> T,
) -> (String, T) {
    with_terminal(window, "\x1b[c", probe, |seen| {
        let answers = kitty_0_47_1(seen.contains("\x1b[16t"));
        vec![vec![(Duration::ZERO, answers)]]
    })
}

/// [`with_kitty`], for an xterm 407, as [`XTERM_407_FIRST_ROUND`] and,
/// to the second round of queries, [`XTERM_407_LIMITS`] answer.
pub(crate) fn with_xterm<T>(probe: impl FnOnce(&File) -> T) -> (String, T) {
    let window = size(100, 30, 1204, 694);
    with_terminal(window, "\x1b[c", probe, |_| {
        vec![
            vec![(Duration::ZERO, XTERM_407_FIRST_ROUND.to_owned())],
            vec![(Duration::ZERO, XTERM_407_LIMITS.to_owned())],
        ]
    })
}

/// [`with_xterm`], for a terminal that lists sixel in its device
/// attributes but answers nothing to the second round of queries.
pub(crate) fn with_mute_sixel_terminal<T>(probe: impl FnOnce(&File) -> T) -> (String, T) {
    let window = size(100, 30, 1204, 694);
    with_terminal(window, "\x1b[c", probe, |_| {
        vec![
            vec![(Duration::ZERO, XTERM_407_FIRST_ROUND.to_owned())],
            vec![],
        ]
    })
}

/// [`with_xterm`], for a terminal that has sixel and does not list it in
/// its device attributes: the first round's answers are xterm's without
/// the 4, and the second round's are `limits`, such as [`XTERM_407_LIMITS`],
/// likewise without it.
pub(crate) fn with_unlisted_sixel_terminal<T>(
    limits: &str,
    probe: impl FnOnce(&File) -> T,
) -> (String, T) {
    let limits = limits.replace("?63;4;22c", "?63;22c");
    let window = size(100, 30, 1204, 694);
    let first_round = XTERM_407_FIRST_ROUND.replace("?63;4;22c", "?63;22c");
    with_terminal(window, "\x1b[c", probe, move |_| {
        vec![
            vec![(Duration::ZERO, first_round)],
            vec![(Duration::ZERO, limits)],
        ]
    })
}

/// [`with_kitty`], for a probe that sends a second round although kitty
/// does not take it: kitty answers its device attributes only.
pub(crate) fn with_kitty_and_a_second_round<T>(probe: impl FnOnce(&File) -> T) -> (String, T) {
    let window = size(80, 24, 0, 0);
    with_terminal(window, "\x1b[c", probe, |seen| {
        let answers = kitty_0_47_1(seen.contains("\x1b[16t"));
        vec![
            vec![(Duration::ZERO, answers)],
            vec![(Duration::ZERO, "\x1b[?62;c".to_owned())],
        ]
    })
}

/// [`with_kitty`], for a Ghostty 1.1.3, as [`ghostty_1_1_3`] answers.
pub(crate) fn with_ghostty<T>(
    window: rustix::termios::Winsize,
    probe: impl FnOnce(&File) -> T,
) -> (String, T) {
    with_terminal(window, "\x1b[c", probe, |seen| {
        let answers = ghostty_1_1_3(seen.contains("\x1b[16t"));
        vec![vec![(Duration::ZERO, answers)]]
    })
}

/// Runs `probe` on a pseudo-terminal like [`with_kitty`], whose other side
/// answers like tmux 3.8 in a kitty 0.47.1: tmux's own answers at once
/// ([`TMUX_3_8`]), and kitty's ([`KITTY_BEHIND_TMUX`]) to the queries
/// wrapped in passthrough 50 ms later, if `kitty_answers`, as they come
/// back through tmux.
pub(crate) fn with_tmux<T>(kitty_answers: bool, probe: impl FnOnce(&File) -> T) -> (String, T) {
    let window = size(80, 24, 0, 0);
    with_terminal(window, "\x1bPtmux;\x1b\x1b[c\x1b\\", probe, move |_| {
        let mut answers = vec![(Duration::ZERO, TMUX_3_8.to_owned())];
        if kitty_answers {
            let kitty = KITTY_BEHIND_TMUX.to_owned();
            answers.push((Duration::from_millis(50), kitty));
        }
        vec![answers]
    })
}

/// [`with_tmux`], for a foot, which has sixel: [`SIXEL_FOOT_BEHIND_TMUX`]
/// comes behind tmux's answers, and the second round of queries, which
/// goes through the passthrough, is answered by the terminal outside:
/// [`XTERM_407_LIMITS`] stand for its limits.
pub(crate) fn with_tmux_and_sixel<T>(probe: impl FnOnce(&File) -> T) -> (String, T) {
    let window = size(80, 24, 0, 0);
    with_terminal(window, "\x1bPtmux;\x1b\x1b[c\x1b\\", probe, |_| {
        vec![
            vec![
                (Duration::ZERO, TMUX_3_8.to_owned()),
                (Duration::from_millis(50), SIXEL_FOOT_BEHIND_TMUX.to_owned()),
            ],
            vec![(Duration::ZERO, XTERM_407_LIMITS.to_owned())],
        ]
    })
}

/// How long the fake terminal waits for the first round of queries: the
/// terminal and the probe need time to start, so the guard is long.
const FIRST_ROUND_WAIT: Duration = Duration::from_secs(2);

/// How long the fake terminal waits for a later round, counted from when it
/// wrote the answers of the round before. A probe sends its next round
/// right after it has read those answers, so a round that does not come
/// within this time is not coming, and a test that expects no second round
/// need not wait the full [`FIRST_ROUND_WAIT`]. The longest wait in any
/// answer is 50 ms and it runs before this guard starts, so 300 ms leaves
/// a wide margin for a loaded machine.
const LATER_ROUND_WAIT: Duration = Duration::from_millis(300);

/// Runs `probe` on a pseudo-terminal with a window of `window`, whose
/// other side reads until the queries end with `last`, then writes what
/// `answer` returns for them, each part after its wait. `answer` returns
/// the answers by round: a probe may send a second round of queries, ended
/// like the first, by `last`, when the answers to the first list
/// sixel, and each round after the first is read to that end. Returns the
/// queries the terminal saw and what `probe` returned. The terminal waits
/// for the queries of the first round for [`FIRST_ROUND_WAIT`] and for a
/// later round for [`LATER_ROUND_WAIT`], counted from the last answer it
/// wrote, and then does not answer.
pub(crate) fn with_terminal<T>(
    window: rustix::termios::Winsize,
    last: &'static str,
    probe: impl FnOnce(&File) -> T,
    answer: impl FnOnce(&str) -> Vec<Vec<(Duration, String)>> + Send + 'static,
) -> (String, T) {
    use std::io::{Read, Write};
    use std::time::Instant;

    use rustix::event::{PollFd, PollFlags, Timespec, poll};

    let (mut terminal, tty) = pty();
    rustix::termios::tcsetwinsize(&tty, window).unwrap();
    let kitty = std::thread::spawn(move || {
        let mut seen = Vec::new();
        let mut start = 0;
        let mut answer = Some(answer);
        let mut rounds = None;
        let mut index = 0;
        loop {
            // Every round ends the way the first does: behind tmux, the
            // device attributes of each are wrapped.
            let end = last;
            let wait = if index == 0 {
                FIRST_ROUND_WAIT
            } else {
                LATER_ROUND_WAIT
            };
            let deadline = Instant::now() + wait;
            let mut buffer = [0; 1024];
            while !seen[start..].ends_with(end.as_bytes()) {
                let Some(left) = deadline.checked_duration_since(Instant::now()) else {
                    return (String::from_utf8(seen).unwrap(), terminal);
                };
                let timeout = Timespec::try_from(left).unwrap();
                let mut fds = [PollFd::new(&terminal, PollFlags::IN)];
                if poll(&mut fds, Some(&timeout)).unwrap() == 0 {
                    continue;
                }
                let read = terminal.read(&mut buffer).unwrap();
                seen.extend_from_slice(&buffer[..read]);
            }
            start = seen.len();
            let rounds = rounds.get_or_insert_with(|| {
                let answer = answer.take().unwrap();
                answer(&String::from_utf8(seen.clone()).unwrap()).into_iter()
            });
            let Some(parts) = rounds.next() else {
                return (String::from_utf8(seen).unwrap(), terminal);
            };
            for (wait, part) in parts {
                std::thread::sleep(wait);
                terminal.write_all(part.as_bytes()).unwrap();
            }
            if rounds.len() == 0 {
                return (String::from_utf8(seen).unwrap(), terminal);
            }
            index += 1;
        }
    });
    let result = probe(&tty);
    let (seen, _terminal) = kitty.join().unwrap();
    (seen, result)
}

mod tests {
    use super::*;
    use crate::present::answers::interpret;
    use crate::typeset::caps::{Capabilities, PanePlace, Playback};
    use crate::typeset::color::Color;

    #[test]
    #[ignore = "slow"]
    fn the_fake_kitty_gives_up_when_it_is_not_asked() {
        let (seen, ()) = with_kitty(size(80, 24, 0, 0), |_| ());
        assert_eq!(seen, "");
    }

    #[test]
    fn kittys_answers_tell_text_sizing_placeholders_colours_and_cells() {
        let probe = interpret(kitty_0_47_1(true).as_bytes());
        assert!(probe.text_sizing);
        assert!(probe.kitty_graphics);
        assert!(probe.image_placeholders);
        assert_eq!(probe.cell_pixels, Some((9, 19)));
        assert_eq!(probe.foreground, Some(Color::Rgb(0xdd, 0xdd, 0xdd)));
        assert_eq!(probe.dark_background, Some(true));
        assert_eq!(interpret(kitty_0_47_1(false).as_bytes()).cell_pixels, None);
    }

    #[test]
    fn ghosttys_answers_tell_images_without_text_sizing() {
        let probe = interpret(ghostty_1_1_3(true).as_bytes());
        assert!(!probe.text_sizing);
        assert!(probe.kitty_graphics);
        assert!(probe.image_placeholders);
        assert_eq!(probe.cell_pixels, Some((9, 20)));
        assert_eq!(probe.dark_background, Some(true));
        assert_eq!(interpret(ghostty_1_1_3(false).as_bytes()).cell_pixels, None);
    }

    #[test]
    fn tmuxs_answers_alone_tell_no_graphics_and_kittys_behind_it_do() {
        let alone = interpret(TMUX_3_8.as_bytes());
        assert!(!alone.kitty_graphics);
        assert!(!alone.text_sizing);
        let both = interpret(format!("{TMUX_3_8}{KITTY_BEHIND_TMUX}").as_bytes());
        assert!(both.kitty_graphics);
    }

    #[test]
    fn the_fake_ghostty_answers_the_probe_as_the_fixture_does() {
        let (seen, answered) = with_ghostty(size(80, 24, 0, 0), |tty| {
            let graphics = crate::term::probe::GraphicsQuery::Plain;
            crate::term::probe::ask(tty, true, graphics, false, LONG)
        });
        assert!(seen.contains("\x1b[16t"), "{seen:?}");
        let answered = String::from_utf8(answered.unwrap()).unwrap();
        assert_eq!(answered, ghostty_1_1_3(true));
    }

    /// What `detect` makes of the recording in the window `window`, in
    /// auto mode with the passthrough detected, and whether it asked for
    /// the cell size.
    fn detected(recorded: Recorded, window: WindowSize) -> (Capabilities, bool) {
        use crate::config::Passthrough;
        use crate::term::Mode;
        let (found, asked) =
            recorded.detect(Mode::Auto, None, Passthrough::Detect, window, true, None);
        (found.caps, asked)
    }

    /// A window of 80 × 24 cells that tells no pixels.
    const BARE: WindowSize = WindowSize {
        columns: 80,
        rows: 24,
        width: 0,
        height: 0,
    };

    /// A window of xterm's, 100 × 30 cells of 12 × 23 pixels.
    const XTERM_WINDOW: WindowSize = WindowSize {
        columns: 100,
        rows: 30,
        width: 1204,
        height: 694,
    };

    #[test]
    fn detect_gives_a_recorded_kitty_images_and_text_sizing() {
        let (caps, asked) = detected(Recorded::Kitty, BARE);
        assert!(asked);
        assert_eq!(caps.graphics.name(), "kitty");
        assert_eq!(caps.max_image_cells(), crate::typeset::caps::MAX_CELLS);
        assert!(caps.draws_images());
        assert!(caps.text_sizing);
        assert!(!caps.carrier.wraps_graphics);
        assert_eq!(caps.cell_pixels, Some((9, 19)));
        // The same as for the present tests: kitty does not scroll.
        assert!(!caps.scroll);
        assert_eq!(caps.playback, Playback::Terminal);
    }

    #[test]
    fn detect_gives_a_recorded_ghostty_images_without_text_sizing() {
        let (caps, asked) = detected(Recorded::Ghostty, BARE);
        assert!(asked);
        assert_eq!(caps.graphics.name(), "kitty");
        assert!(caps.draws_images());
        assert!(!caps.text_sizing);
        assert_eq!(caps.cell_pixels, Some((9, 20)));
        assert!(caps.scroll);
        assert_eq!(caps.playback, Playback::Redraw);
        assert_eq!(caps.dark_background, Some(true));
    }

    #[test]
    fn detect_gives_a_recorded_xterm_sixel_with_its_limits() {
        let (caps, asked) = detected(Recorded::Xterm, XTERM_WINDOW);
        // The window tells the cells, so the probe does not ask.
        assert!(!asked);
        let crate::typeset::caps::Graphics::Sixel(sixel) = &caps.graphics else {
            panic!("{:?}", caps.graphics);
        };
        assert_eq!(sixel.terminal.as_deref(), Some("XTerm(407)"));
        assert_eq!((sixel.max_width, sixel.registers), (1000, 256));
        assert!(caps.draws_images());
        assert!(caps.draws_sixel());
        assert!(!caps.text_sizing);
        assert!(caps.truecolor());
        assert_eq!(caps.cell_pixels, Some((12, 23)));
        assert!(!caps.scroll);
    }

    #[test]
    fn detect_gives_a_recorded_kitty_behind_tmux_images_through_passthrough() {
        let (caps, asked) = detected(Recorded::TmuxKitty, BARE);
        assert!(asked);
        // tmux's five answers are all read.
        let (found, _) = Recorded::TmuxKitty.detect(
            crate::term::Mode::Auto,
            None,
            crate::config::Passthrough::Detect,
            BARE,
            true,
            None,
        );
        let pane = found.tmux.expect("asked tmux");
        assert_eq!(pane.focus_events, Some(true));
        assert_eq!(pane.hyperlinks, Some(false));
        assert_eq!(pane.term_name.as_deref(), Some("xterm-kitty"));
        assert_eq!(caps.graphics.name(), "kitty");
        assert!(caps.draws_images());
        assert!(caps.carrier.wraps_graphics);
        assert!(found.sending.image_run.is_some());
        // tmux cannot pass text sizing, and links need its own features.
        assert!(!caps.text_sizing);
        assert!(!caps.hyperlinks);
        assert!(!caps.scroll);
        assert_eq!(caps.playback, Playback::Terminal);
    }

    #[test]
    fn detect_puts_a_recorded_foot_sixel_behind_tmux_at_the_pane_s_place() {
        let (caps, _) = detected(Recorded::TmuxFootSixel, BARE);
        assert_eq!(caps.graphics.name(), "sixel");
        assert!(caps.carrier.wraps_graphics);
        assert_eq!(caps.carrier.place, Some(PanePlace { row: 1, column: 1 }));
        assert!(caps.draws_sixel());
        assert!(caps.sixel_through_carrier());
        // foot scrolls its screen right with sixel, but tmux redraws a pane
        // beside another instead, and the placed pictures would go.
        assert!(!caps.scroll);
        // The window told no cell size, and nothing is drawn without it.
        assert!(!caps.draws_images());
    }
}
