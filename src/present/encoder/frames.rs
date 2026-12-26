//! The frames of an animation that an encoder sends, for an animated image and
//! for a picture that plays in a part of a page of reading mode.
//!
//! The frames are those of an animated image placed as a block or in a line, and
//! of the inset of an animated picture in a part of a page of reading mode, the
//! cells of the part it lies on. A part of a page is sent as a still image; when
//! the reader has started a picture in it, the picture is sent as an inset over
//! the still, the frames of the cells the picture lies on. What a picture shows
//! depends on its state, told by `show_marks`: a play button over the first
//! frame, its frames with no mark, or its last frame with a replay icon.

use std::collections::HashMap;
use std::io::{self, Write};
use std::rc::Rc;
use std::sync::Arc;

use image::{RgbaImage, imageops};

use super::{
    Command, Encoder, Overlays, Pages, Scaled, canvas, cells_of, counted, fit_frame, frame_of,
    held_of, line_width, no_frames, selected_number,
};
use crate::present::adapter::{
    Adapter as _, Cells, Identity, Plan, Play, Prepare, RowPlan, Slices,
};
use crate::present::ledger::{DRIVEN, Held, Ledger};
use crate::typeset::caps::{Capabilities, Playback};
use crate::typeset::images::animation::Animation;
use crate::typeset::images::build::{FramesJob, Signature, framed};
use crate::typeset::images::marks::{self, State};
use crate::typeset::images::size::{Placement, cell_size};
use crate::typeset::images::{ImageKey, Images, ReadingKey, Source};
use crate::typeset::reading::animated::{Pic, Rect};
use crate::typeset::reading::engine::Parts;
use crate::typeset::reading::page::Overlay;

/// The animation that a placement shows and how each of its frames is drawn.
pub(super) struct Frames<'a> {
    pub animation: Arc<Animation>,
    placement: &'a Placement,
    cell: (u16, u16),
    /// The colour round the selected animation.
    outline: Option<[u8; 3]>,
    /// For a part of a page: how to draw it.
    page: Option<Part<'a>>,
}

struct Part<'a> {
    marks: &'a HashMap<ImageKey, State>,
    parts: &'a Rc<Parts>,
    slice: u32,
    overlay: Option<&'a Overlay>,
    pictures: Vec<Pic>,
    /// The number of the picture that plays among those in the part.
    driver: usize,
    /// Where that picture lies in the part: its frames are this much of it.
    rect: Rect,
}

