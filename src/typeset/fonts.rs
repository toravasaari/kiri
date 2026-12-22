//! The one font database that text is drawn with, in SVG images and in reading
//! mode, and the lists of the families kiri falls back to. The database is
//! loaded lazily from a loader that is handed in. Scanning the system for fonts
//! is the platform's (`src/load/fonts.rs`); everything here is pure given the
//! database.
//!
//! `Fonts` is the one database, loaded when text first needs it
//! (`Fonts::lazy`), and has a `fingerprint`. The lists of families are `SERIF`,
//! `SANS_SERIF`, `MONOSPACE`, `EMOJI` and `SCRIPTS`. `Fonts::covering` chooses
//! the face for a PDF's Chinese, Japanese or Korean text.

use std::collections::HashSet;
use std::fmt;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::{Arc, OnceLock};

use resvg::usvg::{self, fontdb};
#[cfg(feature = "pdf")]
use skrifa::{FontRef, MetadataProvider};

/// The bytes of a font file and the index of a face in it.
pub(crate) type FaceData = (Arc<dyn AsRef<[u8]> + Send + Sync>, u32);

/// The fonts that text is drawn with. They are loaded when the first text
/// needs them, so a document without SVGs or reading mode never reads the
/// system's fonts. One `Fonts` is shared by everything that draws text, by
/// reference or in an `Arc`, also between threads.
pub struct Fonts {
    load: fn() -> fontdb::Database,
    database: OnceLock<Arc<fontdb::Database>>,
    svg_resolver: OnceLock<usvg::FontdbResolver>,
    fingerprint: OnceLock<u64>,
}

impl Fonts {
    /// The fonts that `load` gives, called when they are first needed; the
    /// generic families (`serif`, `sans-serif`, `monospace`) are then made
    /// to name installed fonts.
    pub fn lazy(load: fn() -> fontdb::Database) -> Self {
        Self {
            load,
            database: OnceLock::new(),
            svg_resolver: OnceLock::new(),
            fingerprint: OnceLock::new(),
        }
    }

    /// No fonts at all: text in SVGs is left out.
    #[cfg_attr(kiri_dead_code, expect(dead_code, reason = "tests/it/examples.rs"))]
    pub fn none() -> Self {
        Self::lazy(fontdb::Database::new)
    }

    /// DejaVu Sans and its oblique face from the test fixtures and nothing
    /// else, so text in SVGs looks the same on every machine.
    #[cfg(test)]
    pub(crate) fn fixture() -> Self {
        Self::lazy(|| fixture_database(&["DejaVuSans.ttf", "DejaVuSans-Oblique.ttf"]))
    }

    /// The fixture fonts that reading mode's tests lay text out in: DejaVu
    /// Sans in its regular, bold and oblique faces, Noto Sans Mono, and a
    /// few of Noto Color Emoji's emoji.
    #[cfg(test)]
    pub(crate) fn reading_fixture() -> Self {
        Self::lazy(|| {
            fixture_database(&[
                "DejaVuSans.ttf",
                "DejaVuSans-Bold.ttf",
                "DejaVuSans-Oblique.ttf",
                "NotoSansMono.ttf",
                "NotoColorEmoji-subset.ttf",
            ])
        })
    }

    /// A subset of a Japanese font: printable ASCII and a few Japanese
    /// characters, nothing else.
    #[cfg(all(test, feature = "pdf"))]
    pub(crate) fn japanese_fixture() -> Self {
        Self::lazy(|| fixture_database(&["NotoSansMonoCJKjp-japan.otf"]))
    }

    /// The same without the ASCII.
    #[cfg(all(test, feature = "pdf"))]
    pub(crate) fn japanese_without_latin_fixture() -> Self {
        Self::lazy(|| fixture_database(&["NotoSansMonoCJKjp-japan-no-latin.otf"]))
    }

    /// Whether anything has needed the fonts yet.
    pub fn loaded(&self) -> bool {
        self.database.get().is_some()
    }

