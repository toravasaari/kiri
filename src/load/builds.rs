//! The builds of the frames of animated pictures: a build is a job for each
//! place the picture is shown, and comes as one result or a piece at a time.
//! The work is done by the runner (`Runner::work`, the CPU lane of
//! `lane.rs`); this keeps what is being built and takes what comes.
//!
//! `Builds` keeps which builds are under way, by picture, and what has come
//! of them. A build hands its frames over as its `Delivery` says: all at
//! once as one `Finished` when every job is done, for a terminal that plays
//! the frames itself; or a piece at a time as `Fresh`, with how many frames
//! there are for every place, so that kiri can start playing at the first,
//! and, for a place whose adapter prepares ahead, the slices of each piece's
//! frames (`Prepare` of the adapter contract, chained after the frames by the
//! lane). The work itself is a pure function over owned inputs, `FramesJob`, done
//! through the `Runner`'s `work` on the CPU lane.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};

use crate::images::ImageKey;
use crate::load::lane::{Handed, Task};
use crate::load::runner::Runner;
use crate::present::adapter::{Prepare, Slices};
use crate::typeset::images::build::{FramesJob, Signature};
use crate::typeset::images::size::Placement;

/// How a build hands over its frames.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Delivery {
    /// All at once, in the one [`Finished`], when every job is done: for a
    /// terminal that plays the animation itself and needs all the frames
    /// first.
    Whole,
    /// A piece at a time as each is built ([`Fresh`]), for kiri to play the
    /// frames itself from the first. [`Finished`] then only tells the end,
    /// with no frames: they have been handed over already.
    Pieces,
}

/// The builds under way, by their picture, and what has come of them.
#[derive(Debug)]
pub(super) struct Builds {
    /// The frames being built, by their picture.
    running: HashMap<ImageKey, Building>,
    /// The number of the last build, which tells it from an earlier build
    /// of the same picture.
    next: u64,
    pub(super) sender: Sender<BuildDone>,
    pub(super) receiver: Receiver<BuildDone>,
    /// Builds that came to nothing at once, for [`Builds::poll`].
    nothing: Vec<Finished>,
    /// What came from the jobs and is not yet taken.
    finished: Vec<Finished>,
    fresh: Vec<Fresh>,
    there: Vec<(ImageKey, usize)>,
}

/// The frames of a picture being built: a job for each place it is shown.
#[derive(Debug)]
struct Building {
    id: u64,
    stop: Arc<AtomicBool>,
    delivery: Delivery,
    /// How many of its jobs have not come to an end.
    waiting: usize,
    /// For each place, what its job has made so far.
    places: Vec<Made>,
    failed: bool,
    /// The frames there were for every place when this was last told.
    told: Option<usize>,
}

/// What the job of one place has made.
#[derive(Debug)]
struct Made {
    place: Placement,
    signature: Signature,
    /// The frames there are for the place: those before the job's start,
    /// and those it has made.
    count: usize,
    /// Whether its job has made all its frames.
    whole: bool,
    /// For [`Delivery::Whole`], the frames made.
    frames: Vec<image::RgbaImage>,
}

/// One job of a build that has come.
#[derive(Debug)]
pub(super) struct BuildDone {
    id: u64,
    picture: ImageKey,
    place: Placement,
    handed: Handed,
}

/// The frames of a picture, built, from a [`Delivery::Whole`] build: for
/// each place it is shown, the frames as the images the terminal is sent;
/// or `ok` is false when they could not be built, or would take too much.
/// From a [`Delivery::Pieces`] build it tells the end, and `frames` is
/// empty.
#[derive(Debug)]
pub struct Finished {
    pub picture: ImageKey,
    pub ok: bool,
    pub frames: Vec<(Placement, Vec<image::RgbaImage>)>,
}

/// Frames of a [`Delivery::Pieces`] build that a piece made, for one
/// place: frames `at` and on, in the order they were built.
#[derive(Debug)]
pub struct Fresh {
    pub picture: ImageKey,
    pub place: Placement,
    /// What the frames are made from (`FramesJob::signature`): frames of
    /// another signature are not those that came before.
    pub signature: Signature,
    pub at: usize,
    pub frames: Vec<image::RgbaImage>,
    /// What the adapter prepared of the frames' rows (its `Prepare`), for
    /// as many frames from the first as it wanted: none when it prepares
    /// nothing.
    pub slices: Vec<Slices>,
}

