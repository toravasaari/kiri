//! The documents shown, as a version of them: the versions of their files
//! and what is worked out of the documents once for each version.
//!
//! The state engine owns an [`Edition`] for each view (`DocumentState::edition`),
//! made from the sources the view shows. It is made when
//! a layout starts with versions the edition does not have, so it is made
//! once for the first version and once for each reload, and not again when
//! the window changes size, the mode changes or an image comes. A reload
//! brings the hashes of the new document with it, which the comparison of
//! the two versions made already, so nothing is hashed twice.
//!
//! This is in a file of its own and not in `sources.rs`, which holds what
//! the session knows of the sources and none of their documents.
//!
//! What is worked out of the documents once for each version is their text,
//! their links and embeds, and their hashes. `Held` is a value made of places
//! with the versions they are of, and `Moves` carries places from one version
//! to the next.

use std::collections::BTreeSet;
use std::ops::Range;
use std::path::PathBuf;

use crate::session::replaced;
use crate::session::sources::{FileKind, Session, Version, ViewId};
use crate::typeset::align::Align;
use crate::typeset::compare::Comparison;
use crate::typeset::contents::{Contents, Entry, contents};
use crate::typeset::driver::Content;
use crate::typeset::model::{Document, Hashes};
use crate::typeset::position::Pos;
use crate::typeset::targets::{Targets, targets};
use crate::typeset::text::DocumentText;

/// The versions of the files shown, and what is derived from their
/// documents once for each version.
#[derive(Debug)]
pub(crate) struct Edition {
    /// The view the edition is of.
    view: ViewId,
    /// The path each document was read from, where it was a file.
    paths: Vec<Option<PathBuf>>,
    /// What the file of each document is, as [`FileKind`] says.
    kinds: Vec<FileKind>,
    /// The version of each file shown, in the order they are shown.
    versions: Vec<Version>,
    /// The text of the documents: where a search looks.
    pub(crate) text: DocumentText,
    /// The links and the embeds of the documents: what Tab stops at.
    pub(crate) targets: Targets,
    /// The headings of the documents, with each file above its own when
    /// several are shown, or the bookmarks of a PDF.
    pub(crate) contents: Contents,
    /// The files whose rest of partial contents could not be read, and is not
    /// asked for again.
    pub(crate) lost: BTreeSet<usize>,
    /// The name each file is shown by, as the session's sources have it: what
    /// keeps a file's folds in the contents bar through a reopened view.
    pub(crate) names: Vec<String>,
    /// The hashes of the documents' blocks, one table for each file.
    hashes: Vec<Hashes>,
}

impl Edition {
    /// The edition of `content`, which `view` shows, at the versions
    /// `session` has now, with `hashes` of its documents when they were
    /// made already.
    pub(crate) fn new(
        content: Content,
        session: &Session,
        view: ViewId,
        hashes: Option<Vec<Hashes>>,
    ) -> Self {
        let documents = documents(content);
        let hashes = hashes
            .filter(|hashes| hashes.len() == documents.len())
            .unwrap_or_else(|| documents.iter().map(|document| document.hashes()).collect());
        let sources = session.sources_of(view);
        let paths = (0..documents.len())
            .map(|file| sources.get(file)?.path().map(PathBuf::from))
            .collect();
        let kinds = (0..documents.len())
            .map(|file| {
                sources
                    .get(file)
                    .map_or(FileKind::default(), |source| source.kind())
            })
            .collect();
        let targets = targets(documents.iter().copied());
        let names = names(content);
        Self {
            view,
            paths,
            kinds,
            names: (0..documents.len())
                .map(|file| {
                    sources
                        .get(file)
                        .map_or_else(String::new, |s| s.name().to_owned())
                })
                .collect(),
            versions: versions(content, session, view),
            lost: BTreeSet::new(),
            contents: match content {
                Content::Document(Document {
                    outline: Some(outline),
                    ..
                }) => Contents::listed(outline.entries.iter().cloned(), outline.more),
                _ => contents(names.into_iter().zip(documents.iter().copied()), &targets),
            },
            targets,
            text: DocumentText::new(documents),
            hashes,
        }
    }

