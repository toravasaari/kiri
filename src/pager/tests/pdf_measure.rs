//! A measurement and no test: what a large PDF costs the pager in a round.
//! Run it by hand, on a base and on a branch, in the same
//! build profile (a test build is a debug build, so ratios between the two
//! runs are what counts, not the times):
//!
//! ```sh
//! cargo test --lib pdf_measure -- --ignored --nocapture --test-threads 1
//! ```
//!
//! The documents are synthetic: 43, 1000, 10 000 and 100 000 pages of 600
//! by 849 points, A4's ratio, in a window of 80 columns and 24 rows of cells
//! of 10 by 20 pixels, each page a few dozen rows of picture. The worker is
//! left out: a page's job is noted when it starts, and its picture comes
//! with the next read. The terminal's writes are made in memory and not
//! timed apart.
//!
//! For each document it prints the layout's line count, the layouts made, the
//! time of the rounds in which a page's picture had arrived, and the time of
//! a burst of wheel events upwards after `End`.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use super::pdf_ahead::{A4_HEIGHT, COLUMNS, ROWS, drive, number, pages_tall, picture};
use super::*;
use crate::load::testing::Arrival;
use crate::typeset::driver::{layouts_begun, lines_last};

/// The reads that give the pictures of the first pages time to arrive.
const OPENING: usize = 6;
/// The reads after `End` and after the burst's start: pictures arrive.
const SETTLING: usize = 6;
/// The notches of the wheel upwards after `End`.
const BURST: usize = 20;

/// What the pager had done when a read began: the time, the layouts begun
/// and the lines of the layout of the round that ended last.
struct Stamp {
    at: Instant,
    layouts: usize,
    lines: usize,
    /// Whether a picture came with this read.
    arrived: bool,
}

/// One read's work, from its start to the next read's: how long it took
/// (the key's handling, the layout it made, the frame), whether a picture
/// came with it, and what the pager had after it.
struct Read {
    took: Duration,
    arrived: bool,
    layouts: usize,
    lines: usize,
}

/// The reads of a run of `count` pages, and the first read of each part: the
/// opening, `End`, the burst.
struct Run {
    reads: Vec<Read>,
    /// The time from the start to the first read, and the layouts made in it:
    /// the first layout and its frame.
    first: Option<(Duration, usize)>,
    end_at: usize,
    burst_at: usize,
    resize_at: usize,
}

fn run(count: usize) -> Run {
    let document = pages_tall(count, A4_HEIGHT);
    let mut reads: Vec<Vec<u8>> = vec![Vec::new(); OPENING];
    let end_at = reads.len();
    reads.push(b"\x1b[F".to_vec());
    reads.extend(std::iter::repeat_n(Vec::new(), SETTLING));
    let burst_at = reads.len();
    reads.extend(std::iter::repeat_n(wheel_up(5, 3), BURST));
    // A resize makes a new layout, as an arrival does, and where there is no
    // arrival to make one, as when no page is drawn, it is the cost of a
    // round that ends with a new layout.
    let resize_at = reads.len();
    reads.push(Vec::new());
    reads.push(b"q".to_vec());
    let keys: Vec<&[u8]> = reads.iter().map(Vec::as_slice).collect();

    let running: Rc<RefCell<Vec<(usize, Arrival)>>> = Rc::default();
    let stamps: Rc<RefCell<Vec<Stamp>>> = Rc::default();
    let (bring, stamped) = (running.clone(), stamps.clone());
    // The first layout is timed from just before the first round, not
    // from before the rig is built.
    let began: Rc<RefCell<Option<(Instant, usize)>>> = Rc::default();
    let start = began.clone();
    drive(
        &document,
        &keys,
        Some(256_000_000),
        |terminal, runner| {
            // The size is read at each read: the same, but at the resize.
            terminal.sizes = (0..keys.len())
                .map(|read| window(COLUMNS, ROWS + u16::from(read == resize_at)))
                .collect();
            let noted = runner.clone();
            terminal.hook = Some(Box::new(move |_| {
                // The stamp is taken before the pictures come: a read's work
                // ends where the next read starts.
                let mut arrived = false;
                for (key, arrival) in noted.0.borrow_mut().drain(..) {
                    bring.borrow_mut().push((number(&key), arrival));
                }
                for (page, arrival) in bring.borrow_mut().drain(..) {
                    if !arrival.stopped() {
                        arrived = true;
                        arrival.come(picture(page));
                    }
                }
                stamped.borrow_mut().push(Stamp {
                    at: Instant::now(),
                    layouts: layouts_begun(),
                    lines: lines_last(),
                    arrived,
                });
            }));
        },
        move || *start.borrow_mut() = Some((Instant::now(), layouts_begun())),
    );
    let (began, layouts_before) = began.borrow().expect("the first round starts");
    let stamps = stamps.borrow();
    let reads = stamps
        .windows(2)
        .map(|pair| Read {
            took: pair[1].at.duration_since(pair[0].at),
            arrived: pair[0].arrived,
            layouts: pair[1].layouts - pair[0].layouts,
            lines: pair[1].lines,
        })
        .collect();
    let first = stamps
        .first()
        .map(|stamp| (stamp.at - began, stamp.layouts - layouts_before));
    Run {
        reads,
        first,
        end_at,
        burst_at,
        resize_at,
    }
}