    /// A number that names what is in the database, for the keys of what
    /// is drawn with it: each face's family names, weight, style, stretch
    /// and source (its path, or that it is in memory), whatever the order
    /// they were found in, and the fonts the generic families name. The
    /// same for the same fonts in any run of the same build; 0 for a
    /// database without a font, which draws no text. Worked out on the
    /// first call, which loads the fonts, and kept.
    pub fn fingerprint(&self) -> u64 {
        *self.fingerprint.get_or_init(|| {
            let database = self.database();
            let mut faces: Vec<String> = database.faces().map(face_description).collect();
            if faces.is_empty() {
                return 0;
            }
            faces.sort_unstable();
            let mut hasher = DefaultHasher::new();
            faces.hash(&mut hasher);
            for family in [
                fontdb::Family::Serif,
                fontdb::Family::SansSerif,
                fontdb::Family::Monospace,
            ] {
                database.family_name(&family).hash(&mut hasher);
            }
            hasher.finish().max(1)
        })
    }

    /// The fonts, loaded now if they are not yet.
    pub(crate) fn database(&self) -> Arc<fontdb::Database> {
        Arc::clone(self.database.get_or_init(|| {
            let mut database = (self.load)();
            choose_generic_families(&mut database);
            Arc::new(database)
        }))
    }

    /// The fonts as usvg picks them for the text of an SVG, loaded now if
    /// they are not yet. Made once, since making one indexes every face.
    pub(crate) fn svg_resolver(&self) -> &usvg::FontdbResolver {
        self.svg_resolver.get_or_init(|| {
            let database = self.database();
            usvg::FontdbResolver::new(move || database)
        })
    }
}

/// The bytes of the file that the face `id` of `database` is in, and the
/// face's index there, or `None` when the file cannot be read. A file on
/// disk is mapped into memory, not read, once for all its faces; `database`
/// holds the map too, so it lasts as long as the database or the bytes do.
pub(crate) fn face_data(database: &mut fontdb::Database, id: fontdb::ID) -> Option<FaceData> {
    // SAFETY: the file is mapped as resvg maps it for SVG text, which also
    // takes font files not to change while kiri runs.
    unsafe { database.make_shared_face_data(id) }
}

/// The region a PDF's Chinese, Japanese or Korean font is made for, after
/// its character collection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Region {
    Japan,
    SimplifiedChinese,
    TraditionalChinese,
    Korea,
}

impl Region {
    /// Every region.
    pub const ALL: [Region; 4] = [
        Region::Japan,
        Region::SimplifiedChinese,
        Region::TraditionalChinese,
        Region::Korea,
    ];

    /// The name of its character collection, as a worker's note names it.
    pub fn word(self) -> &'static str {
        match self {
            Region::Japan => "Japan1",
            Region::SimplifiedChinese => "GB1",
            Region::TraditionalChinese => "CNS1",
            Region::Korea => "Korea1",
        }
    }

    /// The name of its language, as kiri tells it.
    pub fn language(self) -> &'static str {
        match self {
            Region::Japan => "Japanese",
            Region::SimplifiedChinese => "Simplified Chinese",
            Region::TraditionalChinese => "Traditional Chinese",
            Region::Korea => "Korean",
        }
    }
}

#[cfg(feature = "pdf")]
impl Region {
    /// How the name of a family made for the region ends.
    fn suffix(self) -> &'static str {
        match self {
            Region::Japan => " JP",
            Region::SimplifiedChinese => " SC",
            Region::TraditionalChinese => " TC",
            Region::Korea => " KR",
        }
    }

    /// Characters of the region's own standard, rare ones among them: a
    /// face that lacks one of them is not taken for the region.
    fn probe(self) -> &'static str {
        match self {
            Region::Japan => "あんがアンヴ日本語東国竜辻峠畑働熙遙瑤凜龠堯",
            Region::SimplifiedChinese => "简体中国这说听龙书习马鸟图门车东乐骨馨齄鼹黯",
            Region::TraditionalChinese => "繁體中國這說聽龍書習馬鳥圖門車東樂臺灣鑿龘籲",
            Region::Korea => "한글가국어서울대민는을의훤뷔쇼휠촐힝뺑쫓",
        }
    }
}

