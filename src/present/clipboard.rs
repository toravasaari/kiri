//! Copying text to the terminal's clipboard with OSC 52: it builds the bytes and
//! writes them to an `impl Write`.
//!
//! It uses `tmux::passthrough` (in `src/present/tmux.rs`) to reach the terminal
//! outside tmux.

use std::io::{self, Write};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;

use crate::present::tmux;

/// [`LIMIT`] in KiB, a macro so that [`TOO_LONG`] names the same number.
macro_rules! limit_kib {
    () => {
        512
    };
}

/// The most text `copy` is asked to send: 512 KiB, 524288 bytes. Measured
/// in a tmux 3.6 pane in the container, without kiri: 512 KiB of text, which
/// is 699052 bytes of base64, came through the passthrough whole, three times
/// out of three; 1 MiB of text, 1398104 bytes of base64, did not come through
/// at all. tmux's `input-buffer-size` is 1 MiB, which is the bound there.
pub const LIMIT: usize = limit_kib!() * 1024;

/// What the status line shows when a text over [`LIMIT`] is not copied.
pub const TOO_LONG: &str = concat!("too long to copy (over ", limit_kib!(), " KiB)");

/// Whether `text` is at most [`LIMIT`] bytes, so that `copy` sends all of it.
pub fn fits(text: &str) -> bool {
    text.len() <= LIMIT
}

/// Writes the sequence that puts `text` on the clipboard, `ESC ] 52 ; c ;
/// <base64> ESC \`, to `out`. In tmux with passthrough, `through_tmux`,
/// the sequence is wrapped in it, so that it reaches kitty whatever tmux's
/// `set-clipboard` says, as long as `allow-passthrough` lets the images
/// through too. Without passthrough tmux gets it as it is and does with it
/// what its own `set-clipboard` setting says.
pub fn copy(text: &str, through_tmux: bool, out: &mut impl Write) -> io::Result<()> {
    let sequence = format!("\x1b]52;c;{}\x1b\\", STANDARD.encode(text));
    match through_tmux {
        true => out.write_all(tmux::passthrough(&sequence).as_bytes()),
        false => out.write_all(sequence.as_bytes()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copies_text_as_base64_in_an_osc_52_sequence() {
        let mut out = Vec::new();
        copy("https://a.example/ü", false, &mut out).unwrap();
        assert_eq!(out, b"\x1b]52;c;aHR0cHM6Ly9hLmV4YW1wbGUvw7w=\x1b\\");
    }

    #[test]
    fn a_text_over_the_limit_does_not_fit() {
        assert!(fits(&"a".repeat(LIMIT)));
        assert!(!fits(&"a".repeat(LIMIT + 1)));
    }

    #[test]
    fn wraps_the_sequence_in_tmux_s_passthrough_when_asked() {
        let mut out = Vec::new();
        copy("a", true, &mut out).unwrap();
        assert_eq!(out, b"\x1bPtmux;\x1b\x1b]52;c;YQ==\x1b\x1b\\\x1b\\");
    }

    #[test]
    fn what_the_wrapping_writer_gets_comes_out_as_it_went_in() {
        // The terminal's output wraps graphics sequences only, and leaves
        // a wrapped sequence of another kind alone.
        let mut out = tmux::Wrapping::new(Vec::new(), true);
        copy("a", true, &mut out).unwrap();
        out.flush().unwrap();
        assert_eq!(
            out.into_inner(),
            b"\x1bPtmux;\x1b\x1b]52;c;YQ==\x1b\x1b\\\x1b\\"
        );
    }
}
