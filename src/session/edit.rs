//! What `E` opens: the line of the place at the top of the view, in the file
//! that the status line names, as `:12` takes a line.

#[cfg(test)]
use crate::session::view::Anchor;
#[cfg(test)]
use crate::typeset::model::Document;
#[cfg(test)]
use crate::typeset::source_lines::line_of;

/// The line to open file `file` at, counted from 1, for the view's anchor
/// asked with `exact`: the line of its place when the place is in `file`, and
/// line 1 for the start of the document and for a place in another file.
#[cfg(test)]
pub(crate) fn line_for(anchor: &Anchor, file: usize, document: &Document) -> usize {
    match anchor {
        Anchor::At { pos, .. } if pos.file == file => line_of(document, pos),
        _ => 1,
    }
}

#[cfg(test)]
mod tests {
    use super::line_for;
    use crate::session::view::Anchor;
    use crate::typeset::parse::file;
    use crate::typeset::position::Pos;

    #[test]
    fn the_line_is_the_line_of_the_place_in_its_file() {
        let document = file("one\ntwo\nthree", None);
        let at = Anchor::At {
            pos: Pos::text(0, &[0], 0, 5),
            lines: 0,
        };
        assert_eq!(line_for(&at, 0, &document), 2);
    }

    #[test]
    fn the_start_and_a_place_in_another_file_give_line_one() {
        let document = file("one\ntwo\nthree", None);
        let elsewhere = Anchor::At {
            pos: Pos::text(1, &[0], 0, 5),
            lines: 0,
        };
        assert_eq!(line_for(&elsewhere, 0, &document), 1, "another file");
        assert_eq!(line_for(&Anchor::Start, 0, &document), 1, "the start");
    }
}
