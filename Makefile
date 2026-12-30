# The definition of done, and the target CI is to run. Every target covers
# all crates in the workspace, except that `test-it`, `test-<area>`,
# `check-it` and `check-<area>` run the tests of the kiri-the-reader
# package only.
.PHONY: check
check: fmt-check module-map-check example-pdfs-check clippy test licences
	@$(MAKE) --no-print-directory sweep

# Deletes build entries in target/ that nothing has used for 7 days, then the
# least recently used ones until target/ is under 100 GB; cargo never removes
# the old copies itself, and scripts/sweep.py reads the layout of current
# cargo. Skipped in a container, which is destroyed anyway. A failing sweep
# only warns, so it cannot turn a passing `check` red.
.PHONY: sweep
sweep:
	@if command -v systemd-detect-virt >/dev/null \
			&& systemd-detect-virt --container --quiet; then \
		echo "sweep: skipped in a container"; \
	else \
		python3 scripts/sweep.py || echo "sweep: failed, ignored"; \
	fi

# Compiles everything `check` needs without running it, so a later
# `make check` starts warm.
.PHONY: build
build:
	cargo test --workspace --no-run
	cargo test --workspace --no-default-features --no-run
	cargo clippy --workspace --all-targets -- -D warnings
	cargo clippy --workspace --all-targets --no-default-features -- -D warnings

.PHONY: fmt
fmt:
	cargo fmt --all

.PHONY: fmt-check
fmt-check:
	cargo fmt --all --check

# docs/module-map.md is made from the `//!` documents of src/. `module-map`
# writes it, like `fmt`; `module-map-check` fails when it is out of date, like
# `fmt-check`. The script's own tests: `python3 scripts/test_module_map.py`.
.PHONY: module-map
module-map:
	python3 scripts/module-map.py

.PHONY: module-map-check
module-map-check:
	python3 scripts/module-map.py --check

# examples/S11a-pdf.pdf and S11b-long.pdf are written by the script below, which
# needs Pillow. `example-pdfs` writes them; `example-pdfs-check` compares the
# digest they carry of the two scripts and the embedded font with the files as
# they are, and needs only Python. It does not see a PDF changed by hand.
# `check-fast` leaves it out.
.PHONY: example-pdfs
example-pdfs:
	python3 -I tests/fixtures/pdf/examples.py

.PHONY: example-pdfs-check
example-pdfs-check:
	python3 -I tests/fixtures/pdf/examples.py --check

# The parts of docs/roadmap.md that are not done, with their line numbers.
# The script's own tests: `python3 scripts/test_roadmap.py`.
.PHONY: roadmap-open
roadmap-open:
	@python3 scripts/roadmap.py

# The tests of everything in scripts/: every scripts/test_*.py. Run it after a
# change to scripts/. Not part of `make check`.
.PHONY: test-scripts
test-scripts:
	@for t in scripts/test_*.py; do \
		echo "== $$t"; python3 -I "$$t" || exit 1; \
	done

# The code nothing in kiri uses, by part: the library is built inside the
# binary in a copy under target/dead-code/. It fails only when a build fails.
# The script's own tests: `python3 scripts/test_dead_code.py`.
.PHONY: dead-code
dead-code:
	@python3 -I scripts/dead-code.py

# Like `test`, also without the default features, so code only that
# build compiles is linted too.
.PHONY: clippy
clippy:
	cargo clippy --workspace --all-targets -- -D warnings
	cargo clippy --workspace --all-targets --no-default-features -- -D warnings

# Checks that cargo-nextest is installed. Every target that runs tests has it
# as a prerequisite, so a missing runner stops the target before anything runs.
.PHONY: need-nextest
need-nextest:
	@command -v cargo-nextest >/dev/null || { echo "cargo-nextest is not installed: cargo install --locked cargo-nextest" >&2; exit 1; }

# Also without the default features, so a build with only some of them
# keeps working, and on every document (FULL_RUN). Runs with cargo-nextest,
# which runs each test in its own process and in one pool.
.PHONY: test
test: need-nextest
	@$(FULL_RUN) $(NEXTEST) --workspace --run-ignored all -E '$(LEFT_OUT_FILTER)'
	@$(FULL_RUN) $(NEXTEST) --workspace --no-default-features --run-ignored all -E '$(LEFT_OUT_FILTER)'

# cargo nextest run, followed by scripts/slow-tests.py's look at how long
# each test took.
NEXTEST = python3 scripts/slow-tests.py