impl<'a> Frames<'a> {
    /// The frames `placement` shows, when it shows an animation: an image
    /// from `images`, or a part of a page with the animated picture `driver`
    /// in it, whose frames play while the others stay on their first.
    pub fn of(
        placement: &'a Placement,
        images: &'a Images,
        (pages, overlays): (&'a Pages, &'a Overlays),
        cell: (u16, u16),
        caps: &Capabilities,
        (driver, marks): (Option<&ImageKey>, &'a HashMap<ImageKey, State>),
    ) -> Option<Self> {
        let outline = frame_of(placement, caps).map(|(rgb, _)| rgb);
        let page = match placement.key.reading() {
            Some(&ReadingKey::Page {
                page,
                slice,
                overlay,
                ..
            }) => {
                let parts = pages.get(&page)?;
                let pictures = parts.animated(images);
                let here = parts.in_part(slice, &pictures);
                let driver = here.iter().position(|(p, _)| Some(&p.key) == driver)?;
                let rect = parts.rect(slice, &here[driver].0, here[driver].1)?;
                let animation = Arc::clone(&here[driver].0.animation);
                let overlay = overlays.get(&(page, overlay)).map(Rc::as_ref);
                let part = Part {
                    marks,
                    parts,
                    slice,
                    overlay,
                    pictures,
                    driver,
                    rect,
                };
                return Some(Self {
                    animation,
                    placement,
                    cell,
                    outline,
                    page: Some(part),
                });
            }
            _ => None,
        };
        let Some(Ok(Source::Animated(animation))) =
            placement.key.image().and_then(|key| images.get(key))
        else {
            return None;
        };
        Some(Self {
            animation: Arc::clone(animation),
            placement,
            cell,
            outline,
            page,
        })
    }

    /// Frame `index`, drawn as the first frame of the placement is.
    pub fn pixels(&self, index: usize) -> RgbaImage {
        let Some(part) = &self.page else {
            let mut pixels = fit_frame(&self.animation, index, self.placement, self.cell);
            if let Some(frame) = frame_of_rgb(self) {
                framed(&mut pixels, self.cell.1, frame);
            }
            return pixels;
        };
        let line = ((u32::from(self.cell.1) + 10) / 20).max(1);
        let outline = self.outline.map(|rgb| (rgb, line));
        // The picture that plays shows its frame and has no mark; the others
        // in the part are as they stand.
        let playing = part
            .pictures_in_part()
            .get(part.driver)
            .map(|pic| pic.key.clone());
        let drawn = |pic: &Pic| match Some(&pic.key) == playing.as_ref() {
            true => (index, None),
            false => static_look(part.marks, pic),
        };
        // The frame goes round the picture that is selected.
        let here = part.parts.in_part(part.slice, &part.pictures);
        let chosen = self.placement.frame.as_ref().and_then(|frame| {
            let picture = frame.picture.as_ref()?;
            here.iter().position(|(pic, _)| &pic.key == picture)
        });
        let outline = (outline.zip(chosen)).map(|((rgb, line), number)| (number, rgb, line));
        let whole =
            (part.parts).draw_frame(part.slice, part.overlay, &part.pictures, &drawn, outline);
        let Rect {
            x,
            y,
            width,
            height,
            ..
        } = part.rect;
        imageops::crop_imm(&whole, x, y, width, height).to_image()
    }
}

/// The frame round a whole image placement, as a placement has it.
fn frame_of_rgb(frames: &Frames) -> Option<([u8; 3], std::ops::Range<u16>)> {
    let frame = frames.placement.frame.as_ref()?;
    Some((frames.outline?, frame.rows.clone()))
}

impl Part<'_> {
    /// The animated pictures in the part, from the top.
    fn pictures_in_part(&self) -> Vec<Pic> {
        (self.parts.in_part(self.slice, &self.pictures).into_iter())
            .map(|(pic, _)| pic)
            .collect()
    }
}

/// The frame of `pic` that stands in a part and the mark over it, by the
/// state it is in; a picture that is in no state shows its first frame.
pub(super) fn static_look(
    states: &HashMap<ImageKey, State>,
    pic: &Pic,
) -> (usize, Option<marks::Mark>) {
    let big = marks::is_big(pic.width, pic.height);
    match states.get(&pic.key) {
        Some(state) => marks::drawn(*state, pic.animation.frames.len(), big),
        None => (0, None),
    }
}

impl Encoder {
    /// What the frames of `picture` are made from, for each placement the
    /// encoder has sent that shows it, as owned data for a thread of its own:
    /// the jobs, each with the placement it is for.
    pub fn frame_jobs(
        &self,
        picture: &ImageKey,
        images: &Images,
        caps: &Capabilities,
    ) -> Vec<(Placement, FramesJob)> {
        let cell = cell_size(caps);
        let mut jobs = Vec::new();
        for placement in self.ledger.still_placements() {
            if !self
                .states_in(placement, images)
                .iter()
                .any(|(key, _)| key == picture)
            {
                continue;
            }
            if let Some(job) = self.frames_job(placement, picture, images, cell, caps) {
                let job = self.resumed(placement, picture, job, caps);
                jobs.push((placement.clone(), job));
            }
        }
        jobs
    }

    /// `job`, which builds the frames of `picture` for `placement`, starting
    /// after the frames already built from the same things, for what kiri
    /// plays itself and takes the frames a piece at a time: a replay then
    /// builds only the frames it lacks. Anything else starts at the first.
    fn resumed(
        &self,
        placement: &Placement,
        picture: &ImageKey,
        job: FramesJob,
        caps: &Capabilities,
    ) -> FramesJob {
        if caps.playback != Playback::Redraw {
            return job.starting_at(0);
        }
        let key = (placement.clone(), picture.clone());
        let same = self.built_from.get(&key) == Some(&job.signature());
        match (same, self.built.get(&key)) {
            (true, Some(built)) => job.starting_at(built.len()),
            _ => job.starting_at(0),
        }
    }