    /// The view the edition is of.
    pub(crate) fn view(&self) -> ViewId {
        self.view
    }

    /// The path each document was read from, in the order they are shown;
    /// `None` for one that was not a file, such as standard input.
    pub(crate) fn paths(&self) -> &[Option<PathBuf>] {
        &self.paths
    }

    /// What the file of document `file` is, as [`FileKind`] says.
    pub(crate) fn kind(&self, file: usize) -> FileKind {
        self.kinds.get(file).copied().unwrap_or_default()
    }

    /// The version of each file shown.
    pub(crate) fn versions(&self) -> &[Version] {
        &self.versions
    }

    /// The hashes of the blocks of file `file`.
    pub(crate) fn hashes(&self, file: usize) -> Option<&Hashes> {
        self.hashes.get(file)
    }

    /// The hashes of the blocks of each file.
    pub(crate) fn all_hashes(&self) -> &[Hashes] {
        &self.hashes
    }
}

/// A value that is made of places, and the versions of the files whose
/// places they are. Its fields are private, so the only way to have the value
/// in another version is [`Held::align`], and the only way to move a place
/// from one version to another is [`Align`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Held<T> {
    versions: Vec<Version>,
    value: T,
}

impl<T> Held<T> {
    /// `value`, whose places are in the versions of `edition`.
    pub(crate) fn new(edition: &Edition, value: T) -> Self {
        Self {
            versions: edition.versions().to_vec(),
            value,
        }
    }

    /// The value whatever version it is of, for a place that is to be found
    /// again in a file that is read anew, where it is only a best guess.
    pub(crate) fn value(&self) -> &T {
        &self.value
    }

    /// [`Held::value`], to be changed where it says nothing of a version, as
    /// the rows below a place.
    pub(crate) fn value_mut(&mut self) -> &mut T {
        &mut self.value
    }

    /// A value made of `f` of this one, in the versions this one is of.
    pub(crate) fn map<U>(&self, f: impl FnOnce(&T) -> U) -> Held<U> {
        Held {
            versions: self.versions.clone(),
            value: f(&self.value),
        }
    }

    /// The value when `edition` is the one it is of, and otherwise `None`.
    pub(crate) fn get(&self, edition: &Edition) -> Option<&T> {
        (self.versions == edition.versions()).then_some(&self.value)
    }
}

impl<T: Aligned> Held<T> {
    /// The value in the new versions `moves` leads to, as `edition` has
    /// them; `None` when it was not of the versions `moves` leads from, or
    /// is no more, such as a place in a block that is gone.
    pub(crate) fn align(&self, moves: &Moves, edition: &Edition) -> Option<Held<T>> {
        if self.versions != moves.from {
            return None;
        }
        Some(Held::new(edition, self.value.aligned(moves)?))
    }
}

/// How the places of one edition move to the next: the alignment of each
/// file whose version changed, and for the others, none, as their places stay.
pub(crate) struct Moves<'a> {
    from: Vec<Version>,
    to: Vec<Version>,
    files: Vec<Option<Align<'a>>>,
    /// The files that show another document, which no place in what they
    /// showed before is to be aligned to (`src/session/replaced.rs`).
    replaced: Vec<usize>,
    /// The number each entry of the old contents has in the new, when files
    /// were replaced, and whether it is the same entry: for one of what a
    /// replaced file showed it is the file's own.
    entries: Vec<(usize, bool)>,
}

impl<'a> Moves<'a> {
    /// The moves from `old` to `new`. `changes` is how the document of file
    /// 0, the only one that is read again, differs from the one before; a
    /// file that changed with nothing to align by loses its places.
    pub(crate) fn new(old: &Edition, new: &'a Edition, changes: Option<&Comparison>) -> Self {
        let files = (0..new.versions().len())
            .map(
                |file| match old.versions().get(file) == new.versions().get(file) {
                    true => None,
                    false => changes
                        .filter(|_| file == 0)
                        .map(|changes| Align::new(file, changes, &new.text)),
                },
            )
            .collect();
        Self {
            from: old.versions().to_vec(),
            to: new.versions().to_vec(),
            files,
            replaced: Vec::new(),
            entries: Vec::new(),
        }
    }

