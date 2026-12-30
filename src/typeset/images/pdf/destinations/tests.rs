use std::sync::Arc;

use super::super::tests::pdf_of;
use super::*;

/// A document of three pages, objects 3 to 5, with `catalog` in its catalog
/// and `more` as the objects from 6 on.
fn three_pages(catalog: &str, more: &[String]) -> Document {
    let mut objects = vec![
        format!("<< /Type /Catalog /Pages 2 0 R {catalog} >>"),
        "<< /Type /Pages /Kids [3 0 R 4 0 R 5 0 R] /Count 3 >>".to_owned(),
    ];
    objects.extend((0..3).map(|_| "<< /Type /Page /Parent 2 0 R >>".to_owned()));
    objects.extend_from_slice(more);
    Document::new(Arc::new(pdf_of(&objects))).unwrap()
}

/// The catalog's entry for a tree of names whose root is object 6.
const TREE: &str = "/Names << /Dests 6 0 R >>";

/// What is read of the names of `pdf` before `until`.
fn read(pdf: &Document, until: Instant) -> Named {
    Names::new(&Destinations::default(), pdf, until).read()
}

/// The names of the tree of `pdf` with their pages, sorted.
fn names(pdf: &Document) -> Vec<(String, usize)> {
    sorted(read(pdf, Instant::now() + LONG).tree)
}

fn sorted(table: Table) -> Vec<(String, usize)> {
    let text = |name: Box<[u8]>| String::from_utf8_lossy(&name).into_owned();
    let named = table.into_iter();
    let mut named: Vec<(String, usize)> = named.map(|(name, page)| (text(name), page)).collect();
    named.sort();
    named
}

/// Long enough for a loaded machine.
const LONG: Duration = Duration::from_secs(600);

fn named(names: &[(&str, usize)]) -> Vec<(String, usize)> {
    let named = names.iter().map(|&(name, page)| (name.to_owned(), page));
    named.collect()
}

#[test]
fn names_come_from_the_dictionary_and_from_the_tree() {
    let pdf = three_pages(
        "/Dests << /old [4 0 R /Fit] /both << /D [5 0 R /Fit] >> /none 7 >> \
         /Names << /Dests 6 0 R >>",
        &[
            "<< /Kids [7 0 R << /Names [(direct) [2 /Fit]] >>] >>".into(),
            "<< /Names [(both) [3 0 R /Fit] (dict) 8 0 R (gone) [2 0 R /Fit] \
             (last) [5 0 R /Fit]] >>"
                .into(),
            "<< /D [4 0 R /XYZ 0 0 0] >>".into(),
        ],
    );
    let read = read(&pdf, Instant::now() + LONG);
    assert_eq!(sorted(read.dictionary), named(&[("both", 3), ("old", 2)]));
    let tree = [("both", 1), ("dict", 2), ("direct", 3), ("last", 3)];
    assert_eq!(sorted(read.tree), named(&tree));
}

/// The page of `pdf` that `destination`, as a file writes it, goes to.
fn page_of(pdf: &Document, destination: &str) -> Option<usize> {
    let other = three_pages("", &[format!("<< /Dest {destination} >>")]);
    let holder: Dict<'_> = other.xref().get(ObjRef::new(6, 0).into()).unwrap();
    let Some(Action::GoTo(destination)) = action(&holder) else {
        panic!("no destination: {destination}")
    };
    Destinations::default().page(pdf, &destination)
}

#[test]
fn a_destination_is_found_by_its_page_and_by_its_name() {
    let pdf = three_pages(TREE, &["<< /Names [(two) [4 0 R /Fit]] >>".into()]);
    let page = |destination: &str| page_of(&pdf, destination);
    assert_eq!(page("[5 0 R /Fit]"), Some(3));
    assert_eq!(page("[1 /Fit]"), Some(2));
    assert_eq!(page("(two)"), Some(2));
    assert_eq!(page("/two"), Some(2));
    assert_eq!(page("(three)"), None);
    assert_eq!(page("[3 /Fit]"), None);
    assert_eq!(page("[2 0 R /Fit]"), None);
    assert_eq!(page("7"), None);
}

