# AGENTS.md

Instructions for coding agents working on kiri. Read this file in full before
your first edit. Human-facing documentation starts at [README.md](README.md).

## Project

kiri renders Markdown documents in the kitty terminal so that they look close
to what a browser would show: real large headings through kitty's text sizing
protocol, images, formulas and diagrams through the graphics protocol, and
clickable links. It is written in Rust and ships as a single binary, `kiri`.

- Direction and phases: [docs/roadmap.md](docs/roadmap.md)
- Design and module boundaries: [docs/architecture.md](docs/architecture.md)

## Code that lasts

kiri's code is made to stand the test of time. When fixing a problem or a bug,
prefer the solution that fixes the problem more widely and is more useful in
the long run.

## Language

- Everything committed is in English: code, comments, docs, commit messages.
- Write what the code or the program does, in words a reader understands
  without knowing the code. Code and programs do not say, tell or speak:
  they define, show, report, log or record things. For example, "defined in
  one place", not "said once"; "the status line shows the address", not "the
  status line tells where it goes". A document or a section may tell the
  reader something. "Asks" and "answers" are right when a query is really
  sent, such as to the terminal.
- A heading names its subject plainly: "Splitting large files", not "Splits
  along seams".

## Source of truth

- The code and its tests describe current behaviour. Docs describe intent and
  rationale; when they disagree with the code, say so instead of guessing.
- Plans and specs are working notes. Keep them out of the committed tree,
  and never reference them from committed files.

## Architecture rules

- The pipeline is parse -> document model -> backend. Parsing does not
  depend on terminals; backends do not depend on Markdown syntax.
- Every escape sequence of a terminal protocol that kiri uses lives in
  that protocol's place: kitty's under `src/present/kitty/`, sixel's under
  `src/present/sixel/`, and tmux's passthrough in `src/present/tmux.rs`.
  docs/module-map.md and "Where a new thing goes" in docs/architecture.md
  put them in the terminal layer.
  Other backends (HTML, pixel rendering) and terminals without kitty's
  protocols must stay possible without touching the parser or the document
  model.
- Rendering writes to a `std::io::Write` and takes terminal capabilities as
  input. Capability detection and other terminal I/O happen in one place
  (`src/term/`), so renderers stay pure and testable.
- No global mutable state. The one written exception is the heap counter of
  the global allocator (`src/heap.rs`): it counts the live heap only once
  kiri's worker sets a heap limit, and in the pager it passes every
  allocation through. It does not cover the stack or memory mapped
  directly with `mmap`. `tests/it/guard_global_state.rs` keeps it to that
  one allocator.

## Placement

- New code goes where docs/module-map.md and "Where a new thing goes" in
  docs/architecture.md put it.
  When the map has no place for it, put it in the module closest to what
  it does and write a ledger entry (below). Do not copy code, compress it
  or move it to an unrelated file to get past a guard.
- A reviewer checks the placement of new code against the map.

## Ledger

When you do something other than a rule, the map of modules or your plan
says, or you see something outside your task that looks wrong, write it
down and go on. Do not stop to ask, and do not work round the rule.

- An entry is a file of its own in `.local/ledger/`, which is not in git,
  named by the date, the branch and the subject, such as
  `2026-11-13-refactor-c-line-engine-cap.md`.
- It tells its kind (a deviation or a doubt), where (the file and the
  function, and the commit), what you were doing, what you did, what you
  would have done with a free hand, and what it costs if it stays.
- In a deviation, choose what is easiest to see and to undo: the code
  stays in one piece, where a reader would look for it.
- In a doubt, leave the code as it is.
- Stop and ask the maintainer only when the choice changes what kiri does
  for its user, or cannot be undone.
- Name the entries you wrote in your report or your last message.

## Commands

Run everything through `make` so local runs match CI:

- `make check` runs formatting check, the module map check, the check of the
  example PDFs, clippy with warnings as errors, the test suite, and the
  licence check of `make licences` when `cargo-deny` is installed. This is
  the definition of done.
- `make check-fast` runs the formatting check, the module map check, and clippy
  and the tests of the default build, without the ignored tests (the slow ones,
  see Testing). `make clippy` also lints the build without the default
  features. The tests named `__sampled`, which go through every example and
  fixture document, run on a sample of four documents: the ones
  `KIRI_DOCS=4:<id>` picks, with `<id>` the short id of the last commit, so the
  sample changes with each commit. `test-<area>` and `check-<area>` use the
  same sample. `make check` and `make test-slow` run them on every document. To
  run a failure again on its document, use `KIRI_DOCS=<file name>.md`; the
  failing test prints the sample's names. The check of a count, and the check
  that every known difference is seen, run only on every document.
