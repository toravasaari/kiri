//! Scales the images a layout shows and sends them through the adapter
//! contract, keeping what the terminal holds of them in the ledger.
//!
//! What the terminal holds is kept in the ledger (`src/present/ledger.rs`).
//! What is sent, deleted, checked and told goes through the held part of the
//! contract (`src/present/adapter.rs`), which kitty's adapter serves; the
//! encoder knows placements and identities. For a terminal that holds no
//! images, `inline.rs` here gives a row's identity and its pixels, and the
//! adapter writes the row.
//!
//! The animations' frames are in `frames.rs`, reading mode's pages and bands
//! in `pages.rs`, the boxes over a page of a PDF in `boxes.rs`,
//! the held terminal's life (delete, answered, lost, send
//! again) in `held.rs`, the scaled picture with its bytes in `scaled.rs`, and
//! the stills prepared off the loop in `stills.rs`.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::{self, Write};
use std::num::NonZeroU32;
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use image::RgbaImage;

use crate::present::adapter::{self, Adapter, Cells, Identity, Inset, Sending};
use crate::present::chosen::Chosen;
use crate::typeset::caps::{Capabilities, Playback};
use crate::typeset::color::Color;
use crate::typeset::images::animation::{Animation, Plays};
use crate::typeset::images::build::{
    Signature, StillJob, frame_links, framed, line_width, on_canvas,
};
use crate::typeset::images::marks::State;
use crate::typeset::images::size::{LinkFrameBox, Placement, Shows, Size, cell_size};
use crate::typeset::images::{ImageKey, Images, PlacedKey, ReadingKey, Source};
use crate::typeset::placements::walk;
use crate::typeset::reading::animated::{Pic, Rect};
use crate::typeset::reading::engine::Parts;
use crate::typeset::reading::page::Overlay;

mod boxes;
mod frames;
mod held;
mod inline;
mod pages;
mod scaled;
mod stills;
use crate::present::ledger::{Held, Kept, Ledger, Moves};
#[cfg(test)]
use crate::typeset::style::ImageRow;
use crate::typeset::style::Line;
use scaled::Scaled;
pub use stills::ReadyStill;

/// What the terminal is told to do with an animation, by its image.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    /// Stop, and go back to the first frame.
    Stop(ImageKey),
    /// Play from the first frame, `plays` times in all.
    Replay(ImageKey, Plays),
    /// Not for the terminal, but for the loop: have the frames of this
    /// picture built.
    Build(ImageKey),
    /// Not for the terminal, but for the loop: the build of this picture's
    /// frames is no longer wanted.
    Cancel(ImageKey),
}

/// The columns and the colour under a row, by the number of the row.
type WrittenRows = BTreeMap<u16, (Range<u16>, Option<[u8; 3]>)>;

/// The frames that the adapter prepared the slices of, in the order they
/// came, and how many of them are pinned.
#[derive(Debug, Default)]
struct Prepared {
    images: Vec<Identity>,
    pinned: usize,
}

/// The placements of the images `lines` show, whole lines and embeds.
fn placements(lines: &[Line]) -> impl Iterator<Item = &Placement> {
    lines
        .iter()
        .flat_map(|line| {
            let embeds = line.spans.iter().filter_map(|span| span.embed.as_ref());
            (line.image.as_ref().map(|image| &image.placement))
                .into_iter()
                .chain(embeds.map(|embed| &embed.placement))
        })
        .map(Rc::as_ref)
}

/// An image a walk over lines came to.
#[derive(Debug)]
pub struct Seen<'a> {
    pub placement: &'a Placement,
    #[cfg(test)]
    pub row: Option<&'a ImageRow>,
    #[cfg(test)]
    pub in_view: bool,
    pub held: Option<Identity>,
}

/// What one area of the window shows, for [`Encoder::near`].
#[derive(Debug)]
pub struct Near<'a> {
    /// The lines of the area's layout that are near the view, which the
    /// budget keeps.
    pub lines: &'a [Line],
    /// The range of `lines` that is in view.
    pub visible: Range<usize>,
    /// The lines the frame draws for the area, painted as they are
    /// written: a part with a highlight is another placement than the same
    /// part without, and only these have it.
    pub drawn: &'a [Line],
}

