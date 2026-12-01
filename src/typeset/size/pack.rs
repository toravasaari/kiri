//! The packing of text at a fraction into groups of at most seven cells, chosen for the smallest and most even gaps between words.

use super::{Fraction, Group, HorizontalAlign};
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

/// `text` cut into the groups it is packed in; see [`Packer::groups`].
pub(super) fn groups(fraction: Fraction, text: &str) -> Vec<Group<'_>> {
    let mut packer = Packer::new(fraction);
    packer.push(text);
    packer.groups(text)
}

const ALIGNS: [HorizontalAlign; 3] = [
    HorizontalAlign::Left,
    HorizontalAlign::Right,
    HorizontalAlign::Centre,
];

/// The packing of a text at a fraction, which grows as text is pushed to
/// its end. The best packings of the text up to each grapheme are kept,
/// and a grapheme more adds the packings that end at it, so that a text
/// pushed in pieces is packed once and not once for each piece.
///
/// The packings up to a grapheme depend on the graphemes before it only;
/// the end of the text, which costs a gap after a word, and a grapheme
/// that joins the last one are looked at when the packing is read or the
/// next piece is pushed.
pub(in crate::typeset) struct Packer {
    fraction: Fraction,
    /// The text cells one group holds.
    most: usize,
    graphemes: Vec<Grapheme>,
    /// The best packings of the text up to each grapheme, one for each way
    /// its last group can start and be aligned: `ends[end]` holds those of
    /// the first `end` graphemes.
    ends: Vec<Vec<Packing>>,
    /// The text of the last grapheme, which the next piece may join.
    last: String,
    /// The bytes pushed.
    len: usize,
    /// The graphemes with a width.
    wide: usize,
}

/// What [`Packer::rewind`] needs to take back the pieces pushed after
/// [`Packer::mark`].
pub(in crate::typeset) struct Mark {
    graphemes: usize,
    wide: usize,
    len: usize,
    last: String,
    /// The last grapheme and its packings, which a piece may replace.
    kept: Option<(Grapheme, Vec<Packing>)>,
}

impl Packer {
    pub(in crate::typeset) fn new(fraction: Fraction) -> Self {
        Self {
            fraction,
            most: 7 * usize::from(fraction.denominator) / usize::from(fraction.numerator),
            graphemes: Vec::new(),
            ends: vec![Vec::new()],
            last: String::new(),
            len: 0,
            wide: 0,
        }
    }

    /// Appends `piece` to the text, wherever it cuts a grapheme.
    pub(in crate::typeset) fn push(&mut self, piece: &str) {
        if piece.is_empty() {
            return;
        }
        // The last grapheme may grow with the piece: pack it again.
        let mut text = std::mem::take(&mut self.last);
        let from = self.len - text.len();
        if let Some(last) = self.graphemes.pop() {
            self.ends.pop();
            self.wide -= usize::from(last.width > 0);
        }
        text.push_str(piece);
        for (at, grapheme) in text.grapheme_indices(true) {
            let width = grapheme.width();
            self.graphemes.push(Grapheme {
                at: from + at,
                width,
                space: grapheme.starts_with(char::is_whitespace),
            });
            self.wide += usize::from(width > 0);
            self.extend();
            self.last.clear();
            self.last.push_str(grapheme);
        }
        self.len += piece.len();
    }

    /// Where the text is now, to come back to with [`Packer::rewind`].
    pub(in crate::typeset) fn mark(&self) -> Mark {
        Mark {
            graphemes: self.graphemes.len(),
            wide: self.wide,
            len: self.len,
            last: self.last.clone(),
            kept: (self.graphemes.last().copied()).zip(self.ends.last().cloned()),
        }
    }

    /// Takes back what was pushed since `mark`, which came from this
    /// packer, with none of the pieces taken back before it.
    pub(in crate::typeset) fn rewind(&mut self, mark: Mark) {
        let Mark {
            graphemes,
            wide,
            len,
            last,
            kept,
        } = mark;
        self.graphemes.truncate(graphemes);
        self.ends.truncate(graphemes + 1);
        if let Some((grapheme, packings)) = kept {
            self.graphemes[graphemes - 1] = grapheme;
            self.ends[graphemes] = packings;
        }
        (self.wide, self.len, self.last) = (wide, len, last);
    }

    /// The normal cells the text takes, as many as its groups.
    pub(in crate::typeset) fn cells(&self) -> usize {
        if self.wide == 0 {
            return 0;
        }
        self.best().map_or(0, |packing| packing.cells)
    }

