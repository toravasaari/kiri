//! Text sizes: the values the theme and the renderers share, as kitty's
//! text sizing protocol takes them.

use unicode_width::UnicodeWidthStr;

/// The size text is drawn at. The text occupies `scale` rows and `scale`
/// cells for each normal cell of its width. A fraction draws the font
/// smaller inside those same cells, at `scale * numerator / denominator`
/// times the normal size, and `align` places it among their rows; the
/// fraction never changes the cells or rows the text occupies. So one and
/// a half times the normal size is scale 2 with the fraction 3/4.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TextSize {
    scale: u8,
    fraction: Option<Fraction>,
    align: VerticalAlign,
    /// Where text at a fraction sits among its cells when it is packed as
    /// one group of its own, as a piece cut out between groups is, so that
    /// it keeps the packing it had in the whole text.
    group: Option<HorizontalAlign>,
}

/// A fraction below one: `numerator` from 1 to 7 and below `denominator`,
/// which is at most 15. Text at a fraction is packed: `denominator` cells of
/// it take `numerator` cells, and the protocol gives one escape sequence at
/// most seven.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fraction {
    numerator: u8,
    denominator: u8,
}

/// Text at a fraction that one escape sequence holds, packed into fewer
/// cells than it would take at the normal size.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Group<'a> {
    pub text: &'a str,
    /// Where the group starts in the text it was cut from, in bytes.
    pub at: usize,
    /// The cells of the text's scale the group takes, the protocol's `w`.
    pub cells: u8,
    /// Where the text sits among its cells when it is drawn narrower than
    /// they are.
    pub align: HorizontalAlign,
}

/// Where text drawn at a fraction of its scale sits among the cells of its
/// group.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum HorizontalAlign {
    #[default]
    Left,
    Right,
    Centre,
}

/// Where text drawn at a fraction of its scale sits among the rows the
/// scale gives it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum VerticalAlign {
    #[default]
    Top,
    Bottom,
    Centre,
}

impl TextSize {
    /// The normal size, scale 1.
    pub const NORMAL: Self = Self {
        scale: 1,
        fraction: None,
        align: VerticalAlign::Top,
        group: None,
    };

    /// `scale` times the normal size; `None` unless it is 1 to 7, the
    /// scales the text sizing protocol accepts.
    pub const fn new(scale: u8) -> Option<Self> {
        if scale < 1 || scale > 7 {
            return None;
        }
        Some(Self {
            scale,
            ..Self::NORMAL
        })
    }

    /// The size nearest to `value` times the normal size that kiri can
    /// draw, with a fraction placed by `align`; `None` unless `value` is
    /// from 0.5 to 7. The scale is the whole number at or above `value`,
    /// so the text takes no more rows than it needs, and the fraction the
    /// one nearest to the rest; a tie goes to the smaller denominator. So
    /// 1.71 is 2 · 6/7, and 3 is 3 with no fraction.
    pub fn nearest(value: f64, align: VerticalAlign) -> Option<Self> {
        if !(0.5..=7.0).contains(&value) {
            return None;
        }
        // In range, so the cast cannot truncate.
        let size = Self::new(value.ceil() as u8)?;
        Some(size.nearest_fraction(value / f64::from(size.scale), align))
    }

    /// The size nearest to `factor` times this one in the same scale, so
    /// in the same rows, with its fraction placed by `align`.
    pub fn times(self, factor: f64, align: VerticalAlign) -> Self {
        let whole = Self {
            scale: self.scale,
            ..Self::NORMAL
        };
        whole.nearest_fraction(self.value() * factor / f64::from(self.scale), align)
    }

    /// This scale with the fraction nearest to `rest`, or none when the
    /// whole scale is nearer; a tie goes to the smaller denominator.
    fn nearest_fraction(self, rest: f64, align: VerticalAlign) -> Self {
        // The whole scale first, so that it wins a tie.
        let mut best = (1.0 - rest).abs();
        let mut nearest = self;
        for denominator in 2..=15 {
            for numerator in 1..denominator.min(8) {
                let Some(fraction) = Fraction::new(numerator, denominator) else {
                    continue;
                };
                let distance = (f64::from(numerator) / f64::from(denominator) - rest).abs();
                // A distance that only rounding errors make smaller is a
                // tie.
                if distance < best - 1e-12 {
                    best = distance;
                    nearest = self.with_fraction(fraction, align);
                }
            }
        }
        nearest
    }