/// The images the terminal holds, by where and how large they are shown.
/// One encoder can serve one layout after another, as the pager's does,
/// so that an image the terminal holds is not sent again.
#[derive(Debug)]
pub struct Encoder {
    /// What the terminal holds of the images sent.
    ledger: Ledger,
    /// The pages of reading mode whose parts lines show, by their id,
    /// which draw a part when it is sent.
    pages: HashMap<u64, Rc<Parts>>,
    /// What is drawn over parts of those pages, by the hash in their keys.
    overlays: Overlays,
    /// The overlays the frame being drawn has used; those of the frames
    /// before are dropped when it is done.
    drawn: HashSet<(u64, u64)>,
    /// What the encoder sends by: who plays the animated images, the run
    /// that its image ids carry and how hard the pixels are compressed.
    sending: Sending,
    /// The frame each of those animations shows now, by picture.
    shown_frames: HashMap<ImageKey, usize>,
    /// Where each animation is in its life, which decides what is drawn in
    /// its picture.
    marks: HashMap<ImageKey, State>,
    /// The frames of pictures that were built off the loop, by the
    /// placement they are for and the picture.
    built: HashMap<(Placement, ImageKey), Rc<Vec<RgbaImage>>>,
    /// What the frames that came a piece at a time are made from, by the
    /// same key: a job of the same signature goes on from them.
    built_from: HashMap<(Placement, ImageKey), Signature>,
    /// The animated images sent with their frames, which the terminal
    /// holds stopped on the first.
    fresh: Vec<ImageKey>,
    /// The rows of each placement as they were last written for a terminal
    /// that plays by redrawing: the row's columns and the colour under
    /// it, by row. The adapter slices those ahead for the frames.
    written: HashMap<Placement, WrittenRows>,
    /// The colour under the rows of each part of a page as they were last
    /// written, for a terminal that plays by redrawing and draws pixels
    /// itself: the adapter slices a picture's frames over it ahead.
    part_backgrounds: HashMap<Placement, Option<[u8; 3]>>,
    /// The frames the adapter prepared slices of, by place and picture.
    prepared: HashMap<(Placement, ImageKey), Prepared>,
    /// The stills prepared off the loop that wait for a draw, by placement
    /// (`stills.rs`).
    ready: HashMap<Placement, ReadyStill>,
    /// What the share of the stills prepared off the loop keeps (`stills.rs`).
    share: stills::Share,
    /// What the stills prepared off the loop came to for the placements that
    /// wait for them (`stills.rs`).
    waits: stills::Waits,
    /// The pixels of the image scaled last for a terminal that holds no
    /// images, which its adapter asks for when it draws that image's rows.
    last_scaled: Option<(Identity, Rc<RgbaImage>)>,
    /// The pixels of the frames asked this draw for such a terminal, by
    /// identity: a row is written after others were asked, and a frame
    /// drawn on the loop is in no other place.
    drawn_frames: HashMap<Identity, Rc<RgbaImage>>,
    /// The page of a PDF that the boxes over it are cut from, while a frame is
    /// drawn (`boxes.rs`).
    boxed_page: Option<boxes::BoxedPage>,
    /// The most bytes of images the terminal is to hold, if any.
    budget: Option<usize>,
    /// The images of the frame about to be drawn and those near it.
    kept: Kept,
    /// The adapter of the terminal, chosen by its capabilities: what the
    /// images are sent, deleted, checked and told through where it holds
    /// them, and what the writer writes the rows of images through.
    adapter: Chosen,
    /// Whether a picture was drawn by redrawing its cells to the next
    /// frame's image since [`Encoder::take_redrew`] was last called.
    redrew: bool,
}

#[cfg(test)]
impl Default for Encoder {
    /// An encoder that has sent nothing, with the default [`Sending`] and
    /// kitty's adapter.
    fn default() -> Self {
        Self::with_adapter(Sending::default(), Chosen::default())
    }
}

impl Encoder {
    /// An encoder that has sent nothing, and sends by the default
    /// [`Sending`]: no one plays an animation and the image ids are the
    /// same on every run.
    #[cfg(test)]
    pub fn new() -> Self {
        Self::default()
    }

    /// An encoder that has sent nothing, given the half of the profile that
    /// it sends by, with the adapter of the terminal that `caps` tell, made
    /// with the terminal's facts that `sending` carries. Nothing changes
    /// either later: only the pager's loop writes the profile at run time,
    /// and it has no part of it that the encoder reads.
    pub fn with(sending: Sending, caps: &Capabilities) -> Self {
        Self::with_adapter(sending, Chosen::for_terminal(caps, sending))
    }

