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

# Also without the default features, so a build with only some of them
# keeps working, and on every document (FULL_RUN). Runs with cargo-nextest
# when it is installed, which runs each test in its own process and in one
# pool, and with cargo test otherwise.
.PHONY: test
test:
	@if command -v cargo-nextest >/dev/null; then \
		$(FULL_RUN) $(NEXTEST) --workspace \
			&& $(FULL_RUN) $(NEXTEST) --workspace --no-default-features; \
	else \
		echo "test: cargo-nextest not installed, using cargo test (cargo install --locked cargo-nextest)"; \
		$(FULL_RUN) cargo test --workspace \
			&& $(FULL_RUN) cargo test --workspace --no-default-features; \
	fi

# cargo nextest run, followed by scripts/slow-tests.py's look at how long
# each test took.
NEXTEST = python3 scripts/slow-tests.py

# The tests that take more than 5 s. `check` runs them; `check-fast` and the
# checks and tests of one part leave them out. A test over 5 s (10 s in a
# container) in two runs in a row goes on this list by itself, first in it,
# through $(NEXTEST); commit the change. The tests that take their documents
# from `testing::sampled_documents()` are on SAMPLED_TESTS, not here.
SLOW_TESTS = \
	frontend::tests::pdf_open::a_pdf_of_many_pages_shows_them_all_and_warns_of_nothing \
	session::page_texts::tests::a_term_goes_over_the_kept_texts_a_slice_at_a_time_and_keys_come_between \
	typeset::reading::engine::tests::a_long_layout_in_reading_mode_made_in_steps_is_the_layout_made_whole \
	pager::tests::copy_budget::at_the_largest_zoom_few_copies_are_held \
	pager::tests::copy_budget::whatever_is_done_the_copies_stay_few_and_the_layouts_too \
	pager::tests::files::a_jump_that_waited_ends_as_the_laid_out_one \
	pager::tests::pdf_search::a_first_jump_that_waits_goes_where_one_at_once_does_under_a_sticky_row \
	pager::tests::pdf_stream_props::what_is_at_the_top_of_a_stream_stays_there_until_the_reader_moves \
	pager::tests::replaced_props::the_readers_places_stay_whichever_files_are_replaced \
	pager::tests::replaced_props::the_readers_places_stay_while_pdfs_come_among_far_pages \
	pager::tests::waited_jumps::a_jump_that_waits_ends_where_it_would_on_a_whole_layout \
	typeset::in_place::props::files_laid_out_again_in_place_are_as_laid_out_anew_in_reading_mode \
	pager::tests::restored_props::a_restored_place_lands_where_it_does_in_the_whole_layout \
	pager::tests::reader_place_props::any_order_of_changes_ends_as_their_sum_also_while_g_waits \
	load::worker::handle::tests::pool::props::every_request_of_ten_documents_is_told_with_four_workers_alive_at_most \
	pager::tests::kept_place::the_kept_place_follows_the_rule_in_any_order_of_events \
	typeset::reading::paint::tests::bands_of_a_long_marked_paragraph_draw_the_same_pixels_as_with_every_range \
	load::worker::handle::tests::a_changed_file_one_end_short_of_the_limit_is_told_and_a_reload_starts_a_worker \
	typeset::layout::marking::tests::a_long_document_with_marks_has_the_rows_it_was_counted_to_have \
	typeset::measured::the_map_finds_the_line_of_a_place_in_a_stretch_that_is_only_measured \
	typeset::reading::marking::tests::every_token_stays_readable_where_text_is_turned \
	typeset::measured::tables::a_measured_table_has_the_lines_and_the_heights_of_the_whole_one \
	load::worker::handle::tests::a_document_mostly_drawn_is_drawn_to_the_end \
	typeset::measured::a_measured_layout_has_as_many_lines_as_the_whole_one_and_most_hold_nothing \
	typeset::measured::a_stretch_that_is_jumped_to_has_the_text_of_the_whole_layout \
	typeset::measured::tables::a_long_table_laid_out_in_steps_is_the_table_laid_out_in_one \
	typeset::measured::tables::a_long_table_with_marks_has_the_rows_it_was_counted_to_have_with_all_settings \
	typeset::measured::tables::a_stretch_measured_laid_let_go_and_laid_again_is_the_whole_one \
	typeset::measured::the_map_goes_on_with_the_lines_laid_out_in_the_place_of_measured_ones \
	typeset::reading::marking::tests::a_long_block_with_marks_has_the_rows_it_was_counted_to_have_and_one_notice_a_kind \
	rust_source::the_module_map_lists_the_files_the_guards_read \
	pager::tests::image_budget::a_photo_missed_read_and_let_go_of_again_is_held_by_its_new_copy \
	load::worker::handle::tests::versions_props::a_page_whose_file_is_gone_or_damaged_says_it_changed_and_starts_no_more_workers \
	load::worker::handle::tests::a_reload_after_the_limit_starts_workers_again_from_none_ended \
	load::worker::handle::tests::versions_props::every_page_drawn_is_of_the_version_listed \
	pager::tests::image_budget::a_resize_with_a_photo_let_go_of_in_view_shows_its_box_reads_it_and_then_the_photo \
	pager::tests::long_blocks::the_view_in_a_long_block_is_where_it_was_after_text_mode_and_back \
	typeset::measured::past_the_time_a_stretch_is_coloured_by_guess_when_guesses_do_well_in_the_file \
	typeset::near::tests::a_page_laid_let_go_and_laid_again_is_the_same_page_with_its_band_and_its_marks \
	pager::tests::pdf_place_props::the_readers_place_or_the_end_stays_until_the_reader_moves \
	pager::tests::pdf_standins_props::every_page_picture_a_stand_in_holds_is_one_the_store_holds \
	pager::tests::pdf_failed_place::paging_down_through_failing_pages_skips_no_row_and_goes_no_way_back \
	pager::tests::pdf_failed_place::paging_up_through_failing_pages_skips_no_row_and_goes_no_way_back \
	frontend::tests::pdf_resize_props::a_page_is_asked_for_at_the_width_of_the_last_change_of_the_window_after_the_rest \
	cli_worker_pdf::a_page_past_the_cpu_limit_ends_the_worker_by_sigxcpu \
	guard_lines::only_the_listed_files_read_the_spans_of_a_line \
	pager::tests::long_blocks::the_view_in_a_long_block_stays_at_its_line_when_the_window_changes \
	pager::tests::image_budget::going_back_to_a_view_whose_photos_were_let_go_of_draws_them_from_its_kept_layout \
	pager::tests::image_budget::with_a_small_budget_no_photo_loads_twice_while_the_view_stays_still \
	typeset::parse::html::tests::table::a_document_nested_to_the_cap_lays_out_in_both_layouts \
	pager::tests::image_budget::reading_mode_off_and_back_within_the_budget_finds_the_copies_the_budget_kept \
	pager::tests::image_budget::a_view_that_closes_has_its_copies_forgotten \
	pager::tests::image_budget::an_animation_let_go_of_is_read_again_and_plays_when_started \
	pager::tests::image_budget::in_reading_mode_the_photos_on_the_parts_in_view_are_held_past_a_small_budget \
	pager::tests::long_blocks::the_laying_out_note_of_a_one_block_document_is_the_place_in_the_block \
	pager::tests::reading_parts::the_percent_while_a_layout_goes_on_to_a_place_is_the_place_in_the_document \
	pager::tests::reading_parts::the_status_line_shows_the_rows_percent_when_the_work_makes_the_layout_whole \
	typeset::near::tests::a_stretch_of_a_long_block_laid_let_go_and_laid_again_is_the_same_page \
	typeset::reading::pen::tests::a_long_text_has_the_colours_of_its_highlighting_too \
	pager::tests::reading_parts::the_percent_to_a_place_is_the_same_when_a_note_is_defined_at_the_top \
	pager::tests::long_blocks::the_percent_of_a_long_block_laid_to_a_place_is_the_place_in_the_document \
	pager::tests::long_blocks::a_search_in_a_long_code_block_goes_to_each_match_and_shows_it \
	pager::tests::long_blocks::a_long_block_is_one_band_that_scrolls_sideways_across_its_stretches \
	pager::tests::long_blocks::the_view_in_a_long_block_stays_at_its_line_when_the_zoom_changes \
	typeset::reading::pen::tests::a_long_code_block_has_its_rows_its_band_and_the_places_of_its_lines \
	typeset::reading::pen::tests::a_long_code_block_has_the_colours_of_one_highlighter_fed_all_of_its_lines \
	typeset::reading::pen::tests::a_long_text_has_its_rows_its_band_and_the_places_of_its_lines \
	typeset::reading::pen::tests::the_gap_where_two_stretches_of_code_meet_is_less_than_a_row \
	frontend::tests::first_layout::an_image_far_down_a_document_is_shown_when_the_view_comes_to_it \
	guard_global_state::no_code_keeps_global_mutable_state \
	guard_laid::nothing_outside_the_typesetting_engine_names_stream_or_makes_a_map \
	guard_lines::no_file_of_the_state_engine_finds_places_in_the_lines \
	pager::tests::going_on::a_first_frame_whose_near_range_crosses_the_end_of_a_page_lays_each_page_once \
	pager::tests::going_on::the_first_frame_of_a_view_that_was_at_a_place_lays_out_the_pages_down_to_it \
	pager::tests::harness::a_reading_layout_that_is_not_whole_is_resized_and_read_again_alike \
	pager::tests::harness::a_reading_layout_that_is_not_whole_is_scrolled_and_toggled_alike \
	pager::tests::idle::an_animation_on_a_page_let_go_and_laid_again_is_still_known_and_starts \
	pager::tests::image_budget::scrolling_through_24_large_photos_holds_no_more_than_the_budget \
	pager::tests::image_budget::jumping_between_the_two_ends_of_24_large_photos_holds_no_more_than_the_budget \
	pager::tests::image_budget::a_second_document_of_photos_over_the_first_holds_no_more_than_the_budget \
	pager::tests::image_budget::going_back_draws_the_return_screen_without_a_load \
	pager::tests::image_budget::opening_24_large_photos_decodes_only_the_protected_ones \
	pager::tests::image_budget::a_jump_to_the_end_of_24_large_photos_decodes_the_photos_there_and_none_between \
	pager::tests::idle::what_an_image_on_a_late_page_left_is_told_when_the_layout_is_whole \
	pager::tests::reading_parts::m_at_a_place_past_the_frontier_lays_out_the_new_layout_down_to_it_and_back \
	session::search::tests::a_search_over_reading_pages_let_go_finds_each_match_on_the_line_the_page_has_it \
	session::unlaid::a_change_in_a_part_not_laid_out_is_kept_where_the_whole_layout_has_it \
	typeset::driver::tests::a_highlighted_block_in_stretches_is_the_block_whole \
	typeset::measured::grown::a_file_of_code_grown_inside_a_comment_and_a_string_is_laid_out_as_afresh \
	typeset::near::tests::a_page_laid_again_is_one_call_to_the_layout_of_pages \
	typeset::near::tests::a_page_let_go_is_laid_out_again_near_the_view_as_the_whole_layout_has_it \
	typeset::near::tests::a_reading_layout_gone_on_with_a_near_range_keeps_the_page_that_holds_it_laid \
	typeset::parse::html::tests::table::centring_divs_one_in_another_cut_by_blank_lines_are_read_in_linear_time \
	typeset::reading::page::tests::a_table_of_single_words_over_the_room_by_a_hair_is_no_band \
	pager::tests::idle::a_g_that_waits_for_the_layout_is_read_between_pieces_and_q_ends_it_early \
	typeset::locate::tests::a_page_let_go_and_laid_out_again_gives_the_map_its_answers_and_band_numbers_back \
	typeset::measured::tables::props::a_long_csv_is_measured_as_it_is_laid_out \
	typeset::reading::engine::tests::a_page_of_more_than_65_535_rows_is_not_cut_off \
	typeset::measured::a_reader_who_reads_on_meets_the_colours_of_the_whole_layout_and_no_line_moves \
	cli_pager::the_diagram_program_is_wired_in_for_real \
	typeset::size::tests::groups_of_long_and_joined_texts_are_pinned \
	typeset::wrap::tests::wrapping_text_at_a_fraction_is_pinned \
	pager::tests::stretches::the_work_of_a_large_file_draws_no_frame_of_its_own \
	session::unlaid::a_removal_in_a_part_not_laid_out_leaves_the_view_where_it_is_and_tints_nothing \
	typeset::driver::tests::a_run_of_many_pages_is_handed_to_the_layout_a_few_times_over \
	typeset::driver::tests::a_stretch_laid_out_again_from_its_checkpoint_equals_itself \
	pager::tests::growing::a_followed_log_text_and_csv_that_grow_show_what_they_show_opened_afresh \
	guard_sequences::each_protocols_sequences_are_only_in_its_own_place \
	typeset::driver::tests::a_layout_in_reading_mode_goes_on_from_a_checkpoint_between_pages \
	typeset::measured::tables::a_long_headerless_table_laid_out_in_steps_is_the_table_laid_out_in_one \
	typeset::measured::tables::a_long_table_of_cells_of_paragraphs_laid_out_in_steps_is_the_table_laid_out_in_one \
	typeset::wrap::tests::wrapping_text_at_a_fraction_never_overflows \
	examples::a_code_block_longer_than_a_stretch_is_laid_out_in_steps_as_it_is_whole \
	pager::tests::growing::a_followed_file_that_changed_before_its_end_is_laid_out_afresh \
	pager::tests::stretches::a_key_that_comes_in_two_pieces_is_one_key_while_the_layout_works \
	props_layout::the_generated_documents_reach_images_tables_and_code \
	session::unlaid::a_search_over_a_layout_with_a_part_not_laid_out_is_the_whole_layouts \
	session::unlaid::the_stops_of_tab_over_a_layout_with_a_part_not_laid_out_are_the_whole_layouts \
	typeset::measured::grown::a_file_grown_at_random_places_is_laid_out_as_afresh \
	typeset::measured::two_large_blocks_and_two_files_come_to_the_whole_layout_wherever_the_view_jumps \
	typeset::reading::engine::tests::a_narrow_part_draws_what_the_page_draws_and_leaves_the_rest_empty \
	typeset::reading::page::tests::a_table_of_single_words_over_the_room_by_a_hair_keeps_its_words_whole \
	pager::tests::stretches::paging_through_a_csv_of_a_million_rows_makes_cells_of_the_rows_near_the_view_only \
	typeset::measured::a_layout_taken_back_into_a_measured_block_keeps_the_colours_of_the_whole_one \
	typeset::driver::tests::a_page_that_starts_inside_a_details_is_restarted_as_it_is_laid_out_whole \
	typeset::measured::grown::ten_thousand_lines_appended_lay_out_the_stretches_from_the_old_last_on \
	typeset::measured::grown::a_line_appended_to_a_log_of_100_000_lines_lays_out_its_last_stretch_alone \
	examples::the_visual_check_documents_fit_every_mode \
	pager::tests::stretches::a_csv_of_a_million_rows_shows_its_first_frame_having_made_cells_of_few_of_them \
	guard_direction::non_test_code_uses_only_the_parts_above_it

