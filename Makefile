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

# The slow tests. `check` runs them; `check-fast` and the checks and tests of
# one part leave them out. The tests over 1 s on a quiet machine were put here
# once, by hand; since then a test over 5 s (10 s in a container) in two runs
# in a row goes on this list by itself, first in it, through $(NEXTEST);
# commit the change. The tests that take their documents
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
	guard_direction::non_test_code_uses_only_the_parts_above_it \
	cli_csv::rows_past_the_cell_limit_are_counted_below_the_table \
	cli_diagrams::a_mermaid_file_that_fails_tells_why_below_its_source_as_the_setting_says \
	cli_diagrams::a_signal_ignored_when_kiri_starts_stays_ignored \
	cli_diagrams::diagrams_off_shows_them_as_code_without_rendering_them \
	cli_pager::a_killed_worker_is_replaced_for_the_next_page \
	cli_pager::a_pdf_opens_with_the_pages_its_worker_found_and_draws_them_all \
	cli_pager::the_program_of_a_diagram_ends_with_kiri_on_ctrl_c_and_on_quit \
	cli_worker_pdf::every_page_of_the_example_pdf_draws_but_the_broken_one \
	frontend::tests::first_layout::a_contents_bar_makes_the_pager_lay_out_the_first_page_again_and_no_more \
	frontend::tests::first_layout::a_list_of_image_files_lays_out_only_the_window_first \
	frontend::tests::first_layout::the_first_frame_of_a_long_document_lays_out_its_first_page_once \
	frontend::tests::pdf_open::a_slow_open_tells_that_it_waits_and_a_quick_one_says_nothing \
	frontend::tests::pdf_outline::a_second_t_lets_go_of_a_bar_that_waits_for_the_outline \
	load::loads::tests::halting_does_not_wait_for_the_programs_and_waiting_does \
	load::runner::tests::a_page_that_was_stopped_is_not_told \
	load::runner::tests::a_slow_page_holds_up_neither_the_threads_of_the_loads_nor_a_place_of_a_program \
	load::worker::handle::tests::a_page_larger_than_a_pipe_that_comes_while_kiri_is_stopped_is_not_late \
	load::worker::handle::tests::a_request_stopped_at_work_does_not_count \
	load::worker::handle::tests::a_worker_that_closed_its_output_and_stayed_is_killed_and_its_page_asked_again \
	load::worker::handle::tests::pool::the_worker_idle_the_longest_is_ended_for_another_document \
	pager::layouts::again::tests::a_long_file_of_reading_mode_goes_on_in_pieces \
	pager::tests::animations::in_ghostty_a_frame_that_is_due_and_not_built_holds_the_one_before_until_it_comes \
	pager::tests::click_selection::a_click_s_selection_lasts_as_long_as_its_message \
	pager::tests::code_stops::c_copies_a_large_whole_file_seen_at_its_top_middle_and_end \
	pager::tests::code_stops::tab_shows_a_far_block_taller_than_the_window_from_its_top_row \
	pager::tests::code_stops::tab_to_a_far_block_shows_it_from_the_top_of_its_frame \
	pager::tests::copy_budget::a_layout_dropped_for_its_copies_keeps_the_row_and_the_place \
	pager::tests::copy_budget::a_view_opened_on_the_way_holds_few_copies_and_lays_out_few_times \
	pager::tests::copy_budget::at_the_smallest_zoom_few_copies_are_held \
	pager::tests::copy_budget::going_through_many_files_holds_few_copies_and_lays_out_few_times \
	pager::tests::going_on::a_view_that_waits_for_a_place_gets_the_layout_as_far_as_the_place \
	pager::tests::going_on::a_view_that_waits_for_the_end_gets_the_rest_of_the_layout_and_the_last_page \
	pager::tests::going_on::a_wait_for_the_layout_is_done_in_pieces_of_a_few_pages_that_keep_the_need \
	pager::tests::going_on::an_idle_layout_that_is_not_whole_goes_on_a_piece_and_the_view_has_its_rows \
	pager::tests::growing::a_reload_of_a_log_or_csv_grown_by_a_line_lays_out_its_last_stretch_alone \
	pager::tests::idle::a_picture_of_the_first_page_is_held_while_the_loop_lays_the_rest_out_and_when_it_ends \
	pager::tests::idle::a_reading_layout_that_is_not_whole_is_idle_work_and_a_whole_one_is_not \
	pager::tests::idle::an_animation_on_a_page_past_the_first_window_starts_once_the_page_is_laid \
	pager::tests::idle::an_animation_on_a_page_the_idle_time_laid_is_known_when_the_view_comes_to_it \
	pager::tests::idle::the_loop_lays_a_long_reading_document_out_in_the_idle_time_and_then_waits \
	pager::tests::image_budget::a_page_laid_out_again_in_the_round_loads_the_pictures_no_copy_holds \
	pager::tests::image_budget::a_photo_let_go_of_and_back_in_view_shows_from_its_scaled_copy_without_a_read \
	pager::tests::image_budget::a_picture_with_more_in_its_frames_than_the_budget_is_decoded_once_and_stays_let_go_of \
	pager::tests::image_budget::photos_decoded_before_the_pager_opened_are_let_go_of_past_the_budget \
	pager::tests::image_budget::the_loads_of_what_is_wanted_carry_on_until_they_come_and_stop_when_not_wanted \
	pager::tests::image_budget::the_status_line_counts_the_photos_rendering_and_not_the_measures \
	pager::tests::image_budget::with_reading_mode_off_a_photo_let_go_of_with_a_spare_copy_is_read_again \
	pager::tests::image_budget::with_reading_mode_off_the_copies_go_before_the_decoded_pictures_over_a_small_budget \
	pager::tests::image_budget::with_the_sizes_not_yet_measured_the_boxes_have_three_rows_and_then_the_right_ones \
	pager::tests::in_place::a_budget_that_stays_passed_does_not_have_the_files_laid_out_anew_each_round \
	pager::tests::lend::e_at_every_top_row_gives_a_line_of_the_file_the_status_line_names \
	pager::tests::loading::quitting_leaves_the_programs_ending_to_the_caller \
	pager::tests::long_blocks::the_view_in_a_long_block_is_where_it_was_after_a_file_is_opened_and_left \
	pager::tests::pdf_ahead::the_budget_lets_go_of_old_widths_before_any_picture_of_the_new_one \
	pager::tests::pdf_contents::escape_from_a_preview_of_a_far_entry_comes_back_to_the_row_of_a_long_pdf \
	pager::tests::pdf_far::a_wheel_burst_up_from_the_end_never_shows_a_stand_in_and_moves_three_rows_a_notch \
	pager::tests::pdf_far::pages_of_different_sizes_never_show_a_stand_in_and_do_not_make_a_layout_for_each_move \
	pager::tests::pdf_far::the_pages_after_a_run_of_failed_ones_in_the_middle_are_drawn \
	pager::tests::pdf_links::a_link_on_the_top_row_leaves_the_place_as_it_is_through_a_zoom_and_a_narrower_window \
	pager::tests::pdf_place::a_window_dragged_there_and_back_leaves_the_reader_where_they_were \
	pager::tests::pdf_place::g_and_home_are_going_to_the_start_also_from_a_view_that_is_there \
	pager::tests::pdf_place::g_on_a_view_that_a_zoom_left_at_the_end_is_going_to_the_end \
	pager::tests::pdf_search::a_jump_past_the_laid_lines_is_made_also_when_the_outline_grows_in_the_same_poll \
	pager::tests::pdf_search::the_view_moves_only_for_a_key_and_the_matches_end_as_with_all_read \
	pager::tests::pdf_stream::a_bar_hidden_after_backspace_to_a_page_gives_the_place_of_the_focus_back \
	pager::tests::pdf_stream::a_bar_hidden_by_a_narrower_window_gives_the_preview_s_row_of_a_page_back \
	pager::tests::pdf_stream::a_preview_of_a_page_of_a_stream_and_esc_lay_no_layout_anew \
	pager::tests::pdf_stream::a_zoom_between_a_jump_and_backspace_keeps_the_row_of_a_page_in_proportion \
	pager::tests::pdf_stream::a_zoom_keeps_the_place_on_a_page_of_a_second_pdf \
	pager::tests::pdf_stream::backspace_after_a_jump_from_a_page_of_a_stream_comes_back_to_its_row \
	pager::tests::pdf_stream::backspace_to_a_page_of_a_stream_lays_no_layout_anew \
	pager::tests::pdf_stream::enter_after_a_preview_stays_there_and_backspace_comes_back_to_the_row_of_a_page \
	pager::tests::pdf_stream::esc_from_a_preview_of_the_bar_comes_back_to_the_row_of_a_page_of_a_stream \
	pager::tests::pdf_stream::giving_the_focus_back_after_a_preview_comes_back_to_the_row_of_a_page \
	pager::tests::pdf_stream::moving_far_through_a_stream_of_long_pdfs_never_shows_a_stand_in \
	pager::tests::pdf_zoom::between_pages_of_one_height_v_takes_the_one_with_more_rows_in_view \
	pager::tests::reader_place::a_place_deep_in_a_long_document_stays_through_resizes_and_a_key_that_does_nothing \
	pager::tests::reader_place::a_place_gone_back_to_stands_where_the_layout_takes_the_view_to \
	pager::tests::reader_place::backspace_to_the_end_while_the_layout_goes_on_ends_at_the_end \
	pager::tests::reader_place_props::any_order_of_changes_ends_as_their_sum_also_while_g_waits \
	pager::tests::reader_place_props::changes_while_g_waits_in_a_long_document_are_tried \
	pager::tests::reading_parts::a_band_scrolled_on_a_page_that_was_let_go_is_scrolled_again_when_the_page_is_laid_out \
	pager::tests::reading_parts::a_jump_past_the_frontier_is_placed_as_it_is_when_the_place_is_laid_out \
	pager::tests::reading_parts::a_jump_to_a_match_in_a_band_on_a_page_past_the_frontier_scrolls_the_band_to_it \
	pager::tests::reading_parts::a_reload_at_a_place_past_the_frontier_keeps_the_place \
	pager::tests::reading_parts::a_reload_during_the_wait_for_a_jump_keeps_the_jump_when_its_place_is_still_there \
	pager::tests::reading_parts::a_resize_during_the_wait_for_a_line_keeps_the_anchor_and_not_the_old_line \
	pager::tests::reading_parts::a_wait_for_the_end_goes_to_it_in_a_layout_that_is_whole_at_once \
	pager::tests::reading_parts::the_first_frame_of_a_long_document_hands_only_the_first_window_of_blocks_to_the_page_layout \
	pager::tests::replaced::going_back_to_the_old_end_lands_on_its_line_before_the_layout_is_whole \
	pager::tests::search::a_match_on_a_line_with_a_control_character_is_marked \
	pager::tests::sidebar_mouse::in_reading_mode_ctrl_with_the_wheel_over_the_bar_scrolls_its_list_as_far_as_the_wheel_and_does_not_zoom \
	pager::tests::stretches::a_jump_into_a_stretch_that_is_only_measured_shows_its_lines \
	pager::tests::stretches::paging_through_a_large_file_shows_every_row_in_order \
	pager::tests::waited_jumps::a_match_in_a_band_is_scrolled_to_after_a_reload_that_moves_its_block \
	pager::tests::waited_jumps::a_match_in_a_band_is_scrolled_to_when_the_next_layout_is_whole \
	pager::tests::waited_jumps::the_entry_jumped_to_from_the_bar_stays_after_a_resize_and_a_key_that_does_nothing \
	rust_source::the_sources_are_the_non_test_files \
	session::go_to::tests::every_line_of_a_whole_file_is_gone_to \
	session::go_to::tests::every_line_of_every_fixture_is_gone_to_in_both_modes \
	session::step::tests::a_click_on_a_cell_of_a_scrolled_band_follows_the_link_that_is_drawn_there \
	session::unlaid::the_matches_of_a_band_laid_out_are_in_the_order_of_its_lines_not_of_its_places \
	term::check::tests::kiri_does_not_wait_long_for_a_kitty_that_does_not_answer \
	term::testing::tests::the_fake_kitty_gives_up_when_it_is_not_asked \
	typeset::driver::tests::a_band_waiting_for_the_line_below_it_is_kept_by_a_checkpoint \
	typeset::driver::tests::a_failing_line_leaves_the_block_in_its_geometry_and_stretches_equal_whole \
	typeset::driver::tests::bands_settle_as_they_do_whole_wherever_the_steps_stop \
	typeset::images::decode::tests::scales_raster_images_like_the_image_crate \
	typeset::images::page_text::matching::tests::a_long_term_on_a_repetitive_page_is_searched_for_in_time \
	typeset::images::pdf::destinations::tests::the_bytes_of_the_names_have_a_limit \
	typeset::in_place::props::files_laid_out_again_in_place_are_as_laid_out_anew_in_cells \
	typeset::in_place::tests::the_far_pages_of_the_files_are_let_go_and_the_near_ones_stay \
	typeset::locate::tests::the_box_of_a_code_block_over_pages_is_one_and_let_go_is_its_text \
	typeset::locate::tests::the_map_of_a_code_block_of_20000_lines_is_made_in_time \
	typeset::measured::a_line_that_ends_in_two_carriage_returns_is_measured_as_it_is_laid_out \
	typeset::measured::a_measured_layout_of_plain_and_unpadded_code_has_as_many_lines_as_the_whole_one \
	typeset::measured::a_stretch_jumped_to_is_shown_without_colours_at_once_and_coloured_by_the_work \
	typeset::measured::grown::rows_appended_to_a_csv_make_cells_of_the_rows_near_the_view_only \
	typeset::measured::past_the_time_a_stretch_stays_without_colours_when_guesses_do_badly_in_the_file \
	typeset::measured::tables::a_long_table_is_cut_in_stretches_only_in_the_pager \
	typeset::measured::tables::a_long_table_that_is_never_cut_is_not_measured_for_its_widths \
	typeset::measured::tables::a_stacked_long_table_with_styled_headers_has_the_lines_of_the_whole_one \
	typeset::measured::tables::a_table_drawn_in_stretches_keeps_its_stripes_and_rules_at_the_seams \
	typeset::measured::tables::the_first_stretch_is_laid_out_without_the_rows_after_it \
	typeset::measured::tables::what_r_measures_of_a_long_table_gives_the_widths_of_all_its_rows \
	typeset::measured::without_time_for_the_highlighting_a_stretch_jumped_to_stays_without_colours \
	typeset::near::tests::a_layout_that_lets_pages_go_keeps_the_newest_and_the_others_stand_in_as_many \
	typeset::near::tests::a_page_let_go_leaves_its_pictures_in_the_cache_as_spares_and_laid_again_finds_them \
	typeset::near::tests::a_page_that_is_let_go_has_its_rows_found_once_for_the_map_and_its_record \
	typeset::near::tests::a_part_that_cut_laid_is_laid_again_from_its_saved_to_the_same_lines \
	typeset::near::tests::a_part_that_cut_laid_is_let_go_far_from_the_view_and_laid_again_near_it \
	typeset::near::tests::a_reading_layout_that_measures_is_as_tall_as_the_whole_one \
	typeset::near::tests::a_reading_layout_that_measures_lets_go_of_its_pages_but_the_newest \
	typeset::near::tests::the_width_a_long_block_is_given_is_the_width_of_the_same_lines_laid_out_whole \
	typeset::parse::html::tests::many_stray_end_tags_in_a_paragraph_are_joined_in_linear_time \
	typeset::parse::html::tests::table::a_block_of_many_centred_elements_is_read_in_linear_time \
	typeset::parse::html::tests::table::a_block_of_many_stray_end_tags_is_read_in_linear_time \
	typeset::parse::html::tests::table::a_block_of_many_summary_tags_is_read_in_linear_time \
	typeset::parse::html::tests::table::many_items_and_many_lists_are_read_in_linear_time \
	typeset::parse::html::tests::table::many_wrappers_that_never_end_are_read_in_linear_time \
	typeset::parse::html::tree::tests::elements_one_in_another_cut_by_blank_lines_are_read_in_linear_time \
	typeset::reading::copies::tests::a_picture_on_an_early_page_stays_in_the_cache_as_a_spare_when_the_page_is_let_go \
	typeset::reading::engine::tests::a_document_cut_into_pages_is_within_a_row_a_cut_of_one_page \
	typeset::reading::engine::tests::a_document_with_snapping_headings_is_within_a_row_a_cut_of_one_page \
	typeset::reading::engine::tests::a_page_of_one_block_of_more_than_65_535_rows_is_not_cut_off \
	typeset::reading::engine::tests::an_edit_in_the_last_block_of_a_long_run_leaves_the_first_page_s_keys_alone \
	typeset::reading::engine::tests::highlighting_that_goes_on_from_where_the_lines_before_left_it_is_the_whole_texts \
	typeset::reading::marking::tests::a_band_of_code_whose_lines_end_in_crlf_has_room_for_the_carriage_return \
	typeset::reading::marking::tests::nested::every_layout_marks_the_selectors_that_the_document_calls_for \
	typeset::reading::page::tests::a_code_block_of_over_65535_style_runs_is_laid_out \
	typeset::reading::page::tests::a_table_that_shares_the_room_exactly_is_no_band \
	typeset::reading::page::tests::props::a_code_box_has_the_same_whole_pixels_in_any_window \
	typeset::reading::page::tests::props::a_code_box_has_the_same_whole_pixels_wherever_it_is_used \
	typeset::reading::pen::tests::a_paragraph_of_twenty_thousand_lines_is_still_laid_out_whole \
	typeset::reading::places::tests::the_links_of_rows_of_17_pixels_are_the_ones_a_scan_finds_too \
	typeset::reading::places::tests::the_rows_of_every_text_of_a_long_paragraph_are_found_in_time \
	typeset::reading::text::tests::every_piece_has_the_direction_of_the_whole_text \
	typeset::size::tests::groups_hold_the_text_in_order_in_at_most_seven_cells \
	typeset::size::tests::groups_of_every_short_text_are_pinned \
	typeset::size::tests::no_gap_shows_inside_a_word_that_two_groups_hold \
	typeset::size::tests::the_width_of_every_short_text_is_pinned \
	typeset::source_lines::tests::the_first_word_of_every_line_is_in_the_block_that_the_line_is_in \
	typeset::wrap::props::fill_appends_the_spaces_the_reference_does_at_a_small_fraction \
	typeset::wrap::tests::filling_a_line_costs_about_one_packing_of_the_line_with_most_spaces \
	typeset::wrap::tests::wrapping_text_at_a_fraction_takes_time_in_line_with_its_length

