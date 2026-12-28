//! Which decoded pictures and their scaled copies the pager lets go of when it holds more than its budget of them, and which pictures it reads again.
//!
//! The pictures in view are protected always, even when they alone are over
//! the budget; then the return screen of the view under the one on top, and
//! then the top's other pictures, nearest the view first, while their bytes
//! fit the budget ([`protected`]). A protected picture is never let go of,
//! and is read again when it was. When the store holds more than the budget,
//! the others go ([`evictions`]): first the pictures that nothing plans
//! ([`unplanned_pictures`]: pages at widths no plan names, and headings at
//! font sizes no plan names), then those of the views that are
//! covered, the deepest first, then the top's own, each view's shown longest ago
//! first, by the rule the terminal's ledger keeps to as well
//! (`src/base/budget.rs`). The pager asks the loads for what it wants with
//! the same set ([`wanted`]), so that a picture is not let go of and asked
//! for again in one round. A picture that may go and was never read is
//! measured first: it then has its size and no pixels, as one let go of
//! has, and is decoded once it is protected.
//!
//! The budget counts reading mode's scaled copies of the pictures too
//! ([`total`]). A copy a layout holds is counted and stays; the spare ones go
//! with the decoded pictures in one order ([`evictions`], [`Gone`]). A
//! picture let go of whose copy reading mode shows it from is held by the
//! copy, weighs what the copy does, and is not read again, even in view
//! ([`by_copy`]).
//!
//! A view's pictures and their order come from the walk of its lines
//! (`src/typeset/placements.rs`), a part of a reading page giving the
//! pictures drawn on it, outwards from the view only as far as the budget
//! lets [`protected`] look. A round starts with no lines, so each view notes
//! them at the end of every round it is on top ([`Note`]); a covered view's
//! note is what going back to it shows. "Protected" is this module's word:
//! the ledger's `Kept` and the loads' `Need::Kept` mean other things.

use std::cell::OnceCell;
use std::collections::{HashMap, HashSet};
use std::ops::Range;

use crate::base::budget::{self, Candidate};
use crate::session::loading::{self, Need};
use crate::typeset::images::{ImageError, ImageKey, Images, PlacedKey};
use crate::typeset::placements::{self, Placed};
use crate::typeset::reading::engine::{PictureKey, Weight};
use crate::typeset::style::Line;

/// The scaled copies of reading mode's pictures as the budget weighs them:
/// each copy with its bytes and whether a layout holds it, as a plain value,
/// not the cache, and whether reading mode is on, so that the copies are
/// drawn.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Copies {
    pub weights: Vec<Weight>,
    /// Whether reading mode is on. Cells mode draws no copy, so its spare
    /// copies go before every decoded picture.
    pub drawn: bool,
    /// Where the weights of each image are, made when first asked, so that
    /// [`Copies::showing`] looks an image up and does not scan every weight.
    index: Index,
}

/// The places in [`Copies::weights`] of the weights of each image, in order.
/// Two copies are alike whatever their index has made.
#[derive(Debug, Clone, Default)]
struct Index(OnceCell<HashMap<ImageKey, Vec<usize>>>);

impl PartialEq for Index {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl Copies {
    /// The copies `weights`, with reading mode on when `drawn`.
    pub fn new(weights: Vec<Weight>, drawn: bool) -> Self {
        Self {
            weights,
            drawn,
            index: Index::default(),
        }
    }

