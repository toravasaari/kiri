//! Colours of the block encoder: sRGB bytes, their linear light and Oklab,
//! the palettes, and the colour a cell is written with.

/// An sRGB colour.
pub type Rgb = [u8; 3];

/// A colour of a cell's character: a true colour, an entry of the terminal's
/// palette, or the terminal's own default foreground or background.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ink {
    Rgb(Rgb),
    /// 0 to 15 are the terminal's 16 colours, 16 to 255 the 256 palette.
    Index(u8),
    /// The terminal's default foreground.
    Fg,
    /// The terminal's default background.
    Default,
}

/// The colours a terminal shows for the 16 and its defaults, as the caller
/// knows them (its own theme, or one it assumes).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Palette16 {
    pub ansi: [Rgb; 16],
    pub fg: Rgb,
    pub bg: Rgb,
}

impl Palette16 {
    /// Tango's 16 colours, GNOME Terminal's, with its foreground and a
    /// background of #1e1e1e: what a terminal that does not tell its own is
    /// taken to show.
    pub fn tango() -> Palette16 {
        Palette16 {
            ansi: [
                [46, 52, 54],
                [204, 0, 0],
                [78, 154, 6],
                [196, 160, 0],
                [52, 101, 164],
                [117, 80, 123],
                [6, 152, 154],
                [211, 215, 207],
                [85, 87, 83],
                [239, 41, 41],
                [138, 226, 52],
                [252, 233, 79],
                [114, 159, 207],
                [173, 127, 168],
                [52, 226, 226],
                [238, 238, 236],
            ],
            fg: [211, 215, 207],
            bg: [0x1e, 0x1e, 0x1e],
        }
    }

    /// The colours a cell may take, in the order the encoder tries them: the
    /// 16, then the default foreground and background.
    pub fn entries(&self) -> Vec<(Ink, Rgb)> {
        let mut out: Vec<(Ink, Rgb)> = (0..16)
            .map(|i| (Ink::Index(i as u8), self.ansi[i]))
            .collect();
        out.push((Ink::Fg, self.fg));
        out.push((Ink::Default, self.bg));
        out
    }
}

/// An entry of the 256 palette from 16 on: the colour cube, then the greys.
pub fn index256(i: u8) -> Rgb {
    if i < 232 {
        let i = i - 16;
        let level = |v: u8| if v == 0 { 0 } else { 55 + v * 40 };
        [level(i / 36), level((i / 6) % 6), level(i % 6)]
    } else {
        let v = 8 + (i - 232) * 10;
        [v, v, v]
    }
}

pub fn clamp8(v: f32) -> u8 {
    v.round().clamp(0.0, 255.0) as u8
}

pub fn to_linear(c: u8) -> f32 {
    let c = c as f32 / 255.0;
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

pub fn from_linear(v: f32) -> u8 {
    let v = v.clamp(0.0, 1.0);
    let c = if v <= 0.0031308 {
        v * 12.92
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    };
    clamp8(c * 255.0)
}

pub fn oklab(c: Rgb) -> [f32; 3] {
    oklab_lin([to_linear(c[0]), to_linear(c[1]), to_linear(c[2])])
}

/// Oklab of a linear-light colour, each channel 0 to 1.
pub fn oklab_lin(c: [f32; 3]) -> [f32; 3] {
    let [r, g, b] = c;
    let l = 0.412_221_46 * r + 0.536_332_55 * g + 0.051_445_995 * b;
    let m = 0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b;
    let s = 0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b;
    let (l, m, s) = (l.cbrt(), m.cbrt(), s.cbrt());
    [
        0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s,
        1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s,
        0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s,
    ]
}

pub fn from_oklab(v: [f32; 3]) -> Rgb {
    let l = v[0] + 0.396_337_78 * v[1] + 0.215_803_76 * v[2];
    let m = v[0] - 0.105_561_346 * v[1] - 0.063_854_17 * v[2];
    let s = v[0] - 0.089_484_18 * v[1] - 1.291_485_5 * v[2];
    let (l, m, s) = (l * l * l, m * m * m, s * s * s);
    [
        from_linear(4.076_741_7 * l - 3.307_711_6 * m + 0.230_969_94 * s),
        from_linear(-1.268_438 * l + 2.609_757_4 * m - 0.341_321_44 * s),
        from_linear(-0.0041960863 * l - 0.703_418_6 * m + 1.707_614_7 * s),
    ]
}

pub fn dist2(a: [f32; 3], b: [f32; 3]) -> f32 {
    (a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)
}
