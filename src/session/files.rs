//! The files the pager shows as one stream: where each starts, which one a
//! line is in, where `:n` and `:p` go, and the lines of each file's header.

use std::ops::Range;

use crate::session::sources::Source;
use crate::typeset::block::Header;
use crate::typeset::locate::Map;
use crate::typeset::position::Pos;
use crate::typeset::style::Line;

/// The files of a stream, found from the places of the document its lines
/// show. Their names and their number are the session's sources'. A lone
/// document is no file, so it has none.
#[derive(Debug, Clone, Copy)]
pub struct Files<'a> {
    files: &'a [&'a Source],
    map: &'a Map,
    /// How many lines there are.
    lines: usize,
}

impl<'a> Files<'a> {
    /// The sources `files`, laid out as `lines` lines of which `map` is the
    /// map.
    pub fn new(files: &'a [&'a Source], map: &'a Map, lines: usize) -> Self {
        Self { files, map, lines }
    }

    /// The number of the file of the first place that the line `line`
    /// shows, if it shows one. A line of reading mode's page whose rows no
    /// text touches shows none though its block is known, and a row that
    /// a text touches shows one though it is outside every block; `at`
    /// and `start` look upward and forward past them, so they give what
    /// the blocks of the lines would.
    fn of_line(&self, line: usize) -> Option<usize> {
        Some(self.map.first_on(line)?.file)
    }

    /// The file that line `line` is in: the one of the nearest line at or
    /// above it that shows a place. The blank line between two files is
    /// the first one's.
    pub fn at(&self, line: usize) -> Option<usize> {
        if self.files.is_empty() {
            return None;
        }
        let last = line.min(self.lines.checked_sub(1)?);
        (0..=last).rev().find_map(|above| self.of_line(above))
    }

    /// The name of the file numbered `file`, counted from 0.
    pub fn name(&self, file: usize) -> &'a str {
        self.files[file].name()
    }

    /// The line the file numbered `file` starts on, the first of its
    /// header. `None` while the layout has not laid out a line of the file.
    pub fn start(&self, file: usize) -> Option<usize> {
        (0..self.lines).find(|&line| self.of_line(line) == Some(file))
    }

    /// The place of the start of the file numbered `file`: what a jump to
    /// the file waits for while its lines are not laid out.
    pub fn start_pos(&self, file: usize) -> Pos {
        Pos::block(file, &[])
    }

    /// The lines of the header of the file numbered `file`, and the header
    /// as the layout recorded it, with the row that stands for it. `None`
    /// before the header is laid out.
    pub fn header(&self, file: usize) -> Option<(Range<usize>, &'a Header)> {
        self.map.header(file)
    }

    /// The lines that a sticky row covers while one of them is the top
    /// line: for each file with a header, the lines past the header's
    /// first name row, on a later name row, the empty row below, or the
    /// file's text, up to the blank line before the next header. None when
    /// the stream has one file or none.
    pub fn covers(&self) -> Vec<Range<usize>> {
        if !self.several() {
            return Vec::new();
        }
        (0..self.count())
            .filter_map(|file| {
                let (rows, header) = self.header(file)?;
                let from = rows.start + header.name + 1;
                let end = (self.header(file + 1)).map_or(self.lines, |(next, _)| {
                    // The layout puts one blank line, which shows no place,
                    // between two files: it stays as it is, and the cover
                    // ends above it. Without one the cover goes on to the
                    // next header.
                    let gap = next.start.checked_sub(1).filter(|&line| line >= from);
                    match gap.is_some_and(|line| self.of_line(line).is_none()) {
                        true => next.start - 1,
                        false => next.start,
                    }
                });
                Some(from..end)
            })
            .collect()
    }

    /// The sticky row of the file that the line `top` is in. Whether it
    /// shows is for [`View::covered`](crate::session::view::View::covered).
    pub fn sticky(&self, top: usize) -> Option<&'a Line> {
        Some(&self.header(self.at(top)?)?.1.sticky)
    }

    /// How many files there are.
    pub fn count(&self) -> usize {
        self.files.len()
    }

    /// Whether there is more than one file.
    pub fn several(&self) -> bool {
        self.count() > 1
    }

    /// The file `:n` goes to from the file `file`: the one after it, if
    /// any.
    pub fn next(&self, file: usize) -> Option<usize> {
        Some(file + 1).filter(|&next| next < self.count())
    }

    /// The file `:p` goes to from the file `file`, with the top of the view
    /// on the line `top`: `file` itself when its start is above the view,
    /// or else the one before it, if any.
    pub fn previous(&self, file: usize, top: usize) -> Option<usize> {
        // A file whose start is not laid out lies below every laid line, so
        // the view is above it.
        match self.start(file).is_some_and(|start| top > start) {
            true => Some(file),
            false => file.checked_sub(1),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::sources::Session;
    use crate::typeset::block::Blocks;
    use crate::typeset::locate::Map;
    use crate::typeset::style::Line;

    fn named(names: &[&str]) -> Session {
        Session::new(names.iter().copied())
    }

    /// Lines as the files start on `starts`, in a stream of `count` lines:
    /// each comes from the block of the file it is in, which is all it
    /// shows.
    fn stream(starts: &[usize], count: usize) -> (Vec<Line>, Blocks) {
        let mut blocks = Blocks::default();
        let ids: Vec<_> = (0..starts.len())
            .map(|file| blocks.add(file, Vec::new()))
            .collect();
        let lines = (0..count)
            .map(|line| {
                let file = starts.iter().rposition(|&start| start <= line).unwrap();
                Line {
                    block: Some(ids[file]),
                    inner: Some(ids[file]),
                    ..Line::blank()
                }
            })
            .collect();
        (lines, blocks)
    }

    #[test]
    fn a_line_is_in_the_last_file_that_starts_above_it() {
        let shown = named(&["a.md", "b.md", "c.md"]);
        let (lines, blocks) = stream(&[0, 10, 12], 14);
        let map = Map::new(&lines, &blocks);
        let sources = shown.sources_of(shown.base().id());
        let files = Files::new(&sources, &map, lines.len());
        let at = |line| files.at(line).map(|file| files.name(file));
        assert_eq!(at(0), Some("a.md"));
        assert_eq!(at(9), Some("a.md"));
        assert_eq!(at(10), Some("b.md"));
        assert_eq!(at(11), Some("b.md"));
        assert_eq!(at(12), Some("c.md"));
        assert_eq!(at(100), Some("c.md"));
    }

    #[test]
    fn a_line_without_a_block_is_in_the_file_above_it() {
        let shown = named(&["a.md", "b.md"]);
        let (mut lines, blocks) = stream(&[0, 6], 12);
        // A blank line in the middle of each file, the one between the
        // files, and one under the second header.
        for line in [3, 5, 7, 9] {
            (lines[line].block, lines[line].inner) = (None, None);
        }
        let map = Map::new(&lines, &blocks);
        let sources = shown.sources_of(shown.base().id());
        let files = Files::new(&sources, &map, lines.len());
        assert_eq!(files.at(3), Some(0));
        assert_eq!(files.at(5), Some(0));
        assert_eq!(files.at(7), Some(1));
        assert_eq!(files.at(9), Some(1));
        assert_eq!(files.at(11), Some(1));
        assert_eq!(files.start(1), Some(6));
    }

    #[test]
    fn the_header_of_a_file_is_what_the_layout_recorded_of_it() {
        let shown = named(&["a.md", "b.md"]);
        let (lines, mut blocks) = stream(&[0, 6], 12);
        let sticky = Line::blank();
        for file in 0..2 {
            let header = Header {
                rows: 3,
                name: 1,
                sticky: sticky.clone(),
            };
            blocks.set_header(file, header);
        }
        let map = Map::new(&lines, &blocks);
        let sources = shown.sources_of(shown.base().id());
        let files = Files::new(&sources, &map, lines.len());
        let (rows, header) = files.header(1).expect("the second header");
        assert_eq!((rows, header.name), (6..9, 1));
        assert_eq!(files.header(0).map(|(rows, _)| rows), Some(0..3));
        assert!(files.header(2).is_none());
    }

    #[test]
    fn a_sticky_row_covers_a_file_from_below_its_first_name_row_to_the_gap_before_the_next_header()
    {
        let shown = named(&["a.md", "b.md"]);
        let (lines, mut blocks) = stream(&[0, 6], 12);
        for file in 0..2 {
            let header = Header {
                rows: 3,
                name: 1,
                sticky: Line::blank(),
            };
            blocks.set_header(file, header);
        }
        let map = Map::new(&lines, &blocks);
        let sources = shown.sources_of(shown.base().id());
        let files = Files::new(&sources, &map, lines.len());
        // The blank line before b.md's header, line 5, is a.md's.
        assert_eq!(files.covers(), [2..6, 8..12]);
        assert!(files.sticky(5).is_some() && files.sticky(0).is_some());
        // The blank line between the files, which shows no place, is not
        // covered: the cover ends above it.
        let (mut gapped, _) = stream(&[0, 6], 12);
        (gapped[5].block, gapped[5].inner) = (None, None);
        let map = Map::new(&gapped, &blocks);
        let files = Files::new(&sources, &map, gapped.len());
        assert_eq!(files.covers(), [2..5, 8..12]);
        let map = Map::new(&lines, &blocks);
        // One file is no several: nothing is covered.
        let sources = &sources[..1];
        assert!(Files::new(sources, &map, lines.len()).covers().is_empty());
    }

    #[test]
    fn a_lone_document_is_in_no_file() {
        let (lines, blocks) = stream(&[], 0);
        let map = Map::new(&lines, &blocks);
        let files = Files::new(&[], &map, lines.len());
        assert_eq!(files.at(0), None);
        assert!(!files.several());
    }

    #[test]
    fn lines_with_blocks_are_in_no_file_when_there_are_no_files() {
        let (lines, blocks) = stream(&[0], 5);
        let map = Map::new(&lines, &blocks);
        let files = Files::new(&[], &map, lines.len());
        assert_eq!(files.at(2), None);
    }

    /// Every fixture and example as the first and the third of three files,
    /// with the next one between them, laid out as text and as reading mode.
    fn three_files(paths: &[std::path::PathBuf], mut check: impl FnMut(&str, &[Line], &Blocks)) {
        use crate::typeset::caps::Capabilities;
        use crate::typeset::driver::{Content, Stream, content};
        use crate::typeset::inputs::Inputs;
        use crate::typeset::model::File;
        use crate::typeset::parse::parse;
        use crate::typeset::reading::Fonts;
        use crate::typeset::reading::engine::Reading;
        use crate::typeset::reading::page::Wide;
        let read = |path: &std::path::PathBuf| {
            std::sync::Arc::new(parse(&std::fs::read_to_string(path).unwrap()))
        };
        let documents: Vec<_> = paths.iter().map(read).collect();
        // The next document in the list of all of them, so that a sample of
        // one tests the same pair as the full run does.
        let next: Vec<_> = paths
            .iter()
            .map(|path| read(&crate::testing::next_in_documents(path)))
            .collect();
        let reading = Inputs {
            reading: Some(Reading {
                pictures: Default::default(),
                glyphs: Default::default(),
                fonts: std::rc::Rc::new(Fonts::fixture()),
                wide: Wide::Scroll,
                snap: false,
            }),
            ..Inputs::new(Capabilities {
                cell_pixels: Some((10, 20)),
                ..Capabilities::kitty(60)
            })
        };
        for inputs in [Inputs::new(Capabilities::kitty(60)), reading] {
            for (index, document) in documents.iter().enumerate() {
                let files = [document, &next[index], document].map(|document| File {
                    name: "a.md".to_owned(),
                    document: document.clone(),
                });
                let Stream { lines, blocks } = content(Content::Files(&files), &inputs);
                check(&paths[index].display().to_string(), &lines, &blocks);
            }
        }
    }

    #[test]
    fn the_file_of_a_line_is_that_of_the_nearest_line_above_it_with_a_block__sampled() {
        // How the files were found before the map: from the blocks of the
        // lines. A row of a page may show a place and have no block, or
        // the other way round, but the nearest above gives the same file.
        let shown = named(&["a.md", "b.md", "c.md"]);
        let (paths, complete) = crate::testing::sampled_documents();
        let mut checked = 0;
        three_files(&paths, |name, lines, blocks| {
            let map = Map::new(lines, blocks);
            let sources = shown.sources_of(shown.base().id());
            let files = Files::new(&sources, &map, lines.len());
            let of_block = |line: usize| Some(blocks.get(lines[line].block?).file());
            let mut above = None;
            for line in 0..lines.len() {
                above = of_block(line).or(above);
                assert_eq!(files.at(line), above, "{name}: line {line}");
            }
            for file in 0..3 {
                let start = (0..lines.len()).find(|&line| of_block(line) == Some(file));
                assert_eq!(files.start(file), start, "{name}: file {file}");
            }
            checked += lines.len();
        });
        assert!(!complete || checked > 10_000, "{checked} lines checked");
    }

    #[test]
    fn colon_n_goes_to_the_next_file_until_the_last() {
        let shown = named(&["a.md", "b.md"]);
        let (lines, blocks) = stream(&[0, 10], 14);
        let map = Map::new(&lines, &blocks);
        let sources = shown.sources_of(shown.base().id());
        let files = Files::new(&sources, &map, lines.len());
        assert!(files.several());
        assert_eq!(files.next(0), Some(1));
        assert_eq!(files.next(1), None);
    }

    #[test]
    fn colon_p_goes_to_the_start_of_the_file_and_then_the_one_before() {
        let shown = named(&["a.md", "b.md"]);
        let (lines, blocks) = stream(&[0, 10], 14);
        let map = Map::new(&lines, &blocks);
        let sources = shown.sources_of(shown.base().id());
        let files = Files::new(&sources, &map, lines.len());
        assert_eq!(files.previous(1, 15), Some(1));
        assert_eq!(files.previous(1, 10), Some(0));
        // Short of the start of the file, as on the last page.
        assert_eq!(files.previous(1, 4), Some(0));
        assert_eq!(files.previous(0, 4), Some(0));
        assert_eq!(files.previous(0, 0), None);
    }
}
