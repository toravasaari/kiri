#!/usr/bin/env python3
"""Tests of scripts/dead-code.py: its pure parts, with no cargo run. Run by
hand after changing the script, and by CI; not part of `make check`:

    python3 scripts/test_dead_code.py
"""

import importlib.util
import json
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location("dead_code", HERE / "dead-code.py")
dc = importlib.util.module_from_spec(spec)
spec.loader.exec_module(dc)
mm = dc.load_module_map()
# -I keeps this folder off the import path, so the helper is loaded by path.
helpers = importlib.util.spec_from_file_location(
    "test_module_map", HERE / "test_module_map.py"
)
test_module_map = importlib.util.module_from_spec(helpers)
helpers.loader.exec_module(test_module_map)
tree = test_module_map.tree

LIB = """//! The library.

pub mod a;
pub mod b;

#[cfg(test)]
mod testing;

// Shared with the integration tests.
#[cfg(test)]
extern crate self as kiri;
#[cfg(test)]
#[path = "../tests/it/common/steps.rs"]
#[allow(dead_code)]
pub(crate) mod steps;
"""
MAIN = "//! The binary.\n\nmod cli;\n\nfn main() {}\n"


def warning(text, spans, code="dead_code", level="warning"):
    message = {
        "code": {"code": code},
        "level": level,
        "message": text,
        "spans": [
            {
                "file_name": path,
                "line_start": line,
                "is_primary": True,
                "text": [{"text": source, "highlight_start": 1, "highlight_end": len(source) + 1}],
            }
            for path, line, source in spans
        ],
    }
    return json.dumps({"reason": "compiler-message", "message": message})


class Rewrite(unittest.TestCase):
    def test_main_gets_the_modules_and_the_test_items(self):
        out = dc.rewrite_main(MAIN, LIB)
        self.assertTrue(out.startswith(MAIN))
        tail = out[len(MAIN) :].splitlines()
        self.assertEqual(
            [line for line in tail if line],
            [
                "extern crate self as kiri;",
                "mod a;",
                "mod b;",
                "#[cfg(test)]",
                "mod testing;",
                "#[cfg(test)]",
                '#[path = "../tests/it/common/steps.rs"]',
                "#[allow(dead_code)]",
                "pub(crate) mod steps;",
            ],
        )

    def test_extern_crate_self_is_not_carried_over_twice(self):
        out = dc.rewrite_main(MAIN, LIB)
        self.assertEqual(out.count("extern crate self as kiri;"), 1)

    def test_lib_section_is_removed(self):
        manifest = '[package]\nname = "x"\n\n[lib]\nname = "kiri"\n\n[[bin]]\nname = "kiri"\n'
        self.assertEqual(
            dc.remove_lib_section(manifest),
            '[package]\nname = "x"\n\n[[bin]]\nname = "kiri"\n',
        )

    def test_lib_section_at_the_end(self):
        self.assertEqual(dc.remove_lib_section('[a]\nx = 1\n[lib]\nname = "k"\n'), "[a]\nx = 1\n")


class Sync(unittest.TestCase):
    def test_copy_keeps_times_and_drops_gone_files(self):
        source_dir, source = tree({"a.rs": "a", "b.rs": "b"})
        self.addCleanup(source_dir.cleanup)
        root, target = source.parent, source.parent / "target/dead-code/copy"
        (root / "target").mkdir()
        (root / "target/x").write_text("x")
        dc.sync(root, target, {})
        self.assertTrue((target / "src/a.rs").exists())
        self.assertFalse((target / "target").exists())
        before = (target / "src/a.rs").stat().st_mtime_ns
        (root / "src/b.rs").unlink()
        dc.sync(root, target, {})
        self.assertEqual((target / "src/a.rs").stat().st_mtime_ns, before)
        self.assertFalse((target / "src/b.rs").exists())


class Messages(unittest.TestCase):
    def test_one_item(self):
        out = dc.read_items(
            warning("function `foo` is never used", [("src/a.rs", 3, "foo")])
        )
        self.assertEqual(out, {("src/a.rs", 3, "function", "foo")})

    def test_several_names_give_several_items(self):
        out = dc.read_items(
            warning(
                "methods `a` and `b` are never used",
                [("src/a.rs", 3, "a"), ("src/a.rs", 9, "b")],
            )
        )
        self.assertEqual(
            out, {("src/a.rs", 3, "method", "a"), ("src/a.rs", 9, "method", "b")}
        )

    def test_unused_import(self):
        out = dc.read_items(
            warning("unused import: `x::y`", [("src/a.rs", 1, "x::y")], code="unused_imports")
        )
        self.assertEqual(out, {("src/a.rs", 1, "import", "x::y")})

    def test_other_lints_files_and_levels_are_left_out(self):
        text = "\n".join(
            [
                warning("unused variable: `v`", [("src/a.rs", 1, "v")], code="unused_variables"),
                warning("function `f` is never used", [("crates/c/src/a.rs", 1, "f")]),
                warning("function `g` is never used", [("src/a.rs", 1, "g")], level="error"),
                "not json",
            ]
        )
        self.assertEqual(dc.read_items(text), set())


class Tags(unittest.TestCase):
    def item(self, name):
        return ("src/a.rs", 1, "function", name)

    def tags(self, default, minimal, test):
        rows = dc.tag_items(
            {self.item(n) for n in default},
            {self.item(n) for n in minimal},
            {self.item(n) for n in test},
        )
        return {item[3]: tags for item, tags in rows}

    def test_tags(self):
        got = self.tags(
            default=["plain", "tested", "d"], minimal=["plain", "tested", "m"], test=["plain", "d"]
        )
        self.assertEqual(
            got,
            {
                "plain": [],
                "tested": ["tests"],
                "d": ["default only"],
                "m": ["minimal only"],
            },
        )

    def test_default_only_item_used_by_unit_tests_has_both_tags(self):
        self.assertEqual(self.tags(["x"], [], []), {"x": ["tests", "default only"]})


class Grouping(unittest.TestCase):
    def test_grouped_by_part_in_order(self):
        rows = [
            ((p, 1, "function", "f"), [])
            for p in ["src/term/a.rs", "src/session/b.rs", "src/typeset/c.rs", "src/main.rs"]
        ]
        groups = dc.group_by_part(rows, mm.part_of, mm.TITLES, mm.PARTS)
        self.assertEqual(
            [(title, [r[0][0] for r in part]) for title, part in groups],
            [
                (mm.TITLES["typeset"], ["src/typeset/c.rs"]),
                (mm.TITLES["session"], ["src/session/b.rs"]),
                (mm.TITLES["platform"], ["src/term/a.rs", "src/main.rs"]),
            ],
        )

    def test_report_lines_and_counts(self):
        rows = [(("src/typeset/c.rs", 4, "function", "f"), ["tests"])]
        text = dc.report(rows, mm)
        self.assertIn("  src/typeset/c.rs:4 function f [tests]", text)
        self.assertTrue(text.splitlines()[-1].startswith("1 items (0 unused imports)"))


if __name__ == "__main__":
    unittest.main()
