//! A test's name and its `#[ignore]` agree (AGENTS.md, "Testing"), as a test.
//!
//! What runs where is chosen by the name: `make check` leaves out the tests
//! whose name ends in `__child`, `__manual`, `__known_bug` or `__monthly`,
//! and `#[ignore]` leaves a test out of `make check-fast`. A test that keeps
//! its suffix after its `#[ignore]` is taken off would so run in
//! `check-fast` and in no full run, and nothing else would show it.

use std::fs;
use std::path::Path;

use crate::rust_source::{Strings, code_only, rust_files};

/// The suffixes of the tests that no full run runs.
const LEFT_OUT: &[&str] = &["__child", "__manual", "__known_bug", "__monthly"];

/// What `#[ignore]` says of a test.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Ignored {
    No,
    Slow,
    /// Any other reason, or none.
    Other,
}

/// Each test of `source`: its line, its name and its `#[ignore]`.
fn tests(source: &str) -> Vec<(usize, String, Ignored)> {
    // Read where comments and strings are blank, so that code quoted in them
    // is not taken for a test; the reason is read from the source itself.
    let code = code_only(source, Strings::Blank);
    let mut found = Vec::new();
    let (mut depth, mut is_test, mut ignored) = (0i32, false, Ignored::No);
    for (at, (line, written)) in code.lines().zip(source.lines()).enumerate() {
        let line = line.trim();
        if depth > 0 || line.starts_with("#[") {
            is_test |= line.starts_with("#[test]");
            if line.starts_with("#[ignore") {
                ignored = match written.contains("\"slow\"") {
                    true => Ignored::Slow,
                    false => Ignored::Other,
                };
            }
            depth += line.matches('[').count() as i32 - line.matches(']').count() as i32;
            continue;
        }
        if line.is_empty() {
            continue;
        }
        let name = line.split_once("fn ").and_then(|(_, rest)| {
            rest.split(|c: char| !c.is_alphanumeric() && c != '_')
                .next()
        });
        if let Some(name) = name.filter(|_| is_test) {
            found.push((at + 1, name.to_owned(), ignored.clone()));
        }
        (is_test, ignored) = (false, Ignored::No);
    }
    found
}

/// What is wrong with a test of this `name` and `#[ignore]`.
fn fault(name: &str, ignored: &Ignored) -> Option<&'static str> {
    let left_out = LEFT_OUT.iter().any(|suffix| name.ends_with(suffix));
    if left_out {
        return (*ignored != Ignored::Other).then_some(
            "has a suffix that full runs leave out, but no `#[ignore]` with a reason of its own",
        );
    }
    if name.ends_with("__sampled") {
        return (*ignored != Ignored::No).then_some("is sampled and ignored");
    }
    (*ignored == Ignored::Other)
        .then_some("is ignored for another reason than slow, and has no suffix for it")
}

#[test]
fn each_tests_name_and_ignore_agree() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = Vec::new();
    for folder in ["src", "tests", "crates"] {
        rust_files(&root.join(folder), &mut files);
    }
    let (mut faults, mut left_out, mut slow) = (Vec::new(), 0, 0);
    for file in files {
        let source = fs::read_to_string(&file).unwrap();
        for (line, name, ignored) in tests(&source) {
            left_out += usize::from(ignored == Ignored::Other);
            slow += usize::from(ignored == Ignored::Slow);
            if let Some(fault) = fault(&name, &ignored) {
                let shown = file.strip_prefix(root).unwrap_or(&file).display();
                faults.push(format!("{shown}:{line}: {name} {fault}"));
            }
        }
    }
    assert!(faults.is_empty(), "{}", faults.join("\n"));
    // The reading above found the marks at all.
    assert!(left_out > 40 && slow > 200, "{left_out} {slow}");
}

#[test]
fn a_name_and_ignore_that_disagree_are_found() {
    let source = r##"
#[test]
fn a__known_bug() {}
#[test]
#[ignore = "slow"]
fn b__child() {}
#[test]
#[ignore = "a measurement"]
fn c() {}
#[test]
#[ignore]
fn d() {}
#[test]
#[ignore = "slow"]
fn e__sampled() {}
#[test]
#[ignore = "slow"]
fn f() {}
#[test]
#[ignore = "B43"]
fn g__known_bug() {}
/// #[test] #[ignore] in a comment, and in a string: "#[test]"
fn h() {}
"##;
    let faulty: Vec<String> = tests(source)
        .into_iter()
        .filter(|(_, name, ignored)| fault(name, ignored).is_some())
        .map(|(_, name, _)| name)
        .collect();
    assert_eq!(faulty, ["a__known_bug", "b__child", "c", "d", "e__sampled"]);
}