    /// The moves from `old` to `new`, where the files `replaced` show other
    /// documents and the rest stayed.
    pub(crate) fn replacing(old: &Edition, new: &'a Edition, replaced: &[usize]) -> Self {
        let entry = |(at, entry): (usize, &Entry)| {
            // The entries of a file follow each other, its own first.
            let first = |edition: &Edition| edition.contents.range_of(entry.file).start;
            let below = at - first(old);
            match below == 0 || !replaced.contains(&entry.file) {
                true => (first(new) + below, true),
                false => (first(new), false),
            }
        };
        Self {
            replaced: replaced.to_vec(),
            entries: (old.contents.entries().iter().enumerate())
                .map(entry)
                .collect(),
            ..Self::new(old, new, None)
        }
    }

    /// Whether files show other documents, and none was read again.
    pub(crate) fn replaces(&self) -> bool {
        !self.replaced.is_empty()
    }

    /// The number that entry `entry` of the old contents has in the new;
    /// `None` when it is gone, and for a document read again, whose contents
    /// are not compared.
    pub(crate) fn entry(&self, entry: usize) -> Option<usize> {
        self.entries
            .get(entry)
            .filter(|(_, same)| *same)
            .map(|(at, _)| *at)
    }

    /// The entry of the new contents that a selection of entry `entry` of the
    /// old ones moves to when files were replaced: the same one, or its
    /// file's when it is gone. `None` for a document read again.
    pub(crate) fn selection(&self, entry: usize) -> Option<usize> {
        self.entries.get(entry).map(|(at, _)| *at)
    }

    /// Whether `pos` is on what a file that was replaced showed, and not on
    /// its header.
    pub(crate) fn is_gone(&self, pos: &Pos) -> bool {
        self.replaced.contains(&pos.file) && !replaced::on_header(pos)
    }

    /// `pos` in the new versions; `None` for a place in a file that changed
    /// with nothing to align it by.
    pub(crate) fn pos(&self, pos: &Pos) -> Option<Pos> {
        if self.is_gone(pos) {
            return Some(replaced::first_block(pos.file));
        }
        if self.replaced.contains(&pos.file) {
            return Some(pos.clone());
        }
        let changed = self.from.get(pos.file) != self.to.get(pos.file);
        match changed {
            false => Some(pos.clone()),
            true => Some(self.files.get(pos.file)?.as_ref()?.pos(pos)),
        }
    }

    /// The lines from the line of `pos` in the new versions down to the top of
    /// a view that had the top `lines` below that of `pos`: as many, but none
    /// into the first block of a file that was replaced.
    pub(crate) fn lines(&self, pos: &Pos, lines: isize) -> isize {
        match self.is_gone(pos) {
            false => lines,
            // The blank line above the file's first block is still there.
            true if replaced::starts_file(pos) => lines.min(0),
            true => 0,
        }
    }

    /// The path in the new versions of the block at `path` of file `file`;
    /// `None` when the block is gone, or its file changed with nothing to
    /// align by.
    pub(crate) fn block(&self, file: usize, path: &[usize]) -> Option<Vec<usize>> {
        if self.replaced.contains(&file) {
            return path.is_empty().then(Vec::new);
        }
        match self.from.get(file) != self.to.get(file) {
            false => Some(path.to_vec()),
            true => self.files.get(file)?.as_ref()?.block(path),
        }
    }