# The tests that go through every example and fixture, which take more than
# 5 s with every document. `check-fast` and the checks and tests of one part
# run them on a sample of four documents (see SAMPLE_SIZE and KIRI_DOCS);
# `check` and `test-slow` run them on all. They are not timed for SLOW_TESTS:
# a sample run prints one that is over the limit, and a person decides what
# to do.
SAMPLED_TESTS = \
	session::files::tests::the_file_of_a_line_is_that_of_the_nearest_line_above_it_with_a_block__sampled \
	session::links::tests::the_stops_tab_visits_in_every_fixture_and_example_are_pinned__sampled \
	session::search::tests::both_engines_find_the_same_number_of_matches_in_every_fixture__sampled \
	typeset::driver::tests::the_table_is_the_header_and_the_blocks_of_the_document_in_both_engines__sampled \
	typeset::driver::tests::the_table_of_blocks_is_known_before_anything_is_laid_out__sampled \
	typeset::layout::inlines::tests::every_grapheme_of_the_text_is_shown_but_what_the_layout_names_it_leaves_out__sampled \
	typeset::layout::inlines::tests::what_a_span_shows_of_the_document_is_what_the_text_it_names_says__sampled \
	typeset::layout::marking::tests::a_document_without_such_characters_is_written_in_the_same_bytes_as_with_them_kept__sampled \
	typeset::locate::tests::a_map_over_the_lines_that_stand_in_for_pages_answers_as_over_the_pages__sampled \
	typeset::locate::tests::a_piece_starts_at_its_first_line__sampled \
	typeset::locate::tests::line_of_is_the_smallest_line_of_the_stretches_after_the_place__sampled \
	typeset::locate::tests::the_first_place_on_a_line_and_the_first_line_of_a_place_agree__sampled \
	typeset::locate::tests::the_map_is_the_same_after_every_band_is_scrolled_and_selected__sampled \
	typeset::locate::tests::the_same_range_is_in_the_same_pieces_in_both_engines__sampled \
	typeset::locate::tests::what_is_at_a_cell_of_a_page_is_a_place_that_is_shown_on_that_row__sampled \
	typeset::locate::tests::what_is_at_the_start_of_each_grapheme_of_a_line_is_its_place_and_locate_finds_the_line__sampled \
	typeset::parity::tests::the_layouts_differ_only_where_the_list_says__sampled \
	typeset::reading::engine::tests::a_layout_in_reading_mode_made_in_steps_is_the_layout_made_whole__sampled \
	typeset::reading::places::tests::every_byte_of_a_text_on_a_page_is_shown_but_what_the_layout_names_it_leaves_out__sampled \
	typeset::reading::places::tests::the_block_of_every_row_of_a_page_is_the_one_a_scan_of_all_blocks_finds__sampled \
	typeset::reading::places::tests::the_links_of_every_row_of_a_page_are_the_ones_a_scan_of_all_links_finds__sampled \
	typeset::reading::places::tests::the_table_has_the_blocks_of_a_page_in_the_documents_order_and_each_row_is_in_its_block__sampled \
	typeset::reading::places::tests::what_a_text_on_a_page_shows_is_what_the_text_it_names_says__sampled \
	typeset::reading::places::tests::what_is_under_a_glyph_of_a_text_on_a_page_is_the_place_it_shows__sampled \
	typeset::text::tests::every_word_a_layout_shows_is_in_the_text_of_the_document__sampled