    /// The bytes of the copies that show the picture `key` of the print
    /// `print`: those of the layout's scale that are not the hole of an
    /// animation, when reading mode is on and no lookup missed a copy of it
    /// since its document was last laid out anew. Those are the copies a
    /// layout of now finds it at. `None` when there are none: in cells mode,
    /// which draws no copy; at another size, as after a resize; or when a
    /// place shows the picture at a size it has no copy of.
    pub fn showing(&self, key: &ImageKey, print: u64) -> Option<u64> {
        if !self.drawn {
            return None;
        }
        let index = self.index.0.get_or_init(|| {
            let mut index: HashMap<ImageKey, Vec<usize>> = HashMap::new();
            for (at, weight) in self.weights.iter().enumerate() {
                index.entry(weight.key.0.clone()).or_default().push(at);
            }
            index
        });
        let mut bytes = None;
        for weight in index
            .get(key)
            .into_iter()
            .flatten()
            .map(|&at| &self.weights[at])
        {
            if weight.missed {
                return None;
            }
            if weight.key.1 == print && !weight.earlier && !weight.hole {
                bytes = Some(bytes.unwrap_or(0) + weight.bytes);
            }
        }
        bytes
    }
}

/// The bytes of the copies that hold the picture `key` of `images` in place
/// of its pixels, which were let go of: the copies scaled from those pixels
/// ([`Images::print`]) that reading mode shows it from ([`Copies::showing`]).
/// Such a picture is held, and is not read again. `None` for a picture
/// that is not let go of, or was only measured.
pub fn by_copy((images, copies): (&Images, &Copies), key: &ImageKey) -> Option<u64> {
    if !images.is_evicted(key) {
        return None;
    }
    copies.showing(key, images.print(key)?)
}

/// The bytes the picture `key` takes when it is held: those of the copies
/// that hold it ([`by_copy`]), or else its pixels, those it had before they
/// were let go of, or those its measure says it will take
/// ([`Images::bytes_of`]).
fn bytes_of(held: (&Images, &Copies), key: &ImageKey) -> u64 {
    by_copy(held, key).unwrap_or_else(|| held.0.bytes_of(key))
}

/// Every byte the budget weighs: the decoded pictures `images` holds, every
/// copy of `copies`, those a layout holds included, and the `prepared` bytes
/// of the stills prepared off the loop that the encoder holds
/// (`src/present/encoder/stills.rs`), which are a sum of their own.
pub fn total(images: &Images, copies: &Copies, prepared: u64) -> u64 {
    let copied = copies.weights.iter().map(|weight| weight.bytes);
    (images.held_bytes().saturating_add(copied.sum())).saturating_add(prepared)
}

/// What the `budget` leaves the pictures and the copies: the `prepared`
/// bytes of the stills prepared off the loop come out of it first.
pub fn room(budget: u64, prepared: u64) -> u64 {
    budget.saturating_sub(prepared)
}

/// What a view noted of its pictures at the end of the last round it was
/// on top.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Note {
    /// The pictures its lines placed, each once, nearest the view first,
    /// with whether it was in view.
    pub placed: Vec<(ImageKey, bool)>,
    /// The pictures of its documents that may be let go of, in the order of
    /// the documents: image files decoded, shown nowhere in text.
    pub may_go: Vec<ImageKey>,
    /// Whether the walk of its lines stopped before their ends, so that
    /// pictures farther out may be placed too.
    pub cut: bool,
}

impl Note {
    /// The note of a view whose round ended with `lines`, of which those of
    /// `visible` were on the screen, and whose documents let `may_go` go. The
    /// lines are walked outwards from the view only as far as [`protected`] can
    /// look with `budget` bytes for the pictures in `images` and the copies
    /// `copies`: past the pictures in view, until those farther out take more
    /// than the budget, or one that may go has no size yet. A long document is
    /// then not walked whole at each key that moves the view; the pictures it
    /// leaves out go first, as those of lines not laid out.
    pub fn of(
        lines: &[Line],
        visible: Range<usize>,
        may_go: Vec<ImageKey>,
        (images, copies, budget): (&Images, &Copies, u64),
    ) -> Note {
        let goes: HashSet<&ImageKey> = may_go.iter().collect();
        let (mut seen, mut placed, mut bytes) = (HashSet::new(), Vec::new(), 0u64);
        let mut walk = placements::outwards(lines, visible);
        let cut = loop {
            let Some(found) = walk.next() else {
                break false;
            };
            let mut stop = false;
            for key in pictures(&found).into_iter().filter(|key| seen.insert(*key)) {
                placed.push((key.clone(), found.in_view()));
                if !found.in_view() {
                    bytes = bytes.saturating_add(bytes_of((images, copies), key));
                    stop |= bytes > budget || (goes.contains(key) && not_sized(images, key));
                }
            }
            if stop {
                break true;
            }
        };
        Note {
            placed,
            may_go,
            cut,
        }
    }