    /// The job that builds the frames of `picture` for `placement`.
    fn frames_job(
        &self,
        placement: &Placement,
        picture: &ImageKey,
        images: &Images,
        cell: (u16, u16),
        caps: &Capabilities,
    ) -> Option<FramesJob> {
        let selected = frame_of(placement, caps);
        match placement.key.reading() {
            Some(&ReadingKey::Page {
                page,
                slice,
                overlay,
                ..
            }) => {
                let parts = self.pages.get(&page)?;
                let overlay = self.overlays.get(&(page, overlay)).map(Rc::as_ref);
                let pictures = parts.animated(images);
                let here = parts.in_part(slice, &pictures);
                let (pic, top) = here.iter().find(|(pic, _)| &pic.key == picture)?;
                // The part as it is with the picture left out, and the frame
                // round the selected picture if that is another.
                let drawn = |other: &Pic| match other.key == *picture {
                    true => (usize::MAX, None),
                    false => static_look(&self.marks, other),
                };
                let chosen = selected_number(placement, &here);
                let this = here.iter().position(|(other, _)| &other.key == picture);
                let line = line_width(cell.1);
                let others = (selected.as_ref().zip(chosen))
                    .filter(|(_, number)| Some(*number) != this)
                    .map(|((rgb, _), number)| (number, *rgb, line));
                // Only where the picture lies: its frames are an inset over
                // the part.
                let rect = parts.rect(slice, pic, *top)?;
                let base = parts.draw_frame(slice, overlay, &pictures, &drawn, others);
                let base = imageops::crop_imm(&base, rect.x, rect.y, rect.width, rect.height);
                // And round this one, in each frame, when it is selected.
                let mine = (selected.as_ref().zip(chosen))
                    .filter(|(_, number)| Some(*number) == this)
                    .map(|((rgb, _), _)| (*rgb, line));
                Some(FramesJob::Part {
                    animation: Arc::clone(&pic.animation),
                    from: 0,
                    base: base.to_image(),
                    at: (
                        pic.x.round() as i64 - i64::from(rect.x),
                        top.round() as i64 - i64::from(rect.y),
                    ),
                    size: (pic.width, pic.height),
                    outline: mine,
                })
            }
            _ => {
                let Some(Ok(Source::Animated(animation))) =
                    placement.key.image().and_then(|key| images.get(key))
                else {
                    return None;
                };
                let size = placement.size;
                Some(FramesJob::Image {
                    animation: Arc::clone(animation),
                    from: 0,
                    canvas: canvas(size, cell),
                    at: (i64::from(placement.at.0), i64::from(placement.at.1)),
                    size: (size.width, size.height),
                    selected: selected.map(|(rgb, rows)| (rgb, rows, cell.1)),
                })
            }
        }
    }

    /// Takes the frames built for `picture` at `placement`, to send them
    /// when the picture plays.
    pub fn install_frames(
        &mut self,
        placement: Placement,
        picture: ImageKey,
        frames: Vec<RgbaImage>,
    ) {
        self.built_from
            .remove(&(placement.clone(), picture.clone()));
        self.built.insert((placement, picture), Rc::new(frames));
    }

    /// Takes frames `at` and on of those built for `picture` at
    /// `placement` from jobs of `signature` (`FramesJob::signature`),
    /// after those taken before: the frames come a piece at a time, and the
    /// animation can play with the first. Frames of other things than the
    /// ones before replace them when they start at the first; otherwise
    /// they are dropped, as ones that come after a gap. Whether they were
    /// taken.
    pub fn append_frames(
        &mut self,
        placement: Placement,
        picture: ImageKey,
        signature: Signature,
        at: usize,
        frames: Vec<RgbaImage>,
    ) -> bool {
        let key = (placement, picture);
        if self.built_from.get(&key) != Some(&signature) {
            if at != 0 {
                return false;
            }
            self.built.remove(&key);
            self.built_from.insert(key.clone(), signature);
            self.forget_prepared(&key);
        }
        // The frames there are stay where they are: they are added to, not
        // copied, as nothing else holds the list.
        let built = Rc::make_mut(self.built.entry(key).or_default());
        if at > built.len() {
            return false;
        }
        built.truncate(at);
        built.extend(frames);
        true
    }

