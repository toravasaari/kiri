//! No global mutable state (AGENTS.md, "Architecture rules"), as a test.
//!
//! The guard reads the non-test code of `src/` and of each workspace crate's
//! `src/`, and finds:
//!
//! - every `static mut`;
//! - every `static` inside `thread_local!` or `lazy_static!`, by its own name,
//!   so that an allowed one does not let a second in the same block pass;
//! - every other `static` whose type names a type with inner mutability
//!   (`Cell`, `RefCell`, `OnceCell`, `UnsafeCell`, `LazyCell`, `Mutex`,
//!   `RwLock`, an `Atomic…`), or is a raw `*mut` pointer. The names are
//!   matched whole: kiri's own `CellText` or `Cells` are no `Cell`;
//! - the `static` marked `#[global_allocator]`, whatever its type, and that
//!   kiri has one, the heap limit's (`src/heap.rs`).
//!   That count reads `src/`, each workspace crate's `src/` and `tests/`, and
//!   not a crate's own `tests/` or `examples/`, which build binaries apart.
//!
//! `OnceLock` and `LazyLock` of a value without inner mutability are set
//! once and then only read, and tables of constants are not state; both
//! pass. What stays is in `ALLOWED`, with why, and that list can only
//! shrink: an entry the code no longer holds fails too. A new entry is the
//! maintainer's decision.
//!
//! What it does not see: a `static` that a macro other than those two
//! makes; state behind an `Arc<Mutex<…>>` that a function hands to
//! everybody, which is no `static`; a type of kiri's own that holds a
//! `Mutex` inside; and the state the process has outside the code's
//! statics, such as the panic hook (`src/term/screen.rs`) and the signal
//! handlers (`src/term/interrupt.rs`), which are set on purpose in the
//! terminal layer.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use crate::rust_source::{
    Strings, code_only, is_ident, item_end, non_test_sources, rust_files, whole_names,
};

/// The global mutable state that stays, as (file, name, why).
const ALLOWED: &[(&str, &str, &str)] = &[
    (
        "src/heap.rs",
        "HEAP",
        "the global allocator is the process's own, and the heap limit of kiri's \
         worker has to count every allocation, whoever makes it: only the allocator \
         sees them all. It counts only once the worker sets the limit; in the pager \
         it passes every call through",
    ),
    (
        "src/panics.rs",
        "CATCHING",
        "the panic hook is the process's own, and it asks whether the panic on its \
         thread is one that `panics::catch` catches: a flag of the thread is the one \
         place it can ask",
    ),
];

/// The types whose values can change behind a shared reference.
const INNER_MUTABILITY: &[&str] = &[
    "Cell",
    "RefCell",
    "OnceCell",
    "UnsafeCell",
    "LazyCell",
    "Mutex",
    "RwLock",
];

#[test]
#[ignore = "slow"]
fn no_code_keeps_global_mutable_state() {
    let mut found = BTreeSet::new();
    for src in source_roots() {
        for source in non_test_sources(&src, Strings::Blank) {
            for (line, name) in globals(&source.code) {
                found.insert((source.shown.clone(), line, name));
            }
        }
    }
    let allowed: BTreeSet<(&str, &str)> = ALLOWED
        .iter()
        .map(|&(file, name, _)| (file, name))
        .collect();
    let new: Vec<String> = found
        .iter()
        .filter(|(file, _, name)| !allowed.contains(&(file.as_str(), name.as_str())))
        .map(|(file, line, name)| format!("  {file}:{line}: {name}"))
        .collect();
    let gone: Vec<String> = allowed
        .iter()
        .filter(|&&(file, name)| !found.iter().any(|(f, _, n)| f == file && n == name))
        .map(|(file, name)| format!("  {file}: {name}"))
        .collect();
    assert!(
        new.is_empty(),
        "code keeps global mutable state (AGENTS.md, \"Architecture rules\"):\n{}\n\
         Pass the state to what needs it instead. If it has to stay, adding it to \
         ALLOWED with why is the maintainer's decision.\n",
        new.join("\n")
    );
    assert!(
        gone.is_empty(),
        "listed in ALLOWED but no longer in the code:\n{}\n\
         Remove those entries: the list can only shrink.\n",
        gone.join("\n")
    );
}