    /// The pictures that were in view: for a covered view, the screen that
    /// going back to it shows.
    pub fn in_view(&self) -> impl Iterator<Item = &ImageKey> {
        (self.placed.iter())
            .filter(|(_, in_view)| *in_view)
            .map(|(key, _)| key)
    }

    /// Whether its lines placed any of `keys`, or may have, past where the
    /// walk of them stopped.
    pub fn places(&self, keys: &HashSet<ImageKey>) -> bool {
        let farther = self.cut && self.may_go.iter().any(|key| keys.contains(key));
        farther || self.placed.iter().any(|(key, _)| keys.contains(key))
    }

    /// The pictures that may go, in the order they go when none was shown:
    /// those its lines did not place, as in a stretch not laid out yet,
    /// the last in the documents first; then the placed ones, the farthest
    /// from the view first.
    fn last_first(&self) -> Vec<&ImageKey> {
        let placed: HashSet<&ImageKey> = self.placed.iter().map(|(key, _)| key).collect();
        let may_go: HashSet<&ImageKey> = self.may_go.iter().collect();
        let unlaid = (self.may_go.iter().rev()).filter(|key| !placed.contains(key));
        let laid = (self.placed.iter().rev())
            .map(|(key, _)| key)
            .filter(|key| may_go.contains(key));
        unlaid.chain(laid).collect()
    }
}

/// The pictures that `placed` shows: its own image, or for a part of a
/// reading page the pictures drawn on the rows it places.
fn pictures<'a>(placed: &Placed<'a>) -> Vec<&'a ImageKey> {
    match (
        &placed.placement.key,
        placed.row.and_then(|row| row.page.as_deref()),
    ) {
        (PlacedKey::Reading(key), Some(parts)) => {
            (parts.pictures_in(key, 0..placed.placement.size.rows)).collect()
        }
        (PlacedKey::Image(key), _) => vec![key],
        (PlacedKey::Reading(_), None) => Vec::new(),
    }
}

/// The pictures that the lines `visible` of `lines` show, each once: what
/// a frame of them shows, which the use clock notes
/// ([`Images::touch`]). Only the lines on the screen are walked; a part of
/// a page in view gives every picture drawn on it, as a note has them.
pub fn in_view(lines: &[Line], visible: Range<usize>) -> Vec<&ImageKey> {
    let end = visible.end.min(lines.len());
    let shown = lines.get(visible.start.min(end)..end).unwrap_or_default();
    let mut seen = HashSet::new();
    (placements::walk(shown, 0..shown.len()).iter())
        .flat_map(pictures)
        .filter(|key| seen.insert(*key))
        .collect()
}

/// The pictures that are not let go of, and are read again when they were and
/// no copy holds them, with `budget` bytes for the pictures `images` and the
/// copies `copies` hold, a picture a copy holds weighing what the copy does
/// ([`by_copy`]): those `top`'s note had in view, always; then `return_screen`,
/// the pictures the view under it showed, while they fit the budget; then
/// `top`'s other pictures, nearest first, while they fit. A large picture of
/// the top stops the walk outwards, though a smaller one farther out would fit:
/// the set is then the pictures nearest the view, which is simple to say and
/// keeps no gap. A picture of the top that may go and has no size yet stops it
/// too, as what it will take is not known. A return-screen picture that does
/// not fit is only left out. Without a note of the top, as in a view's first
/// round, the return screen alone.
pub fn protected(
    (images, copies): (&Images, &Copies),
    budget: u64,
    top: Option<&Note>,
    return_screen: &[ImageKey],
) -> HashSet<ImageKey> {
    let weigh = |key| bytes_of((images, copies), key);
    let mut set = HashSet::new();
    let mut bytes = 0u64;
    for key in top.into_iter().flat_map(Note::in_view) {
        if set.insert(key.clone()) {
            bytes = bytes.saturating_add(weigh(key));
        }
    }
    // A return-screen picture that does not fit is skipped: it must not take
    // the protection of the top's near pictures, which a larger one stops.
    for key in return_screen {
        let more = bytes.saturating_add(weigh(key));
        if !set.contains(key) && more <= budget {
            set.insert(key.clone());
            bytes = more;
        }
    }
    let may_go: HashSet<&ImageKey> = top.into_iter().flat_map(|top| &top.may_go).collect();
    let near = top.into_iter().flat_map(|top| &top.placed);
    for key in near.filter(|(_, in_view)| !in_view).map(|(key, _)| key) {
        if set.contains(key) {
            continue;
        }
        if may_go.contains(key) && not_sized(images, key) {
            break;
        }
        let more = bytes.saturating_add(weigh(key));
        if more > budget {
            break;
        }
        set.insert(key.clone());
        bytes = more;
    }
    set
}