#[cfg(feature = "pdf")]
impl Fonts {
    /// The face that the text of `region` is drawn with, when the document
    /// does not carry its font: its bytes and its index. It has all of
    /// printable ASCII and the region's probe characters, since hayro draws
    /// a wrong character, not a blank, for one that a font lacks. `None`
    /// when no face does. Loads the fonts.
    pub(crate) fn covering(&self, region: Region) -> Option<FaceData> {
        let database = self.database();
        let mut faces: Vec<&fontdb::FaceInfo> =
            database.faces().filter(|face| !passed_over(face)).collect();
        faces.sort_by(|a, b| preference(a, region).cmp(&preference(b, region)));
        let id = faces
            .iter()
            .find(|face| covers(&database, face.id, region))?
            .id;
        // A clone, since mapping the file takes the database as `&mut`. The
        // map is kept in the clone and in the bytes, so it lasts as long as
        // they do.
        face_data(&mut (*database).clone(), id)
    }
}

/// Whether the face `id` of `database` has the characters a font for
/// `region` needs.
#[cfg(feature = "pdf")]
fn covers(database: &fontdb::Database, id: fontdb::ID, region: Region) -> bool {
    let has_all = database.with_face_data(id, |data, index| {
        FontRef::from_index(data, index).is_ok_and(|font| {
            let characters = font.charmap();
            (' '..='~')
                .chain(region.probe().chars())
                .all(|c| characters.map(c).is_some_and(|glyph| glyph.to_u32() != 0))
        })
    });
    has_all == Some(true)
}

/// Where `face` stands among the faces for `region`, the least first: a
/// family of the region, then the weight nearest to 400, then a family
/// reading mode falls back to for these scripts, then the name, upright
/// before slanted.
#[cfg(feature = "pdf")]
fn preference(face: &fontdb::FaceInfo, region: Region) -> impl Ord + '_ {
    let names = || face.families.iter().map(|(name, _)| name.as_str());
    let own = names().any(|name| name.ends_with(region.suffix()));
    let listed = names().any(|name| CJK.contains(&name) || KOREAN.contains(&name));
    (
        !own,
        face.weight.0.abs_diff(fontdb::Weight::NORMAL.0),
        !listed,
        names().next(),
        face.style != fontdb::Style::Normal,
        face.post_script_name.as_str(),
    )
}

/// Whether `face` is never taken for the text of a region: macOS's
/// LastResort has a sign for every character, and its families whose name
/// starts with a dot are for the system alone.
#[cfg(feature = "pdf")]
fn passed_over(face: &fontdb::FaceInfo) -> bool {
    (face.families.iter()).any(|(name, _)| name == "LastResort" || name.starts_with('.'))
}

/// What tells a face from another, as text: its family names, weight, style
/// and stretch, and where it comes from.
fn face_description(face: &fontdb::FaceInfo) -> String {
    let mut names: Vec<&str> = face
        .families
        .iter()
        .map(|(name, _)| name.as_str())
        .collect();
    names.sort_unstable();
    let source = match &face.source {
        fontdb::Source::File(path) | fontdb::Source::SharedFile(path, _) => {
            path.display().to_string()
        }
        fontdb::Source::Binary(_) => "in memory".to_owned(),
    };
    format!(
        "{names:?} {} {:?} {:?} {source} {}",
        face.weight.0, face.style, face.stretch, face.index
    )
}

/// A database of the fixture fonts `names` and nothing else.
#[cfg(test)]
fn fixture_database(names: &[&str]) -> fontdb::Database {
    let mut database = fontdb::Database::new();
    let fonts = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/fonts");
    for name in names {
        database
            .load_font_file(fonts.join(name))
            .expect("the fixture font loads");
    }
    database
}