    /// What the adapter makes ahead of the frames that `jobs` build, for
    /// each placement it can: the job carries the rows the placement was last
    /// written with, as plain data, and the thread that builds the frames
    /// slices them (`Adapter::preparing`). A terminal that plays the frames
    /// itself, or whose adapter prepares nothing, has none.
    pub fn preparing(
        &self,
        jobs: &[(Placement, FramesJob)],
        caps: &Capabilities,
    ) -> HashMap<Placement, Arc<dyn Prepare>> {
        let mut preparing = HashMap::new();
        if caps.playback != Playback::Redraw {
            return preparing;
        }
        let cell = cell_size(caps);
        // The cells a placement's frames cover, and the rows of them that
        // were written: those of the picture's own image, or for a part of
        // a page, all the rows of the inset, which the part's colour is
        // under.
        let planned: Vec<_> = jobs
            .iter()
            .filter_map(|(placement, job)| {
                Some((placement, self.rows_planned(placement, job, cell)?))
            })
            .collect();
        // The placements share what the adapter keeps for the picture.
        let share = planned.len();
        for (placement, (cells, rows)) in planned {
            let plan = Plan {
                cells,
                run: self.sending.image_run,
                cell,
                rows,
                share,
            };
            if let Some(prepare) = self.adapter.preparing(plan) {
                preparing.insert(placement.clone(), prepare);
            }
        }
        preparing
    }

    /// The cells that the frames `job` builds for `placement` cover, and the
    /// rows of them to prepare; `None` when nothing was written that tells.
    fn rows_planned(
        &self,
        placement: &Placement,
        job: &FramesJob,
        cell: (u16, u16),
    ) -> Option<(Cells, Vec<RowPlan>)> {
        match job {
            FramesJob::Image { .. } => {
                let rows = self
                    .written
                    .get(placement)
                    .filter(|rows| !rows.is_empty())?;
                let rows = (rows.iter())
                    .map(|(row, (columns, background))| RowPlan {
                        row: *row,
                        columns: columns.clone(),
                        background: *background,
                    })
                    .collect();
                Some((Cells::of(placement.size), rows))
            }
            FramesJob::Part { base, .. } => {
                let background = *self.part_backgrounds.get(placement)?;
                let (width, height) = base.dimensions();
                let columns = u16::try_from(width / u32::from(cell.0.max(1))).ok()?;
                let rows = u16::try_from(height / u32::from(cell.1.max(1))).ok()?;
                let plan = |row| RowPlan {
                    row,
                    columns: 0..columns,
                    background,
                };
                Some((Cells { columns, rows }, (0..rows).map(plan).collect()))
            }
        }
    }

    /// Lets go of the pins of the frames prepared for `key`, a place and a
    /// picture, and forgets them: frames that replace them are not those.
    fn forget_prepared(&mut self, key: &(Placement, ImageKey)) {
        if let Some(pins) = self.prepared.remove(key) {
            self.adapter.unpin(&pins.images[..pins.pinned]);
        }
    }

    /// Takes the slices that were prepared of frames of `picture` at
    /// `placement` (the frames that `Encoder::append_frames` took with
    /// them), for the adapter to write the rows from: they are pinned while
    /// the picture plays.
    pub fn adopt_slices(&mut self, placement: &Placement, picture: &ImageKey, slices: Vec<Slices>) {
        if slices.is_empty() {
            return;
        }
        let key = (placement.clone(), picture.clone());
        let pinned = self.wants_pins(&key);
        let images: Vec<Identity> = slices.iter().map(|slices| slices.image).collect();
        self.adapter.adopt(slices, pinned);
        let pins = self.prepared.entry(key).or_default();
        pins.images.extend(images);
        if pinned {
            pins.pinned = pins.images.len();
        }
    }

