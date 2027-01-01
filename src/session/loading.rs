//! What stands in for the images of a reloaded document, or for the pages of
//! a PDF at a new width, while they load in the background. It is chosen by
//! what their blocks showed before: a block that changed shows its old image
//! dimmed, and any other block, such as one that
//! stayed while its image file changed, shows as it does without its image. The
//! images nearest to the view load first.
//!
//! For the loop the module also says which of the images a version wants load:
//! `wanted` (kept or missing, nearest the view first), `in_view` (those
//! loading that the view shows), `starting` (those with
//! nothing to stand in for them yet), `images_wanted` (the `--no-images`
//! rule) and `on_move` (whether a move of the view tells the loads again).

use std::collections::{HashMap, HashSet};
use std::ops::Range;

use crate::typeset::caps::Capabilities;
use crate::typeset::compare::{self, Comparison, Fate};
use crate::typeset::images::{ImageKey, Images, Looks, PlacedKey, Placeholder, Source};
use crate::typeset::model::{Block, Document, Inline};
use crate::typeset::placements;
use crate::typeset::style::Line;

#[cfg(test)]
thread_local! {
    /// How many times this thread gathered the blocks of a reloaded document
    /// to find the one a key is of.
    static SEARCHES: crate::testing::Counter = const { crate::testing::Counter::new() };
    /// How many calls of [`page_of`] this thread made, by which a test tells
    /// how often keys were read for their page.
    static PAGES_READ: crate::testing::Counter = const { crate::testing::Counter::new() };
}

/// The key of the image `block` shows, when it may show one: the image of
/// a paragraph of only an image, or the diagram a code block may be drawn
/// as, drawn as `looks` say. Only a lone document is reloaded, so the key is
/// of the first.
fn key_of(block: &Block, looks: &Looks) -> Option<ImageKey> {
    match block {
        Block::Paragraph(content) => {
            Inline::lone_image(content).map(|image| ImageKey::from(image.url.as_str()))
        }
        Block::CodeBlock {
            language: Some(language),
            code,
            ..
        } => Some(ImageKey::rendered(language, code).with_look(looks.diagram_look())),
        _ => None,
    }
}

/// The images loading that `lines` show, nearest to the lines `visible`
/// first: those in view in the order they come, then the others by how
/// many lines away they are, one below the view before one above it at
/// the same distance.
pub fn nearest(lines: &[Line], visible: Range<usize>) -> Vec<ImageKey> {
    let mut found: Vec<_> = by_line(lines, visible).collect();
    found.sort_by_key(|&(away, at, _)| (away, at));
    let mut seen = HashSet::new();
    (found.into_iter())
        .filter(|&(_, _, key)| seen.insert(key))
        .map(|(_, _, key)| key.clone())
        .collect()
}

/// The images loading that the lines `visible` of `lines` show.
pub fn in_view(lines: &[Line], visible: Range<usize>) -> impl Iterator<Item = &ImageKey> {
    by_line(lines, visible)
        .filter(|&((lines_away, _), _, _)| lines_away == 0)
        .map(|(_, _, key)| key)
}

/// The image loading that each of `lines` tells of: how many lines away from
/// the lines `visible` it is shown and whether above them, the line, and its
/// key.
fn by_line(
    lines: &[Line],
    visible: Range<usize>,
) -> impl Iterator<Item = ((usize, bool), usize, &ImageKey)> {
    (lines.iter().enumerate()).filter_map(move |(at, line)| {
        let loading = line.loading.as_ref()?;
        let shown = at.saturating_sub(loading.above)..at + 1;
        let away = if shown.end <= visible.start {
            (visible.start - shown.end + 1, true)
        } else if shown.start >= visible.end {
            (shown.start - visible.end + 1, false)
        } else {
            (0, false)
        };
        Some((away, at, &loading.key))
    })
}

/// The pages of a PDF that `lines` show, of which `visible` is on the screen,
/// as the look-ahead sees them: the pages in view, in order, and the pages
/// to draw ahead of them, the one below first and then the one above.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Pages {
    pub in_view: Vec<ImageKey>,
    pub ahead: Vec<ImageKey>,
    /// The most bytes a page in view takes as a picture, from its size on
    /// the screen: what a page drawn ahead is reckoned to take.
    pub each: u64,
}

/// The pages of `lines` in view and those drawn ahead of them: the first page
/// below the pages in view and the first above, which may be none.
pub fn look_ahead(lines: &[Line], visible: Range<usize>) -> Pages {
    let mut pages = Pages::default();
    let (mut below, mut above) = (None, None);
    // Outwards from the view: the pages in view come first, and then the
    // first of those past them on either side. The side is by the order of
    // the lines, as page numbers start again in each PDF of a stream.
    for found in placements::outwards(lines, visible) {
        let PlacedKey::Image(key @ ImageKey::Page { .. }) = &found.placement.key else {
            continue;
        };
        if found.in_view() {
            let size = found.placement.size;
            let bytes = u64::from(size.width) * u64::from(size.height) * 4;
            pages.each = pages.each.max(bytes);
            pages.in_view.push(key.clone());
            continue;
        }
        let side = if found.above { &mut above } else { &mut below };
        if side.is_none() {
            *side = Some(key.clone());
        }
        if below.is_some() && above.is_some() {
            break;
        }
    }
    pages.ahead = below.into_iter().chain(above).collect();
    pages
}

/// What reconciling does with an image a version wants.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Need {
    /// Held already, loaded or failed: nothing starts, and a load of it
    /// under way carries on.
    Kept,
    /// Not held: it loads, unless a load of it is under way.
    Missing,
    /// Not held, and its size not known: its size is read first, with no
    /// pixel decoded, unless a load of it is under way. Only a picture that
    /// may be let go of is measured first (`src/session/eviction.rs`).
    Measure,
}