/// Installed fonts for the generic families, in fontconfig's order of
/// preference and then the usual ones on macOS and Windows.
const SERIF: &[&str] = &[
    "Noto Serif",
    "DejaVu Serif",
    "Liberation Serif",
    "Times New Roman",
    "Nimbus Roman",
    "Times",
];

const SANS_SERIF: &[&str] = &[
    "Noto Sans",
    "DejaVu Sans",
    "Liberation Sans",
    "Verdana",
    "Arial",
    "Nimbus Sans",
    "Helvetica",
];

const MONOSPACE: &[&str] = &[
    "Noto Sans Mono",
    "DejaVu Sans Mono",
    "Liberation Mono",
    "Courier New",
    "Nimbus Mono PS",
    "Menlo",
    "Courier",
];

/// Installed fonts for emoji, in the order they are tried.
pub const EMOJI: &[&str] = &[
    "Noto Color Emoji",
    "Apple Color Emoji",
    "Segoe UI Emoji",
    "Twemoji",
    "JoyPixels",
    "Noto Emoji",
];

/// Fonts for the text of each script that the sans-serif font may lack,
/// by its ISO 15924 code, in the order they are tried. A script that is
/// not here falls back to the sans-serif font alone.
pub const SCRIPTS: &[(&str, &[&str])] = &[
    ("Latn", COMMON),
    ("Grek", COMMON),
    ("Cyrl", COMMON),
    // Common characters, such as symbols and punctuation.
    ("Zyyy", SYMBOLS),
    ("Hani", CJK),
    ("Hira", CJK),
    ("Kana", CJK),
    ("Hang", KOREAN),
    (
        "Arab",
        &[
            "Noto Sans Arabic",
            "Noto Naskh Arabic",
            "Droid Arabic Kufi",
            "DejaVu Sans",
        ],
    ),
    (
        "Hebr",
        &["Noto Sans Hebrew", "Droid Sans Hebrew", "DejaVu Sans"],
    ),
    (
        "Deva",
        &[
            "Noto Sans Devanagari",
            "Droid Sans Devanagari",
            "Lohit Devanagari",
        ],
    ),
    ("Beng", &["Noto Sans Bengali", "Lohit Bengali"]),
    ("Guru", &["Noto Sans Gurmukhi", "Lohit Gurmukhi"]),
    ("Gujr", &["Noto Sans Gujarati", "Lohit Gujarati"]),
    ("Taml", &["Noto Sans Tamil", "Lohit Tamil"]),
    ("Telu", &["Noto Sans Telugu", "Lohit Telugu"]),
    ("Knda", &["Noto Sans Kannada", "Lohit Kannada"]),
    ("Mlym", &["Noto Sans Malayalam", "Lohit Malayalam"]),
    ("Sinh", &["Noto Sans Sinhala"]),
    (
        "Thai",
        &["Noto Sans Thai", "Droid Sans Thai", "Loma", "Tlwg Typo"],
    ),
    ("Laoo", &["Noto Sans Lao"]),
    ("Khmr", &["Noto Sans Khmer"]),
    ("Mymr", &["Noto Sans Myanmar"]),
    ("Tibt", &["Noto Serif Tibetan"]),
    ("Geor", &["Noto Sans Georgian", "DejaVu Sans"]),
    ("Armn", &["Noto Sans Armenian", "DejaVu Sans"]),
    ("Ethi", &["Noto Sans Ethiopic"]),
];

const COMMON: &[&str] = &["Noto Sans", "DejaVu Sans", "Liberation Sans", "Arial"];

const SYMBOLS: &[&str] = &[
    "Noto Sans Symbols",
    "Noto Sans Symbols 2",
    "Noto Sans Math",
    "DejaVu Sans",
    "Symbola",
];

const CJK: &[&str] = &[
    "Noto Sans CJK JP",
    "Noto Sans CJK SC",
    "Noto Sans CJK TC",
    "Source Han Sans",
    "Droid Sans Fallback",
    "WenQuanYi Zen Hei",
];