impl Default for Builds {
    fn default() -> Self {
        let (sender, receiver) = mpsc::channel();
        Builds {
            running: HashMap::new(),
            next: 0,
            sender,
            receiver,
            nothing: Vec::new(),
            finished: Vec::new(),
            fresh: Vec::new(),
            there: Vec::new(),
        }
    }
}

impl Builds {
    /// Starts building the frames of `picture`: `jobs` are each the frames
    /// for a place it is shown at, which `runner` has done, handed over as
    /// `delivery` says. A build of it that is under way gives way. Without
    /// jobs, the build comes to nothing at once.
    pub(super) fn start(
        &mut self,
        picture: ImageKey,
        jobs: Vec<(Placement, FramesJob)>,
        delivery: Delivery,
        ahead: &HashMap<Placement, Arc<dyn Prepare>>,
        runner: &mut dyn Runner,
    ) {
        self.cancel(&picture);
        if jobs.is_empty() {
            self.nothing.push(Finished {
                picture,
                ok: false,
                frames: Vec::new(),
            });
            return;
        }
        self.next += 1;
        let (id, stop) = (self.next, Arc::new(AtomicBool::new(false)));
        let places: Vec<Made> = (jobs.iter())
            .map(|(place, job)| Made {
                place: place.clone(),
                // Only what comes a piece at a time is added to frames there
                // are, and so compared; hashing a part's base costs.
                signature: match delivery {
                    Delivery::Pieces => job.signature(),
                    Delivery::Whole => Signature::unsigned(),
                },
                count: job.from(),
                whole: false,
                frames: Vec::new(),
            })
            .collect();
        // What an earlier build of the picture told is not true of this one.
        self.there.retain(|(key, _)| *key != picture);
        // A replay has frames already: it waits for nothing, but tells them.
        let had = match delivery {
            Delivery::Pieces => places
                .iter()
                .map(|made| made.count)
                .min()
                .filter(|n| *n > 0),
            Delivery::Whole => None,
        };
        if let Some(count) = had {
            self.there.push((picture.clone(), count));
        }
        let building = Building {
            id,
            stop: Arc::clone(&stop),
            delivery,
            waiting: jobs.len(),
            places,
            failed: false,
            told: had,
        };
        self.running.insert(picture.clone(), building);
        for (place, job) in jobs {
            // Only what is handed over a piece at a time can carry slices.
            let prepare = ahead.get(&place).filter(|_| delivery == Delivery::Pieces);
            let prepare = prepare.map(Arc::clone);
            let (sender, stop, picture) = (self.sender.clone(), Arc::clone(&stop), picture.clone());
            let hand = {
                let picture = picture.clone();
                move |handed| {
                    let _ = sender.send(BuildDone {
                        id,
                        picture: picture.clone(),
                        place: place.clone(),
                        handed,
                    });
                }
            };
            runner.work(Task::frames(picture, stop, job, prepare, hand));
        }
    }

    /// Stops the build of the frames of `picture`, if one is under way.
    pub(super) fn cancel(&mut self, picture: &ImageKey) {
        if let Some(building) = self.running.remove(picture) {
            building.stop.store(true, Ordering::SeqCst);
        }
    }

    /// Whether the frames of `picture` are being built.
    #[cfg(test)]
    pub(super) fn contains(&self, picture: &ImageKey) -> bool {
        self.running.contains_key(picture)
    }

    /// The builds that are done since the last call, each once; those that
    /// were stopped are left out.
    pub(super) fn poll(&mut self) -> Vec<Finished> {
        self.drain();
        let mut finished = std::mem::take(&mut self.nothing);
        finished.append(&mut self.finished);
        finished
    }

    /// The frames that pieces of [`Delivery::Pieces`] builds made since the
    /// last call, in the order they were built, and for each picture that
    /// one came of how many frames there are now for every place it is
    /// built at.
    pub(super) fn frames(&mut self) -> (Vec<Fresh>, Vec<(ImageKey, usize)>) {
        self.drain();
        (
            std::mem::take(&mut self.fresh),
            std::mem::take(&mut self.there),
        )
    }

