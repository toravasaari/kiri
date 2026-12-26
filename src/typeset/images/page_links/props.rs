//! The rule of which links are one Tab stop, over many layouts: links wrapped
//! over two to five lines, ragged and justified, and contents lists,
//! outdented and at one indent.

use proptest::prelude::*;

use super::*;

/// The edges of the text of a page, and the height of its lines and links.
const MARGIN: f32 = 40.0;
const EDGE: f32 = 500.0;
const PITCH: f32 = 14.0;
const HEIGHT: f32 = 12.0;

/// One thing of a page, which starts on a line of its own.
#[derive(Debug, Clone)]
enum Item {
    /// An address from the middle of a line, `start` to `first` points, over
    /// the lines of `ends` from the margin: all but the last reach the edge
    /// when `justified`.
    Wrapped {
        start: f32,
        first: f32,
        ends: Vec<f32>,
        justified: bool,
    },
    /// An address from the margin to `first`, and on the next line to less.
    AtMargin { first: f32, last: f32 },
    /// An entry of a contents list: its title, from its indent, and far from
    /// it on the same line its page number. Both go to the entry's place.
    Entry { indent: f32, title: f32 },
}

fn item() -> impl Strategy<Value = Item> {
    let wrapped = (
        150.0..400.0f32,
        420.0..EDGE,
        prop::collection::vec(60.0..EDGE, 1..5),
        any::<bool>(),
    );
    let indent = prop_oneof![Just(MARGIN), Just(MARGIN + 20.0), Just(MARGIN + 40.0)];
    prop_oneof![
        wrapped.prop_map(|(start, first, ends, justified)| Item::Wrapped {
            start,
            first,
            ends,
            justified,
        }),
        (200.0..EDGE, 60.0..190.0f32).prop_map(|(first, last)| Item::AtMargin { first, last }),
        (indent, 150.0..400.0f32).prop_map(|(indent, title)| Item::Entry { indent, title }),
    ]
}

/// The links of the `items` down a page, and for each link the number of the
/// first of the stop it is to be of. Two entries after each other are places
/// of one page, so that a contents list at one indent, with every `outdent`
/// false, is one too.
fn laid(items: &[Item], outdent: bool) -> (Vec<PageLink>, Vec<usize>) {
    let (mut links, mut firsts) = (Vec::new(), Vec::new());
    let mut top = 0.0;
    for (at, item) in items.iter().enumerate() {
        let here = firsts.len();
        let web = LinkTarget::Address(format!("https://kiri.example/{at}"));
        let mut add = |left: f32, top: f32, right: f32, target: &LinkTarget, first: usize| {
            let spot = match target {
                LinkTarget::Page(_) => at as u64 + 1,
                LinkTarget::Address(_) => 0,
            };
            firsts.push(first);
            links.push(PageLink {
                pieces: vec![Piece {
                    left,
                    top,
                    right,
                    bottom: top + HEIGHT,
                }],
                target: target.clone(),
                spot,
                frame: None,
            });
        };
        match item {
            Item::Wrapped {
                start,
                first,
                ends,
                justified,
            } => {
                add(
                    *start,
                    top,
                    if *justified { EDGE } else { *first },
                    &web,
                    here,
                );
                for (line, end) in ends.iter().enumerate() {
                    top += PITCH;
                    let full = *justified && line + 1 < ends.len();
                    add(MARGIN, top, if full { EDGE } else { *end }, &web, here);
                }
            }
            Item::AtMargin { first, last } => {
                add(MARGIN, top, *first, &web, here);
                top += PITCH;
                add(MARGIN, top, *last, &web, here);
            }
            Item::Entry { indent, title } => {
                let indent = if outdent { *indent } else { MARGIN };
                let page = LinkTarget::Page(at / 3 + 1);
                add(indent, top, *title, &page, here);
                add(EDGE - 15.0, top, EDGE, &page, here + 1);
            }
        }
        top += PITCH;
    }
    (links, firsts)
}

proptest! {
    #[test]
    fn the_stops_are_the_wrapped_links_whole_and_the_entries_apart(
        items in prop::collection::vec(item(), 1..12),
        outdent in any::<bool>(),
    ) {
        let (links, firsts) = laid(&items, outdent);
        prop_assert_eq!(joined(&links), firsts);
    }
}