    /// [`Encoder::with`] for the adapter `adapter`, whose budget is what
    /// the terminal stores, where it says.
    pub(crate) fn with_adapter(sending: Sending, adapter: Chosen) -> Self {
        Self {
            ledger: Ledger::default(),
            pages: HashMap::new(),
            overlays: Overlays::default(),
            drawn: HashSet::new(),
            sending,
            shown_frames: HashMap::new(),
            marks: HashMap::new(),
            built: HashMap::new(),
            built_from: HashMap::new(),
            fresh: Vec::new(),
            written: HashMap::new(),
            part_backgrounds: HashMap::new(),
            prepared: HashMap::new(),
            ready: HashMap::new(),
            share: stills::Share::default(),
            waits: stills::Waits::default(),
            last_scaled: None,
            drawn_frames: HashMap::new(),
            boxed_page: None,
            budget: adapter.facts().stores_at_most,
            kept: Kept::default(),
            adapter,
            redrew: false,
        }
    }

    /// Whether, since it was last asked, a picture that kiri plays by
    /// redrawing its cells was drawn: the row drawn then shows a frame of
    /// an animation by its cells alone, if it is written.
    pub fn take_redrew(&mut self) -> bool {
        std::mem::take(&mut self.redrew)
    }

    /// The pieces the row written last kept back from its cells, as the
    /// adapter's `take_kept` gives them: none for every adapter but sixel's
    /// with the setting on and the placed adapter, which keeps them all.
    pub fn take_kept(&mut self) -> Vec<adapter::Kept> {
        self.adapter.take_kept()
    }

    /// Whether the terminal holds the images it is sent, as its adapter
    /// says.
    pub fn holds_images(&self) -> bool {
        self.adapter.holds_images()
    }

    /// What the adapter of the terminal sends and writes by.
    pub fn facts(&self) -> adapter::Facts {
        self.adapter.facts()
    }

    /// The held part of the adapter, which is sent, deleted, checked and
    /// told through; an error where the terminal holds no images, which no
    /// path that sends reaches.
    pub fn held_part(&mut self) -> io::Result<&mut dyn adapter::Held> {
        held_of(&mut self.adapter)
    }

    /// What the encoder sends by.
    pub fn sends_by(&self) -> &Sending {
        &self.sending
    }

    /// Sets the most bytes of images the terminal is to hold, as sent, or
    /// none; never more than the terminal stores, where the adapter says
    /// ([`Facts::stores_at_most`](adapter::Facts::stores_at_most)). The
    /// budget is soft: [`Encoder::delete_unused`] lets go of images past it
    /// that the frame does not draw, so a screen that is over it alone
    /// stays.
    pub fn set_budget(&mut self, bytes: Option<usize>) {
        let stores = self.adapter.facts().stores_at_most;
        self.budget = match (bytes, stores) {
            (Some(bytes), Some(stores)) => Some(bytes.min(stores)),
            (bytes, stores) => bytes.or(stores),
        };
    }

    /// The budget set by [`Encoder::set_budget`].
    #[cfg(test)]
    pub(crate) fn budget(&self) -> Option<usize> {
        self.budget
    }