/// Whether `images` has neither an outcome nor a size for `key`: a picture
/// that has not come and was not measured.
fn not_sized(images: &Images, key: &ImageKey) -> bool {
    images.get(key).is_none() && !images.is_evicted(key)
}

/// Whether the pager counts `key` as held, so that it starts no load of
/// it: when `images` has it, and when its pixels were let go of and it is
/// not `protected` or a copy of `copies` holds it ([`by_copy`]).
pub fn held(
    (images, copies): (&Images, &Copies),
    protected: &HashSet<ImageKey>,
    key: &ImageKey,
) -> bool {
    let copied = || by_copy((images, copies), key).is_some();
    images.get(key).is_some() || (images.is_evicted(key) && (!protected.contains(key) || copied()))
}

/// The images of `planned` to load, as [`loading::wanted`] gives them with the
/// rule of [`held`] for `images` and the copies `copies`, `first` first, but
/// without the pictures let go of that are not protected: a load of one of
/// those that is under way stops, as the loads stop what they are not told. A
/// picture that may go (`may_go[at]` for `planned[at]`) and that `images` has
/// no outcome and no size for is measured first ([`Need::Measure`]): it is
/// decoded once it is protected, as one let go of is. `protected` makes the
/// set; it is called only when some picture was let go of or measured, so that
/// otherwise no line is walked.
pub fn wanted(
    planned: &[&ImageKey],
    may_go: &[bool],
    first: &[ImageKey],
    (images, copies): (&Images, &Copies),
    protected: impl FnOnce() -> HashSet<ImageKey>,
) -> Vec<(usize, Need)> {
    let protected = match images.has_evicted() {
        true => protected(),
        false => HashSet::new(),
    };
    let held = |key: &ImageKey| held((images, copies), &protected, key);
    let mut wanted = loading::wanted(planned.iter().copied(), first, held);
    let gone = |key: &ImageKey| images.is_evicted(key) && !protected.contains(key);
    wanted.retain(|&(at, _)| !gone(planned[at]));
    for (at, need) in &mut wanted {
        if *need == Need::Missing && may_go[*at] && !images.is_evicted(planned[*at]) {
            *need = Need::Measure;
        }
    }
    wanted
}

/// What the budget lets go of: the decoded pixels of a picture, or one of
/// its scaled copies.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Gone {
    Pixels(ImageKey),
    Copy(PictureKey),
}

/// The pages of a PDF to draw of `wanted`, the images of `planned` to load, as
/// `ahead` says where the view is: those in view, and then the one below
/// and the one above, as many as `budget` bytes hold beside the pages in
/// view, each reckoned as large as the largest of those. None of a PDF is drawn
/// ahead once a page of it has ended at a limit. The pictures `wanted` holds
/// that are not pages, and the pages held, are as they were. `ahead` is `None`
/// for a document that has no pages.
pub fn drawn_ahead(
    mut wanted: Vec<(usize, Need)>,
    planned: &[&ImageKey],
    ahead: Option<loading::Pages>,
    (images, budget): (&Images, u64),
) -> Vec<(usize, Need)> {
    let Some(pages) = ahead else {
        return wanted;
    };
    let is_page = |key: &ImageKey| matches!(key, ImageKey::Page { .. });
    let limited: HashSet<usize> = (images.iter())
        .filter(|(key, image)| is_page(key) && image.as_ref().is_err_and(ImageError::is_limit))
        .map(|(key, _)| key.document())
        .collect();
    let mut allowed: HashSet<&ImageKey> = pages.in_view.iter().collect();
    let mut bytes = pages.each.saturating_mul(pages.in_view.len() as u64);
    for key in (pages.ahead.iter()).filter(|key| !limited.contains(&key.document())) {
        bytes = bytes.saturating_add(pages.each);
        if bytes > budget {
            break;
        }
        allowed.insert(key);
    }
    wanted.retain(|&(at, need)| {
        need == Need::Kept || !is_page(planned[at]) || allowed.contains(planned[at])
    });
    wanted
}