# The tests that go through every example and fixture, which take more than
# 5 s with every document. `check-fast` and the checks and tests of one part
# run them on a sample of four documents (see SAMPLE_SIZE and KIRI_DOCS);
# `check` and `test-slow` run them on all. They are not timed for SLOW_TESTS:
# a sample run prints one that is over the limit, and a person decides what
# to do.
SAMPLED_TESTS = \
	session::files::tests::the_file_of_a_line_is_that_of_the_nearest_line_above_it_with_a_block \
	session::links::tests::the_stops_tab_visits_in_every_fixture_and_example_are_pinned \
	session::search::tests::both_engines_find_the_same_number_of_matches_in_every_fixture \
	typeset::driver::tests::the_table_is_the_header_and_the_blocks_of_the_document_in_both_engines \
	typeset::driver::tests::the_table_of_blocks_is_known_before_anything_is_laid_out \
	typeset::layout::inlines::tests::every_grapheme_of_the_text_is_shown_but_what_the_layout_names_it_leaves_out \
	typeset::layout::inlines::tests::what_a_span_shows_of_the_document_is_what_the_text_it_names_says \
	typeset::layout::marking::tests::a_document_without_such_characters_is_written_in_the_same_bytes_as_with_them_kept \
	typeset::locate::tests::a_map_over_the_lines_that_stand_in_for_pages_answers_as_over_the_pages \
	typeset::locate::tests::a_piece_starts_at_its_first_line \
	typeset::locate::tests::line_of_is_the_smallest_line_of_the_stretches_after_the_place \
	typeset::locate::tests::the_first_place_on_a_line_and_the_first_line_of_a_place_agree \
	typeset::locate::tests::the_map_is_the_same_after_every_band_is_scrolled_and_selected \
	typeset::locate::tests::the_same_range_is_in_the_same_pieces_in_both_engines \
	typeset::locate::tests::what_is_at_a_cell_of_a_page_is_a_place_that_is_shown_on_that_row \
	typeset::locate::tests::what_is_at_the_start_of_each_grapheme_of_a_line_is_its_place_and_locate_finds_the_line \
	typeset::parity::tests::the_layouts_differ_only_where_the_list_says \
	typeset::reading::engine::tests::a_layout_in_reading_mode_made_in_steps_is_the_layout_made_whole \
	typeset::reading::places::tests::every_byte_of_a_text_on_a_page_is_shown_but_what_the_layout_names_it_leaves_out \
	typeset::reading::places::tests::the_block_of_every_row_of_a_page_is_the_one_a_scan_of_all_blocks_finds \
	typeset::reading::places::tests::the_links_of_every_row_of_a_page_are_the_ones_a_scan_of_all_links_finds \
	typeset::reading::places::tests::the_table_has_the_blocks_of_a_page_in_the_documents_order_and_each_row_is_in_its_block \
	typeset::reading::places::tests::what_a_text_on_a_page_shows_is_what_the_text_it_names_says \
	typeset::reading::places::tests::what_is_under_a_glyph_of_a_text_on_a_page_is_the_place_it_shows \
	typeset::text::tests::every_word_a_layout_shows_is_in_the_text_of_the_document