#[test]
fn a_name_in_both_tables_is_of_the_one_its_kind_belongs_to() {
    let pdf = three_pages(
        "/Dests << /both [4 0 R /Fit] /old [4 0 R /Fit] >> /Names << /Dests 6 0 R >>",
        &["<< /Names [(both) [5 0 R /Fit] (new) [5 0 R /Fit]] >>".into()],
    );
    let page = |destination: &str| page_of(&pdf, destination);
    assert_eq!(page("(both)"), Some(3));
    assert_eq!(page("/both"), Some(2));
    // Files that mix the two up are followed too.
    assert_eq!(page("(old)"), Some(2));
    assert_eq!(page("/new"), Some(3));
}

#[test]
fn a_tree_of_names_that_loops_ends() {
    let pdf = three_pages(
        TREE,
        &[
            "<< /Kids [6 0 R 7 0 R 7 0 R] >>".into(),
            "<< /Kids [7 0 R 6 0 R 8 0 R] /Names [(a) [3 0 R /Fit]] >>".into(),
            "<< /Kids [7 0 R] /Names [(b) [4 0 R /Fit]] >>".into(),
        ],
    );
    assert_eq!(names(&pdf), named(&[("a", 1), ("b", 2)]));
}

#[test]
fn a_tree_of_names_is_read_as_deep_as_the_limit() {
    // A chain of nodes, each with a name: the root is at depth 0.
    let node = |at: usize| {
        let name = format!("/Names [({at:03}) [3 0 R /Fit]]");
        format!("<< {name} /Kids [{} 0 R] >>", at + 7)
    };
    let nodes: Vec<String> = (0..DEEPEST + 5).map(node).collect();
    let names = names(&three_pages(TREE, &nodes));
    assert_eq!(names.len(), DEEPEST + 1);
}

#[test]
fn nodes_past_the_limit_are_not_looked_at() {
    // The same empty node over and over, and then one with a name.
    let of = |empty: usize| {
        let root = format!("<< /Kids [{} 8 0 R] >>", "7 0 R ".repeat(empty));
        let name = "<< /Names [(a) [3 0 R /Fit]] >>".to_owned();
        names(&three_pages(TREE, &[root, "<< >>".into(), name]))
    };
    assert_eq!(of(MOST_NODES - 2), named(&[("a", 1)]));
    assert_eq!(of(MOST_NODES), []);
}

#[test]
fn names_past_the_limit_are_not_looked_at() {
    // Names of no page, and then a good one.
    let of = |none: usize| {
        let node = format!("<< /Names [{} (a) [3 0 R /Fit]] >>", "() 0 ".repeat(none));
        names(&three_pages(TREE, &[node]))
    };
    assert_eq!(of(MOST_NAMES - 1), named(&[("a", 1)]));
    assert_eq!(of(MOST_NAMES), []);
}

#[test]
#[ignore = "slow"]
fn the_bytes_of_the_names_have_a_limit() {
    // Names of a megabyte each, told apart by their last byte.
    let long = "n".repeat(1_000_000);
    let entries: String = (0..70)
        .map(|at| format!("({long}{at:02}) [3 0 R /Fit] "))
        .collect();
    let names = names(&three_pages(TREE, &[format!("<< /Names [{entries}] >>")]));
    assert_eq!(names.len(), MOST_BYTES / 1_000_002);
}

#[test]
fn names_are_not_read_past_their_time() {
    let pdf = three_pages(TREE, &["<< /Names [(a) [3 0 R /Fit]] >>".into()]);
    assert_eq!(sorted(read(&pdf, Instant::now()).tree), []);
}

#[test]
fn a_page_listed_twice_is_the_first() {
    let objects = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
        "<< /Type /Pages /Kids [3 0 R 4 0 R 4 0 R] /Count 3 >>".to_owned(),
        "<< /Type /Page /Parent 2 0 R >>".to_owned(),
        "<< /Type /Page /Parent 2 0 R >>".to_owned(),
    ];
    let pdf = Document::new(Arc::new(pdf_of(&objects))).unwrap();
    let destinations = Destinations::default();
    let pages = destinations.pages(&pdf);
    assert_eq!(pages.get(&ObjRef::new(4, 0)), Some(&2));
}