    /// Tells which images the frame about to be drawn shows and which are
    /// near them, for the `areas` of the window; the budget keeps these
    /// ([`Encoder::set_budget`]). The marks serve the next
    /// [`Encoder::delete_unused`] only.
    pub fn near(&mut self, areas: &[Near<'_>], _images: &Images) {
        // Without a budget nothing is let go, so nothing needs marking. Under
        // it the marks are made all the same: the frame's own sends are
        // weighed after this, before the delete, and may take it over.
        if self.budget.is_none() {
            return;
        }
        let mut kept = Kept::default();
        let ids = |lines: &[Line], visible: Range<usize>, into: &mut HashSet<Identity>| {
            for seen in self.placed(lines, visible) {
                // Whatever the terminal may hold for it, sent or not, frames
                // included.
                into.extend(self.ledger.ids_of(seen.placement));
            }
        };
        for area in areas {
            ids(area.lines, area.visible.clone(), &mut kept.near);
            ids(area.drawn, 0..area.drawn.len(), &mut kept.view);
        }
        self.kept = kept;
    }

    /// The id of the image `placement` shows, from `images`, on a terminal
    /// with `caps`: sent to `out` first unless the terminal holds it. An
    /// image sent for `placement` before, which the pixels no longer
    /// give, is deleted: at once, but inside tmux later, when kitty has
    /// answered the check of the new one. For a part of a page with a
    /// picture that plays, the part under the picture's inset, which
    /// [`Encoder::part_id`] gives too. A terminal that holds no images is
    /// sent nothing: its adapter draws the pixels of each row itself.
    pub fn id(
        &mut self,
        placement: &Placement,
        images: &Images,
        caps: &Capabilities,
        out: &mut impl Write,
    ) -> io::Result<Identity> {
        Ok(self.part_id(placement, images, caps, out)?.0)
    }

    /// [`Encoder::id`] for a row of an image shown as a block: the id of
    /// what the cells show, and for a part of a page with a picture that
    /// plays, the inset of that picture, which goes over the cells it lies on.
    pub fn part_id(
        &mut self,
        placement: &Placement,
        images: &Images,
        caps: &Capabilities,
        out: &mut impl Write,
    ) -> io::Result<(Identity, Option<Inset>)> {
        // A terminal that holds no images is sent nothing: the adapter draws
        // the pixels.
        if !self.adapter.holds_images() {
            return self.inline_part_id(placement, images, caps);
        }
        // A picture that plays is shown as its frames: those of the image the
        // terminal plays, sent when the reader starts it and not before, or,
        // for what kiri plays, the image of the current frame. One that is
        // stopped or has ended is a still image with its mark.
        let playing = self.playing_now(placement, images);
        let page = placement.key.is_page();
        match (playing, caps.playback) {
            // In a part of a page the picture is an image of its own, the
            // size of the cells it lies on, over the part, which stands as it
            // would with the picture stopped.
            (Some((picture, index)), Playback::Redraw | Playback::Terminal) if page => {
                let id = self.still_id(placement, images, caps, out)?;
                let Some(rect) = self.rect_of(placement, &picture, images) else {
                    return Ok((id, None));
                };
                let inset = match caps.playback {
                    Playback::Redraw => {
                        self.redrew = true;
                        self.frame_id(placement, (&picture, index), Some(&rect), images, caps, out)?
                    }
                    _ => self.driven_id(placement, &picture, Some(&rect), images, caps, out)?,
                };
                Ok((id, Some(inset_at(inset, rect.columns, rect.rows))))
            }
            (Some((picture, index)), Playback::Redraw) => {
                self.redrew = true;
                let id = self.frame_id(placement, (&picture, index), None, images, caps, out)?;
                Ok((id, None))
            }
            (Some((picture, _)), Playback::Terminal) => {
                let id = self.driven_id(placement, &picture, None, images, caps, out)?;
                Ok((id, None))
            }
            _ => Ok((self.still_id(placement, images, caps, out)?, None)),
        }
    }

    /// Where `picture` lies in the part of a page `placement` shows, spread
    /// out to whole cells; `None` when nothing of it is drawn there.
    fn rect_of(&self, placement: &Placement, picture: &ImageKey, images: &Images) -> Option<Rect> {
        let Some(&ReadingKey::Page { page, slice, .. }) = placement.key.reading() else {
            return None;
        };
        let parts = self.pages.get(&page)?;
        let pictures = parts.animated(images);
        let here = parts.in_part(slice, &pictures);
        let (pic, top) = here.iter().find(|(pic, _)| &pic.key == picture)?;
        parts.rect(slice, pic, *top)
    }

    /// The states the pictures are drawn in under the inset of a picture
    /// that plays, in a part of a page: as they are, with the one that
    /// plays as though it were stopped, its play button hidden by the
    /// inset. A part that stops is then the part the terminal already holds.
    fn still_marks(&self, placement: &Placement) -> HashMap<ImageKey, State> {
        still_marks_of(&self.marks, placement)
    }

    /// The animated pictures `placement` shows with their states: the
    /// picture itself, or those in a part of a page.
    fn states_in(&self, placement: &Placement, images: &Images) -> Vec<(ImageKey, State)> {
        self.states_with(placement, images, &self.marks)
    }

    /// [`Encoder::states_in`] with the states `marks`.
    fn states_with(
        &self,
        placement: &Placement,
        images: &Images,
        marks: &HashMap<ImageKey, State>,
    ) -> Vec<(ImageKey, State)> {
        if marks.is_empty() || placement.shows != Shows::Image {
            return Vec::new();
        }
        let keys = match &placement.key {
            PlacedKey::Reading(ReadingKey::Page { page, slice, .. }) => {
                let Some(parts) = self.pages.get(page) else {
                    return Vec::new();
                };
                let pictures = parts.animated(images);
                let here = parts.in_part(*slice, &pictures);
                here.into_iter().map(|(pic, _)| pic.key).collect()
            }
            PlacedKey::Reading(ReadingKey::Band { .. }) => Vec::new(),
            PlacedKey::Image(key) => vec![key.copy(placement.copy)],
        };
        (keys.into_iter())
            .filter_map(|key| Some((key.clone(), *marks.get(&key)?)))
            .collect()
    }

    /// The states `marks` of the animated pictures `placement` shows,
    /// hashed: the pixels are other pixels when they change.
    fn state_hash(
        &self,
        placement: &Placement,
        images: &Images,
        marks: &HashMap<ImageKey, State>,
    ) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        self.states_with(placement, images, marks).hash(&mut hasher);
        hasher.finish()
    }