# A list of tests as a cargo-nextest filter; the name of the list is the
# argument.
empty :=
space := $(empty) $(empty)
list_filter = $(subst $(space), | ,$(strip $(foreach test,$($(1)),test(=$(test)))))
SLOW_FILTER = $(call list_filter,SLOW_TESTS)
SAMPLED_FILTER = $(call list_filter,SAMPLED_TESTS)
SLOW_SKIPS = $(foreach test,$(SLOW_TESTS),--skip $(test))

# The tests on SAMPLED_TESTS run on a sample in the targets that leave out the
# slow tests: SAMPLE_SIZE documents, chosen by the short id of the last commit
# (`--short=8`, so a host and a container pick the same ones), or by `none`
# without git, so that the documents change with the commits. A non-empty
# KIRI_DOCS, from the shell or the make command line, takes the place of that
# sample, to run a failure again:
# `make test-typeset KIRI_DOCS=S09-reading-mode.md`.
# The full run clears KIRI_DOCS, also when the shell or the command line has set
# it: `test` and `test-slow`, and so `check`, run every document.
SAMPLE_SIZE = 4
SAMPLE_WORD := $(shell git rev-parse --short=8 HEAD 2>/dev/null || echo none)
SAMPLED_RUN = KIRI_DOCS="$${KIRI_DOCS:-$(SAMPLE_SIZE):$(SAMPLE_WORD)}"
FULL_RUN = KIRI_DOCS=

