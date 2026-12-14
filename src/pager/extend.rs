//! How a layout goes on after it was made: near the view, in idle time, and to
//! a place.
//!
//! A layout that measures has lines that stand in the place of others, the
//! stretches of a large code block and the pages of reading mode that were
//! let go, and the lines near the view are laid out as the view comes to
//! them. When the layout is idle, a piece of the work it has left is done,
//! and a line taller than the window is drawn at normal size, as it is when
//! the layout is made.

use std::ops::Range;
use std::time::Instant;

use super::ready;
use crate::typeset::driver::{Colouring, Content};
use crate::typeset::inputs::Inputs;
use crate::typeset::laid::Laid;

/// How many lines above and below the view the stretches of a large block
/// are laid out, when a layout is made or its view has come to lines that
/// are only measured.
const NEAR: usize = 256;

/// The lines near a view of `rows` rows whose top line is `top`: the
/// stretches of a large block that hold one of them are laid out.
pub(super) fn near(top: usize, rows: usize) -> Range<usize> {
    top.saturating_sub(NEAR)..top.saturating_add(rows + NEAR)
}

/// The time a layout spends taking the highlighting of a large block on
/// from its top, in the background.
pub(super) const COLOUR_BUDGET: std::time::Duration = std::time::Duration::from_secs(5);

/// Goes on with `laid`, the layout of `content` with `inputs`, whose view
/// has the line `top` on top in a window of `rows` rows, with the clock
/// `now`: when the pager was `idle`, a piece of the work the layout
/// has left is done, and otherwise the view came to lines that are only
/// measured, which are laid out. The lines that changed, by stretch, if any
/// did: a line among them taller than the window is drawn at normal size, as
/// it is when the layout is made.
pub(super) fn went_on(
    laid: &mut Laid,
    idle: bool,
    (content, inputs): (Content, &Inputs),
    (top, rows): (usize, usize),
    now: &dyn Fn() -> Instant,
) -> Vec<Range<usize>> {
    let near = near(top, rows);
    let colouring = Colouring {
        budget: COLOUR_BUDGET,
        now,
    };
    let changed = match idle {
        true => laid
            .work(content, inputs, near, colouring)
            .into_iter()
            .collect(),
        false => laid.show(content, inputs, near),
    };
    for lines in &changed {
        ready::to_window(laid, lines.clone(), &inputs.caps, rows);
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::typeset::caps::Capabilities;
    use crate::typeset::driver;
    use crate::typeset::model::Document;

    fn kitty(width: u16) -> Inputs {
        Inputs::new(Capabilities {
            cell_pixels: Some((10, 20)),
            ..Capabilities::kitty(width)
        })
    }

    #[test]
    fn going_on_says_which_lines_it_laid_and_none_when_there_is_nothing_to_do() {
        let code: String = (0..2000).map(|n| format!("let x{n} = {n};\n")).collect();
        let document = Document::new(vec![crate::typeset::model::Block::CodeBlock {
            language: Some("rust".to_owned()),
            code: code.into(),
            whole_file: true,
        }]);
        let (content, inputs) = (Content::Document(&document), kitty(60));
        let mut laid = driver::laid_measured(content, 0, &inputs);
        let now = std::time::Instant::now;
        let (top, rows) = (1000, 20);
        let laid_now = went_on(&mut laid, false, (content, &inputs), (top, rows), &now);
        let first = laid_now
            .first()
            .expect("the stretches near the view are laid out");
        let last = laid_now.last().unwrap();
        assert!(first.start <= top && top + rows <= last.end, "{laid_now:?}");
        assert!(last.end <= laid.len(), "{laid_now:?}");
        let again = went_on(&mut laid, false, (content, &inputs), (top, rows), &now);
        assert!(again.is_empty(), "{again:?}");
    }

    #[test]
    fn going_on_after_a_jump_says_each_stretch_it_changed_and_not_the_lines_between() {
        let code: String = (0..20_000).map(|n| format!("let x{n} = {n};\n")).collect();
        let document = Document::new(vec![crate::typeset::model::Block::CodeBlock {
            language: Some("rust".to_owned()),
            code: code.into(),
            whole_file: true,
        }]);
        let (content, inputs) = (Content::Document(&document), kitty(60));
        let mut laid = driver::laid_measured(content, 0, &inputs);
        let now = std::time::Instant::now;
        went_on(&mut laid, false, (content, &inputs), (5000, 20), &now);
        // The jump lets go of the stretch at 5000, which is a change that
        // is said, and lays out the last.
        let jumped = went_on(&mut laid, false, (content, &inputs), (19_900, 20), &now);
        let said: usize = jumped.iter().map(|lines| lines.len()).sum();
        let (first, last) = (jumped.first().unwrap(), jumped.last().unwrap());
        assert!(said * 4 < last.end - first.start, "{jumped:?}");
        // Each range is one stretch; none is the lines between the two.
        assert!(jumped.iter().all(|lines| lines.len() < 1000), "{jumped:?}");
        assert!(
            jumped
                .iter()
                .all(|lines| lines.end <= 6000 || 19_000 <= lines.start),
            "{jumped:?}"
        );
    }
}