    /// [`Encoder::id`] for what shows as one image.
    fn still_id(
        &mut self,
        placement: &Placement,
        images: &Images,
        caps: &Capabilities,
        out: &mut impl Write,
    ) -> io::Result<Identity> {
        let cell = cell_size(caps);
        let marks = self.still_marks(placement);
        let states = self.state_hash(placement, images, &marks);
        if let Some(id) = self.held_with(placement, cell, states) {
            self.ledger.touch(id);
            return Ok(id);
        }
        // A still prepared off the loop is sent as it is; any other is made
        // here.
        let scaled = match self.take_prepared(placement, images, caps) {
            Some(scaled) => scaled,
            None => Scaled::new(
                placement,
                images,
                (&self.pages, &self.overlays),
                cell,
                self.sending.image_run,
                frame_of(placement, caps),
                &marks,
            )?
            .prepared(
                self.adapter.preparing_still().as_deref(),
                self.sending.effort,
            )?,
        };
        let held = Held::now(scaled.id, cell, states);
        // The same pixels under another placement are held, or under one the
        // last layout placed, which the terminal still holds: not sent again.
        // Asked before `put_still` holds the new still as sent.
        let sent = self.ledger.holds_sent(scaled.id) || self.ledger.take_back(scaled.id, states);
        let old = self.ledger.put_still(placement.clone(), held);
        self.ledger
            .weigh(scaled.id, scaled.bytes(held_of(&mut self.adapter)?));
        self.terminal_holds(placement, scaled.id);
        if let Some(old) = old {
            if old.id == scaled.id && old.sent {
                return Ok(scaled.id);
            }
            self.let_go(old.id, scaled.id, caps, out)?;
        }
        if !sent {
            self.send_marked(&scaled, caps, out)?;
        }
        Ok(scaled.id)
    }

    /// The bytes the terminal holds for the images this has sent, as sent.
    #[cfg(test)]
    pub fn image_bytes(&self) -> usize {
        self.ledger.bytes()
    }

    /// The image the terminal holds for `placement`, if any, without
    /// drawing it: the id of a still that is sent and is of the pixels as
    /// they are now.
    pub fn held(
        &self,
        placement: &Placement,
        images: &Images,
        caps: &Capabilities,
    ) -> Option<Identity> {
        let cell = cell_size(caps);
        let marks = self.still_marks(placement);
        let states = self.state_hash(placement, images, &marks);
        self.held_with(placement, cell, states)
    }

    /// [`Encoder::held`] for the `cell` and `states` worked out.
    fn held_with(&self, placement: &Placement, cell: (u16, u16), states: u64) -> Option<Identity> {
        (self.ledger.still(placement))
            .filter(|held| held.serves(cell, states))
            .map(|held| held.id)
    }