NO_NEXTEST = echo "$@: cargo-nextest not installed, using cargo test (cargo install --locked cargo-nextest)"

# Before each commit: the formatting, clippy of both builds and the tests of
# the default build, without the slow tests; the tests that go through every
# document run on a sample (SAMPLED_RUN). `check`, before the merge, also
# runs the slow tests, on every document, and the tests of the build without
# the default features.
.PHONY: check-fast
check-fast: fmt-check module-map-check
	cargo clippy --workspace --all-targets -- -D warnings
	cargo clippy --workspace --all-targets --no-default-features -- -D warnings
	@if command -v cargo-nextest >/dev/null; then \
		$(SAMPLED_RUN) $(NEXTEST) --workspace -E 'not ($(SLOW_FILTER))'; \
	else \
		$(NO_NEXTEST); \
		$(SAMPLED_RUN) cargo test --workspace -- $(SLOW_SKIPS); \
	fi

# The tests in tests/it, without the slow tests. `test-it` runs only them;
# `check-it` is `check-fast` for them.
define test_it
@if command -v cargo-nextest >/dev/null; then \
	$(SAMPLED_RUN) $(NEXTEST) --workspace \
		-E 'binary_id(kiri-the-reader::it) and not ($(SLOW_FILTER))'; \
else \
	$(NO_NEXTEST); \
	$(SAMPLED_RUN) cargo test --test it -- $(SLOW_SKIPS); \
