use crate::typeset::images::size::LinkFrameBox;
use std::time::Duration;

use image::Rgba;

use super::*;
use crate::typeset::images::animation::{Frame, Plays};

fn animation(frames: usize) -> Arc<Animation> {
    let colours = [[255, 0, 0, 255], [0, 255, 0, 255], [0, 0, 255, 255]];
    let frames = (0..frames)
        .map(|n| Frame {
            image: RgbaImage::from_pixel(10, 10, Rgba(colours[n % 3])),
            gap: Duration::from_millis(100),
        })
        .collect();
    Arc::new(Animation {
        frames,
        plays: Plays::Forever,
        over_budget: false,
    })
}

#[test]
fn a_picture_shown_as_an_image_gets_each_frame_on_its_canvas() {
    let job = FramesJob::Image {
        animation: animation(3),
        from: 0,
        canvas: (40, 40),
        at: (5, 10),
        size: (10, 10),
        selected: None,
    };
    let frames = build(&job, &AtomicBool::new(false)).expect("built");
    assert_eq!(frames.len(), 3);
    assert_eq!(frames[1].dimensions(), (40, 40));
    assert_eq!(frames[1].get_pixel(6, 11).0, [0, 255, 0, 255]);
    assert_eq!(frames[2].get_pixel(6, 11).0, [0, 0, 255, 255]);
    // The canvas round it is clear.
    assert_eq!(frames[1].get_pixel(0, 0).0[3], 0);
}

#[test]
fn a_selected_picture_has_the_frame_round_its_cells_in_each_frame() {
    let job = FramesJob::Image {
        animation: animation(2),
        from: 0,
        canvas: (40, 40),
        at: (0, 0),
        size: (10, 10),
        selected: Some(([255, 255, 0], 0..2, 20)),
    };
    let frames = build(&job, &AtomicBool::new(false)).unwrap();
    for frame in &frames {
        assert_eq!(frame.get_pixel(0, 20).0, [255, 255, 0, 255]);
    }
}

#[test]
fn a_picture_in_a_part_is_laid_on_the_part_without_it_with_a_rectangle_round_it() {
    let base = RgbaImage::from_pixel(60, 60, Rgba([9, 9, 9, 255]));
    let job = FramesJob::Part {
        animation: animation(3),
        from: 0,
        base,
        at: (20, 20),
        size: (10, 10),
        outline: Some(([255, 255, 0], 1)),
    };
    let frames = build(&job, &AtomicBool::new(false)).unwrap();
    assert_eq!(frames.len(), 3);
    assert_eq!(frames[1].get_pixel(25, 25).0, [0, 255, 0, 255]);
    assert_eq!(frames[1].get_pixel(20, 25).0, [255, 255, 0, 255]);
    assert_eq!(frames[1].get_pixel(5, 5).0, [9, 9, 9, 255]);
}

#[test]
fn building_stops_when_asked_and_refuses_what_is_over_the_budget() {
    let job = FramesJob::Image {
        animation: animation(3),
        from: 0,
        canvas: (40, 40),
        at: (0, 0),
        size: (10, 10),
        selected: None,
    };
    assert!(build(&job, &AtomicBool::new(true)).is_none());
    // 64 MiB is 16 million pixels: three frames of 3000 × 2000 are over.
    let big = FramesJob::Image {
        animation: animation(3),
        from: 0,
        canvas: (3000, 2000),
        at: (0, 0),
        size: (10, 10),
        selected: None,
    };
    assert!(build(&big, &AtomicBool::new(false)).is_none());
}

/// A job of `frames` frames on a canvas of 1000 × 1000 pixels, 4 MB a
/// frame: a piece of it is two frames.
fn large(frames: usize) -> FramesJob {
    FramesJob::Image {
        animation: animation(frames),
        from: 0,
        canvas: (1000, 1000),
        at: (5, 10),
        size: (10, 10),
        selected: None,
    }
}

#[test]
fn a_build_goes_a_piece_of_frames_at_a_time_and_gives_the_frames_of_one_go() {
    let job = large(5);
    let stop = AtomicBool::new(false);
    let mut pieces = Build::new(job.clone()).expect("within the budget");
    let Piece::More(mut frames) = pieces.piece(&stop) else {
        panic!("more is left");
    };
    assert_eq!(frames.len(), 2, "a piece is two frames of 4 MB");
    let Piece::More(second) = pieces.piece(&stop) else {
        panic!("more is left");
    };
    frames.extend(second);
    let Piece::Done(last) = pieces.piece(&stop) else {
        panic!("the third piece is the last");
    };
    assert_eq!(last.len(), 1, "a frame is left for it");
    frames.extend(last);
    assert_eq!(frames.len(), 5);
    // The same frames, in the same order, as each drawn by itself.
    for (index, frame_in_pieces) in frames.iter().enumerate() {
        assert_eq!(frame_in_pieces, &frame(&job, index), "frame {index}");
    }
    assert_eq!(Some(frames), build(&job, &stop));
}