    /// Walks the `lines`, of which the range `visible` is on the screen,
    /// and gives each image placed once, those in view first and then
    /// those near it, the nearest first, each with the id the terminal
    /// holds for it, if any. A line outside `lines` is not asked about. A
    /// part of a page spans many lines, so repeats are dropped; it is in
    /// view when any of its lines is.
    pub fn walk<'a>(
        &self,
        lines: &'a [Line],
        visible: Range<usize>,
        images: &Images,
        caps: &Capabilities,
    ) -> Vec<Seen<'a>> {
        (self.placed(lines, visible).into_iter())
            .map(|mut seen| {
                seen.held = self.held(seen.placement, images, caps);
                seen
            })
            .collect()
    }

    /// [`Encoder::walk`] without the ids held: each image placed once, in
    /// view first and then the nearest first, with `held` left empty.
    fn placed<'a>(&self, lines: &'a [Line], visible: Range<usize>) -> Vec<Seen<'a>> {
        (walk(lines, visible).into_iter())
            .map(|placed| Seen {
                placement: placed.placement,
                #[cfg(test)]
                row: placed.row,
                #[cfg(test)]
                in_view: placed.in_view(),
                held: None,
            })
            .collect()
    }

    /// Asks the terminal at `now` whether it still holds the images shown by the
    /// `lines` that are on the screen, each once: those the ledger has as
    /// sent, which the terminal answers as [`Held::read_answer`] reads.
    /// One not sent is skipped: the next draw sends it.
    ///
    /// [`Held::read_answer`]: crate::present::adapter::Held::read_answer
    pub fn check_view(
        &mut self,
        lines: &[Line],
        images: &Images,
        caps: &Capabilities,
        now: Instant,
        out: &mut impl Write,
    ) -> io::Result<()> {
        for (id, cells) in self.in_view(lines, images, caps) {
            self.check(id, cells, now, out)?;
        }
        Ok(())
    }

    /// The images shown by the `lines`, which are on the screen, that the
    /// ledger has as sent, each once, with their cells.
    fn in_view(
        &self,
        lines: &[Line],
        images: &Images,
        caps: &Capabilities,
    ) -> Vec<(Identity, Cells)> {
        let mut view: Vec<(Identity, Cells)> = Vec::new();
        for seen in self.walk(lines, 0..lines.len(), images, caps) {
            if let Some(id) = seen.held
                && !view.iter().any(|&(other, _)| other == id)
            {
                view.push((id, Cells::of(seen.placement.size)));
            }
        }
        view
    }

    /// Deletes `old`, which `new` replaced in the ledger, unless they are
    /// one or something else holds `old`: at once, or through tmux once
    /// kitty has answered the check of `new`.
    fn let_go(
        &mut self,
        old: Identity,
        new: Identity,
        caps: &Capabilities,
        out: &mut impl Write,
    ) -> io::Result<()> {
        // The old id is known to be stale only now that the image has been
        // scaled again.
        if old == new || self.ledger.holds(old) {
            return Ok(());
        }
        if caps.carrier.wraps_graphics {
            // tmux passes a delete on at once but draws the cells of this
            // frame only after it: until then they would show the image
            // deleted, which is nothing. It goes once kitty has answered
            // the check of the new one.
            self.ledger.replace(old, new);
        } else if let Err(error) = held_of(&mut self.adapter)?.delete(old, out) {
            // At once, not queued as `keep` does. The old id is out of the
            // ledger by now: a delete that fails is put back to be tried
            // again.
            self.ledger.unuse(&[old]);
            return Err(error);
        } else {
            self.ledger.forget(old);
            self.waits.deleted(old);
        }
        Ok(())
    }

    /// Keeps only the images `lines` place on a terminal with `caps`, as
    /// the lines of a new layout do: the others are deleted by the next
    /// [`Encoder::delete_unused`]. An image is placed by a line whether
    /// or not the line is in view.
    #[cfg(test)]
    pub fn keep(&mut self, lines: &[Line], caps: &Capabilities) {
        self.keep_views(lines, &[], caps);
    }

    /// As `Encoder::keep` for the lines `top` of the layout shown, and
    /// the images that the lines `below` place, of the layouts of views it
    /// covers, are held as well: the terminal keeps them, so that they are
    /// not sent again when the view is back. What is built or drawn for a
    /// layout only, the frames and the pages, is kept for `top`'s images
    /// alone.
    pub fn keep_views(&mut self, top: &[Line], below: &[&[Line]], caps: &Capabilities) {
        let cell = cell_size(caps);
        let placed: HashSet<&Placement> = placements(top).collect();
        let bands: HashSet<u16> = (top.iter())
            .filter_map(|line| line.loading.as_ref()?.band.as_ref())
            .map(|band| band.columns)
            .collect();
        let pages: HashSet<u64> = (placed.iter())
            .filter_map(|placement| placement.key.reading().map(ReadingKey::page))
            .collect();
        self.pages.retain(|page, _| pages.contains(page));
        // The terminal holds the images of the layouts below too.
        let mut held = placed.clone();
        held.extend(below.iter().flat_map(|lines| placements(lines)));
        // What was built or written for a part of a page laid out again is
        // its part's on the new page.
        let moves = Moves::new(&held);
        moves.carry_pictures(&mut self.built);
        moves.carry_pictures(&mut self.built_from);
        moves.carry_pictures(&mut self.prepared);
        moves.carry_placed(&mut self.written);
        moves.carry_placed(&mut self.part_backgrounds);
        self.built
            .retain(|(placement, _), _| placed.contains(placement));
        self.built_from
            .retain(|(placement, _), _| placed.contains(placement));
        self.written
            .retain(|placement, _| placed.contains(placement));
        self.part_backgrounds
            .retain(|placement, _| placed.contains(placement));
        self.ready.retain(|placement, _| placed.contains(placement));
        self.settle_pins();
        self.ledger.keep(&moves, &bands, cell);
    }

    /// A new frame starts: only the overlays the last one drew are kept,
    /// as the parts it showed are drawn anew from them. The images let go
    /// of are deleted when it has been drawn, by [`Encoder::delete_unused`].
    pub fn start_frame(&mut self) {
        self.ledger.tick();
        self.waits.start_frame();
        self.drawn_frames.clear();
        self.boxed_page = None;
        let drawn = std::mem::take(&mut self.drawn);
        self.overlays.retain(|hash, _| drawn.contains(hash));
    }
}