- `make module-map` writes `docs/module-map.md` from the first sentences of
  the `//!` documents of `src/`, as `make fmt` writes the formatting;
  `make module-map-check` fails when the page is out of date. Run `make
  module-map` after changing the first sentence of a `//!` document, and
  commit the page with it.
- `make example-pdfs` writes `examples/S11a-pdf.pdf` and
  `examples/S11b-long.pdf` from `tests/fixtures/pdf/examples.py` (it needs
  Pillow). Each PDF carries a digest of `examples.py`, `writer.py` and the
  embedded font, and `make example-pdfs-check` compares it with the digest of
  those files as they are now, so it does not see a PDF changed by hand.
  After a change to `examples.py`, `writer.py` or either PDF, a comment in a
  script included, run `make example-pdfs`, look at the changed pages, and run
  `make example-pdfs-check` before the commit: `check-fast` leaves it out.
- `make check-<area>` does the same for one part of kiri: `make
  check-typeset` runs the formatting check, clippy and the tests of
  `src/typeset`, and so on for each module at the top of `src/` that has
  tests; `make check-it` does it for the tests in `tests/it`.
- `make test-<area>` and `make test-it` run only those tests, without the
  formatting check and clippy: `make test-typeset` runs the tests of
  `src/typeset`. Type `make test-` or `make check-` and press Tab twice to
  list the parts.
- `make test-slow` runs only the slow tests and the `__sampled` tests, on
  every document, with and without the default features.
- `make test-scripts` runs the tests of `scripts/` (every `scripts/test_*.py`);
  run it after a change to `scripts/`. It is not part of `make check`.
- `make test` runs the suite with cargo-nextest, which every target that runs
  Rust tests needs (`cargo install --locked cargo-nextest`).
- `make build` compiles everything `make check` needs without running
  it, so a later `make check` finds most of the build done.
- `make sweep` runs `scripts/sweep.py`, which deletes the compiled units and
  incremental data in `target/` that cargo has not used for 7 days, and then
  the least recently used ones until `target/` is under 100 GB. Finished
  programs and logs stay. `make check` runs it after a passing run; it skips
  itself in a container. No cargo-sweep is needed. `python3 scripts/sweep.py
  --dry-run` lists what would go; its tests are `scripts/test_sweep.py`.
- `make props` runs only the property tests, with `PROPTEST_CASES` cases
  each (10000 by default); `make check` runs them with a few cases. A
  property that fails gets its smallest case as an ordinary test first. It
  also runs the `__monthly` tests, which `make check` leaves out.
- `make fmt` formats the code.
- Run `make check` and the other checks in the foreground. A job started
  in the background of a non-interactive shell, as `( make check & )` or
  `nohup make check`, inherits SIGINT as ignored, and a few tests of
  signals and stopping programs then fail although the code is fine.
- Give the tool call that runs a check a `timeout` of 600000: without one,
  the tool moves a call that takes over two minutes to the background. If
  that happens anyway, wait for the completion notice and then read the
  output; do not poll with `sleep` or `pgrep`, because `pgrep -f` finds the
  waiting shell's own command line and never ends.
- `make licences` fails when a dependency has a licence that `deny.toml` does
  not list. `make notices` makes the third-party notices of a release,
  `target/notices/THIRD-PARTY-NOTICES.md`; it needs `cargo-about`
  (`cargo install --locked --features cli cargo-about`).
- `make build-release` builds the optimised binary, `target/release/kiri`.
- `make patch-release`, `make minor-release` and `make major-release` make
  a release: they raise the version, date the changelog, run the checks, and
  commit and tag the result, without pushing. This is the maintainer's work,
  done on `master`. `make release-version VERSION=x.y.z` tags a version by
  name, `DRY_RUN=1` shows what would happen, and `make release-undo` takes
  back a release that is not pushed. See `scripts/release.sh`.
- `cargo run -- <file.md>` renders a document in the current terminal.
- `make roadmap-open` lists the parts of docs/roadmap.md that are not done,
  with their line numbers; read the lines of the parts you need instead of
  the whole roadmap.