/// The loaded pictures of PDF pages and of headings that nothing plans, in the
/// documents the plan names: the pages at the widths a page had before, and
/// the headings at the cells of a font size before. They are in no view's
/// note, so [`evictions`] has to be told of them, and lets them go before any
/// other picture. The one that stands in for a page in view is left out: for
/// each page in the view of `top` that has not come, the loaded picture of it
/// nearest in width, which [`loading::old_before`] shows meanwhile. A heading
/// has no stand-in.
pub fn unplanned_pictures<'k>(
    images: &Images,
    planned: impl IntoIterator<Item = &'k ImageKey>,
    top: Option<&Note>,
) -> HashSet<ImageKey> {
    let planned: HashSet<&ImageKey> = planned.into_iter().collect();
    let documents: HashSet<usize> = planned.iter().map(|key| key.document()).collect();
    let loaded: Vec<&ImageKey> = (images.iter())
        .filter(|(key, image)| {
            matches!(key, ImageKey::Page { .. } | ImageKey::Heading { .. }) && image.is_ok()
        })
        .map(|(key, _)| key)
        .collect();
    let missing: Vec<&ImageKey> = (top.into_iter())
        .flat_map(Note::in_view)
        .filter(|key| matches!(key, ImageKey::Page { .. }) && images.get(key).is_none())
        .collect();
    // This runs every round, so the pictures are indexed only when a page in
    // view has not come.
    let pictures = (!missing.is_empty()).then(|| loading::PagePictures::new(images));
    let stands_in: HashSet<&ImageKey> = (pictures.iter())
        .flat_map(|pictures| (missing.iter()).filter_map(|key| Some(pictures.nearest(key)?.0)))
        .collect();
    (loaded.into_iter())
        .filter(|key| documents.contains(&key.document()))
        .filter(|key| !planned.contains(key) && !stands_in.contains(key))
        .cloned()
        .collect()
}

/// What goes so that `images` and the copies hold no more than `budget`
/// bytes together ([`total`]), or as near to it as the protected pictures
/// and the copies a layout holds let it; nothing when they hold no more.
/// `deck` has the notes of the views from the bottom up, the one on top
/// last, `None` for a view that has not had a round on top. The copies that
/// go first are the spare ones of the scale before, those of no view's note
/// and, when reading mode is off, all of them: nothing draws them. Then
/// the `unplanned` pictures ([`unplanned_pictures`]), shown longest ago first.
/// Then what is not [`protected`] goes, one list for the decoded pictures and
/// their spare copies: the pictures of the covered views first, the deepest
/// view's first, then the top's own, unless it has no note yet; each view's
/// shown longest ago first, and among those never shown, the ones its lines
/// did not place first, the last in the documents first, then the farthest
/// from the view. A picture's decoded pixels go before its copies. The spare
/// copies that are left go last. A copy a layout holds is counted and never
/// goes.
pub fn evictions(
    (images, copies, prepared): (&Images, &Copies, u64),
    budget: u64,
    (deck, unplanned): (&[Option<&Note>], &HashSet<ImageKey>),
) -> Vec<Gone> {
    let mut total = total(images, copies, prepared);
    let Some((top, below)) = deck.split_last() else {
        return Vec::new();
    };
    if total <= budget {
        return Vec::new();
    }
    let under = below.last().copied().flatten();
    let return_screen: Vec<ImageKey> = under.into_iter().flat_map(Note::in_view).cloned().collect();
    // The prepared stills are not let go of here, so the pictures have what
    // they leave of the budget.
    let protected = protected(
        (images, copies),
        room(budget, prepared),
        *top,
        &return_screen,
    );
    let spares = Spares::of(images, copies, deck);
    let mut order = Order {
        total: &mut total,
        budget,
        taken: HashSet::new(),
        gone: Vec::new(),
    };
    let noted = spares.noted_all.then_some(&spares.noted);
    let early = |spare: &&Spare| {
        spare.weight.earlier
            || !copies.drawn
            || noted.is_some_and(|noted| !noted.contains(spare.image()))
    };
    order.take((spares.all.iter().filter(early)).map(|spare| spare.candidate(0)));
    // In the store's order, so that a tie does not depend on the set's.
    let unplanned_in_order = (images.iter())
        .map(|(key, _)| key)
        .filter(|key| unplanned.contains(key));
    order.take((unplanned_in_order.enumerate()).map(|(at, key)| {
        candidate(
            Gone::Pixels(key.clone()),
            images.bytes_of(key),
            images.used(key),
            u32::try_from(at).unwrap_or(u32::MAX),
        )
    }));
    for note in below.iter().chain([top]).flatten() {
        let list = (note.last_first().into_iter().enumerate())
            .filter(|(_, key)| !protected.contains(*key));
        let mut candidates = Vec::new();
        for (at, key) in list {
            let tie = u32::try_from(at).unwrap_or(u32::MAX >> 10) << 10;
            if images.get(key).is_some_and(|image| image.is_ok()) {
                candidates.push(candidate(
                    Gone::Pixels(key.clone()),
                    images.bytes_of(key),
                    images.used(key),
                    tie,
                ));
            }
            let own = spares.of_image(key).enumerate();
            candidates.extend(own.map(|(n, spare)| spare.candidate(tie + 1 + n.min(1000) as u32)));
        }
        order.take(candidates.into_iter());
    }
    order.take(spares.all.iter().map(|spare| spare.candidate(0)));
    order.gone
}