/// The number, among the pictures `here` in a part, of the one that the
/// frame of `placement` goes round.
fn selected_number(placement: &Placement, here: &[(Pic, f32)]) -> Option<usize> {
    let picture = placement.frame.as_ref()?.picture.as_ref()?;
    here.iter().position(|(pic, _)| &pic.key == picture)
}

/// The pages of reading mode, by their id, and what is drawn over parts of
/// them, by the hash in their keys.
type Pages = HashMap<u64, Rc<Parts>>;
type Overlays = HashMap<(u64, u64), Rc<Overlay>>;

/// The held part of `adapter`, or the error of a terminal that holds no
/// images.
fn held_of(adapter: &mut Chosen) -> io::Result<&mut dyn adapter::Held> {
    adapter
        .held()
        .ok_or_else(|| io::Error::new(io::ErrorKind::Unsupported, "the terminal holds no images"))
}

/// How many times an image is sent again at most for being lost.
pub use crate::present::ledger::AGAIN;

/// What a band's id is made from besides its size: it is the same image
/// whatever step of its light part it shows.
const BAND: &[u8] = b"kiri: the band of an image that is loading";

/// The colour of the frame `placement` has, as RGB where the terminal's
/// palette tells it.
fn frame_of(placement: &Placement, caps: &Capabilities) -> Option<([u8; 3], Range<u16>)> {
    let frame = placement.frame.as_ref()?;
    let Color::Rgb(red, green, blue) = frame.color.rgb_or_xterm(&caps.palette) else {
        unreachable!("a colour that is RGB or else xterm's is RGB");
    };
    Some(([red, green, blue], frame.rows.clone()))
}

/// The pixels of the cells of `size`, each of `cell` pixels.
fn canvas(size: Size, cell: (u16, u16)) -> (u32, u32) {
    (
        u32::from(size.columns) * u32::from(cell.0),
        u32::from(size.rows) * u32::from(cell.1),
    )
}

/// Frame `index` of `animation` laid out on the canvas of `placement` as
/// [`fit`] lays out a still image.
fn fit_frame(
    animation: &Animation,
    index: usize,
    placement: &Placement,
    cell: (u16, u16),
) -> RgbaImage {
    let image = animation.render(index, placement.size.width, placement.size.height);
    let at = placement.at;
    on_canvas(
        &image,
        canvas(placement.size, cell),
        (i64::from(at.0), i64::from(at.1)),
    )
}

