use super::*;

#[test]
fn a_long_line_is_shortened() {
    let line = "x".repeat(300);
    assert_eq!(first_lines(&line), Some(format!("{}…", "x".repeat(200))));
    assert_eq!(first_lines(" \n\n"), None);
}

#[test]
fn a_stack_frame_ends_with_its_place_in_a_file() {
    for frame in [
        "Parser.parseError (https://x.invalid/a.js:1:2)",
        "    at #evaluate (file:///x/b.js:3:4)",
        "Parser.parse (/usr/lib/x.js:10:20)",
        "    at async run (node:internal/main:5:7)",
        "    at /usr/lib/x.js:1:2",
    ] {
        assert!(is_stack_frame(frame), "{frame}");
    }
    // Lines of a message that look a little like one.
    for line in [
        "at least one node is needed",
        "at position 5",
        "...B(Docs http://x.org)",
        "Expecting 'SQE', got 'PE' (line 3)",
    ] {
        assert!(!is_stack_frame(line), "{line}");
    }
}

#[test]
fn at_most_five_lines_tell_why() {
    let said = "\n one\ntwo\n\n  three\nfour\nfive\nsix\n";
    assert_eq!(
        first_lines(said),
        Some("one\ntwo\n  three\nfour\nfive".to_owned())
    );
}