#[test]
fn kiri_has_one_global_allocator() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = Vec::new();
    for dir in source_roots().into_iter().chain([root.join("tests")]) {
        rust_files(&dir, &mut files);
    }
    // A file is named once for each allocator it has.
    let found: Vec<String> = files
        .iter()
        .flat_map(|file| {
            let code = code_only(&fs::read_to_string(file).unwrap(), Strings::Blank);
            let shown = format!("  {}", file.strip_prefix(root).unwrap().display());
            std::iter::repeat_n(shown, allocators(&code))
        })
        .collect();
    assert!(
        found == ["  src/heap.rs"],
        "kiri has one `#[global_allocator]`, `HEAP` in src/heap.rs, the one \
         exception to \"No global mutable state\" that counts the heap \
         (AGENTS.md); found it in:\n{}\n",
        found.join("\n")
    );
}

/// `src/` and the `src/` of each workspace crate.
fn source_roots() -> Vec<PathBuf> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut roots = vec![root.join("src")];
    let mut crates: Vec<PathBuf> = fs::read_dir(root.join("crates"))
        .unwrap()
        .map(|entry| entry.unwrap().path().join("src"))
        .filter(|src| src.is_dir())
        .collect();
    assert!(!crates.is_empty(), "no workspace crates under crates/");
    crates.sort();
    roots.extend(crates);
    roots
}

/// The global mutable state in `code`, which has no comments, strings or
/// test code, as (line number, name).
fn globals(code: &str) -> Vec<(usize, String)> {
    let blocks: Vec<(usize, usize)> = ["thread_local!", "lazy_static!"]
        .iter()
        .flat_map(|name| whole_names(code, name).map(|at| (at, item_end(code, at + name.len()))))
        .collect();
    // The first `static` after each `#[global_allocator]` is the allocator.
    let allocator_statics: Vec<usize> = allocator_attributes(code)
        .filter_map(|end| {
            whole_names(&code[end..], "static")
                .next()
                .map(|at| end + at)
        })
        .collect();
    let mut found = Vec::new();
    for at in whole_names(code, "static") {
        if code[..at].ends_with('\'') {
            continue; // A lifetime: `&'static str`.
        }
        let rest = code[at + "static".len()..].trim_start();
        let (mutable, rest) = match rest.strip_prefix("mut") {
            Some(after) if !after.starts_with(is_ident) => (true, after.trim_start()),
            _ => (false, rest),
        };
        // `lazy_static!` writes `static ref NAME`.
        let rest = match rest.strip_prefix("ref") {
            Some(after) if !after.starts_with(is_ident) => after.trim_start(),
            _ => rest,
        };
        let name: String = rest.chars().take_while(|&c| is_ident(c)).collect();
        if name.is_empty() {
            continue;
        }
        let in_block = blocks
            .iter()
            .any(|&(start, end)| (start..end).contains(&at));
        let ty = rest[name.len()..]
            .trim_start()
            .strip_prefix(':')
            .map(type_text);
        if mutable || in_block || allocator_statics.contains(&at) || ty.is_some_and(changes) {
            found.push((code[..at].matches('\n').count() + 1, name));
        }
    }
    found
}

/// The type after a `static`'s colon: up to its `=` or, with no value, its
/// `;`, outside brackets (`[u8; 4]`). An `=` of `==`, `=>`, `<=`, `>=` or
/// `!=` is inside the type.
fn type_text(after_colon: &str) -> &str {
    let bytes = after_colon.as_bytes();
    let mut depth = 0i32;
    let mut end = bytes.len();
    for (i, &byte) in bytes.iter().enumerate() {
        match byte {
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => depth -= 1,
            b';' if depth <= 0 => {
                end = i;
                break;
            }
            b'=' if depth <= 0 => {
                let next = bytes.get(i + 1).copied();
                let before = i.checked_sub(1).map(|j| bytes[j]);
                if !matches!(next, Some(b'=' | b'>'))
                    && !matches!(before, Some(b'=' | b'<' | b'>' | b'!'))
                {
                    end = i;
                    break;
                }
            }
            _ => {}
        }
    }
    &after_colon[..end]
}

