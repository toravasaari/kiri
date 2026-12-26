//! The rule of the kept links over many orders of events: a page with a
//! picture, or with a stand-in of one, has its links, however small the limit.

use std::collections::{HashMap, HashSet};

use image::RgbaImage;
use proptest::prelude::*;

use super::*;
use crate::typeset::images::page_links::{LinkTarget, Piece};

#[derive(Debug, Clone, Copy)]
enum Event {
    /// The page comes drawn at a width, with its links before its picture.
    Draw(usize, usize, u32, usize),
    /// The budget lets go of a picture.
    Evict(usize, usize, u32),
    /// A picture at a width nothing plans is forgotten.
    Remove(usize, usize, u32),
    /// The picture of another width stands in for the page at this one.
    Stand(usize, usize, u32),
    Unstand(usize, usize, u32),
    /// The documents but one are set aside and put back.
    Aside(usize),
    Forget(usize),
}

fn event() -> impl Strategy<Value = Event> {
    let page = || (0..2usize, 1..6usize, 1..3u32);
    prop_oneof![
        4 => (page(), 0..5usize).prop_map(|((d, n, w), links)| Event::Draw(d, n, w, links)),
        3 => page().prop_map(|(d, n, w)| Event::Evict(d, n, w)),
        1 => page().prop_map(|(d, n, w)| Event::Remove(d, n, w)),
        1 => page().prop_map(|(d, n, w)| Event::Stand(d, n, w)),
        1 => page().prop_map(|(d, n, w)| Event::Unstand(d, n, w)),
        1 => (0..2usize).prop_map(Event::Aside),
        1 => (0..2usize).prop_map(Event::Forget),
    ]
}

fn key(document: usize, number: usize, width: u32) -> ImageKey {
    ImageKey::Page {
        document,
        number,
        width,
    }
}

fn links(count: usize) -> Vec<PageLink> {
    let piece = Piece {
        left: 1.0,
        top: 2.0,
        right: 3.0,
        bottom: 4.0,
    };
    (0..count)
        .map(|to| PageLink {
            pieces: vec![piece],
            target: LinkTarget::Page(to + 1),
            spot: 0,
            frame: None,
        })
        .collect()
}

fn picture() -> Source {
    Source::Raster(RgbaImage::new(1, 1).into())
}

/// The bytes that `count` links are counted as.
fn bytes(count: usize) -> u64 {
    (count * (size_of::<PageLink>() + size_of::<Piece>())) as u64
}

proptest! {
    #[test]
    fn a_page_that_is_shown_always_has_its_links(
        events in prop::collection::vec(event(), 0..60),
        limit in 0..12usize,
    ) {
        let mut images = Images::new();
        images.set_link_limit(bytes(limit));
        // How many links each page had when it was drawn last, and which
        // pictures and stand-ins there are.
        let mut drawn = HashMap::new();
        let (mut pictures, mut stands) = (HashSet::new(), HashSet::new());
        for event in events {
            match event {
                Event::Draw(d, n, w, count) => {
                    images.set_page_links(&key(d, n, w), links(count));
                    images.insert(key(d, n, w), Ok(picture()));
                    drawn.insert((d, n), count);
                    pictures.insert((d, n, w));
                    stands.remove(&(d, n, w));
                }
                Event::Evict(d, n, w) => {
                    images.evict(&key(d, n, w));
                    pictures.remove(&(d, n, w));
                }
                Event::Remove(d, n, w) => {
                    images.remove(&key(d, n, w));
                    pictures.remove(&(d, n, w));
                }
                Event::Stand(d, n, w) => {
                    if pictures.contains(&(d, n, 3 - w)) && !pictures.contains(&(d, n, w)) {
                        images.wait(key(d, n, w), Placeholder::Old(picture()));
                        stands.insert((d, n, w));
                    }
                }
                Event::Unstand(d, n, w) => {
                    images.forget_waiting(&key(d, n, w));
                    stands.remove(&(d, n, w));
                }
                Event::Aside(kept) => {
                    let taken = images.take_besides(&[kept]);
                    images.restore(taken);
                }
                Event::Forget(d) => {
                    images.forget(d);
                    drawn.retain(|&(of, _), _| of != d);
                    pictures.retain(|&(of, _, _)| of != d);
                    stands.retain(|&(of, _, _)| of != d);
                }
            }
            let shown: HashSet<(usize, usize)> = (pictures.iter().chain(&stands))
                .map(|&(d, n, _)| (d, n))
                .collect();
            let (mut held, mut in_shown) = (0, 0);
            for (&(d, n), &count) in &drawn {
                let kept = images.page_links(d, n);
                if shown.contains(&(d, n)) {
                    prop_assert_eq!(kept, links(count), "page {} of {}", n, d);
                    in_shown += bytes(count);
                } else {
                    prop_assert!(kept.is_empty() || kept == links(count));
                }
                held += bytes(kept.len());
            }
            // A draw is what adds links, so the limit holds after one.
            if let Event::Draw(d, n, ..) = event {
                let new = drawn[&(d, n)];
                let shown_or_new = if shown.contains(&(d, n)) { 0 } else { bytes(new) };
                prop_assert!(held <= bytes(limit).max(in_shown + shown_or_new));
            }
        }
    }
}
