//! A screen that the tests feed the bytes kiri writes: the text of each row
//! and the images placed on it with kitty's graphics protocol, as zellij
//! keeps them.
//!
//! A row is the bytes written to it since it was last erased, without the
//! cursor moves that reach it, as the pager's tests have always read it;
//! the cursor's column is followed beside it, so that an image placed at
//! the cursor lands on its cell. Each placement (`a=p`, or `a=T` that is
//! not virtual) is kept with its cell, its crop and its depth. The rules
//! are the ones measured in zellij 0.46.1 (`5.1.5.1`'s step 0): text over a
//! placement does not take it away; `ESC [ 2 J` takes every placement
//! away; a delete by image and number (`a=d,d=i,i,p`) takes that one alone,
//! and a delete of an image (`d=i` or `d=I` without a number) all of its
//! placements; and a placement under the image and number of one already
//! there, at another cell or with another crop, leaves the old one stuck:
//! no delete takes it away, nor a clear. A test asks that none is ever
//! stuck. A scroll of the screen moves the placements with the text.
//!
//! This is the start of the display model of the simulated frontend: the
//! cells of scaled text are not modelled yet.

use unicode_width::UnicodeWidthChar;

#[cfg(test)]
mod tests;

/// One image placed on the screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Placement {
    /// The image's id (`i`) and the placement's number (`p`, 0 for none).
    pub image: u32,
    pub number: u32,
    /// The cell its top left corner is on, row and column from 1.
    pub row: usize,
    pub column: usize,
    /// The part of the image shown, in its pixels (`x`, `y`, `w`, `h`; 0
    /// for the rest of the image).
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
    /// The cells across and down it is drawn over (`c`, `r`; 0 for as many
    /// as the image takes).
    pub columns: u32,
    pub rows: u32,
    /// Its depth (`z`).
    pub z: i32,
}

impl Placement {
    /// Whether `other` lies where this does and shows the same.
    fn same_geometry(&self, other: &Placement) -> bool {
        Placement {
            image: other.image,
            number: other.number,
            ..self.clone()
        } == *other
    }
}

/// The screen, as the bytes fed to it so far leave it.
#[derive(Debug, Clone, Default)]
pub(crate) struct Screen {
    /// Each row's bytes since it was last erased, as far down as a move has
    /// reached.
    rows: Vec<String>,
    /// The cursor's row from 0 and column from 1; no row before the first
    /// move.
    cursor: Option<(usize, usize)>,
    /// What `ESC 7` saved.
    saved: Option<(usize, usize)>,
    placements: Vec<Placement>,
    stuck: Vec<Placement>,
}

impl Screen {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    /// The rows, each the bytes written to it since it was last erased.
    pub(crate) fn rows(&self) -> &[String] {
        &self.rows
    }

    /// The placements on the screen, in the order they were placed.
    pub(crate) fn placements(&self) -> &[Placement] {
        &self.placements
    }

    /// The placements left stuck by a placement again under their image
    /// and number with another geometry.
    pub(crate) fn stuck(&self) -> &[Placement] {
        &self.stuck
    }

    /// Takes `bytes` as the terminal does.
    pub(crate) fn feed(&mut self, bytes: &str) {
        let mut rest = bytes;
        while !rest.is_empty() {
            if let Some(after) = rest.strip_prefix("\x1b[") {
                rest = self.csi(rest, after);
                continue;
            }
            // What is written goes to the row the cursor is on before it.
            let row = self.cursor.map(|(row, _)| row);
            let (taken, tail) = match rest.as_bytes() {
                [0x1b, b'_' | b'P' | b']', ..] => {
                    let end = string_end(rest);
                    if rest.as_bytes()[1] == b'_' {
                        self.graphics(&rest[2..end.0]);
                    }
                    rest.split_at(end.1)
                }
                [0x1b, b'7', ..] => {
                    self.saved = self.cursor;
                    rest.split_at(2)
                }
                [0x1b, b'8', ..] => {
                    if self.saved.is_some() {
                        self.cursor = self.saved;
                    }
                    rest.split_at(2)
                }
                _ => {
                    let c = rest.chars().next().unwrap();
                    if let Some((_, column)) = &mut self.cursor {
                        *column += c.width().unwrap_or(0);
                    }
                    rest.split_at(c.len_utf8())
                }
            };
            if let Some(row) = row {
                self.rows[row].push_str(taken);
            }
            rest = tail;
        }
    }