/// Whether a type lets its value change behind a shared reference, or is
/// a raw pointer to a mutable one (`*mut`). A `&mut` in an argument of a
/// function pointer, as in a table of handlers, changes nothing.
fn changes(ty: &str) -> bool {
    let raw_mut = ty.split_whitespace().collect::<String>().contains("*mut");
    raw_mut
        || ty
            .split(|c: char| !is_ident(c))
            .any(|name| name.starts_with("Atomic") || INNER_MUTABILITY.contains(&name))
}

#[test]
fn the_guard_finds_mutable_statics_and_lets_constant_ones_pass() {
    let names =
        |code: &str| -> Vec<String> { globals(code).into_iter().map(|(_, name)| name).collect() };
    assert_eq!(names("static A: AtomicUsize = AtomicUsize::new(0);"), ["A"]);
    assert_eq!(
        names("pub(crate) static B: Mutex<Vec<u8>> = Mutex::new(Vec::new());"),
        ["B"]
    );
    assert_eq!(names("static mut C: u8 = 0;"), ["C"]);
    assert_eq!(names("static R: * mut u8 = std::ptr::null_mut();"), ["R"]);
    assert!(names("static HANDLERS: &[fn(&mut Pager)] = &[quit];").is_empty());
    assert_eq!(
        names("static L: OnceLock<Mutex<u8>> = OnceLock::new();"),
        ["L"]
    );
    assert_eq!(names("extern \"C\" { static E: AtomicU8; }"), ["E"]);
    assert_eq!(names("static P: *mut u8 = std::ptr::null_mut();"), ["P"]);
    // Multiline, as `src/typeset/driver.rs` has one.
    assert_eq!(
        names("static BUDGET: std::cell::Cell<Option<Duration>> =\n    const { Cell::new(None) };"),
        ["BUDGET"]
    );
    // Each static of a thread-local block, by its own name, whatever its type.
    assert_eq!(
        names("thread_local! {\n    static A: u8 = 0;\n    static B: Cell<u8> = Cell::new(0);\n}"),
        ["A", "B"]
    );
    assert_eq!(
        names("lazy_static! {\n    static ref R: Vec<u8> = Vec::new();\n}"),
        ["R"]
    );
    assert!(names("static TABLE: &[(&str, &str)] = &[];").is_empty());
    assert!(names("static S: OnceLock<SyntaxSet> = OnceLock::new();").is_empty());
    assert!(names("static CELLS: [CellText; 2] = [CellText::A, CellText::B];").is_empty());
    assert!(
        names("static N: [Cells; 1] = [Cells::new()]; static M: MutexGuardLike = X;").is_empty()
    );
    assert!(names("fn f() -> &'static str { \"\" } fn g<T: 'static>() {}").is_empty());
    assert!(names("static Q: Wrap<{ A >= B }> = Wrap;").is_empty());
}

#[test]
fn the_global_allocator_is_global_state_whatever_its_type() {
    let names =
        |code: &str| -> Vec<String> { globals(code).into_iter().map(|(_, name)| name).collect() };
    assert_eq!(
        names("#[global_allocator]\npub static HEAP: Heap = Heap::new();"),
        ["HEAP"]
    );
    assert_eq!(
        names("# [ global_allocator ] static A: System = System;"),
        ["A"]
    );
    assert!(names("static B: Heap = Heap::new();").is_empty());
    assert_eq!(
        allocators("#[global_allocator]\nstatic A: System = System;"),
        1
    );
    assert_eq!(
        allocators("fn global_allocator() {} let global_allocator = 1;"),
        0
    );
}

#[test]
fn a_line_number_is_the_statics_own() {
    assert_eq!(globals("\n\nstatic mut X: u8 = 0;"), [(3, "X".to_owned())]);
}

/// How many `#[global_allocator]` attributes `code` has.
fn allocators(code: &str) -> usize {
    allocator_attributes(code).count()
}

/// Where each `#[global_allocator]` attribute of `code` ends.
fn allocator_attributes(code: &str) -> impl Iterator<Item = usize> + '_ {
    whole_names(code, "global_allocator")
        .filter(|&at| {
            let before = code[..at].trim_end();
            before
                .strip_suffix('[')
                .is_some_and(|before| before.trim_end().ends_with('#'))
        })
        .map(|at| at + "global_allocator".len())
}