fn ms(time: Duration) -> String {
    format!("{:.2} ms", time.as_secs_f64() * 1000.0)
}

/// The count, the mean and the largest of `times`, as text.
fn spread(times: &[Duration]) -> String {
    match times.iter().max() {
        None => "none".into(),
        Some(max) => {
            let mean = times.iter().sum::<Duration>() / times.len() as u32;
            format!("{} reads, mean {}, max {}", times.len(), ms(mean), ms(*max))
        }
    }
}

fn measure(count: usize) {
    let run = run(count);
    let part = |from: usize, to: usize| -> &[Read] {
        let to = to.min(run.reads.len());
        &run.reads[from.min(to)..to]
    };
    let opening = part(0, run.end_at);
    let after_end = part(run.end_at, run.burst_at);
    let burst = part(run.burst_at, run.resize_at);
    let resize = part(run.resize_at, run.resize_at + 1);
    // The first read has the first layout, and the reads after one where a
    // picture came have the layout that the arrival ends the round with.
    let arrivals = |part: &[Read]| -> Vec<Duration> {
        let arrived = part.iter().filter(|read| read.arrived);
        arrived.map(|read| read.took).collect()
    };
    let wheels: Vec<Duration> = (burst.iter())
        .filter(|read| !read.arrived)
        .map(|read| read.took)
        .collect();
    let layouts = |part: &[Read]| part.iter().map(|read| read.layouts).sum::<usize>();
    let lines = |part: &[Read]| part.last().map(|read| read.lines);
    println!("\n{count} pages of 600 x 849 points, window 80 x 24");
    println!(
        "  lines: {:?} after the opening, {:?} after End, {:?} after the burst",
        lines(opening),
        lines(after_end),
        lines(burst)
    );
    println!(
        "  layouts made: {} in the opening, {} from End, {} in the burst",
        layouts(opening),
        layouts(after_end),
        layouts(burst)
    );
    if let Some((took, layouts)) = run.first {
        println!(
            "  the first layout and frame: {}, {layouts} layout(s)",
            ms(took)
        );
    }
    println!(
        "  reads with an arrival, opening: {}",
        spread(&arrivals(opening))
    );
    println!(
        "  reads with an arrival, from End: {}",
        spread(&arrivals(after_end))
    );
    println!(
        "  End and the reads after it: {}",
        spread(&after_end.iter().map(|read| read.took).collect::<Vec<_>>())
    );
    println!(
        "  a burst of {BURST} wheel events up after End, without an arrival: {}",
        spread(&wheels)
    );
    println!("  the same, with an arrival: {}", spread(&arrivals(burst)));
    println!(
        "  the burst in all: {}",
        ms(burst.iter().map(|read| read.took).sum())
    );
    println!(
        "  a resize after the burst, a new layout: {}, {} layout(s), {:?} lines",
        resize.first().map_or("none".into(), |read| ms(read.took)),
        layouts(resize),
        lines(resize)
    );
}

#[test]
#[ignore = "a measurement to run by hand, see the module's comment"]
fn pdf_measure_43_pages__manual() {
    measure(43);
}

#[test]
#[ignore = "a measurement to run by hand, see the module's comment"]
fn pdf_measure_1_000_pages__manual() {
    measure(1000);
}

#[test]
#[ignore = "a measurement to run by hand, see the module's comment"]
fn pdf_measure_10_000_pages__manual() {
    measure(10_000);
}

#[test]
#[ignore = "a measurement to run by hand, see the module's comment"]
fn pdf_measure_100_000_pages__manual() {
    measure(100_000);
}