/// The share of the budget, as a divisor, that the copies may grow by before
/// a layout is let go of for them.
const GROWTH: u64 = 4;

/// Whether the layout on top, which is to have files laid out again, is to be
/// let go of, so that a new one holds only the copies it draws.
///
/// The rule: past the budget, the copies the layouts hold are at most a quarter
/// of the budget more than what the last new layout held, or than the copies of
/// the protected pictures when those weigh more. A layout laid out again goes on
/// holding the copies of every file it drew, so without this they would grow
/// with each file the reader goes to. And each layout let go of takes at least
/// that quarter of new copies first, so a budget that stays passed does not have
/// the files laid out over and over. `fresh` is the bytes of the copies held
/// when the layout was last made new.
pub fn drops_layout(
    fresh: u64,
    (images, copies, prepared): (&Images, &Copies, u64),
    budget: u64,
    (deck, unplanned): (&[Option<&Note>], &HashSet<ImageKey>),
) -> bool {
    let held = (images, copies, prepared);
    let gone = evictions(held, budget, (deck, unplanned));
    let bytes = |gone: &Gone| match gone {
        Gone::Pixels(key) => images.bytes_of(key),
        Gone::Copy(key) => (copies.weights.iter())
            .find(|weight| weight.key == *key)
            .map_or(0, |weight| weight.bytes),
    };
    let gone: u64 = gone.iter().map(bytes).sum();
    let Some((top, below)) = deck.split_last() else {
        return false;
    };
    if total(images, copies, prepared).saturating_sub(gone) <= budget {
        return false;
    }
    let under = below.last().copied().flatten();
    let return_screen: Vec<ImageKey> = under.into_iter().flat_map(Note::in_view).cloned().collect();
    let room = room(budget, prepared);
    let protected = protected((images, copies), room, *top, &return_screen);
    let needed: u64 = (copies.weights.iter())
        .filter(|copy| copy.in_use && protected.contains(&copy.key.0))
        .map(|copy| copy.bytes)
        .sum();
    in_use_bytes(copies) > fresh.max(needed).saturating_add(budget / GROWTH)
}

/// The bytes of the copies that a layout holds.
pub fn in_use_bytes(copies: &Copies) -> u64 {
    let held = copies.weights.iter().filter(|copy| copy.in_use);
    held.map(|copy| copy.bytes).sum()
}

/// A candidate of [`evictions`], with `near` false: what must go later goes
/// in a later call of [`Order::take`] (a covered view's pictures before the
/// top's, the spare copies that are left last), and [`protected`] pictures are
/// left out of the views' lists, so no call needs the flag.
fn candidate(key: Gone, bytes: u64, used: u64, tie: u32) -> Candidate<Gone> {
    Candidate {
        key,
        bytes,
        used,
        near: false,
        tie,
    }
}