fi
endef

.PHONY: test-it
test-it: ; $(test_it)

.PHONY: check-it
check-it: fmt-check
	cargo clippy --workspace --all-targets -- -D warnings
	$(test_it)

# The tests of one part of kiri, without the slow tests, and on a sample of
# the documents: `make test-typeset` runs the tests of src/typeset,
# `make test-session` those of src/session.
# `make check-typeset` is `check-fast` for them. Every module at the top of
# src/ that has tests has its two targets written out below, so that the
# shell can list them with `make test-<Tab>`. A new module gets its two lines
# there. Without cargo-nextest, cargo test finds the name anywhere in a
# test's path, so more tests run, of other parts too.
define test_area
@if command -v cargo-nextest >/dev/null; then \
	$(SAMPLED_RUN) $(NEXTEST) --workspace \
		-E 'package(kiri-the-reader) and kind(lib) and test(/^$(1)::/) and not ($(SLOW_FILTER))'; \
else \
	$(NO_NEXTEST); \
	$(SAMPLED_RUN) cargo test --lib -- $(1):: $(SLOW_SKIPS); \
fi
endef

define check_area
cargo clippy --workspace --all-targets -- -D warnings
$(call test_area,$(1))
endef

.PHONY: test-config test-diagrams test-doctor test-frontend test-heap test-images \
	test-list test-load test-pager test-panics test-present \
	test-session test-term test-testing test-typeset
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