    /// `range` in the new versions; `None` too when it starts or ends in what
    /// a file that was replaced showed.
    pub(crate) fn range(&self, range: &Range<Pos>) -> Option<Range<Pos>> {
        if self.is_gone(&range.start) || self.is_gone(&range.end) {
            return None;
        }
        let changed = self.from.get(range.start.file) != self.to.get(range.start.file)
            || self.from.get(range.end.file) != self.to.get(range.end.file);
        match changed {
            false => Some(range.clone()),
            true => Some(self.pos(&range.start)?..self.pos(&range.end)?),
        }
    }
}

/// A value of places that can be moved to the next version.
pub(crate) trait Aligned: Sized {
    /// The value in the versions `moves` leads to, or `None` when it is no
    /// more.
    fn aligned(&self, moves: &Moves) -> Option<Self>;
}

impl Aligned for Pos {
    fn aligned(&self, moves: &Moves) -> Option<Self> {
        moves.pos(self)
    }
}

impl Aligned for Range<Pos> {
    fn aligned(&self, moves: &Moves) -> Option<Self> {
        moves.range(self)
    }
}

/// The document of file `file` of `content`; a lone document is file 0.
pub(crate) fn document_of<'a>(content: Content<'a>, file: usize) -> Option<&'a Document> {
    match content {
        Content::Document(document) => (file == 0).then_some(document),
        Content::Files(files) => files.get(file).map(|file| &*file.document),
    }
}

/// The documents of `content`, in the order they are shown.
pub(crate) fn documents<'a>(content: Content<'a>) -> Vec<&'a Document> {
    match content {
        Content::Document(document) => vec![document],
        Content::Files(files) => files.iter().map(|file| &*file.document).collect(),
    }
}

/// The name each file of `content` shows in its header: none for a lone
/// document, which has no header.
fn names<'a>(content: Content<'a>) -> Vec<Option<&'a str>> {
    match content {
        Content::Document(_) => vec![None],
        Content::Files(files) => files.iter().map(|file| Some(file.name.as_str())).collect(),
    }
}