    /// `text`, which is what was pushed, cut into the groups it is packed
    /// in. A group of text `w` cells wide takes `w * numerator /
    /// denominator` cells, rounded up and at most seven, the most one
    /// escape sequence holds, and ends between graphemes.
    ///
    /// kitty draws text at a fraction a little narrower than its cells,
    /// and a group that rounds up has cells to spare, so each group leaves
    /// a gap on the side it is not aligned to. The groups and their
    /// alignment are chosen for the smallest and most even gaps between
    /// words, with none inside a word: where two groups meet in a word,
    /// the first sits at the right of its cells and the second at the
    /// left. Only a word too long for two groups has a gap in it.
    pub(in crate::typeset) fn groups<'a>(&self, text: &'a str) -> Vec<Group<'a>> {
        debug_assert_eq!(text.len(), self.len);
        if self.wide == 0 {
            // Nothing to pack: a group of no cells, which shows nothing.
            return (!text.is_empty())
                .then_some(Group {
                    text,
                    at: 0,
                    cells: 0,
                    align: HorizontalAlign::Left,
                })
                .into_iter()
                .collect();
        }
        let offset =
            |index: usize| (self.graphemes.get(index)).map_or(self.len, |grapheme| grapheme.at);
        let mut groups = Vec::new();
        let mut stop = self.graphemes.len();
        let mut best = self.best_index();
        while let Some(index) = best {
            let packing = &self.ends[stop][index];
            groups.push(Group {
                text: &text[offset(packing.start)..offset(stop)],
                at: offset(packing.start),
                cells: self.fraction.cells(packing.width),
                align: packing.align,
            });
            (stop, best) = (packing.start, packing.last);
        }
        groups.reverse();
        groups
    }

    /// The packings of the whole text, the best of them first by what the
    /// end of the text costs.
    fn best_index(&self) -> Option<usize> {
        let ends = self.ends.last()?;
        let end = |packing: &Packing| packing.cost + self.end_cost(packing.after);
        (ends.iter().enumerate())
            .min_by(|(_, a), (_, b)| end(a).total_cmp(&end(b)))
            .map(|(index, _)| index)
    }

    fn best(&self) -> Option<&Packing> {
        Some(&self.ends.last()?[self.best_index()?])
    }

    /// What a gap `gap` wide at the end of the text costs.
    fn end_cost(&self, gap: f64) -> f64 {
        match self.graphemes.last() {
            Some(last) if !last.space => END * gap * gap,
            _ => gap * gap,
        }
    }

    /// Whether `index` is between two graphemes of one word.
    fn inside_word(&self, index: usize) -> bool {
        index > 0
            && index < self.graphemes.len()
            && !self.graphemes[index - 1].space
            && !self.graphemes[index].space
    }

    /// The gaps a group `width` cells of text wide leaves before and after
    /// it when it is aligned by `align`.
    fn gaps(&self, width: usize, align: HorizontalAlign) -> (f64, f64) {
        let (numerator, denominator) = (
            f64::from(self.fraction.numerator),
            f64::from(self.fraction.denominator),
        );
        let drawn = width as f64 * numerator / denominator;
        let spare = f64::from(self.fraction.cells(width)) - drawn * (1.0 - NARROWER);
        match align {
            HorizontalAlign::Left => (0.0, spare),
            HorizontalAlign::Right => (spare, 0.0),
            HorizontalAlign::Centre => (spare / 2.0, spare / 2.0),
        }
    }

    /// What a gap `gap` wide before the grapheme `index`, which is not the
    /// end of the text, costs.
    fn cost(&self, index: usize, gap: f64) -> f64 {
        match self.inside_word(index) && gap > 0.0 {
            true => INSIDE_WORD + gap * gap,
            false => gap * gap,
        }
    }

    /// Adds the packings that end at the last grapheme.
    fn extend(&mut self) {
        let end = self.graphemes.len();
        let mut found = Vec::new();
        let (mut width, mut spaces) = (0, true);
        for start in (0..end).rev() {
            width += self.graphemes[start].width;
            spaces &= self.graphemes[start].space;
            if width > self.most {
                break;
            }
            // Zero-width graphemes go with the text around them.
            if width == 0 {
                continue;
            }
            for align in ALIGNS {
                found.extend(self.packing(start, width, spaces, align));
            }
        }
        self.ends.push(found);
    }

    /// The best packing of the text up to the end of a group of `width`
    /// cells that starts at `start`, is aligned by `align` and holds only
    /// spaces if `spaces`.
    fn packing(
        &self,
        start: usize,
        width: usize,
        spaces: bool,
        align: HorizontalAlign,
    ) -> Option<Packing> {
        let (before, after) = self.gaps(width, align);
        let cells = usize::from(self.fraction.cells(width));
        // The gaps on both sides of a group of spaces show as one, so they
        // are weighed together. Of packings with even gaps, the one of
        // fewer groups.
        let packing = |cost_so_far: f64, gap: f64, last: Option<usize>, cells_so_far: usize| {
            let (cost, after) = match spaces {
                true => (cost_so_far + GROUP, gap + after),
                false => (cost_so_far + GROUP + self.cost(start, gap), after),
            };
            Packing {
                start,
                width,
                align,
                after,
                cost,
                last,
                cells: cells_so_far + cells,
            }
        };
        match start {
            0 => Some(packing(0.0, before, None, 0)),
            _ => (self.ends[start].iter().enumerate())
                .map(|(index, last)| {
                    packing(last.cost, last.after + before, Some(index), last.cells)
                })
                .min_by(|a, b| a.cost.total_cmp(&b.cost)),
        }
    }
}

/// How much narrower than its cells kitty draws text at a fraction, as a
/// share of the text's width: about 4 % with an 11 pt font. It only weighs
/// one packing against another.
const NARROWER: f64 = 0.04;

/// What a gap after text that ends in a word costs: it is most often at
/// the end of the line, where it does not show. After a space, it is a gap
/// between words like any other.
const END: f64 = 0.25;

/// What a gap inside a word costs: more than any gaps between words.
const INSIDE_WORD: f64 = 1000.0;

/// What a group costs, so that of two packings with gaps as even, the one
/// of fewer groups wins.
const GROUP: f64 = 1e-6;

#[derive(Clone, Copy)]
struct Grapheme {
    /// Where it starts in the text, in bytes.
    at: usize,
    width: usize,
    space: bool,
}

/// The best packing of text up to a grapheme whose last group starts at
/// `start` and is aligned by `align`.
#[derive(Clone)]
struct Packing {
    start: usize,
    /// The text cells of the last group.
    width: usize,
    align: HorizontalAlign,
    /// The gap the last group leaves at its end.
    after: f64,
    /// What the gaps before the end cost.
    cost: f64,
    /// The packing of the text before the last group, in the packings that
    /// end at `start`.
    last: Option<usize>,
    /// The normal cells of the groups up to this one.
    cells: usize,
}