.PHONY: check-config check-diagrams check-doctor check-frontend check-heap check-images \
	check-list check-load check-pager check-panics check-present \
	check-session check-term check-testing check-typeset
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

# The slow tests and the tests on SAMPLED_TESTS alone, in both builds, on
# every document.
.PHONY: test-slow
test-slow:
	@if command -v cargo-nextest >/dev/null; then \
		$(FULL_RUN) cargo nextest run --workspace -E '$(SLOW_FILTER) | $(SAMPLED_FILTER)' \
			&& $(FULL_RUN) cargo nextest run --workspace --no-default-features -E '$(SLOW_FILTER) | $(SAMPLED_FILTER)'; \
	else \
		$(NO_NEXTEST); \
		$(FULL_RUN) cargo test --workspace -- $(SLOW_TESTS) $(SAMPLED_TESTS) \
			&& $(FULL_RUN) cargo test --workspace --no-default-features -- $(SLOW_TESTS) $(SAMPLED_TESTS); \
	fi

# The property tests alone (the tests of the `props` modules and of
# tests/it/props_layout.rs), each with PROPTEST_CASES cases instead of the
# few `check` runs. A failing property prints the seed and the smallest case
# it found; the case is saved under proptest-regressions/ (or
# tests/proptest-regressions/) to be committed with its fix. Takes a few
# minutes; CI runs it monthly.
PROPTEST_CASES ?= 10000

.PHONY: props
props:
	@if command -v cargo-nextest >/dev/null; then \
		PROPTEST_CASES=$(PROPTEST_CASES) cargo nextest run --lib --test it props; \
	else \
		PROPTEST_CASES=$(PROPTEST_CASES) cargo test --lib --test it props; \
	fi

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
