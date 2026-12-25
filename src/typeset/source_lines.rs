//! The lines of a source: where each ends and how many there are, counted one
//! way for every reader of a source.

/// The byte after each line end of `text`: a line ends at `\n`, at `\r\n`
/// and at a `\r` of its own, as comrak counts them.
pub(crate) fn line_ends(text: &str) -> impl Iterator<Item = usize> + '_ {
    let bytes = text.as_bytes();
    (bytes.iter().enumerate())
        .filter(|&(at, &byte)| {
            byte == b'\n' || (byte == b'\r' && bytes.get(at + 1) != Some(&b'\n'))
        })
        .map(|(at, _)| at + 1)
}

/// How many lines `text` has. A line break at its end starts no line.
pub(crate) fn count(text: &str) -> usize {
    let ended = text.ends_with(['\n', '\r']);
    line_ends(text).count() + usize::from(!ended && !text.is_empty())
}

#[cfg(test)]
mod tests {
    use crate::typeset::parse::{code, csv, file, parse};
    use crate::typeset::source_rows::Separator;

    #[test]
    fn a_map_has_the_number_of_lines_of_its_source() {
        let sources = [
            ("", 0),
            ("a", 1),
            ("a\n", 1),
            ("a\nb", 2),
            ("a\nb\n", 2),
            ("a\n\n\n", 3),
            ("\n", 1),
            ("a\r\nb\r\n", 2),
            ("a\rb\r", 2),
            ("---\ntitle: x\n---\n\ntext\n\n", 6),
        ];
        for (source, lines) in sources {
            for document in [parse(source), code(source, None), file(source, None)] {
                assert_eq!(document.places.lines(), lines, "{source:?}");
            }
        }
    }

    #[test]
    fn a_csv_map_counts_the_blank_lines_after_its_table() {
        for (source, lines) in [
            ("a,b\n1,2\n\n\n", 4),
            ("a,b\n\n1,2", 3),
            ("a\n\"b\nc\"\n\n", 4),
            ("\n\n", 2),
        ] {
            let document = csv::parse(source, Separator::Comma).expect("narrow");
            assert_eq!(document.places.lines(), lines, "{source:?}");
        }
    }
}