- `make dead-code` lists the code nothing in kiri uses, by part, one line
  `path:line kind name` each. It builds the library inside the binary in a
  copy under `target/dead-code/`, because rustc takes a `pub` item of a
  library as used; the first run builds the dependencies, a rerun checks only
  kiri. `allow(dead_code)` does not hide an item from it. It fails only when
  a build fails. A tag ends a line: `[tests]` means no production code uses
  the item and unit tests do, in both builds, and `tests/it/` may too;
  `[default only]` or `[minimal only]` means it is dead with the default
  features or without them, and not in the other build.
- What to do with a line of `make dead-code`: tagged `tests`, put the item
  behind `#[cfg(test)]`, or into its file's tests module. Tagged `default
  only` or `minimal only`, put it behind the `cfg(feature = ...)` that uses
  it, or delete it. An unused import is deleted, or put behind `#[cfg(test)]`
  when tagged `tests`. An untagged item is used by no unit test: delete it.
  After each change `cargo check --tests` must pass. When it fails,
  `tests/it/` uses the item: keep it and mark it with
  `#[cfg_attr(kiri_dead_code, expect(dead_code, reason = "<the file in
  tests/it/ that uses it>"))]` (`expect(unused_imports, ...)` on a `pub
  use`), the one way to keep it. Mark only what `tests/it/` names: what it
  reaches through a marked item leaves the list by itself. A "Stale marks"
  group lists a mark whose item is used now; delete the mark.
- A build outside the main checkout, such as a scratch copy for a review,
  uses a `CARGO_TARGET_DIR` of its own, never the checkout's `target/`, and
  removes it when done. Test binaries bake in their source path, so a shared
  `target/` ends up running stale binaries.

[`.jailbee/`](.jailbee/README.md) configures isolated containers for agent
work.

## Testing

- Renderer output is tested with snapshot tests (`insta`). The snapshot is
  the escape-sequence stream, so tests run without a terminal.
- Review new or changed snapshots before accepting them; a snapshot that
  nobody looked at is not a test.
- Fixes and behaviour changes start with a test that fails on the current
  code. Show that failing run before making the change. The run must fail
  on an assertion, not only on a compile error, wherever possible: stub the
  new code first if needed. The test and the change go in one commit. The
  history cannot show the failing run, so show it in the session, or in
  your report when nobody is watching.
- Before each commit, `make fmt-check` and `make clippy` pass. Tests need not
  run for each commit: `make check-fast` passes at the end of each step of the
  plan you work from and at the tip of the branch, and `make check` runs at the
  tip of the branch before the merge. `make test-<area>` runs the tests of one
  part of kiri. A commit in the middle of a step may therefore fail a test.
  When one does, write a ledger entry (above) and fix it in a later commit; the
  history is not rewritten.
- A slow test carries `#[ignore = "slow"]` above its `fn`. A test that takes
  more than 5 s (10 s in a container) in two runs in a row is printed by
  `scripts/slow-tests.py`, which `make check`, `check-fast` and the targets of
  one part run through nextest; a person or an agent then adds the mark, in a
  commit of its own. The script prints only a test that has become slow; it
  does not change any file. A plain `cargo test` or `cargo nextest run`
  leaves the slow tests out, as it does every ignored test.
  `tests/it/guard_test_names.rs` fails when a test's suffix and `#[ignore]`
  disagree. To run one slow test: `cargo nextest run <name> --run-ignored all`.
  `check-fast` and the targets of one part leave out every ignored test, so
  run one that your change adds or touches by its name at the end of the step.
- Some tests have a suffix set apart by two underscores, such as
  `my_foo_test__manual`. `make check` and `make test-slow` leave these out,
  and so does `make props`, except for `__monthly`:
  - `__child`: a test that another test runs in a process of its own; only
    that test runs it.
  - `__manual`: a measurement or a generator that a person runs by hand.
  - `__known_bug`: a pin of an open fault.
  - `__monthly`: a random test that only `make props` runs, which CI runs
    monthly.
  A new test that is ignored for another reason than being slow takes one of
  these four suffixes; without one, the full runs run it as a slow test.
- `__sampled` marks a test that goes through every document. It is not
  ignored: `check-fast` runs it on a sample, and `make check` and
  `make test-slow` on every document. It takes its documents from
  `testing::sampled_documents()`, which returns them and whether they are all
  of them. The script never prints a sampled test for a mark: a sample run
  prints it when it is over the limit, with its name and the sample, and a
  person decides what to do. A full run prints nothing about it.