/// The spare copies, in an order that does not depend on the cache's.
struct Spares<'a> {
    all: Vec<Spare<'a>>,
    /// The pictures any view's note names, and whether every view had one.
    noted: HashSet<&'a ImageKey>,
    noted_all: bool,
}

struct Spare<'a> {
    weight: &'a Weight,
    used: u64,
}

impl<'a> Spares<'a> {
    fn of(images: &Images, copies: &'a Copies, deck: &[Option<&'a Note>]) -> Self {
        let mut all: Vec<Spare> = (copies.weights.iter())
            .filter(|weight| !weight.in_use)
            .map(|weight| Spare {
                weight,
                used: images.used(&weight.key.0),
            })
            .collect();
        all.sort_by_key(|spare| {
            (
                spare.image().to_string(),
                spare.weight.key.1,
                spare.weight.key.2,
            )
        });
        let notes = deck.iter().flatten();
        let noted = notes.flat_map(|note| {
            let placed = note.placed.iter().map(|(key, _)| key);
            placed.chain(note.may_go.iter())
        });
        Spares {
            all,
            noted: noted.collect(),
            noted_all: deck.iter().all(Option::is_some),
        }
    }

    /// The spare copies of the picture `key`.
    fn of_image<'s>(&'s self, key: &'s ImageKey) -> impl Iterator<Item = &'s Spare<'a>> {
        self.all.iter().filter(move |spare| spare.image() == key)
    }
}

impl Spare<'_> {
    fn image(&self) -> &ImageKey {
        &self.weight.key.0
    }

    fn candidate(&self, tie: u32) -> Candidate<Gone> {
        candidate(
            Gone::Copy(self.weight.key.clone()),
            self.weight.bytes,
            self.used,
            tie,
        )
    }
}

/// What goes, in the order of the rule, with what the total is then.
struct Order<'a> {
    total: &'a mut u64,
    budget: u64,
    taken: HashSet<Gone>,
    gone: Vec<Gone>,
}

impl Order<'_> {
    /// Takes from `candidates`, those not taken yet, by [`budget::over`],
    /// while the total is over the budget.
    fn take(&mut self, candidates: impl Iterator<Item = Candidate<Gone>>) {
        let candidates: Vec<_> = candidates
            .filter(|c| !self.taken.contains(&c.key))
            .collect();
        let bytes: Vec<(Gone, u64)> = candidates
            .iter()
            .map(|c| (c.key.clone(), c.bytes))
            .collect();
        for key in budget::over(*self.total, self.budget, candidates) {
            let own = bytes
                .iter()
                .find(|(other, _)| *other == key)
                .map_or(0, |(_, b)| *b);
            *self.total = self.total.saturating_sub(own);
            self.taken.insert(key.clone());
            self.gone.push(key);
        }
    }
}

/// Whether a round that ends now would let something go: when `images` and
/// the copies of reading mode, those a layout holds included, and the stills
/// prepared off the loop (as [`total`] counts them), together hold more than
/// `budget` bytes, and either a spare copy would go or the note `top` makes of the view on
/// top has pictures that are not [`protected`], with the return screen
/// `return_screen` kept. As eviction runs when a round starts, a
/// round in which nothing arrives would hold them all as long as it lasts,
/// as the first does when every picture was read before the pager opened;
/// the pager ends such a round. `top` is called only when the store is
/// over the budget, so that otherwise no line is walked.
pub fn lets_go<'k>(
    (images, copies, prepared): (&Images, &Copies, u64),
    budget: u64,
    top: impl FnOnce() -> Note,
    (return_screen, planned): (&[ImageKey], impl IntoIterator<Item = &'k ImageKey>),
) -> bool {
    if total(images, copies, prepared) <= budget {
        return false;
    }
    let under = Note {
        placed: return_screen
            .iter()
            .map(|key| (key.clone(), true))
            .collect(),
        may_go: Vec::new(),
        cut: false,
    };
    let top = top();
    let unplanned = unplanned_pictures(images, planned, Some(&top));
    let deck = [Some(&under), Some(&top)];
    !evictions((images, copies, prepared), budget, (&deck, &unplanned)).is_empty()
}

#[cfg(test)]
mod tests;