/// The images a version wants, `planned` in plan order, each by its place
/// there with its need, in the order they are to load: those among
/// `first` in its order, then the others in plan order. One that `held`
/// says is held is kept, so a diagram that failed is not drawn again until
/// a new version plans it without its outcome. A key planned twice counts
/// once, at its first place.
pub fn wanted<'k>(
    planned: impl IntoIterator<Item = &'k ImageKey>,
    first: &[ImageKey],
    held: impl Fn(&ImageKey) -> bool,
) -> Vec<(usize, Need)> {
    let planned: Vec<&ImageKey> = planned.into_iter().collect();
    let mut place: HashMap<&ImageKey, usize> = HashMap::new();
    for (at, key) in planned.iter().enumerate() {
        place.entry(key).or_insert(at);
    }
    let mut taken = vec![false; planned.len()];
    let mut order = Vec::with_capacity(planned.len());
    for key in first {
        if let Some(&at) = place.get(key)
            && !std::mem::replace(&mut taken[at], true)
        {
            order.push(at);
        }
    }
    let rest = (0..planned.len()).filter(|&at| place[planned[at]] == at && !taken[at]);
    order.extend(rest);
    (order.into_iter())
        .map(|at| match held(planned[at]) {
            true => (at, Need::Kept),
            false => (at, Need::Missing),
        })
        .collect()
}

/// The images of `planned` that start loading and have nothing to stand
/// in for them yet: those `images` neither holds nor has a placeholder
/// for, a box to measure with (`Placeholder::Rows`) counting as none. A
/// picture whose pixels were let go of has the box of its size.
pub fn starting<'k>(
    planned: impl IntoIterator<Item = &'k ImageKey>,
    images: &Images,
) -> Vec<ImageKey> {
    let mut seen = HashSet::new();
    (planned.into_iter())
        .filter(|key| images.get(key).is_none() && !images.is_evicted(key))
        .filter(
            |key| !matches!(images.placeholder(key), Some(p) if !matches!(p, Placeholder::Rows(_))),
        )
        .filter(|key| seen.insert(*key))
        .cloned()
        .collect()
}

/// The document and the number of the page `key` is a picture of; `None`
/// for a key that is no page's.
fn page_of(key: &ImageKey) -> Option<(usize, usize)> {
    #[cfg(test)]
    PAGES_READ.with(crate::testing::Counter::bump);
    match key {
        ImageKey::Page {
            document, number, ..
        } => Some((*document, *number)),
        _ => None,
    }
}

/// The pictures of one page that loaded, each with its width and its key.
type Widths<'a> = Vec<(u32, &'a ImageKey, &'a Source)>;

/// The pictures of pages that loaded, by document and page, so that a call
/// that looks up many pages walks the store only once. It borrows the store,
/// so it lives no longer than one call.
pub struct PagePictures<'a> {
    /// Each page's pictures with their widths, in the order they were first
    /// inserted.
    by_page: HashMap<(usize, usize), Widths<'a>>,
}

impl<'a> PagePictures<'a> {
    /// The index of the page pictures `images` holds now.
    pub fn new(images: &'a Images) -> Self {
        let mut by_page: HashMap<_, Widths> = HashMap::new();
        for (key, image) in images.iter() {
            if let (ImageKey::Page { width, .. }, Some(page), Ok(image)) =
                (key, page_of(key), image)
            {
                by_page.entry(page).or_default().push((*width, key, image));
            }
        }
        Self { by_page }
    }

    /// The picture of the page `key` is of that is nearest its width, with
    /// its own key, the one inserted first of two equally near; `None` when
    /// `key` is no page's, or no width of it is loaded.
    pub(crate) fn nearest(&self, key: &ImageKey) -> Option<(&'a ImageKey, &'a Source)> {
        let ImageKey::Page { width, .. } = key else {
            return None;
        };
        let pictures = self.by_page.get(&page_of(key)?)?;
        let (_, other, image) =
            (pictures.iter()).min_by_key(|(other, ..)| other.abs_diff(*width))?;
        Some((other, image))
    }
}

/// What stands in for the page `key` of a PDF that starts loading at a new
/// width: the picture of the same page at another width, the nearest one.
/// `None` for any other key, or when `pictures` holds none of the page.
pub fn old_before(key: &ImageKey, pictures: &PagePictures) -> Option<Placeholder> {
    let (_, image) = pictures.nearest(key)?;
    Some(Placeholder::Old(image.clone()))
}

/// Each of `keys` with what [`old_before`] gives it, all found in one index
/// of `images`. The index is built once, and not at all when `keys` is empty.
/// The index borrows the store, so every stand-in is found before the caller
/// puts any in.
pub fn old_stand_ins(keys: Vec<ImageKey>, images: &Images) -> Vec<(ImageKey, Option<Placeholder>)> {
    if keys.is_empty() {
        return Vec::new();
    }
    let pictures = PagePictures::new(images);
    (keys.into_iter())
        .map(|key| {
            let stand = old_before(&key, &pictures);
            (key, stand)
        })
        .collect()
}

/// Stands in anew for each page that `gone` names a picture of and that an
/// old picture stands in for: from the pictures `images` holds now, the one
/// nearest in width, and else as nothing. A stand-in shares the pixels of the
/// picture it was made of, so one that outlived it would hold them outside
/// the store, which is all that the budget counts.
pub fn restand_pages(images: &mut Images, gone: &[ImageKey]) {
    let pages: HashSet<_> = gone.iter().filter_map(page_of).collect();
    if pages.is_empty() {
        return;
    }
    let stale: Vec<ImageKey> = (images.stand_ins())
        .filter(|key| page_of(key).is_some_and(|page| pages.contains(&page)))
        .filter(|key| matches!(images.placeholder(key), Some(Placeholder::Old(_))))
        .cloned()
        .collect();
    for (key, stand) in old_stand_ins(stale, images) {
        images.wait(key, stand.unwrap_or(Placeholder::Unsized));
    }
}