const KOREAN: &[&str] = &[
    "Noto Sans CJK KR",
    "Source Han Sans K",
    "NanumGothic",
    "Droid Sans Fallback",
];

/// Of `candidates`, the fonts that are installed, in their order.
pub fn installed<'a>(candidates: &[&'a str], installed: &HashSet<&str>) -> Vec<&'a str> {
    (candidates.iter().copied())
        .filter(|name| installed.contains(name))
        .collect()
}

/// Makes `serif`, `sans-serif` and `monospace` name installed fonts. The
/// database takes them from fontconfig's aliases, which may name a font
/// that is not installed, and then SVG text would vanish; a browser always
/// finds one.
fn choose_generic_families(database: &mut fontdb::Database) {
    let installed: HashSet<&str> = (database.faces())
        .flat_map(|face| face.families.iter().map(|(name, _)| name.as_str()))
        .collect();
    let choose = |family, candidates| {
        generic_family(database.family_name(&family), candidates, &installed).map(str::to_owned)
    };
    // Text in another generic family falls back to serif, so serif takes
    // any font at all when none of the usual ones is there.
    let any = installed.iter().min().map(|name| (*name).to_owned());
    let serif = choose(fontdb::Family::Serif, SERIF).or(any);
    let sans_serif = choose(fontdb::Family::SansSerif, SANS_SERIF);
    let monospace = choose(fontdb::Family::Monospace, MONOSPACE);
    if let Some(name) = serif {
        database.set_serif_family(name);
    }
    if let Some(name) = sans_serif {
        database.set_sans_serif_family(name);
    }
    if let Some(name) = monospace {
        database.set_monospace_family(name);
    }
}

/// `configured` when it is installed, otherwise the first installed of
/// `candidates`.
fn generic_family<'a>(
    configured: &'a str,
    candidates: &[&'a str],
    installed: &HashSet<&str>,
) -> Option<&'a str> {
    std::iter::once(configured)
        .chain(candidates.iter().copied())
        .find(|name| installed.contains(name))
}

impl fmt::Debug for Fonts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Fonts")
            .field("loaded", &self.loaded())
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_databases_of_the_same_fonts_have_the_same_fingerprint() {
        assert_eq!(
            Fonts::fixture().fingerprint(),
            Fonts::fixture().fingerprint()
        );
        assert_eq!(
            Fonts::reading_fixture().fingerprint(),
            Fonts::reading_fixture().fingerprint()
        );
    }

    #[test]
    fn other_fonts_have_another_fingerprint() {
        let fixture = Fonts::fixture().fingerprint();
        assert_ne!(fixture, 0);
        assert_ne!(fixture, Fonts::reading_fixture().fingerprint());
        assert_ne!(fixture, Fonts::none().fingerprint());
    }

    #[test]
    fn a_database_without_a_font_has_the_fingerprint_0() {
        // Text is drawn nowhere, as in a key made without fonts.
        assert_eq!(Fonts::none().fingerprint(), 0);
    }

    #[test]
    fn the_fingerprint_loads_the_fonts_when_it_is_first_asked_for() {
        let fonts = Fonts::fixture();
        assert!(!fonts.loaded());
        let fingerprint = fonts.fingerprint();
        assert!(fonts.loaded());
        assert_eq!(fonts.fingerprint(), fingerprint);
    }

    #[test]
    fn the_source_of_a_face_is_in_the_fingerprint() {
        // The same faces from files and from memory are not the same
        // fonts: nothing says the bytes are the same.
        let from_files = Fonts::lazy(|| fixture_database(&["DejaVuSans.ttf"]));
        let from_memory = Fonts::lazy(|| {
            let mut database = fontdb::Database::new();
            let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("tests/fixtures/fonts/DejaVuSans.ttf");
            database.load_font_data(std::fs::read(path).unwrap());
            database
        });
        assert_ne!(from_files.fingerprint(), from_memory.fingerprint());
    }

    #[test]
    fn generic_families_take_the_first_installed_font() {
        let installed = HashSet::from(["DejaVu Sans", "Arial", "Noto Serif"]);
        assert_eq!(
            generic_family("Noto Serif", SERIF, &installed),
            Some("Noto Serif")
        );
        assert_eq!(
            generic_family("FreeSans", SANS_SERIF, &installed),
            Some("DejaVu Sans")
        );
        assert_eq!(generic_family("FreeMono", MONOSPACE, &installed), None);
    }

    #[test]
    fn fallbacks_keep_the_installed_fonts_in_their_order() {
        let fonts = HashSet::from(["Noto Sans CJK SC", "Droid Sans Fallback", "DejaVu Sans"]);
        let (_, cjk) = SCRIPTS
            .iter()
            .find(|(script, _)| *script == "Hani")
            .unwrap();
        assert_eq!(
            installed(cjk, &fonts),
            ["Noto Sans CJK SC", "Droid Sans Fallback"]
        );
        assert_eq!(installed(EMOJI, &fonts), Vec::<&str>::new());
    }
}