#[test]
fn a_frame_larger_than_a_piece_is_a_piece_of_its_own() {
    // 2000 × 2000 pixels is 16 MB a frame, twice a piece.
    let job = FramesJob::Image {
        animation: animation(3),
        from: 0,
        canvas: (2000, 2000),
        at: (0, 0),
        size: (10, 10),
        selected: None,
    };
    let mut pieces = Build::new(job).expect("within the budget");
    let stop = AtomicBool::new(false);
    let Piece::More(frames) = pieces.piece(&stop) else {
        panic!("more is left");
    };
    assert_eq!(frames.len(), 1);
}

#[test]
fn a_build_stopped_between_pieces_makes_no_more_frames() {
    let mut pieces = Build::new(large(5)).expect("within the budget");
    let stop = AtomicBool::new(false);
    assert!(matches!(pieces.piece(&stop), Piece::More(_)));
    stop.store(true, Ordering::SeqCst);
    assert!(matches!(pieces.piece(&stop), Piece::Stopped));
}

#[test]
fn a_build_that_starts_at_a_frame_makes_the_frames_from_there() {
    let job = |from| match large(5) {
        FramesJob::Image {
            animation,
            canvas,
            at,
            size,
            selected,
            ..
        } => FramesJob::Image {
            animation,
            from,
            canvas,
            at,
            size,
            selected,
        },
        FramesJob::Part { .. } => unreachable!(),
    };
    let stop = AtomicBool::new(false);
    let frames = build(&job(3), &stop).expect("built");
    assert_eq!(frames.len(), 2);
    assert_eq!(frames[0], frame(&job(0), 3));
    // From the end, or past it, there is nothing left to build.
    assert_eq!(build(&job(5), &stop), Some(Vec::new()));
    assert_eq!(build(&job(9), &stop), Some(Vec::new()));
}

#[test]
fn the_signature_tells_what_frames_are_made_from_and_not_where_the_build_starts() {
    let job = |from, canvas| FramesJob::Image {
        animation: animation(3),
        from,
        canvas,
        at: (0, 0),
        size: (10, 10),
        selected: None,
    };
    let same = animation(3);
    let with = |from, animation: &Arc<Animation>, size| FramesJob::Image {
        animation: Arc::clone(animation),
        from,
        canvas: (40, 40),
        at: (0, 0),
        size,
        selected: None,
    };
    assert_eq!(
        with(0, &same, (10, 10)).signature(),
        with(2, &same, (10, 10)).signature(),
        "the frame it starts at is not what the frames are made from"
    );
    assert_ne!(
        with(0, &same, (10, 10)).signature(),
        with(0, &same, (12, 10)).signature(),
        "another size"
    );
    assert_ne!(
        job(0, (40, 40)).signature(),
        job(0, (40, 40)).signature(),
        "another animation, though alike: a file read again"
    );
    assert_ne!(job(0, (40, 40)).signature(), job(0, (40, 20)).signature());
    let part = |pixel: u8| FramesJob::Part {
        animation: Arc::clone(&same),
        from: 0,
        base: RgbaImage::from_pixel(20, 20, Rgba([pixel, 0, 0, 255])),
        at: (0, 0),
        size: (10, 10),
        outline: None,
    };
    assert_eq!(part(1).signature(), part(1).signature());
    assert_ne!(
        part(1).signature(),
        part(2).signature(),
        "the page under it"
    );
}

#[test]
fn the_signature_of_a_still_tells_each_thing_it_is_made_from() {
    let picture = Arc::new(RgbaImage::from_pixel(10, 10, Rgba([9, 9, 9, 255])));
    let size = Size {
        width: 10,
        height: 10,
        columns: 2,
        rows: 1,
    };
    let job = StillJob {
        picture: Arc::clone(&picture),
        size,
        at: (0, 0),
        links: Default::default(),
        selected: None,
        cell: (10, 20),
        run: None,
        effort: Effort::DEFAULT,
    };
    assert_eq!(job.signature(), job.clone().signature());
    let changed: [(&str, StillJob); 9] = [
        (
            "size",
            StillJob {
                size: Size { width: 12, ..size },
                ..job.clone()
            },
        ),
        (
            "at",
            StillJob {
                at: (1, 0),
                ..job.clone()
            },
        ),
        (
            "cells",
            StillJob {
                size: Size { rows: 2, ..size },
                ..job.clone()
            },
        ),
        (
            "links",
            StillJob {
                links: [LinkFrameBox {
                    at: (1, 1),
                    size: (4, 4),
                    line: 1,
                    colour: [1, 2, 3],
                }]
                .into(),
                ..job.clone()
            },
        ),
        (
            "selected",
            StillJob {
                selected: Some(([1, 2, 3], 0..1)),
                ..job.clone()
            },
        ),
        (
            "cell",
            StillJob {
                cell: (10, 21),
                ..job.clone()
            },
        ),
        (
            "run",
            StillJob {
                run: Some(1),
                ..job.clone()
            },
        ),
        (
            "effort",
            StillJob {
                effort: Effort::new(6),
                ..job.clone()
            },
        ),
        (
            "picture, though of equal pixels",
            StillJob {
                picture: Arc::new((*picture).clone()),
                ..job.clone()
            },
        ),
    ];
    for (field, other) in changed {
        assert_ne!(job.signature(), other.signature(), "another {field}");
    }
}