/// The version of each file of `content`, which `view` shows, in
/// `session`: a lone document is the first source of the view, and each
/// file of several is the source of its number in the view.
pub(crate) fn versions(content: Content, session: &Session, view: ViewId) -> Vec<Version> {
    let sources = session.sources_of(view);
    (0..documents(content).len())
        .map(|file| {
            sources
                .get(file)
                .map_or(Version::FIRST, |source| source.version())
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::sources::FileKind;
    use crate::typeset::model::File;
    use crate::typeset::parse::parse;

    fn file(name: &str, source: &str) -> File {
        File {
            name: name.to_owned(),
            document: parse(source).into(),
        }
    }

    #[test]
    fn an_edition_has_the_version_of_each_file_and_the_hashes_of_its_documents() {
        let mut session = Session::new(["a.md", "b.md"]);
        let files = [file("a.md", "one\n"), file("b.md", "two\n\nthree\n")];
        let id = session.sources()[1].id();
        session.reload(id, None);
        let edition = Edition::new(Content::Files(&files), &session, session.base().id(), None);
        assert_eq!(
            edition.versions(),
            [Version::FIRST, Version::FIRST.next()],
            "{edition:?}"
        );
        assert_eq!(edition.hashes(1), Some(&files[1].document.hashes()));
        assert_eq!(edition.hashes(2), None);
    }

    #[test]
    fn an_edition_has_the_contents_of_its_documents() {
        let session = Session::new(["a.md", "b.md"]);
        let files = [file("a.md", "# One\n\n## Two\n"), file("b.md", "x\n")];
        let edition = Edition::new(Content::Files(&files), &session, session.base().id(), None);
        let seen: Vec<_> = (edition.contents.entries().iter())
            .map(|entry| (entry.file, entry.level, entry.text.as_str()))
            .collect();
        assert_eq!(
            seen,
            [(0, 0, "a.md"), (0, 1, "One"), (0, 2, "Two"), (1, 0, "b.md")]
        );
        let lone = parse("# Only\n");
        let edition = Edition::new(
            Content::Document(&lone),
            &session,
            session.base().id(),
            None,
        );
        let seen: Vec<_> = (edition.contents.entries().iter())
            .map(|entry| entry.text.as_str())
            .collect();
        assert_eq!(seen, ["Only"]);
    }

    #[test]
    fn an_edition_names_its_view_and_the_files_it_was_read_from() {
        let mut session = Session::new(["a.md", "docs/b.md", "-"]);
        let ids: Vec<_> = session.sources().iter().map(|source| source.id()).collect();
        session.came_from(ids[0], Some("a.md".into()), FileKind::Regular);
        session.came_from(ids[1], Some("docs/b.md".into()), FileKind::Regular);
        let files = [
            file("a.md", "one\n"),
            file("b.md", "two\n"),
            file("-", "x\n"),
        ];
        let edition = Edition::new(Content::Files(&files), &session, session.base().id(), None);
        assert_eq!(edition.view(), session.base().id());
        assert_eq!(
            edition.paths(),
            [Some("a.md".into()), Some("docs/b.md".into()), None]
        );
        // A lone file that is read again has its path too.
        let mut lone = Session::new(["a.md"]);
        let id = lone.sources()[0].id();
        let file = crate::session::sources::SourceFile {
            path: "x/a.md".into(),
            input: crate::typeset::input::Input::Markdown,
            look: None,
        };
        lone.read_from(id, file);
        let document = parse("one\n");
        let edition = Edition::new(Content::Document(&document), &lone, lone.base().id(), None);
        assert_eq!(edition.paths(), [Some("x/a.md".into())]);
    }

    fn opened(session: &mut Session, name: &str) -> ViewId {
        let file = crate::session::sources::SourceFile {
            path: name.into(),
            input: crate::typeset::input::Input::Markdown,
            look: None,
        };
        session.open(name.to_owned(), file)
    }

    #[test]
    fn an_edition_takes_the_versions_of_its_view_s_sources() {
        let mut session = Session::new(["a.md"]);
        let view = opened(&mut session, "d.md");
        let (a, d) = (
            session.base().shows()[0],
            session.view(view).unwrap().shows()[0],
        );
        let document = parse("one\n");
        let of = |session: &Session, view| {
            Edition::new(Content::Document(&document), session, view, None)
        };
        let base = session.base().id();
        // A document that is the first source of the view is the view's,
        // not the session's first.
        assert_eq!(of(&session, view).versions(), [Version::FIRST]);
        session.reload(a, None);
        assert_eq!(of(&session, base).versions(), [Version::FIRST.next()]);
        assert_eq!(of(&session, view).versions(), [Version::FIRST]);
        session.reload(d, None);
        session.reload(d, None);
        assert_eq!(of(&session, base).versions(), [Version::FIRST.next()]);
        assert_eq!(
            of(&session, view).versions(),
            [Version::FIRST.next().next()]
        );
        assert_eq!(of(&session, view).view(), view);
    }

    #[test]
    fn the_paths_of_an_edition_are_its_view_s_files() {
        let mut session = Session::new(["a.md"]);
        let id = session.base().shows()[0];
        session.came_from(id, Some("a.md".into()), FileKind::Regular);
        let view = opened(&mut session, "other/d.md");
        let document = parse("one\n");
        let of = |view| Edition::new(Content::Document(&document), &session, view, None);
        assert_eq!(of(session.base().id()).paths(), [Some("a.md".into())]);
        assert_eq!(of(view).paths(), [Some("other/d.md".into())]);
    }

    #[test]
    fn a_lone_document_is_the_first_source_and_a_session_without_one_is_the_first_version() {
        let document = parse("one\n");
        let mut session = Session::new(["a.md"]);
        let id = session.sources()[0].id();
        session.reload(id, None);
        let edition = Edition::new(
            Content::Document(&document),
            &session,
            session.base().id(),
            None,
        );
        assert_eq!(edition.versions(), [Version::FIRST.next()]);
        let bare = Session::new(Vec::<String>::new());
        assert_eq!(
            versions(Content::Document(&document), &bare, bare.base().id()),
            [Version::FIRST]
        );
    }

    #[test]
    fn hashes_that_came_with_a_document_are_kept_and_not_made_again() {
        let document = parse("one\n");
        let session = Session::new(["a.md"]);
        let made = crate::typeset::model::hashes_made();
        let hashes = vec![document.hashes()];
        let edition = Edition::new(
            Content::Document(&document),
            &session,
            session.base().id(),
            Some(hashes),
        );
        assert_eq!(crate::typeset::model::hashes_made() - made, 1);
        assert_eq!(edition.hashes(0), Some(&document.hashes()));
        // Hashes of another number of documents are not trusted.
        let edition = Edition::new(
            Content::Document(&document),
            &session,
            session.base().id(),
            Some(Vec::new()),
        );
        assert_eq!(edition.hashes(0), Some(&document.hashes()));
    }

    #[test]
    fn the_text_of_an_edition_is_the_text_of_its_documents() {
        let document = parse("one two\n");
        let session = Session::new(["a.md"]);
        let edition = Edition::new(
            Content::Document(&document),
            &session,
            session.base().id(),
            None,
        );
        assert_eq!(edition.text, DocumentText::new([&document]));
    }

    /// The editions of `old` and of `new` read again, the session after.
    fn editions<'a>(old: &'a Document, new: &'a Document) -> (Edition, Edition, Session) {
        let mut session = Session::new(["a.md"]);
        let before = Edition::new(Content::Document(old), &session, session.base().id(), None);
        let id = session.sources()[0].id();
        session.reload(id, None);
        let after = Edition::new(Content::Document(new), &session, session.base().id(), None);
        (before, after, session)
    }

    #[test]
    fn a_held_value_is_had_only_in_the_edition_it_is_of() {
        let (old, new) = (parse("a\n"), parse("a\n"));
        let (before, after, _) = editions(&old, &new);
        let held = Held::new(&before, Pos::block(0, &[0]));
        assert_eq!(held.get(&before), Some(&Pos::block(0, &[0])));
        assert_eq!(held.get(&after), None);
    }

    #[test]
    fn a_held_place_is_aligned_to_the_new_version_and_a_place_that_is_gone_is_not_held() {
        let (old, new) = (parse("a\n\nb\n\nc\n"), parse("new\n\na\n\nc\n"));
        let (before, after, _) = editions(&old, &new);
        let comparison = crate::typeset::compare::compare(&old, &new);
        let moves = Moves::new(&before, &after, Some(&comparison));
        let b = Held::new(&before, Pos::text(0, &[0], 0, 1));
        let moved = b.align(&moves, &after).expect("aligned");
        assert_eq!(moved.get(&after), Some(&Pos::text(0, &[1], 0, 1)));
        assert_eq!(moved.get(&before), None);
        // A range is aligned at both ends.
        let range = Pos::block(0, &[2])..Pos::end(0, &[2]);
        let moved = Held::new(&before, range).align(&moves, &after).unwrap();
        assert_eq!(
            moved.get(&after),
            Some(&(Pos::block(0, &[2])..Pos::end(0, &[2])))
        );
    }

    #[test]
    fn a_held_value_of_other_versions_than_the_moves_lead_from_is_not_aligned() {
        let (old, new) = (parse("a\n"), parse("a\n\nb\n"));
        let (before, after, _) = editions(&old, &new);
        let comparison = crate::typeset::compare::compare(&old, &new);
        let moves = Moves::new(&before, &after, Some(&comparison));
        let held = Held::new(&after, Pos::block(0, &[0]));
        assert!(held.align(&moves, &after).is_none());
    }

    #[test]
    fn a_place_in_a_file_that_changed_with_nothing_to_align_by_is_lost() {
        let (old, new) = (parse("a\n"), parse("b\n"));
        let (before, after, _) = editions(&old, &new);
        let moves = Moves::new(&before, &after, None);
        let held = Held::new(&before, Pos::block(0, &[0]));
        assert!(held.align(&moves, &after).is_none());
    }
}