#[cfg(all(test, feature = "pdf"))]
mod region_tests {
    use super::*;

    fn face(family: &str, weight: u16) -> fontdb::FaceInfo {
        fontdb::FaceInfo {
            id: fontdb::ID::dummy(),
            source: fontdb::Source::Binary(Arc::new([])),
            index: 0,
            families: vec![(family.to_owned(), fontdb::Language::English_UnitedStates)],
            post_script_name: family.replace(' ', ""),
            style: fontdb::Style::Normal,
            weight: fontdb::Weight(weight),
            stretch: fontdb::Stretch::Normal,
            monospaced: false,
        }
    }

    /// The families and weights of `faces` in the order they are tried.
    fn order(mut faces: Vec<fontdb::FaceInfo>, region: Region) -> Vec<String> {
        faces.sort_by(|a, b| preference(a, region).cmp(&preference(b, region)));
        (faces.iter())
            .map(|face| format!("{} {}", face.families[0].0, face.weight.0))
            .collect()
    }

    #[test]
    fn the_faces_go_by_region_then_weight_then_list_then_name() {
        let faces = vec![
            face("Zed Sans", 400),
            face("Abc Sans", 400),
            face("Droid Sans Fallback", 400),
            face("Noto Sans CJK SC", 400),
            face("Noto Sans CJK JP", 700),
            face("Noto Sans CJK JP", 300),
            face("Noto Sans Mono CJK JP", 400),
        ];
        assert_eq!(
            order(faces.clone(), Region::Japan),
            [
                "Noto Sans Mono CJK JP 400",
                "Noto Sans CJK JP 300",
                "Noto Sans CJK JP 700",
                "Droid Sans Fallback 400",
                "Noto Sans CJK SC 400",
                "Abc Sans 400",
                "Zed Sans 400",
            ]
        );
        assert_eq!(
            order(faces, Region::SimplifiedChinese)[0],
            "Noto Sans CJK SC 400"
        );
    }

    #[test]
    fn each_region_takes_its_own_family_first() {
        let faces: Vec<_> = ["JP", "SC", "TC", "KR"]
            .map(|region| face(&format!("Sans {region}"), 400))
            .into();
        for (region, own) in [
            (Region::Japan, "Sans JP 400"),
            (Region::SimplifiedChinese, "Sans SC 400"),
            (Region::TraditionalChinese, "Sans TC 400"),
            (Region::Korea, "Sans KR 400"),
        ] {
            assert_eq!(order(faces.clone(), region)[0], own);
        }
    }

    #[test]
    fn a_last_resort_font_and_a_hidden_one_are_passed_over() {
        assert!(passed_over(&face("LastResort", 400)));
        assert!(passed_over(&face(".Hiragino Kaku Gothic Interface", 400)));
        assert!(!passed_over(&face("Noto Sans CJK JP", 400)));
    }
}