# The tests that only `make props` runs, as they are too slow for `check` or
# find a fault too rarely there. Each also has `#[ignore]` in the code.
PROPS_ONLY_TESTS = \
	pager::tests::pdf_failed_place::paging_down_through_failing_pages_skips_no_row_and_goes_no_way_back__monthly \
	pager::tests::pdf_failed_place::paging_up_through_failing_pages_skips_no_row_and_goes_no_way_back__monthly

# A list of tests as a cargo-nextest filter; the name of the list is the
# argument.
empty :=
space := $(empty) $(empty)
list_filter = $(subst $(space), | ,$(strip $(foreach test,$($(1)),test(=$(test)))))
SLOW_FILTER = $(call list_filter,SLOW_TESTS)
SAMPLED_FILTER = $(call list_filter,SAMPLED_TESTS)
PROPS_ONLY_FILTER = $(call list_filter,PROPS_ONLY_TESTS)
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

# At the end of each step: the formatting, and clippy and the tests of the
# default build, without the slow tests; the tests that go through every
# document run on a sample (SAMPLED_RUN). `check`, before the merge, also
# runs the slow tests, on every document, and clippy and the tests of the
# build without the default features.
.PHONY: check-fast
check-fast: fmt-check module-map-check
	cargo clippy --workspace --all-targets -- -D warnings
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
# every document. The filter and the names are each written out once: the
# recipe is one argument of the shell, and Linux allows 128 KiB for one.
.PHONY: test-slow
test-slow:
	@filter='$(SLOW_FILTER) | $(SAMPLED_FILTER)'; tests='$(SLOW_TESTS) $(SAMPLED_TESTS)'; \
	if command -v cargo-nextest >/dev/null; then \
		$(FULL_RUN) cargo nextest run --workspace -E "$$filter" \
			&& $(FULL_RUN) cargo nextest run --workspace --no-default-features -E "$$filter"; \
	else \
		$(NO_NEXTEST); \
		$(FULL_RUN) cargo test --workspace -- $$tests \
			&& $(FULL_RUN) cargo test --workspace --no-default-features -- $$tests; \
	fi

# The property tests alone (the tests of the `props` modules and of
# tests/it/props_layout.rs), each with PROPTEST_CASES cases instead of the
# few `check` runs. A failing property prints the seed and the smallest case
# it found; the case is saved under proptest-regressions/ (or
# tests/proptest-regressions/) to be committed with its fix. Takes about an
# hour on 16 cores; CI runs it monthly.
PROPTEST_CASES ?= 10000

.PHONY: props
props:
	@status=0; export PROPTEST_CASES=$(PROPTEST_CASES); \
	if command -v cargo-nextest >/dev/null; then \
		cargo nextest run --lib --test it props || status=1; \
		cargo nextest run --lib --run-ignored only -E '$(PROPS_ONLY_FILTER)' || status=1; \
	else \
		cargo test --lib --test it props || status=1; \
		cargo test --lib -- --ignored --exact $(PROPS_ONLY_TESTS) || status=1; \
	fi; \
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