    /// Takes what the jobs have sent since the last call.
    fn drain(&mut self) {
        for done in self.receiver.try_iter() {
            let Some(building) = self.running.get_mut(&done.picture) else {
                continue;
            };
            if building.id != done.id {
                continue;
            }
            let delivery = building.delivery;
            let place = (building.places.iter_mut()).find(|made| made.place == done.place);
            let last = !matches!(done.handed, Handed::More(_));
            match (done.handed, place) {
                (Handed::More(handover) | Handed::Last(handover), Some(made)) => {
                    let (frames, slices) = (handover.frames, handover.slices);
                    let at = made.count;
                    made.count += frames.len();
                    made.whole = last;
                    match delivery {
                        Delivery::Whole => made.frames.extend(frames),
                        Delivery::Pieces if frames.is_empty() => {}
                        Delivery::Pieces => self.fresh.push(Fresh {
                            picture: done.picture.clone(),
                            place: done.place,
                            signature: made.signature.clone(),
                            at,
                            frames,
                            slices,
                        }),
                    }
                }
                (Handed::Failed, _) => building.failed = true,
                _ => {}
            }
            if delivery == Delivery::Pieces {
                // How far every place has come, which is what can be shown.
                let all = building.places.iter().map(|made| made.count).min();
                if all.is_some() && all != building.told {
                    building.told = all;
                    self.there.retain(|(picture, _)| *picture != done.picture);
                    self.there.push((done.picture.clone(), all.unwrap_or(0)));
                }
            }
            if last {
                building.waiting -= 1;
            }
            if building.waiting == 0 {
                let building = self.running.remove(&done.picture).expect("a build");
                let frames = (building.places.into_iter())
                    .filter(|made| delivery == Delivery::Whole && made.whole)
                    .map(|made| (made.place, made.frames))
                    .collect();
                self.finished.push(Finished {
                    picture: done.picture,
                    ok: !building.failed,
                    frames,
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::load::loads::Loads;
    use crate::load::testing::Gated;
    use crate::typeset::images::animation::{Animation, Frame, Plays};
    use crate::typeset::images::size::{Placement, Shows, Size};

    fn animation() -> Arc<Animation> {
        let frame = Frame {
            image: image::RgbaImage::new(10, 10),
            gap: Duration::from_millis(100),
        };
        Arc::new(Animation {
            frames: vec![frame; 3],
            plays: Plays::Forever,
            over_budget: false,
        })
    }

    fn job(canvas: (u32, u32)) -> FramesJob {
        FramesJob::Image {
            animation: animation(),
            from: 0,
            canvas,
            at: (0, 0),
            size: (10, 10),
            selected: None,
        }
    }

    fn place(name: &str) -> Placement {
        let size = Size {
            width: 10,
            height: 10,
            columns: 2,
            rows: 1,
        };
        Placement::block(ImageKey::from(name), size, Shows::Image)
    }

    #[test]
    fn a_build_comes_as_the_frames_for_each_place_once_all_are_built() {
        let (mut loads, held) = Loads::held_builds();
        let picture = ImageKey::from("a.gif");
        let jobs = vec![(place("p1"), job((20, 20))), (place("p2"), job((20, 20)))];
        loads.build(picture.clone(), jobs);
        assert!(loads.building(&picture));
        assert_eq!(held.len(), 2);
        assert!(loads.poll_builds().is_empty(), "nothing is built yet");
        held.release();
        let done = loads.poll_builds();
        assert_eq!(done.len(), 1, "one build, though it had two jobs");
        assert!(done[0].ok && done[0].picture == picture);
        assert_eq!(done[0].frames.len(), 2);
        assert!(done[0].frames.iter().all(|(_, frames)| frames.len() == 3));
        assert!(!loads.building(&picture));
        assert!(loads.poll_builds().is_empty(), "told once");
    }

    #[test]
    fn a_build_that_is_stopped_never_comes() {
        let (mut loads, held) = Loads::held_builds();
        let picture = ImageKey::from("a.gif");
        loads.build(picture.clone(), vec![(place("p"), job((20, 20)))]);
        loads.cancel_build(&picture);
        held.release();
        assert!(loads.poll_builds().is_empty());
    }

    #[test]
    fn a_newer_build_of_a_picture_gives_way_to_the_older_one_and_comes_alone() {
        let (mut loads, held) = Loads::held_builds();
        let picture = ImageKey::from("a.gif");
        loads.build(picture.clone(), vec![(place("p"), job((20, 20)))]);
        loads.build(picture.clone(), vec![(place("p"), job((30, 30)))]);
        held.release();
        let done = loads.poll_builds();
        assert_eq!(done.len(), 1);
        assert_eq!(done[0].frames[0].1[0].dimensions(), (30, 30));
    }

    #[test]
    fn frames_that_nobody_waits_for_any_more_are_dropped() {
        let mut loads = Loads::inline_builds();
        let picture = ImageKey::from("a.gif");
        loads.build(picture.clone(), vec![(place("p"), job((20, 20)))]);
        // Built and sent by now; the build is then called off.
        loads.cancel_build(&picture);
        assert!(loads.poll_builds().is_empty());
        assert!(!loads.building(&picture));
    }

    #[test]
    fn a_load_that_holds_its_thread_does_not_delay_a_frame_build() {
        let (mut loads, gated) = (Loads::new(), Gated::default());
        loads.gated(&["slow"], &gated, 0);
        assert_eq!(gated.until(1).len(), 1, "the load holds its thread");
        let picture = ImageKey::from("a.gif");
        loads.build(picture.clone(), vec![(place("p"), job((20, 20)))]);
        // Waits for the frames to come, without a sleep: the lane builds them
        // while the load holds its thread. The result is put back for the poll.
        let came = (loads.builds.receiver)
            .recv_timeout(Duration::from_secs(10))
            .expect("the frames came");
        loads.builds.sender.send(came).unwrap();
        let done = loads.poll_builds();
        let still_loading = !loads.is_empty();
        gated.open.store(true, Ordering::SeqCst);
        assert!(done.len() == 1 && done[0].ok, "{done:?}");
        assert!(still_loading, "the frames came while the load held on");
    }

    /// A job of `frames` frames on `canvas`; at 1000 × 1000 pixels a piece
    /// of it is two frames.
    fn job_of(frames: usize, canvas: (u32, u32), from: usize) -> FramesJob {
        let frame = Frame {
            image: image::RgbaImage::new(10, 10),
            gap: Duration::from_millis(100),
        };
        FramesJob::Image {
            animation: Arc::new(Animation {
                frames: vec![frame; frames],
                plays: Plays::Forever,
                over_budget: false,
            }),
            from,
            canvas,
            at: (0, 0),
            size: (10, 10),
            selected: None,
        }
    }

    fn counts(fresh: &[Fresh]) -> Vec<(usize, usize)> {
        fresh.iter().map(|f| (f.at, f.frames.len())).collect()
    }

    #[test]
    fn a_build_by_pieces_hands_over_each_piece_as_it_is_built_in_order() {
        let (mut loads, held) = Loads::held_builds();
        let picture = ImageKey::from("a.gif");
        let jobs = vec![(place("p"), job_of(5, (1000, 1000), 0))];
        loads.build_as(picture.clone(), jobs, Delivery::Pieces, &HashMap::new());
        let (fresh, there) = loads.poll_frames();
        assert!(fresh.is_empty() && there.is_empty(), "nothing is built yet");
        held.step();
        let (fresh, there) = loads.poll_frames();
        assert_eq!(counts(&fresh), [(0, 2)]);
        assert_eq!(there, [(picture.clone(), 2)]);
        assert!(loads.poll_builds().is_empty(), "not done after one piece");
        assert!(loads.building(&picture));
        held.step();
        let (fresh, there) = loads.poll_frames();
        assert_eq!(counts(&fresh), [(2, 2)]);
        assert_eq!(there, [(picture.clone(), 4)]);
        held.step();
        let (fresh, there) = loads.poll_frames();
        assert_eq!(counts(&fresh), [(4, 1)]);
        assert_eq!(there, [(picture.clone(), 5)]);
        let done = loads.poll_builds();
        assert!(done.len() == 1 && done[0].ok, "{done:?}");
        assert!(done[0].frames.is_empty(), "the frames came as pieces");
        assert!(!loads.building(&picture));
        assert!(loads.poll_frames().0.is_empty(), "told once");
    }

    #[test]
    fn a_build_by_pieces_tells_the_frames_there_are_for_every_place() {
        let (mut loads, held) = Loads::held_builds();
        let picture = ImageKey::from("a.gif");
        // One place builds its five frames in a piece, the other in three.
        let jobs = vec![
            (place("fast"), job_of(5, (100, 100), 0)),
            (place("slow"), job_of(5, (1000, 1000), 0)),
        ];
        loads.build_as(picture.clone(), jobs, Delivery::Pieces, &HashMap::new());
        held.step();
        let (fresh, there) = loads.poll_frames();
        assert_eq!(counts(&fresh), [(0, 5), (0, 2)]);
        assert_eq!(there, [(picture.clone(), 2)], "the slower one counts");
        assert!(loads.poll_builds().is_empty(), "one place is not done");
        held.step();
        let (_, there) = loads.poll_frames();
        assert_eq!(there, [(picture.clone(), 4)]);
        held.step();
        let (_, there) = loads.poll_frames();
        assert_eq!(there, [(picture.clone(), 5)]);
        let done = loads.poll_builds();
        assert!(done.len() == 1 && done[0].ok, "{done:?}");
    }

    #[test]
    fn a_build_by_pieces_that_starts_at_a_frame_builds_only_the_rest() {
        let (mut loads, held) = Loads::held_builds();
        let picture = ImageKey::from("a.gif");
        let jobs = vec![(place("p"), job_of(5, (1000, 1000), 3))];
        loads.build_as(picture.clone(), jobs, Delivery::Pieces, &HashMap::new());
        held.step();
        let (fresh, there) = loads.poll_frames();
        assert_eq!(counts(&fresh), [(3, 2)]);
        assert_eq!(there, [(picture.clone(), 5)]);
        // A replay of all the frames there are builds nothing, and says so.
        let jobs = vec![(place("p"), job_of(5, (1000, 1000), 5))];
        loads.build_as(picture.clone(), jobs, Delivery::Pieces, &HashMap::new());
        held.step();
        let (fresh, there) = loads.poll_frames();
        assert!(fresh.is_empty(), "no frame is built again");
        assert_eq!(there, [(picture.clone(), 5)]);
        let done = loads.poll_builds();
        assert!(
            done.len() == 2 && done.iter().all(|done| done.ok),
            "{done:?}"
        );
    }

    #[test]
    fn a_replay_tells_the_frames_it_has_before_its_first_new_piece_comes() {
        let (mut loads, held) = Loads::held_builds();
        let picture = ImageKey::from("a.gif");
        // Two places, one with 3 frames there, the other with 2.
        let jobs = vec![
            (place("p1"), job_of(5, (1000, 1000), 3)),
            (place("p2"), job_of(5, (1000, 1000), 2)),
        ];
        loads.build_as(picture.clone(), jobs, Delivery::Pieces, &HashMap::new());
        let (fresh, there) = loads.poll_frames();
        assert!(fresh.is_empty(), "nothing is built yet");
        assert_eq!(there, [(picture.clone(), 2)], "what every place has");
        // A build from the first frame has nothing to tell yet, and what an
        // earlier build told is not told again.
        let jobs = vec![(place("p1"), job_of(5, (1000, 1000), 0))];
        loads.build_as(picture.clone(), jobs, Delivery::Pieces, &HashMap::new());
        held.step();
        let (_, there) = loads.poll_frames();
        assert_eq!(there, [(picture, 2)], "the two frames of its first piece");
    }

    #[test]
    fn the_pieces_of_a_build_that_gave_way_do_not_come() {
        let (mut loads, held) = Loads::held_builds();
        let picture = ImageKey::from("a.gif");
        let jobs = vec![(place("p"), job_of(5, (1000, 1000), 0))];
        loads.build_as(picture.clone(), jobs, Delivery::Pieces, &HashMap::new());
        loads.cancel_build(&picture);
        held.step();
        let (fresh, there) = loads.poll_frames();
        assert!(fresh.is_empty() && there.is_empty());
        assert!(loads.poll_builds().is_empty());
    }

    #[test]
    fn a_build_by_pieces_over_the_budget_hands_over_nothing_and_fails() {
        let (mut loads, held) = Loads::held_builds();
        let jobs = vec![(place("p"), job_of(3, (3000, 2000), 0))];
        loads.build_as(
            ImageKey::from("big.gif"),
            jobs,
            Delivery::Pieces,
            &HashMap::new(),
        );
        held.step();
        assert!(loads.poll_frames().0.is_empty());
        let done = loads.poll_builds();
        assert!(done.len() == 1 && !done[0].ok, "{done:?}");
    }

    #[test]
    fn a_build_without_jobs_or_over_the_budget_comes_as_one_that_failed() {
        let (mut loads, held) = Loads::held_builds();
        loads.build(ImageKey::from("none.gif"), Vec::new());
        let done = loads.poll_builds();
        assert!(done.len() == 1 && !done[0].ok && done[0].frames.is_empty());
        let big = job((3000, 2000));
        loads.build(ImageKey::from("big.gif"), vec![(place("p"), big)]);
        held.release();
        let done = loads.poll_builds();
        assert!(done.len() == 1 && !done[0].ok, "{done:?}");
    }

    /// Slices of one byte for each frame, by the number of the call.
    #[derive(Debug, Default)]
    struct Slicing(std::sync::atomic::AtomicU32);

    impl Prepare for Slicing {
        fn prepare(&self, _: &image::RgbaImage, _: usize) -> Option<Slices> {
            use crate::present::adapter::{Identity, Made, Piece, RowSlices};
            let n = self.0.fetch_add(1, Ordering::SeqCst) + 1;
            Some(Slices {
                image: Identity::new(n),
                made: Made::Rows(vec![RowSlices {
                    row: 0,
                    columns: 0..1,
                    background: None,
                    pieces: vec![Piece {
                        offset: 0,
                        bytes: vec![0],
                    }],
                }]),
            })
        }
    }

    fn slicing(place: Placement) -> HashMap<Placement, Arc<dyn Prepare>> {
        HashMap::from([(place, Arc::new(Slicing::default()) as Arc<dyn Prepare>)])
    }

    fn numbers(fresh: &[Fresh]) -> Vec<Vec<u32>> {
        (fresh.iter())
            .map(|f| f.slices.iter().map(|s| s.image.value()).collect())
            .collect()
    }

    #[test]
    fn a_build_by_pieces_hands_over_the_slices_of_a_place_that_prepares_with_its_frames() {
        let (mut loads, held) = Loads::held_builds();
        let picture = ImageKey::from("a.gif");
        let jobs = vec![
            (place("prepared"), job_of(5, (1000, 1000), 0)),
            (place("plain"), job_of(5, (1000, 1000), 0)),
        ];
        let ahead = slicing(place("prepared"));
        loads.build_as(picture.clone(), jobs, Delivery::Pieces, &ahead);
        held.step();
        let (fresh, _) = loads.poll_frames();
        assert_eq!(counts(&fresh), [(0, 2), (0, 2)]);
        assert_eq!(
            numbers(&fresh),
            [vec![1, 2], vec![]],
            "the plain place has none"
        );
        held.step();
        let (fresh, _) = loads.poll_frames();
        assert_eq!(numbers(&fresh), [vec![3, 4], vec![]]);
    }

    #[test]
    fn a_build_that_hands_over_all_at_once_prepares_nothing() {
        let (mut loads, held) = Loads::held_builds();
        let picture = ImageKey::from("a.gif");
        let jobs = vec![(place("p"), job_of(5, (1000, 1000), 0))];
        let ahead = slicing(place("p"));
        loads.build_as(picture.clone(), jobs, Delivery::Whole, &ahead);
        held.release();
        let done = loads.poll_builds();
        assert!(done.len() == 1 && done[0].ok, "{done:?}");
        assert_eq!(done[0].frames[0].1.len(), 5);
        assert!(loads.poll_frames().0.is_empty());
    }

    #[test]
    fn the_slices_of_a_build_that_gave_way_do_not_come() {
        let (mut loads, held) = Loads::held_builds();
        let picture = ImageKey::from("a.gif");
        let jobs = vec![(place("p"), job_of(5, (1000, 1000), 0))];
        let ahead = slicing(place("p"));
        loads.build_as(picture.clone(), jobs, Delivery::Pieces, &ahead);
        held.step();
        loads.cancel_build(&picture);
        let (fresh, there) = loads.poll_frames();
        assert!(fresh.is_empty() && there.is_empty());
    }
}