    /// Whether the frames prepared for `key`, a place and a picture, are to
    /// be kept: the picture is started, with its frames being built or
    /// playing, and the place is still laid out.
    fn wants_pins(&self, (placement, picture): &(Placement, ImageKey)) -> bool {
        matches!(
            self.marks.get(picture),
            Some(State::Waiting(_) | State::Playing)
        ) && self
            .built
            .contains_key(&(placement.clone(), picture.clone()))
    }

    /// Tells the encoder where each animation is in its life, which decides
    /// what is drawn in its picture.
    pub fn show_marks(&mut self, marks: HashMap<ImageKey, State>) {
        self.marks = marks;
        self.settle_pins();
    }

    /// Pins the prepared frames of the pictures that play, and lets go of
    /// the pins of those that do not: the pins have one owner, the animation
    /// that plays, and go with it when it stops or its picture leaves.
    pub(super) fn settle_pins(&mut self) {
        if self.prepared.is_empty() {
            return;
        }
        let mut prepared = std::mem::take(&mut self.prepared);
        for (key, pins) in &mut prepared {
            let wants = self.wants_pins(key);
            if wants && pins.pinned < pins.images.len() {
                self.adapter.pin(&pins.images[pins.pinned..]);
                pins.pinned = pins.images.len();
            } else if !wants && pins.pinned > 0 {
                self.adapter.unpin(&pins.images[..pins.pinned]);
                pins.pinned = 0;
            }
        }
        // What a place that is gone prepared is not asked for again.
        prepared.retain(|key, _| self.built.contains_key(key));
        self.prepared = prepared;
    }

    /// The id of the image of `picture` with every frame: for a picture
    /// shown as an image, the image; for one in a part of a page, its inset,
    /// the part where `rect` says. Sent to `out` first unless the terminal
    /// holds it as drawn with the states the pictures in the part have now.
    pub(super) fn driven_id(
        &mut self,
        placement: &Placement,
        picture: &ImageKey,
        rect: Option<&Rect>,
        images: &Images,
        caps: &Capabilities,
        out: &mut impl Write,
    ) -> io::Result<Identity> {
        let cell = cell_size(caps);
        let at = (placement.clone(), picture.clone(), DRIVEN);
        let states = self.state_hash(placement, images, &self.marks);
        let current = (self.ledger.frame(&at)).filter(|held| held.serves(cell, states));
        if let Some(id) = current.map(|held| held.id) {
            self.ledger.touch(id);
            return Ok(id);
        }
        let pages = (&self.pages, &self.overlays);
        let frame = frame_of(placement, caps);
        let marks = &self.marks;
        let built = self.built.get(&(placement.clone(), picture.clone()));
        let built = built.map(|frames| frames.as_slice());
        let mut scaled = match rect {
            Some(rect) => {
                let driver = (Some(picture), marks);
                let first = match built.and_then(|built| built.first()) {
                    Some(first) => Some(first.clone()),
                    None => Frames::of(placement, images, pages, cell, caps, driver)
                        .map(|frames| frames.pixels(0)),
                };
                let first = first.ok_or_else(|| no_frames(picture))?;
                Scaled::of_frame(cells_of(rect), first, self.sending.image_run)
            }
            None => Scaled::new(
                placement,
                images,
                pages,
                cell,
                self.sending.image_run,
                frame,
                marks,
            )?,
        };
        let driver = (Some(picture), marks, built);
        scaled.add_frames(
            placement,
            images,
            pages,
            cell,
            (caps, self.sending.image_run),
            driver,
        );
        let held = Held::now(scaled.id, cell, states);
        let old = self.ledger.put_frame(at, held);
        self.ledger
            .weigh(scaled.id, scaled.bytes(held_of(&mut self.adapter)?));
        if let Some(old) = old {
            // An inset whose pixels came out the same, as when only a
            // picture outside it changed, is the one the terminal holds.
            if rect.is_some() && old.id == scaled.id && old.sent {
                return Ok(scaled.id);
            }
            self.let_go(old.id, scaled.id, caps, out)?;
        }
        // An image the last layout placed with the same frames and states,
        // which the terminal still holds as it was: not sent again.
        if self.ledger.take_back(scaled.id, states) {
            return Ok(scaled.id);
        }
        self.sending(&scaled, caps);
        scaled.send(held_of(&mut self.adapter)?, out, self.sending.effort)?;
        if !scaled.later.is_empty() {
            self.fresh.push(picture.clone());
        }
        Ok(scaled.id)
    }