/// Lets go of the pictures of the pages `came`, at the widths other than
/// theirs and not among the `planned` keys: a page at a new width has
/// replaced them, and the old picture that stood in for it is a copy.
pub fn drop_old_widths<'k>(
    images: &mut Images,
    came: &[ImageKey],
    planned: impl IntoIterator<Item = &'k ImageKey>,
) {
    if came.is_empty() {
        return;
    }
    let mut kept: HashSet<&ImageKey> = planned.into_iter().collect();
    kept.extend(came);
    let pages: HashSet<_> = came.iter().filter_map(page_of).collect();
    let old: HashSet<ImageKey> = (images.iter())
        .map(|(key, _)| key)
        .filter(|key| !kept.contains(key))
        .filter(|key| page_of(key).is_some_and(|page| pages.contains(&page)))
        .cloned()
        .collect();
    images.remove_all(&old);
    // A page at a width that was passed may have come: the newest width's
    // stand-in was made of a picture that is now gone.
    let old: Vec<ImageKey> = old.into_iter().collect();
    restand_pages(images, &old);
}

/// Lets go of what stands in for the pages of the documents `planned` names,
/// at the widths it does not: a window that is dragged plans a width a
/// column, and a load that never starts or is stopped never comes to let its
/// stand-in go. The pages of other documents, as a view below the top has,
/// and every other kind of image keep theirs.
pub fn drop_unplanned_stand_ins<'k>(
    images: &mut Images,
    planned: impl IntoIterator<Item = &'k ImageKey>,
) {
    let planned: HashSet<&ImageKey> = planned.into_iter().collect();
    let documents: HashSet<usize> = (planned.iter())
        .filter(|key| matches!(key, ImageKey::Page { .. }))
        .map(|key| key.document())
        .collect();
    let stale: Vec<ImageKey> = (images.stand_ins())
        .filter(|key| matches!(key, ImageKey::Page { .. }))
        .filter(|key| documents.contains(&key.document()) && !planned.contains(key))
        .cloned()
        .collect();
    for key in stale {
        images.forget_waiting(&key);
    }
}

/// Whether the images of a run load at all: when the settings show images
/// (`--no-images` turns them off) and the terminal draws them.
pub fn images_wanted(images: crate::session::settings::ImageMode, caps: &Capabilities) -> bool {
    images.shown() && caps.draws_images()
}

/// What a move of the view asks of the loads: whether the loads are told
/// again what is wanted, and whether the budget is weighed again.
#[derive(Debug, PartialEq, Eq)]
pub struct Move {
    pub tell: bool,
    pub weigh: bool,
}

/// What a move of the view is judged by, besides the view.
pub struct Asked {
    /// A picture was let go of.
    pub evicted: bool,
    /// Some planned picture is a page, as in a PDF, whose pages are drawn as
    /// the view comes to them.
    pub pages: bool,
    /// Something that came is waiting to be put in first.
    pub arrivals_waiting: bool,
}

/// The views the loads were last told what is wanted at, and the budget was
/// last weighed at, in lines.
#[derive(Default)]
pub struct Seen {
    wanted_at: Option<Range<usize>>,
    weighed_at: Option<Range<usize>>,
}

impl Seen {
    /// Notes that the loads were told what is wanted with `visible` in view.
    pub fn told(&mut self, visible: Range<usize>) {
        self.wanted_at = Some(visible);
    }

    /// What a move of the view to `visible` does to the loads. A scroll walks
    /// no lines unless something needs them: the loads are told again only
    /// when the view is not the one they were told at, nothing that came is
    /// waiting, and either a picture was let go of or the document is a PDF.
    /// The budget is weighed again whenever the view is not the one it was
    /// weighed at, and that is noted here.
    pub fn on_move(&mut self, asked: Asked, visible: &Range<usize>) -> Move {
        let here = Some(visible);
        let tell = (asked.evicted || asked.pages)
            && self.wanted_at.as_ref() != here
            && !asked.arrivals_waiting;
        let weigh = self.weighed_at.as_ref() != here;
        if weigh {
            self.weighed_at = Some(visible.clone());
        }
        Move { tell, weigh }
    }
}

/// The images reloading `old` as `new` left, which `changes` tells
/// apart, by what they are now and what they were before the reload.
pub struct Reloaded<'a> {
    pub old: &'a Document,
    pub new: &'a Document,
    pub changes: &'a Comparison,
    /// What stood in for the images that were loading before the reload;
    /// [`Self::placeholder`] leaves the pages of a PDF out of it.
    pub before: &'a HashMap<ImageKey, Placeholder>,
    /// The images the reload set aside: those the new document no longer
    /// shows, and those that load anew.
    pub replaced: &'a HashMap<ImageKey, Source>,
    /// The images the new document has at once.
    pub images: &'a Images,
    /// How its diagrams are drawn, which their keys carry.
    pub looks: &'a Looks,
}