/// [`Encoder::still_marks`] for the states `marks`, which a closure that
/// borrows only the encoder's fields can work out too.
fn still_marks_of(
    marks: &HashMap<ImageKey, State>,
    placement: &Placement,
) -> HashMap<ImageKey, State> {
    // `Playing` implies playback `Terminal` or `Redraw`.
    let page = placement.key.is_page();
    (marks.iter())
        .map(|(key, state)| match (page, state) {
            (true, State::Playing) => (key.clone(), State::Stopped),
            _ => (key.clone(), *state),
        })
        .collect()
}

/// The cells of `rect`, as the terminal is told them.
fn cells_of(rect: &Rect) -> Cells {
    Cells {
        columns: rect.columns.end - rect.columns.start,
        rows: rect.rows.end - rect.rows.start,
    }
}

/// The image `image` as an inset over the cells of `columns` and `rows`.
fn inset_at(image: Identity, columns: Range<u16>, rows: Range<u16>) -> Inset {
    Inset {
        image,
        columns,
        rows,
    }
}

/// The error of a picture whose frames cannot be drawn.
fn no_frames(picture: &ImageKey) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidInput,
        format!("no frames for picture {picture}"),
    )
}

/// The plays that the terminal is told, as a number: `None` without end.
/// `Plays::Times` is at least one; a zero would be played without end, as
/// it always was.
fn counted(plays: Plays) -> Option<NonZeroU32> {
    match plays {
        Plays::Forever => None,
        Plays::Times(times) => NonZeroU32::new(times),
    }
}

/// `source` drawn at `size` and placed at `at` pixels from the top left of
/// the cells it covers, the rest transparent; what lies outside them is cut
/// off. The terminal then shows it pixel for pixel
/// when the cells are `cell` pixels, and scales it as a whole when they are
/// not.
fn fit(source: &Source, size: Size, at: (i32, i32), cell: (u16, u16)) -> RgbaImage {
    lay(source, size, (i64::from(at.0), i64::from(at.1)), cell)
}

/// [`fit`] with `at` in the wide type the lane's jobs keep it in.
fn lay(source: &Source, size: Size, at: (i64, i64), cell: (u16, u16)) -> RgbaImage {
    let image = source.render(size.width, size.height);
    on_canvas(&image, canvas(size, cell), at)
}

/// A still's picture as it is sent: `pixels`, laid on the canvas of its
/// cells, with the frames `links` of a PDF page's links on it and, when there
/// is one, the selection frame `frame` round it, in cells `cell_height` pixels
/// high.
fn as_sent(
    mut pixels: RgbaImage,
    cell_height: u16,
    links: &[LinkFrameBox],
    frame: Option<([u8; 3], Range<u16>)>,
) -> RgbaImage {
    frame_links(&mut pixels, links);
    if let Some(frame) = frame {
        framed(&mut pixels, cell_height, frame);
    }
    pixels
}

/// What a still's pixels come to when they are done: [`as_sent`], and the
/// identity they are sent under, from `run` too. The loop ends
/// [`Scaled::new`] with it, and [`still`] makes the lane's stills with it.
fn seal(
    pixels: RgbaImage,
    size: Size,
    cell: (u16, u16),
    links: &[LinkFrameBox],
    frame: Option<([u8; 3], Range<u16>)>,
    run: Option<u64>,
) -> (RgbaImage, Identity) {
    let pixels = as_sent(pixels, cell.1, links, frame);
    let cells = Cells::of(size);
    let (width, height) = pixels.dimensions();
    // The terminal scales an image whose pixels are not its cells'.
    debug_assert_eq!(
        (width, height),
        canvas(size, cell),
        "the pixels are not their {}×{} cells",
        cells.columns,
        cells.rows,
    );
    let id = Identity::of(pixels.as_raw(), width, height, cells, run);
    (pixels, id)
}

/// The pixels and the identity of the raster still `job` lists: the picture
/// laid on the canvas of its cells as [`fit`] does it, framed when selected.
/// `None` when `stop` is set once the picture is laid, before the frame and
/// the hash.
pub(crate) fn still(job: &StillJob, stop: &AtomicBool) -> Option<(RgbaImage, Identity)> {
    let source = Source::Raster(Arc::clone(&job.picture));
    let pixels = lay(&source, job.size, job.at, job.cell);
    if stop.load(Ordering::SeqCst) {
        return None;
    }
    Some(seal(
        pixels,
        job.size,
        job.cell,
        &job.links,
        job.selected.clone(),
        job.run,
    ))
}

#[cfg(test)]
pub(crate) mod tests;