    /// Takes the CSI sequence at the start of `rest`, `after` its `ESC [`,
    /// and gives what follows it.
    fn csi<'a>(&mut self, rest: &'a str, after: &'a str) -> &'a str {
        let end = after
            .find(|c: char| !(c.is_ascii_digit() || ";:?".contains(c)))
            .unwrap_or(after.len());
        let (parameters, tail) = after.split_at(end);
        let Some(last) = tail.chars().next() else {
            return "";
        };
        let sequence = &rest[..2 + end + last.len_utf8()];
        let first = |default: usize| -> usize {
            (parameters.split(';').next())
                .and_then(|n| n.parse().ok())
                .unwrap_or(default)
        };
        match (parameters, last) {
            ("2", 'J') => {
                self.rows.iter_mut().for_each(String::clear);
                self.placements.clear();
            }
            ("2", 'K') => {
                if let Some((row, _)) = self.cursor {
                    self.rows[row].clear();
                }
            }
            ("?2026", 'l') => {}
            // The whole screen scrolls, as far down as the rows seen so
            // far: the first frame writes the bottom one.
            (_, 'S' | 'T') => {
                let n = first(1).min(self.rows.len());
                let height = self.rows.len();
                match last {
                    'S' => self.rows.rotate_left(n),
                    _ => self.rows.rotate_right(n),
                }
                let blank = if last == 'S' {
                    height - n..height
                } else {
                    0..n
                };
                self.rows[blank].iter_mut().for_each(String::clear);
                for placement in &mut self.placements {
                    placement.row = match last {
                        'S' => placement.row.wrapping_sub(n),
                        _ => placement.row + n,
                    };
                }
                self.placements
                    .retain(|placement| (1..=height).contains(&placement.row));
            }
            (_, 'H') => {
                let row = first(1).max(1);
                let column = (parameters.split(';').nth(1))
                    .and_then(|n| n.parse().ok())
                    .unwrap_or(1usize)
                    .max(1);
                if self.rows.len() < row {
                    self.rows.resize(row, String::new());
                }
                self.cursor = Some((row - 1, column));
            }
            _ => {
                if let Some((row, column)) = &mut self.cursor {
                    match last {
                        'C' => *column += first(1).max(1),
                        'D' => *column = column.saturating_sub(first(1).max(1)).max(1),
                        'G' => *column = first(1).max(1),
                        _ => {}
                    }
                    self.rows[*row].push_str(sequence);
                }
            }
        }
        &tail[last.len_utf8()..]
    }

    /// Does what the graphics command `command`, an APC's body, does to
    /// the placements; anything but a placement or a delete does nothing.
    fn graphics(&mut self, command: &str) {
        let Some(keys) = command.strip_prefix('G') else {
            return;
        };
        let keys = keys.split(';').next().unwrap_or("");
        let value = |key: &str| {
            keys.split(',')
                .find_map(|pair| pair.strip_prefix(key)?.strip_prefix('='))
        };
        let number = |key: &str| value(key).and_then(|v| v.parse::<i64>().ok()).unwrap_or(0);
        let unsigned = |key: &str| u32::try_from(number(key)).unwrap_or(0);
        match value("a").unwrap_or("t") {
            "p" | "T" if number("U") == 0 => {
                let Some((row, column)) = self.cursor else {
                    return;
                };
                let placement = Placement {
                    image: unsigned("i"),
                    number: unsigned("p"),
                    row: row + 1,
                    column,
                    x: unsigned("x"),
                    y: unsigned("y"),
                    width: unsigned("w"),
                    height: unsigned("h"),
                    columns: unsigned("c"),
                    rows: unsigned("r"),
                    z: i32::try_from(number("z")).unwrap_or(0),
                };
                self.place(placement);
            }
            "d" => {
                let (image, number) = (unsigned("i"), unsigned("p"));
                match value("d").unwrap_or("a") {
                    "i" | "I" => self.placements.retain(|placement| {
                        placement.image != image || (number != 0 && placement.number != number)
                    }),
                    "a" | "A" => self.placements.clear(),
                    _ => {}
                }
            }
            _ => {}
        }
    }

    /// Adds `placement`; one already there under its image and number
    /// stays where it is if it shows the same, and is stuck if not.
    fn place(&mut self, placement: Placement) {
        let old = (placement.number != 0)
            .then(|| {
                self.placements
                    .iter()
                    .position(|old| old.image == placement.image && old.number == placement.number)
            })
            .flatten();
        if let Some(at) = old {
            if self.placements[at].same_geometry(&placement) {
                return;
            }
            self.stuck.push(self.placements.remove(at));
        }
        self.placements.push(placement);
    }
}

/// Where the string sequence (APC, DCS or OSC) at the start of `rest`
/// ends: the end of its body and of its terminator, `ESC \` or BEL, or of
/// `rest` where it is not ended.
fn string_end(rest: &str) -> (usize, usize) {
    let body = &rest[2..];
    let st = body.find("\x1b\\").map(|at| (at, at + 2));
    let bel = body.find('\x07').map(|at| (at, at + 1));
    let (body_end, end) = match (st, bel) {
        (Some(st), Some(bel)) => st.min(bel),
        (one, other) => one.or(other).unwrap_or((body.len(), body.len())),
    };
    (2 + body_end, 2 + end)
}

/// The screen after each of `frames`: each row's bytes since it was last
/// erased, without the moves that reach it. Each frame starts with no row
/// under the cursor, as frames start with a move.
pub(crate) fn replay(frames: &[String]) -> Vec<Vec<String>> {
    let mut screen = Screen::new();
    let mut screens = Vec::new();
    for frame in frames {
        screen.cursor = None;
        screen.feed(frame);
        screens.push(screen.rows.clone());
    }
    screens
}