- Tests must also pass on a slow machine:
  - Do not use a sleep to make one thing happen before another. Wait for a
    sign that the first one has happened, such as a file or a message on a
    channel. For example, a fake worker that should answer late waits until
    the test creates a file. `testing::comes_true` waits for such a sign.
  - Give a time limit plenty of room, unless the limit is what you test. The
    test must go on as soon as the thing it waits for happens, so that the
    room does not make it slower.
  - Some tests need real time, such as a test of a time limit. Use
    `testing::arranged` there. The test first checks that the situation it
    needs came about, and tries again if it did not. If it did and the result
    is wrong, the test fails at once.
- Tests that compare times (the growth of a parser's time, a Ctrl-C that must
  end a read early) are left out when `KIRI_NO_TIMING` is set, as it is in
  the containers, where many builds share the machine; `scripts/slow-tests.py`
  then flags no slow test either. `make check` on the host runs them: a
  timing test is checked there, with the machine quiet. Such a test calls
  `testing::timing_off()` (`common::timing_off()` in `tests/it`). A test that
  times a computation takes `testing::cpu_of(run)`, the processor time of its
  own thread, so a wait for a core does not count. Work handed to another
  thread does not count either, so assert a least time too where the call
  takes several milliseconds. A test of a wait, such as for a program or a
  signal, reads the wall clock.
- Before rewriting code, pin its current behaviour with tests that pass on
  the old code, then keep them passing.
- Fixture documents live in `tests/fixtures/`. Add one when you add support
  for a Markdown element.
- A change in how some part of a document looks gets an example in the
  topic document in `examples/` it belongs to, with a sentence on what one
  should see there. Do it as part of the feature, without being asked: the
  maintainer checks new work by looking at the examples. A change every
  document shows alike, such as pager scrolling, gets none; the report says
  where to see it.
- Visual output still needs a look in a real kitty window. Say so when you
  could not do that check. For a first look, the render-check skill
  (`.agents/skills/render-check/`) screenshots documents rendered in kitty
  on a virtual display.

## Review and contributions

- Code is reviewed by a different agent running a different model from
  the one that wrote it.
- Agents work on their own branch, one commit per logical change. Review
  fixes go in as ordinary commits on the branch. Agents never rewrite
  history; only the maintainer may rebase an unfinished branch.
- A small review of every commit before the merge, and a larger one when a
  part of the [roadmap](docs/roadmap.md) is finished.
- Reviewers never change the working tree or git state; experiments go in
  a scratch copy.
- The review of a whole branch runs `make dead-code`; an item it lists that
  the branch added is a finding.
- Fix the clear findings, a bug with one obvious fix or a missing test,
  and report them as fixed. Ask the maintainer about the rest: findings
  that are unclear, or that change agreed behaviour or the plan.
- Pull requests from outside are not accepted yet.

## Commits

- Conventional Commits: `feat:`, `fix:`, `docs:`, `test:`, `refactor:`,
  `perf:`, `chore:`, `style:`, with an optional scope such as `feat(kitty):`.
- Keep messages clear, easy to understand and short. Subject in the
  imperative. A body only when the reason is not obvious; longer text is for
  exceptional cases.
- Wrap lines at about 80 characters. Never break URLs or code.
- One logical change per commit, so history stays bisectable.
- Mark AI-assisted commits with an `Assisted-by` trailer naming the agent
  and the exact model in use, in the Linux kernel format:

  ```
  Assisted-by: Claude:claude-opus-5-5
  ```

- Use `Assisted-by` instead of `Signed-off-by` or `Co-Authored-By`
  trailers on AI-assisted commits; do not add those.
- Commits are free; pushes are not. Anything that changes a remote needs the
  maintainer's explicit approval, every time.

## Changelog

- [CHANGELOG.md](CHANGELOG.md) follows Keep a Changelog. A change that a
  user can notice, such as a feature, a changed behaviour or a fix, gets a
  line under `[Unreleased]`; refactoring, tests and internal documentation
  do not.
- Write the lines as late as possible: when the branch is otherwise done,
  in a commit of its own. Branches then do not conflict over the changelog
  before the merge.
- Say what a feature is, in one or two lines, not how it works. The details
  belong in the README and `docs/`: leave out settings, key lists, edge cases
  and which terminal does what. For example: "Animated GIF, WebP and APNG
  images that play when you start them, with a click or with Tab and `p`."
- A release turns `[Unreleased]` into the new version, so the lines are
  written for the readers of the release.

## Reporting

Report failures as failures and skipped steps as skipped. If `make check`
fails, show the output instead of summarising it away.