# The tests that no full target runs. A test with a suffix set apart by two
# underscores (`my_foo_test__manual`) is one of these: `__child` runs in a
# process of its own, `__manual` is a measurement, `__known_bug` pins an open
# fault, and `__monthly` only `make props` runs. A slow test has
# `#[ignore = "slow"]` in its code and no suffix, so the full targets run it
# with `--run-ignored`. The filter is nextest's.
LEFT_OUT_FILTER = not test(/__(child|manual|known_bug|monthly)$$/)

# The tests that go through every document (the `__sampled` ones) run on a
# sample in the targets that leave out the slow tests: SAMPLE_SIZE documents,
# chosen by the short id of the last commit (`--short=8`, so a host and a
# container pick the same ones), or by `none` without git, so that the
# documents change with the commits. A non-empty KIRI_DOCS, from the shell
# or the make command line, takes the place of that sample, to run a failure
# again:
# `make test-typeset KIRI_DOCS=S09-reading-mode.md`.
# The full run clears KIRI_DOCS, also when the shell or the command line has set
# it: `test` and `test-slow`, and so `check`, run every document.
SAMPLE_SIZE = 4
SAMPLE_WORD := $(shell git rev-parse --short=8 HEAD 2>/dev/null || echo none)
SAMPLED_RUN = KIRI_DOCS="$${KIRI_DOCS:-$(SAMPLE_SIZE):$(SAMPLE_WORD)}"
FULL_RUN = KIRI_DOCS=

# At the end of each step: the formatting, and clippy and the tests of the
# default build, without the slow tests; the tests that go through every
# document run on a sample (SAMPLED_RUN). `check`, before the merge, also
# runs the slow tests, on every document, and clippy and the tests of the
# build without the default features.
.PHONY: check-fast
check-fast: need-nextest fmt-check module-map-check
	cargo clippy --workspace --all-targets -- -D warnings
	@$(SAMPLED_RUN) $(NEXTEST) --workspace

# The tests in tests/it, without the slow tests. `test-it` runs only them;
# `check-it` is `check-fast` for them.
define test_it
@$(SAMPLED_RUN) $(NEXTEST) --workspace -E 'binary_id(kiri-the-reader::it)'
endef

.PHONY: test-it
test-it: need-nextest ; $(test_it)

.PHONY: check-it
check-it: need-nextest fmt-check
	cargo clippy --workspace --all-targets -- -D warnings
	$(test_it)

# The tests of one part of kiri, without the slow tests, and on a sample of
# the documents: `make test-typeset` runs the tests of src/typeset,
# `make test-session` those of src/session.
# `make check-typeset` is `check-fast` for them. Every module at the top of
# src/ that has tests has its two targets written out below, so that the
# shell can list them with `make test-<Tab>`. A new module gets its two lines
# there.
define test_area
@$(SAMPLED_RUN) $(NEXTEST) --workspace \
	-E 'package(kiri-the-reader) and kind(lib) and test(/^$(1)::/)'
endef

define check_area
cargo clippy --workspace --all-targets -- -D warnings
$(call test_area,$(1))
endef

TEST_AREAS = test-config test-diagrams test-doctor test-frontend test-heap test-images \
	test-list test-load test-pager test-panics test-present \
	test-session test-term test-testing test-typeset
.PHONY: $(TEST_AREAS)
$(TEST_AREAS): need-nextest
test-config: ; $(call test_area,config)
test-diagrams: ; $(call test_area,diagrams)
test-doctor: ; $(call test_area,doctor)
test-frontend: ; $(call test_area,frontend)
test-heap: ; $(call test_area,heap)
test-images: ; $(call test_area,images)
test-list: ; $(call test_area,list)
test-load: ; $(call test_area,load)
test-pager: ; $(call test_area,pager)
test-panics: ; $(call test_area,panics)
test-present: ; $(call test_area,present)
test-session: ; $(call test_area,session)
test-term: ; $(call test_area,term)
test-testing: ; $(call test_area,testing)
test-typeset: ; $(call test_area,typeset)

CHECK_AREAS = check-config check-diagrams check-doctor check-frontend check-heap check-images \
	check-list check-load check-pager check-panics check-present \
	check-session check-term check-testing check-typeset