impl Reloaded<'_> {
    /// What stands in for each of the images `keys` while it loads, as
    /// [`Self::placeholder`] has it.
    pub fn placeholders(
        &self,
        keys: impl Iterator<Item = ImageKey>,
    ) -> Vec<(ImageKey, Placeholder)> {
        (keys.map(|key| {
            let placeholder = self.placeholder(&key);
            (key, placeholder)
        }))
        .collect()
    }

    /// What stands in for the image `key` while it loads: what stood in
    /// for it before, if it was loading then; the old image of the block
    /// it changed from, dimmed; and otherwise nothing that tells a size,
    /// also for a block that stayed while its image's file changed, so
    /// that it shows its code or alt text as it would without the image.
    /// A page of a PDF is the exception to the first: its stand-in is the
    /// picture of the old version, and the new version's page has none, so
    /// it is an empty box until its own picture comes.
    pub fn placeholder(&self, key: &ImageKey) -> Placeholder {
        // Before the search, which would not find a page: no block has its
        // key, and a PDF asks for each of its pages.
        if matches!(key, ImageKey::Page { .. }) {
            return Placeholder::Unsized;
        }
        if let Some(before) = self.before.get(key) {
            return before.clone();
        }
        #[cfg(test)]
        SEARCHES.with(crate::testing::Counter::bump);
        let new = compare::blocks(self.new);
        let Some((path, _)) =
            (new.iter()).find(|(_, block)| key_of(block, self.looks).as_ref() == Some(key))
        else {
            return Placeholder::Unsized;
        };
        match self.changes.fate(path) {
            Some(Fate::Changed { was }) => {
                let old = compare::blocks(self.old);
                let old_key = (old.iter())
                    .find(|(path, _)| *path == was)
                    .and_then(|(_, block)| key_of(block, self.looks));
                (old_key.and_then(|old| self.old_image(&old))).unwrap_or(Placeholder::Unsized)
            }
            Some(Fate::Stayed { .. } | Fate::Added) | None => Placeholder::Unsized,
        }
    }

    /// The image `key` before the reload, as a placeholder shows it: the
    /// image dimmed, or what stood in for it if it was loading.
    fn old_image(&self, key: &ImageKey) -> Option<Placeholder> {
        if let Some(image) = self.replaced.get(key) {
            return Some(Placeholder::Old(image.clone()));
        }
        if let Some(Ok(image)) = self.images.get(key) {
            return Some(Placeholder::Old(image.clone()));
        }
        self.before.get(key).cloned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::typeset::compare::compare;
    use crate::typeset::images::store::LOOKED;
    use crate::typeset::parse::parse;

    fn square(size: u32) -> Source {
        Source::Raster((image::RgbaImage::new(size, size)).into())
    }

    fn asked(evicted: bool, pages: bool) -> Asked {
        Asked {
            evicted,
            pages,
            arrivals_waiting: false,
        }
    }

    #[test]
    fn a_move_tells_the_loads_again_when_a_picture_was_let_go_of() {
        assert!(Seen::default().on_move(asked(true, false), &(0..10)).tell);
    }

    #[test]
    fn a_move_tells_the_loads_again_in_a_pdf_whether_or_not_a_picture_went() {
        assert!(Seen::default().on_move(asked(false, true), &(0..10)).tell);
        assert!(Seen::default().on_move(asked(true, true), &(0..10)).tell);
    }

    #[test]
    fn a_move_tells_nothing_when_nothing_went_and_no_pdf() {
        assert!(!Seen::default().on_move(asked(false, false), &(0..10)).tell);
    }

    #[test]
    fn a_move_to_a_view_the_loads_were_told_of_tells_nothing() {
        let mut seen = Seen::default();
        seen.told(0..10);
        assert!(!seen.on_move(asked(true, true), &(0..10)).tell);
        assert!(seen.on_move(asked(true, true), &(5..15)).tell);
    }

    #[test]
    fn a_move_waits_while_arrivals_are_not_yet_put_in() {
        let waiting = Asked {
            arrivals_waiting: true,
            ..asked(true, true)
        };
        assert!(!Seen::default().on_move(waiting, &(0..10)).tell);
    }

    #[test]
    fn a_move_weighs_the_budget_again_unless_the_view_is_the_one_weighed() {
        let mut seen = Seen::default();
        let first = seen.on_move(asked(false, false), &(0..10));
        assert_eq!(
            first,
            Move {
                tell: false,
                weigh: true
            }
        );
        assert!(!seen.on_move(asked(false, false), &(0..10)).weigh);
        assert!(seen.on_move(asked(false, false), &(5..15)).weigh);
    }

    /// What stands in for `key` when `old` is reloaded as `new`, with
    /// `replaced` set aside and `before` standing in for what loaded.
    fn placeholder(
        old: &str,
        new: &str,
        key: impl Into<ImageKey>,
        replaced: &[(&str, Source)],
        before: &[(&str, Placeholder)],
    ) -> Placeholder {
        let (old, new) = (parse(old), parse(new));
        let changes = compare(&old, &new);
        let replaced = (replaced.iter())
            .map(|(url, image)| (ImageKey::from(*url), image.clone()))
            .collect();
        let before = (before.iter())
            .map(|(url, placeholder)| (ImageKey::from(*url), placeholder.clone()))
            .collect();
        let reloaded = Reloaded {
            old: &old,
            new: &new,
            changes: &changes,
            before: &before,
            replaced: &replaced,
            images: &Images::new(),
            looks: &Looks::default(),
        };
        reloaded.placeholder(&key.into())
    }

    /// Every page asks after a reload, so a search for each would take a
    /// time that grows with the square of their count. No block has the key
    /// of a page.
    #[test]
    fn a_page_of_a_pdf_is_an_empty_box_without_a_search_of_the_blocks() {
        use crate::typeset::model::PdfPage;
        let page = PdfPage::new(1, 595.0, 842.0);
        let key = ImageKey::Page {
            document: 0,
            number: 1,
            width: 800,
        };
        let mut pdf = parse("");
        pdf.blocks = vec![Block::PdfPage(page)];
        let changes = compare(&pdf, &pdf);
        let reloaded = Reloaded {
            old: &pdf,
            new: &pdf,
            changes: &changes,
            before: &HashMap::new(),
            replaced: &HashMap::new(),
            images: &Images::new(),
            looks: &Looks::default(),
        };
        SEARCHES.with(crate::testing::Counter::reset);
        assert!(matches!(reloaded.placeholder(&key), Placeholder::Unsized));
        assert_eq!(SEARCHES.with(crate::testing::Counter::get), 0);
    }

    /// A blank line with the band of the image `url`, shown by `above`
    /// lines above it too.
    fn band(url: &str, above: usize) -> Line {
        Line {
            loading: Some(Box::new(crate::typeset::style::Loading {
                key: url.into(),
                above,
                band: Some(crate::typeset::style::Band {
                    columns: 4,
                    indent: 0,
                    low: false,
                }),
            })),
            ..Line::blank()
        }
    }

    #[test]
    fn the_images_in_view_come_first_and_then_the_nearest_below_before_above() {
        let mut lines = vec![Line::blank(); 10];
        lines[0] = band("far.png", 0);
        lines[2] = band("above.png", 0);
        // Shown from above the view into it.
        lines[5] = band("in.png", 2);
        // Two lines away, as is the one above.
        lines[8] = band("below.png", 1);
        // Shown again further down.
        lines[9] = band("in.png", 0);
        let keys = nearest(&lines, 4..6);
        let urls: Vec<String> = keys.iter().map(ImageKey::to_string).collect();
        assert_eq!(urls, ["in.png", "below.png", "above.png", "far.png"]);
        let seen: Vec<String> = in_view(&lines, 4..6).map(ImageKey::to_string).collect();
        assert_eq!(seen, ["in.png"]);
    }

    /// Lines of pages of 3 lines each, page 1 first, keyed by number.
    fn pages(count: usize) -> Vec<Line> {
        let pages: Vec<_> = (1..=count).map(|number| (0, number)).collect();
        pages_of(&pages)
    }

    /// Lines of pages of 3 lines each, each given as its document and number.
    fn pages_of(pages: &[(usize, usize)]) -> Vec<Line> {
        use crate::typeset::images::size::{Shows, Size};
        let size = Size {
            width: 20,
            height: 60,
            columns: 2,
            rows: 3,
        };
        (pages.iter())
            .flat_map(|&(document, number)| {
                let key = ImageKey::Page {
                    document,
                    number,
                    width: 640,
                };
                let placement = std::rc::Rc::new(crate::typeset::images::size::Placement::block(
                    key,
                    size,
                    Shows::Image,
                ));
                (0..3).map(move |row| Line::image(placement.clone(), row))
            })
            .collect()
    }

    fn numbers(keys: &[ImageKey]) -> Vec<usize> {
        let number = |key: &ImageKey| match key {
            ImageKey::Page { number, .. } => *number,
            key => panic!("{key:?}"),
        };
        keys.iter().map(number).collect()
    }

    #[test]
    fn the_pages_in_view_are_drawn_with_the_one_below_and_the_one_above() {
        // Lines 4 to 9 show the end of page 2, page 3 and the start of 4.
        let found = look_ahead(&pages(8), 4..10);
        assert_eq!(numbers(&found.in_view), [2, 3, 4]);
        assert_eq!(numbers(&found.ahead), [5, 1]);
    }

    #[test]
    fn at_the_top_there_is_no_page_above_and_at_the_end_none_below() {
        let found = look_ahead(&pages(8), 0..4);
        assert_eq!(numbers(&found.in_view), [1, 2]);
        assert_eq!(numbers(&found.ahead), [3]);
        let found = look_ahead(&pages(8), 20..24);
        assert_eq!(numbers(&found.in_view), [7, 8]);
        assert_eq!(numbers(&found.ahead), [6]);
    }

    #[test]
    fn the_page_below_is_the_next_in_the_lines_whatever_pdf_it_is_of() {
        // Pages 8 and 9 of one PDF, then page 1 of the next: with page 9 in
        // view, page 1 of the next PDF is below it and page 8 above.
        let lines = pages_of(&[(0, 8), (0, 9), (1, 1)]);
        let found = look_ahead(&lines, 3..6);
        assert_eq!(numbers(&found.in_view), [9]);
        assert_eq!(numbers(&found.ahead), [1, 8]);
    }

    #[test]
    fn with_no_page_in_view_one_of_each_side_is_drawn_ahead() {
        // Text in the view between the pages of two PDFs.
        let mut lines = pages_of(&[(0, 2)]);
        lines.extend((0..4).map(|_| Line::new(Vec::new())));
        lines.extend(pages_of(&[(1, 1)]));
        let found = look_ahead(&lines, 3..7);
        assert_eq!(numbers(&found.in_view), Vec::<usize>::new());
        assert_eq!(numbers(&found.ahead), [1, 2]);
    }

    #[test]
    fn a_block_that_changed_shows_its_old_image_dimmed() {
        let shown = placeholder(
            "Text\n\n![a](a.png)\n",
            "Text\n\n![b](b.png)\n",
            "b.png",
            &[("a.png", square(4))],
            &[],
        );
        assert!(matches!(shown, Placeholder::Old(image) if image.size() == (4, 4)));
    }

    #[test]
    fn a_diagram_that_changed_shows_its_old_drawing_dimmed() {
        let old = ImageKey::rendered("mermaid", "flowchart TD\n");
        let (old_doc, new_doc) = (
            parse("```mermaid\nflowchart TD\n```\n"),
            parse("```mermaid\nflowchart LR\n```\n"),
        );
        let changes = compare(&old_doc, &new_doc);
        let replaced = HashMap::from([(old, square(6))]);
        let reloaded = Reloaded {
            old: &old_doc,
            new: &new_doc,
            changes: &changes,
            before: &HashMap::new(),
            replaced: &replaced,
            images: &Images::new(),
            looks: &Looks::default(),
        };
        let shown = reloaded.placeholder(&ImageKey::rendered("mermaid", "flowchart LR\n"));
        assert!(matches!(shown, Placeholder::Old(image) if image.size() == (6, 6)));
    }

    #[test]
    fn a_diagram_with_a_look_shows_its_old_drawing_dimmed() {
        let key = |code| ImageKey::rendered("mermaid", code).with_look(42);
        let (old_doc, new_doc) = (
            parse("```mermaid\nflowchart TD\n```\n"),
            parse("```mermaid\nflowchart LR\n```\n"),
        );
        let changes = compare(&old_doc, &new_doc);
        let replaced = HashMap::from([(key("flowchart TD\n"), square(6))]);
        let reloaded = Reloaded {
            old: &old_doc,
            new: &new_doc,
            changes: &changes,
            before: &HashMap::new(),
            replaced: &replaced,
            images: &Images::new(),
            looks: &Looks {
                diagram_base: 42,
                ..Looks::default()
            },
        };
        let shown = reloaded.placeholder(&key("flowchart LR\n"));
        assert!(
            matches!(&shown, Placeholder::Old(image) if image.size() == (6, 6)),
            "{shown:?}"
        );
    }

    #[test]
    fn a_block_that_stayed_while_its_file_changed_shows_as_without_its_image() {
        let source = "![a](a.png)\n";
        let shown = placeholder(source, source, "a.png", &[("a.png", square(5))], &[]);
        assert!(matches!(shown, Placeholder::Unsized), "{shown:?}");
    }

    fn page(document: usize, number: usize, width: u32) -> ImageKey {
        ImageKey::Page {
            document,
            number,
            width,
        }
    }

    #[test]
    fn stand_ins_of_pages_at_widths_not_planned_go_and_the_rest_stay() {
        let mut images = Images::new();
        let (planned, old) = (page(0, 1, 500), page(0, 1, 510));
        let below = page(7, 1, 510);
        let diagram = ImageKey::diagram("mermaid", "a", 9, 0);
        for key in [&planned, &old, &below, &diagram] {
            images.wait(key.clone(), Placeholder::Old(square(4)));
        }
        drop_unplanned_stand_ins(&mut images, [&planned]);
        assert!(images.placeholder(&planned).is_some());
        assert!(images.placeholder(&old).is_none(), "an old width");
        // A kept view below the top has a document of its own: its pages'
        // stand-ins are not planned here, and stay.
        assert!(images.placeholder(&below).is_some(), "another document");
        assert!(images.placeholder(&diagram).is_some(), "not a page");
    }

    #[test]
    fn a_plan_with_no_page_lets_go_of_no_stand_in() {
        let mut images = Images::new();
        let key = page(0, 1, 510);
        images.wait(key.clone(), Placeholder::Old(square(4)));
        drop_unplanned_stand_ins(&mut images, [&ImageKey::from("a.png")]);
        assert!(images.placeholder(&key).is_some());
    }

    #[test]
    fn a_page_at_a_new_width_has_the_nearest_picture_of_it_as_its_old_one() {
        let page = |number, width| ImageKey::Page {
            document: 0,
            number,
            width,
        };
        let mut images = Images::new();
        images.insert(page(1, 640), Ok(square(4)));
        images.insert(page(1, 1280), Ok(square(8)));
        images.insert(page(2, 704), Ok(square(2)));
        let stand = old_before(&page(1, 704), &PagePictures::new(&images));
        assert!(matches!(stand, Some(Placeholder::Old(old)) if old.size() == (4, 4)));
        // Another page, a page not held, and no page at all have none.
        assert!(old_before(&page(3, 704), &PagePictures::new(&images)).is_none());
        assert!(old_before(&ImageKey::from("a.png"), &PagePictures::new(&images)).is_none());
    }

    #[test]
    fn at_an_equal_distance_in_width_the_picture_inserted_first_stands_in() {
        for (first, second) in [(600, 800), (800, 600)] {
            let mut images = Images::new();
            images.insert(page(0, 1, first), Ok(square(first / 100)));
            images.insert(page(0, 1, second), Ok(square(second / 100)));
            let stand = old_before(&page(0, 1, 700), &PagePictures::new(&images));
            let size = (first / 100, first / 100);
            assert!(
                matches!(&stand, Some(Placeholder::Old(old)) if old.size() == size),
                "{first} first: {stand:?}"
            );
        }
    }

    #[test]
    fn a_picture_that_failed_stands_in_for_no_page() {
        let failed = || Err(crate::typeset::images::ImageError::PageLimit(String::new()));
        let mut images = Images::new();
        images.insert(page(0, 1, 700), failed());
        assert!(old_before(&page(0, 1, 710), &PagePictures::new(&images)).is_none());
        images.insert(page(0, 1, 900), Ok(square(9)));
        let stand = old_before(&page(0, 1, 710), &PagePictures::new(&images));
        assert!(
            matches!(&stand, Some(Placeholder::Old(old)) if old.size() == (9, 9)),
            "{stand:?}"
        );
    }

    #[test]
    fn a_page_that_came_lets_go_of_its_other_widths_and_of_no_other_picture() {
        let mut images = Images::new();
        let (came, planned) = (page(0, 1, 700), page(0, 1, 600));
        let (old, failed) = (page(0, 1, 800), page(0, 1, 900));
        let (other_page, other_document) = (page(0, 2, 800), page(1, 1, 800));
        for key in [&came, &planned, &old, &other_page, &other_document] {
            images.insert(key.clone(), Ok(square(4)));
        }
        images.insert(
            failed.clone(),
            Err(crate::typeset::images::ImageError::PageLimit(String::new())),
        );
        images.insert("a.png", Ok(square(4)));
        drop_old_widths(&mut images, std::slice::from_ref(&came), [&planned]);
        assert!(images.get(&old).is_none(), "an old width");
        assert!(images.get(&failed).is_none(), "an old width that failed");
        for key in [came, planned, other_page, other_document, "a.png".into()] {
            assert!(images.get(&key).is_some(), "{key:?}");
        }
    }

    /// `count` pages, each with a picture at 800 pixels.
    fn pages_at_800(count: usize) -> Images {
        let mut images = Images::new();
        for number in 1..=count {
            images.insert(page(0, number, 800), Ok(square(1)));
        }
        images
    }

    /// A window that is dragged stands in anew for many pages at once, so a
    /// walk of the store for each would take a time that grows with the
    /// pages times the pictures.
    #[test]
    fn standing_in_anew_looks_at_each_picture_a_few_times_not_once_a_page() {
        const PAGES: usize = 200;
        let mut images = pages_at_800(PAGES);
        let keys: Vec<ImageKey> = (1..=PAGES).map(|number| page(0, number, 700)).collect();
        for key in &keys {
            images.wait(key.clone(), Placeholder::Old(square(4)));
        }
        LOOKED.with(crate::testing::Counter::reset);
        restand_pages(&mut images, &keys);
        let looked = LOOKED.with(crate::testing::Counter::get);
        assert!(looked <= 3 * PAGES, "{looked} pictures looked at");
        for key in &keys {
            let stand = images.placeholder(key);
            assert!(
                matches!(stand, Some(Placeholder::Old(old)) if old.size() == (1, 1)),
                "{key:?}: {stand:?}"
            );
        }
    }

    #[test]
    fn sparing_the_stand_ins_in_view_looks_at_each_picture_a_few_times() {
        use crate::session::eviction::{Note, unplanned_pictures};
        const PAGES: usize = 200;
        let images = pages_at_800(PAGES);
        let planned: Vec<ImageKey> = (1..=PAGES).map(|number| page(0, number, 700)).collect();
        let top = Note {
            placed: planned.iter().map(|key| (key.clone(), true)).collect(),
            ..Note::default()
        };
        LOOKED.with(crate::testing::Counter::reset);
        let unplanned = unplanned_pictures(&images, &planned, Some(&top));
        let looked = LOOKED.with(crate::testing::Counter::get);
        assert!(looked <= 3 * PAGES, "{looked} pictures looked at");
        assert!(unplanned.is_empty(), "{unplanned:?}");
    }

    #[test]
    fn standing_in_anew_for_nothing_looks_at_no_picture() {
        let mut images = pages_at_800(3);
        LOOKED.with(crate::testing::Counter::reset);
        restand_pages(&mut images, &[page(0, 1, 700)]);
        assert_eq!(LOOKED.with(crate::testing::Counter::get), 0);
    }

    #[test]
    fn a_stand_in_is_made_anew_of_what_is_left_after_the_old_widths_went() {
        let mut images = Images::new();
        let (came, old, waiting) = (page(0, 1, 400), page(0, 1, 790), page(0, 1, 800));
        images.insert(old.clone(), Ok(square(7)));
        images.insert(came.clone(), Ok(square(4)));
        images.wait(waiting.clone(), Placeholder::Old(square(7)));
        drop_old_widths(&mut images, std::slice::from_ref(&came), [&waiting]);
        assert!(images.get(&old).is_none());
        let stand = images.placeholder(&waiting);
        assert!(
            matches!(stand, Some(Placeholder::Old(old)) if old.size() == (4, 4)),
            "{stand:?}"
        );
    }

    #[test]
    fn the_stand_ins_of_pages_that_start_look_at_each_picture_a_few_times() {
        const PAGES: usize = 200;
        let images = pages_at_800(PAGES);
        let keys: Vec<ImageKey> = (1..=PAGES).map(|number| page(0, number, 700)).collect();
        LOOKED.with(crate::testing::Counter::reset);
        let stands = old_stand_ins(keys, &images);
        let looked = LOOKED.with(crate::testing::Counter::get);
        assert!(looked <= 3 * PAGES, "{looked} pictures looked at");
        assert_eq!(stands.len(), PAGES);
        assert!(stands.iter().all(|(_, stand)| stand.is_some()));
    }

    /// Dropping the old widths of many pages that came, half of them standing
    /// in anew for a third width, so that `restand_pages` runs inside the
    /// count. `Images::remove` still walks the order once for each key it
    /// removes, and that walk is not counted: the test bounds the walks of
    /// `Images::iter` and the page reads only.
    #[test]
    fn dropping_old_widths_of_many_pages_iterates_the_store_a_few_times() {
        const PAGES: usize = 200;
        let mut images = pages_at_800(PAGES);
        let came: Vec<ImageKey> = (1..=PAGES).map(|number| page(0, number, 700)).collect();
        for key in &came {
            images.insert(key.clone(), Ok(square(2)));
        }
        let anew: Vec<ImageKey> = (1..=PAGES / 2).map(|number| page(0, number, 650)).collect();
        for key in &anew {
            images.wait(key.clone(), Placeholder::Old(square(4)));
        }
        LOOKED.with(crate::testing::Counter::reset);
        PAGES_READ.with(crate::testing::Counter::reset);
        drop_old_widths(&mut images, &came, &came);
        let looked = LOOKED.with(crate::testing::Counter::get);
        let read = PAGES_READ.with(crate::testing::Counter::get);
        assert!(looked <= 4 * PAGES, "{looked} pictures looked at");
        assert!(read <= 8 * PAGES, "the page of a key read {read} times");
        assert_eq!(images.len(), PAGES);
        for key in &anew {
            let stand = images.placeholder(key);
            assert!(
                matches!(stand, Some(Placeholder::Old(old)) if old.size() == (2, 2)),
                "{key:?}: {stand:?}"
            );
        }
    }

    #[test]
    fn a_new_block_or_one_without_an_old_image_has_no_size() {
        let added = placeholder("Text\n", "Text\n\n![b](b.png)\n", "b.png", &[], &[]);
        assert!(matches!(added, Placeholder::Unsized), "{added:?}");
        // Its old image did not load.
        let failed = placeholder("![a](a.png)\n", "![b](b.png)\n", "b.png", &[], &[]);
        assert!(matches!(failed, Placeholder::Unsized), "{failed:?}");
    }

    #[test]
    fn what_stood_in_before_stays_and_follows_a_block_that_changes_again() {
        let dimmed = Placeholder::Old(square(3));
        let kept = placeholder(
            "![a](a.png)\n",
            "![a](a.png)\n",
            "a.png",
            &[],
            &[("a.png", dimmed.clone())],
        );
        assert!(
            matches!(&kept, Placeholder::Old(image) if image.size() == (3, 3)),
            "{kept:?}"
        );
        let followed = placeholder(
            "![a](a.png)\n",
            "![b](b.png)\n",
            "b.png",
            &[],
            &[("a.png", dimmed)],
        );
        assert!(
            matches!(&followed, Placeholder::Old(image) if image.size() == (3, 3)),
            "{followed:?}"
        );
    }

    fn keys(urls: &[&str]) -> Vec<ImageKey> {
        urls.iter().map(|url| ImageKey::from(*url)).collect()
    }

    /// `wanted` of `planned` with `first`, where `held` are held, as
    /// (url, need) in the order they load.
    fn order(planned: &[&str], first: &[&str], held: &[&str]) -> Vec<(String, Need)> {
        let planned = keys(planned);
        let held = keys(held);
        let wanted = wanted(&planned, &keys(first), |key| held.contains(key));
        (wanted.into_iter())
            .map(|(at, need)| (planned[at].to_string(), need))
            .collect()
    }

    #[test]
    fn the_images_near_the_view_load_first_and_the_others_in_plan_order() {
        let order = order(&["a", "b", "c", "d"], &["c", "a"], &[]);
        let urls: Vec<&str> = order.iter().map(|(url, _)| url.as_str()).collect();
        assert_eq!(urls, ["c", "a", "b", "d"]);
        assert!(order.iter().all(|(_, need)| *need == Need::Missing));
    }

    #[test]
    fn with_nothing_near_the_view_the_plan_order_stands() {
        let order = order(&["a", "b", "c"], &[], &[]);
        let places: Vec<&str> = order.iter().map(|(url, _)| url.as_str()).collect();
        assert_eq!(places, ["a", "b", "c"]);
        // Keys that are not planned are left out.
        let order = self::order(&["a", "b"], &["z", "b"], &[]);
        let places: Vec<&str> = order.iter().map(|(url, _)| url.as_str()).collect();
        assert_eq!(places, ["b", "a"]);
    }

    #[test]
    fn what_is_held_is_kept_whatever_came_of_it_and_the_rest_is_missing() {
        // The planner is not told how an image fared: a failure is held.
        let order = order(&["a", "b", "c"], &["b"], &["b", "c"]);
        assert_eq!(
            order,
            [
                ("b".to_owned(), Need::Kept),
                ("a".to_owned(), Need::Missing),
                ("c".to_owned(), Need::Kept),
            ]
        );
    }

    #[test]
    fn a_key_planned_twice_counts_once_at_its_first_place() {
        let planned = keys(&["a", "b", "a"]);
        let wanted = wanted(&planned, &[], |_| false);
        assert_eq!(wanted, [(0, Need::Missing), (1, Need::Missing)]);
        let wanted = super::wanted(&planned, &keys(&["a"]), |_| false);
        assert_eq!(wanted, [(0, Need::Missing), (1, Need::Missing)]);
    }

    #[test]
    fn what_starts_is_what_is_neither_held_nor_stood_in_for_by_more_than_a_box() {
        let mut images = Images::new();
        images.insert("held", Ok(square(2)));
        images.insert("failed", Err(crate::typeset::images::ImageError::Remote));
        images.wait("unsized".into(), Placeholder::Unsized);
        images.wait("dimmed".into(), Placeholder::Old(square(2)));
        images.wait("rows".into(), Placeholder::Rows(3));
        let planned = keys(&["held", "failed", "unsized", "dimmed", "rows", "new", "new"]);
        let starting = starting(&planned, &images);
        // A box to measure with counts as nothing; a new key once.
        assert_eq!(starting, keys(&["rows", "new"]));
    }

    #[test]
    fn a_picture_whose_pixels_were_let_go_of_does_not_start_as_its_box_stands_in() {
        let mut images = Images::new();
        let gone = ImageKey::from("gone");
        images.insert(gone.clone(), Ok(square(2)));
        images.evict(&gone);
        // Whether it loads again is the eviction's to say; a placeholder
        // would have the pager lay the view out again each round.
        assert!(starting(&keys(&["gone"]), &images).is_empty());
    }

    #[test]
    fn images_are_wanted_when_the_settings_show_them_and_the_terminal_draws_them() {
        let draws = Capabilities::kitty(80);
        use crate::session::settings::ImageMode::{Auto, Off, On};
        for shown in [Auto, On] {
            assert!(images_wanted(shown, &draws));
            assert!(!images_wanted(shown, &Capabilities::ansi(80)));
        }
        assert!(!images_wanted(Off, &draws));
    }
}
