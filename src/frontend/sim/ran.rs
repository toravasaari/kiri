//! What a run of the simulated frontend left behind, [`Ran`], and the plain text of its output.

use super::world::Stream;
use crate::frontend::Failure;
use crate::present::seen::Seen;
use crate::typeset::model::Document;
use std::path::PathBuf;
use std::time::Duration;

pub(super) fn parse(text: &str) -> Document {
    crate::typeset::parse::parse(text)
}

/// What a run of the pager, or of kiri, did.
pub(crate) struct Ran {
    /// Everything it wrote, in order, to standard output, which is the
    /// terminal's stream with the screen, and to standard error: the only
    /// record of both. Adjacent writes to one stream are joined.
    pub(super) log: Vec<(Stream, Vec<u8>)>,
    /// The screen each frame showed, as the scene meant it: one for each of
    /// [`Ran::frames`].
    pub(super) seen: Vec<Seen>,
    /// Everything it wrote to the terminal, the screen and standard output,
    /// from `log`.
    pub(crate) out: String,
    /// Everything it wrote to standard error, from `log`.
    pub(crate) err: String,
    /// Each file opened for reading, with how many bytes had been written
    /// to the terminal when it was opened.
    pub(crate) opened: Vec<(String, usize)>,
    /// How many files had been opened (the length of `opened`) each time
    /// the run set a handler for the signals, or the pager's screen caught
    /// them: before that, Ctrl-C ends kiri at once.
    pub(crate) caught: Vec<usize>,
    /// Each image file that a load started to read, with the directory its
    /// relative path is read from.
    pub(crate) fetched: Vec<(String, PathBuf)>,
    /// Each page of a PDF the worker was asked to draw, by its key, with
    /// the time on the virtual clock then.
    pub(crate) requested: Vec<(crate::typeset::images::ImageKey, Duration)>,
    /// The key of each load that was stopped before its time came.
    pub(crate) stopped: Vec<crate::typeset::images::ImageKey>,
    /// How long each read of keys was asked to wait.
    pub(crate) waits: Vec<Duration>,
    /// The time on the virtual clock when the pager quit.
    pub(crate) elapsed: Duration,
    /// How many times the pager read the document again. Always 0 after
    /// [`Sim::kiri`], whose reloads read the disk through `PlatformFiles`.
    pub(crate) reloads: usize,
    /// How kiri ended, after [`Sim::kiri`]; `None` for [`Sim::run`].
    pub(crate) result: Option<Result<(), Failure>>,
    /// How much of `err` was written before the pager left its screen;
    /// `None` when it never opened.
    pub(super) before_leaving: Option<usize>,
    /// How many answers to queries for the cursor's position were still on
    /// their way when the pager left its screen: on a terminal they would
    /// show at the shell's prompt.
    pub(crate) answers_left: usize,
    /// Where each write to the terminal starts in `out`, with the time on
    /// the virtual clock then.
    pub(super) written_at: Vec<(usize, Duration)>,
}

impl Ran {
    /// Asserts that nothing was written to standard error, and gives the
    /// run back. A test that expects a warning reads `err` instead.
    #[track_caller]
    pub(crate) fn quiet(self) -> Self {
        assert_eq!(self.err, "", "standard error is not empty");
        self
    }

    /// What was told on standard error while the pager showed or before
    /// it opened: all of `err` when it never opened.
    pub(crate) fn told_before_the_pager_left(&self) -> &str {
        &self.err[..self.before_leaving.unwrap_or(self.err.len())]
    }

    /// What was told on standard error once the pager had left its screen,
    /// where it stays on the terminal; nothing when it never opened.
    pub(crate) fn told_after_the_pager_left(&self) -> &str {
        &self.err[self.before_leaving.unwrap_or(self.err.len())..]
    }

    /// What a terminal shows when standard output and standard error are
    /// both on it: the two streams as they came, in order.
    pub(crate) fn stream(&self) -> String {
        let bytes = (self.log.iter()).flat_map(|(_, bytes)| bytes.iter().copied());
        String::from_utf8(bytes.collect()).expect("kiri writes UTF-8")
    }

    /// The frames drawn, each from the start of its synchronized update to
    /// the next one, as text with its escape sequences.
    pub(crate) fn frames(&self) -> Vec<&str> {
        frames_in(&self.out)
    }

    /// The screen each frame showed, as the scene meant it: text with an
    /// image as a marker and the styles of the cells, one for each of
    /// [`Ran::frames`].
    pub(crate) fn shown(&self) -> &[Seen] {
        assert_eq!(self.seen.len(), self.frames().len(), "a screen a frame");
        &self.seen
    }

    /// The time on the virtual clock when the byte at `offset` of `out` was
    /// written.
    pub(crate) fn time_of(&self, offset: usize) -> Duration {
        let after = (self.written_at).partition_point(|(start, _)| *start <= offset);
        after
            .checked_sub(1)
            .map_or(Duration::ZERO, |write| self.written_at[write].1)
    }

    /// The frames drawn, without their escape sequences. Cursor moves
    /// are gone with them, so the rows run together: use it to tell
    /// whether something is shown, not where.
    pub(crate) fn texts(&self) -> Vec<String> {
        self.frames().into_iter().map(plain).collect()
    }
}

/// The frames in `out`, each from the start of its synchronized update to
/// the next one. Behind tmux before 3.7 a frame also opens an update
/// through tmux's passthrough, where the opening's ESC is doubled: that one
/// starts no frame.
pub(crate) fn frames_in(out: &str) -> Vec<&str> {
    const OPEN: &str = "\x1b[?2026h";
    let starts: Vec<usize> = (out.match_indices(OPEN))
        .map(|(at, _)| at)
        .filter(|&at| !out[..at].ends_with('\x1b'))
        .collect();
    let ends = starts.iter().skip(1).copied().chain([out.len()]);
    (starts.iter().zip(ends))
        .map(|(&start, end)| &out[start + OPEN.len()..end])
        .collect()
}

/// `text` without its escape sequences: a CSI sequence ends at its final
/// byte, and an OSC, DCS, APC, SOS or PM string at BEL or the string
/// terminator, with everything in it.
pub(crate) fn plain(text: &str) -> String {
    let mut plain = String::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\x1b' {
            plain.push(c);
            continue;
        }
        match chars.next() {
            Some('[') => {
                for c in chars.by_ref() {
                    if ('\u{40}'..='\u{7e}').contains(&c) {
                        break;
                    }
                }
            }
            Some(']' | 'P' | '_' | 'X' | '^') => {
                while let Some(c) = chars.next() {
                    if c == '\x07' || c == '\x1b' && chars.next_if_eq(&'\\').is_some() {
                        break;
                    }
                }
            }
            _ => {}
        }
    }
    plain
}