.PHONY: $(CHECK_AREAS)
$(CHECK_AREAS): need-nextest
check-config: fmt-check ; $(call check_area,config)
check-diagrams: fmt-check ; $(call check_area,diagrams)
check-doctor: fmt-check ; $(call check_area,doctor)
check-frontend: fmt-check ; $(call check_area,frontend)
check-heap: fmt-check ; $(call check_area,heap)
check-images: fmt-check ; $(call check_area,images)
check-list: fmt-check ; $(call check_area,list)
check-load: fmt-check ; $(call check_area,load)
check-pager: fmt-check ; $(call check_area,pager)
check-panics: fmt-check ; $(call check_area,panics)
check-present: fmt-check ; $(call check_area,present)
check-session: fmt-check ; $(call check_area,session)
check-term: fmt-check ; $(call check_area,term)
check-testing: fmt-check ; $(call check_area,testing)
check-typeset: fmt-check ; $(call check_area,typeset)

# The slow tests, and then the `__sampled` tests (those that go through every
# document), in both builds, on every document. The slow tests are the
# ignored ones that LEFT_OUT_FILTER does not leave out.
.PHONY: test-slow
test-slow: need-nextest
	@$(FULL_RUN) cargo nextest run --workspace --run-ignored only -E '$(LEFT_OUT_FILTER)'
	@$(FULL_RUN) cargo nextest run --workspace -E 'test(/__sampled$$/)'
	@$(FULL_RUN) cargo nextest run --workspace --no-default-features --run-ignored only -E '$(LEFT_OUT_FILTER)'
	@$(FULL_RUN) cargo nextest run --workspace --no-default-features -E 'test(/__sampled$$/)'

# The property tests alone (the tests of the `props` modules and of
# tests/it/props_layout.rs, the slow ones too, and the `__monthly` tests), each
# with PROPTEST_CASES cases instead of the few `check` runs. The known bugs
# of props_layout.rs stay out. A failing property prints the seed and the
# smallest case it found; the case is saved under proptest-regressions/ (or
# tests/proptest-regressions/) to be committed with its fix. Takes about an
# hour on 16 cores; CI runs it monthly.
PROPTEST_CASES ?= 10000

.PHONY: props
props: need-nextest
	@status=0; export PROPTEST_CASES=$(PROPTEST_CASES); \
	cargo nextest run --lib --test it --run-ignored all -E '$(LEFT_OUT_FILTER)' props || status=1; \
	cargo nextest run --lib --run-ignored only -E 'test(/__monthly$$/)' || status=1; \
	exit $$status

# Fails when a dependency has a licence that kiri's MIT licence cannot ship
# with, as listed in deny.toml. Runs when cargo-deny is installed, and CI
# always runs it.
.PHONY: licences
licences:
	@if command -v cargo-deny >/dev/null; then \
		cargo deny check licenses; \
	else \
		echo "licences: cargo-deny not installed, skipped (cargo install --locked cargo-deny)"; \
	fi

# The third-party notices that a release archive carries, in
# target/notices/THIRD-PARTY-NOTICES.md. Needs cargo-about.
.PHONY: notices
notices:
	scripts/notices.sh

# Optimised binary in target/release/kiri.
.PHONY: build-release
build-release:
	cargo build --release

# Making a release is `scripts/release.sh`: it raises the version, dates the
# changelog, runs the checks, and commits and tags the result. It never
# pushes; pushing the tag is what starts the release workflow. `DRY_RUN=1`
# only says what would happen. `make release-version VERSION=0.1.0` tags a
# version by name, as for the first release, or a release candidate such as
# 0.2.0-rc.1; `make release-undo` takes back an unpushed release.
RELEASE_FLAGS = $(if $(DRY_RUN),--dry-run)

.PHONY: patch-release
patch-release:
	scripts/release.sh bump patch $(RELEASE_FLAGS)

.PHONY: minor-release
minor-release:
	scripts/release.sh bump minor $(RELEASE_FLAGS)

.PHONY: major-release
major-release:
	scripts/release.sh bump major $(RELEASE_FLAGS)

.PHONY: release-version
release-version:
	@test -n "$(VERSION)" || { echo "usage: make release-version VERSION=x.y.z"; exit 2; }
	scripts/release.sh version $(VERSION) $(RELEASE_FLAGS)

.PHONY: release-undo
release-undo:
	scripts/release.sh undo

# The Homebrew formula of a release, on standard output: it goes into the tap
# as kiri.rb. LOCAL=1 names the archives in target/dist by file:// addresses,
# to try the formula before the release is published.
.PHONY: brew-formula
brew-formula:
	@test -n "$(VERSION)" || { echo "usage: make brew-formula VERSION=x.y.z [LOCAL=1]"; exit 2; }
	@scripts/release.sh formula v$(VERSION) $(if $(LOCAL),$(or $(CARGO_TARGET_DIR),target)/dist --local)