    /// Tells the terminal what to do with the animation `command` names,
    /// for each placement of the image that it holds.
    pub fn control(
        &mut self,
        command: &Command,
        caps: &Capabilities,
        out: &mut impl Write,
    ) -> io::Result<()> {
        // What kiri plays itself needs no word to the terminal.
        if caps.playback == Playback::Redraw {
            return Ok(());
        }
        let (key, controls) = match command {
            // Stopped on the frame it is on, and then back on the first.
            Command::Stop(key) => (key, vec![Play::Stop, Play::Show(1)]),
            Command::Replay(key, plays) => (key, vec![Play::Replay(counted(*plays))]),
            // Asks of the loop, not of the terminal.
            Command::Build(_) | Command::Cancel(_) => return Ok(()),
        };
        // The images that were sent with the picture's frames: a still image
        // has no animation to tell.
        for id in self.ledger.driven(key) {
            for control in &controls {
                held_of(&mut self.adapter)?.control(id, *control, out)?;
            }
        }
        Ok(())
    }

    /// Tells which frame each animation that kiri plays itself shows now:
    /// [`Encoder::id`] gives the id of that frame's image.
    pub fn show_frames(&mut self, frames: HashMap<ImageKey, usize>) {
        self.shown_frames = frames;
    }

    /// The id of frame `index` of `picture`, the animation
    /// `placement` shows, sent to `out` first unless the terminal holds
    /// it. Each frame is a still image of its own: of the cells of the
    /// placement, or for a picture in a part of a page, of those `rect`
    /// says, as its inset.
    pub(super) fn frame_id(
        &mut self,
        placement: &Placement,
        (picture, index): (&ImageKey, usize),
        rect: Option<&Rect>,
        images: &Images,
        caps: &Capabilities,
        out: &mut impl Write,
    ) -> io::Result<Identity> {
        let cell = cell_size(caps);
        let at = (placement.clone(), picture.clone(), index);
        let states = self.state_hash(placement, images, &self.marks);
        let current = (self.ledger.frame(&at)).filter(|held| held.serves(cell, states));
        if let Some(id) = current.map(|held| held.id) {
            self.ledger.touch(id);
            return Ok(id);
        }
        let Some(pixels) = self.frame_pixels(placement, (picture, index), images, caps) else {
            if rect.is_some() {
                return Err(no_frames(picture));
            }
            return self.still_id(placement, images, caps, out);
        };
        let cells = rect.map_or_else(|| Cells::of(placement.size), cells_of);
        let scaled = Scaled::of_frame(cells, pixels, self.sending.image_run);
        let held = Held::now(scaled.id, cell, states);
        self.hold(
            &scaled,
            held,
            |ledger, held| ledger.put_frame(at, held),
            caps,
            out,
        )?;
        Ok(scaled.id)
    }

    /// Has the ledger hold `scaled` as `held`, where `put` puts it, giving
    /// back what was there: that is deleted, and `scaled` sent to `out`
    /// unless the terminal holds it.
    pub(super) fn hold(
        &mut self,
        scaled: &Scaled,
        held: Held,
        put: impl FnOnce(&mut Ledger, Held) -> Option<Held>,
        caps: &Capabilities,
        out: &mut impl Write,
    ) -> io::Result<()> {
        // The same pixels held elsewhere, or where the last layout placed
        // them, are not sent again.
        let sent =
            self.ledger.holds_sent(scaled.id) || self.ledger.take_back(scaled.id, held.states);
        let old = put(&mut self.ledger, held);
        self.ledger
            .weigh(scaled.id, scaled.bytes(held_of(&mut self.adapter)?));
        if let Some(old) = old {
            self.let_go(old.id, scaled.id, caps, out)?;
        }
        if !sent {
            self.send_marked(scaled, caps, out)?;
        }
        Ok(())
    }

    /// The images that were sent with their frames since this was last
    /// asked: the terminal has each stopped on its first frame.
    pub fn take_fresh(&mut self) -> Vec<ImageKey> {
        std::mem::take(&mut self.fresh)
    }
}