    /// This size with the font drawn at `fraction` of it, placed by
    /// `align`.
    pub const fn with_fraction(self, fraction: Fraction, align: VerticalAlign) -> Self {
        Self {
            fraction: Some(fraction),
            align,
            ..self
        }
    }

    /// This size for text that is packed as one group, placed by `align`
    /// among its cells, whatever the text around it was.
    pub const fn as_one_group(self, align: HorizontalAlign) -> Self {
        Self {
            group: Some(align),
            ..self
        }
    }

    /// The rows the text occupies, and the cells for each normal cell of
    /// its width.
    pub const fn scale(self) -> u8 {
        self.scale
    }

    /// How many times the normal size the font is drawn at.
    pub fn value(self) -> f64 {
        let fraction = self.fraction.map_or(1.0, |fraction| {
            f64::from(fraction.numerator) / f64::from(fraction.denominator)
        });
        f64::from(self.scale) * fraction
    }

    pub const fn fraction(self) -> Option<Fraction> {
        self.fraction
    }

    /// The fraction the text is packed at, as one packing of the whole
    /// text: none at a whole size, nor for text that is a group of its own.
    pub const fn packed(self) -> Option<Fraction> {
        match self.group {
            None => self.fraction,
            Some(_) => None,
        }
    }

    pub const fn align(self) -> VerticalAlign {
        self.align
    }

    /// `text` cut into the groups it is packed in at this size; none at a
    /// whole size, which packs nothing.
    pub fn groups(self, text: &str) -> Vec<Group<'_>> {
        match (self.fraction, self.group) {
            (None, _) => Vec::new(),
            (Some(_), Some(_)) if text.is_empty() => Vec::new(),
            (Some(fraction), Some(align)) => vec![Group {
                text,
                at: 0,
                cells: fraction.cells(text.width()),
                align,
            }],
            (Some(fraction), None) => fraction.groups(text),
        }
    }

    /// The normal cells `text` takes at this size: `scale` for each cell
    /// of its width, or with a fraction, for each cell of its groups.
    pub fn width(self, text: &str) -> usize {
        let cells = match self.fraction {
            None => text.width(),
            Some(_) => (self.groups(text).iter())
                .map(|group| usize::from(group.cells))
                .sum(),
        };
        usize::from(self.scale) * cells
    }
}

impl Default for TextSize {
    fn default() -> Self {
        Self::NORMAL
    }
}

impl Fraction {
    /// `numerator / denominator`; `None` unless the numerator is from 1 to 7
    /// and below the denominator, which is at most 15.
    pub const fn new(numerator: u8, denominator: u8) -> Option<Self> {
        if numerator < 1 || numerator > 7 || numerator >= denominator || denominator > 15 {
            return None;
        }
        Some(Self {
            numerator,
            denominator,
        })
    }

    pub const fn numerator(self) -> u8 {
        self.numerator
    }

    pub const fn denominator(self) -> u8 {
        self.denominator
    }

    /// The cells a group of text `width` cells wide takes, rounded up.
    fn cells(self, width: usize) -> u8 {
        let cells = (width * usize::from(self.numerator)).div_ceil(usize::from(self.denominator));
        u8::try_from(cells).unwrap_or(u8::MAX)
    }

    /// `text` cut into the groups it is packed in. A group of text `w`
    /// cells wide takes `w * numerator / denominator` cells, rounded up and
    /// at most seven, the most one escape sequence holds, and ends between
    /// graphemes. [`pack`] says how they are chosen.
    pub fn groups(self, text: &str) -> Vec<Group<'_>> {
        pack::groups(self, text)
    }
}

pub(super) mod pack;

#[cfg(test)]
mod props;

#[cfg(test)]
mod tests;
