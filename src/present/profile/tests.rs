use super::*;
use crate::term::testing::ghostty_1_1_3;
use crate::typeset::caps::{MAX_CELLS, Set};

/// [`super::with_probe`] with no carrier.
pub(crate) fn with_probe(caps: Capabilities, probe: &answers::Probe) -> Capabilities {
    super::with_probe(caps, probe, &Carrier::none())
}

/// [`super::with_probe`] behind `carrier`.
pub(crate) fn with_probe_behind(
    caps: Capabilities,
    probe: &answers::Probe,
    carrier: &Carrier,
) -> Capabilities {
    super::with_probe(caps, probe, carrier)
}

#[test]
fn a_probed_kitty_draws_images_up_to_the_placeholder_limit() {
    let answers = "\x1b[5;1R\x1b[5;3R\x1b[5;5R\x1b_Gi=31;OK\x1b\\\x1b[?62;c";
    let caps = with_probe(
        Capabilities::ansi(80),
        &answers::interpret(answers.as_bytes()),
    );
    assert!(caps.draws_images());
    assert_eq!(caps.max_image_cells(), MAX_CELLS);
    assert_eq!(caps, Capabilities::kitty(80));
}

#[test]
fn the_probe_tells_the_cell_size_only_when_the_window_does_not() {
    let probe = answers::Probe {
        cell_pixels: Some((9, 19)),
        ..answers::Probe::default()
    };
    let caps = with_probe(Capabilities::ansi(80), &probe);
    assert_eq!(caps.cell_pixels, Some((9, 19)));
    let window = Capabilities {
        cell_pixels: Some((10, 20)),
        ..Capabilities::ansi(80)
    };
    assert_eq!(with_probe(window, &probe).cell_pixels, Some((10, 20)));
    let caps = with_probe(Capabilities::ansi(80), &answers::Probe::default());
    assert_eq!(caps.cell_pixels, None);
}

#[test]
fn a_probed_kitty_0_28_draws_images_without_text_sizing() {
    let answers = "\x1b[5;1R\x1b[5;1R\x1b[5;1R\x1b_Gi=31;OK\x1b\\\
                       \x1bP>|kitty(0.28.0)\x1b\\\x1b[?62;c";
    let caps = with_probe(
        Capabilities::ansi(80),
        &answers::interpret(answers.as_bytes()),
    );
    assert!(caps.draws_images());
    assert!(!caps.text_sizing);
    assert_eq!(caps.max_image_cells(), MAX_CELLS);
}

#[test]
fn kitty_plays_animations_itself_and_ghostty_has_them_redrawn() {
    let kitty = "\x1b[5;1R\x1b[5;3R\x1b[5;5R\x1b_Gi=31;OK\x1b\\\
                     \x1bP>|kitty(0.47.1)\x1b\\\x1b[?62;c";
    let caps = with_probe(
        Capabilities::ansi(80),
        &answers::interpret(kitty.as_bytes()),
    );
    assert_eq!(caps.playback, Playback::Terminal);
    let ghostty = ghostty_1_1_3(true);
    let caps = with_probe(
        Capabilities::ansi(80),
        &answers::interpret(ghostty.as_bytes()),
    );
    assert_eq!(caps.playback, Playback::Redraw);
    assert_eq!(Capabilities::ansi(80).playback, Playback::None);
}

#[test]
fn a_terminal_that_names_nothing_is_taken_as_kitty_and_plays_animations_itself() {
    assert_eq!(
        playback(&Graphics::kitty(), None, &Carrier::none()),
        Playback::Terminal
    );
}

#[test]
fn a_sixel_terminal_plays_by_redraw_whatever_its_name() {
    let sixel = Graphics::sixel();
    for name in ["XTerm(407)", "foot(1.16.2)"] {
        assert_eq!(
            playback(&sixel, Some(name), &Carrier::none()),
            Playback::Redraw
        );
    }
}

#[test]
fn a_probed_ghostty_draws_images_without_text_sizing() {
    // Ghostty 1.1.3's answers, the palette left out: it ignores the
    // text sizing tests and answers the graphics query.
    let answers = ghostty_1_1_3(true);
    let caps = with_probe(
        Capabilities::ansi(80),
        &answers::interpret(answers.as_bytes()),
    );
    assert!(caps.draws_images());
    assert!(!caps.text_sizing);
    assert_eq!(caps.max_image_cells(), MAX_CELLS);
    assert_eq!(caps.cell_pixels, Some((9, 20)));
    assert_eq!(caps.dark_background, Some(true));
}

#[test]
fn a_terminal_without_placeholders_draws_no_images() {
    let answers = "\x1b[5;1R\x1b[5;1R\x1b[5;1R\x1b_Gi=31;OK\x1b\\\x1b[?62;c";
    let caps = with_probe(
        Capabilities::ansi(80),
        &answers::interpret(answers.as_bytes()),
    );
    assert_eq!(caps.graphics.name(), "kitty");
    assert!(!caps.draws_images());
    assert_eq!(caps.max_image_cells(), 0);
}

/// Capabilities from the answers `answers`, as detection builds them
/// outside tmux.
fn caps_from(answers: &str) -> Capabilities {
    with_probe(
        Capabilities::ansi(80),
        &answers::interpret(answers.as_bytes()),
    )
}

#[test]
fn kitty_with_placeholders_wins_over_sixel() {
    let answers = crate::term::testing::kitty_0_47_1(false).replace("?62;c", "?62;4;c");
    let caps = caps_from(&answers);
    assert_eq!(caps.graphics.name(), "kitty");
    assert_eq!(caps.max_image_cells(), MAX_CELLS);
}

#[test]
fn graphics_without_placeholders_is_sixel_where_the_terminal_has_it() {
    let graphics = "\x1b[5;1R\x1b[5;1R\x1b[5;1R\x1b_Gi=31;OK\x1b\\";
    let caps = caps_from(&format!("{graphics}\x1b[?65;4;6;18;22c"));
    assert_eq!(caps.graphics.name(), "sixel");
    assert!(!caps.draws_images());
    let caps = caps_from(&format!("{graphics}\x1b[?62;c"));
    assert_eq!(caps.graphics.name(), "kitty");
    assert_eq!(caps.max_image_cells(), 0);
    assert!(!caps.draws_images());
}

#[test]
fn the_run_id_gives_the_image_run_behind_tmux_and_the_first_number_of_printed_pieces() {
    let wanted = Wanted {
        run: 7,
        links_from_tmux: true,
        forced: None,
        colours: None,
        effort: Effort::DEFAULT,
        fallback: false,
        named: None,
    };
    let pane = Pane::default();
    let (_, behind) = profile(Capabilities::ansi(80), None, Some(&pane), &wanted);
    assert_eq!(behind.image_run, Some(7));
    assert_eq!(behind.print_start, 7);
    let (_, alone) = profile(Capabilities::ansi(80), None, None, &wanted);
    assert_eq!(alone.image_run, None);
    assert_eq!(alone.print_start, 7);
}

#[test]
fn the_profile_says_nobody_plays_where_no_image_is_drawn() {
    // kitty's graphics without placeholders: blocks are drawn instead, and
    // kiri redraws their frames. Where the output takes no colour, none is
    // drawn, and the terminal names nothing, so it would play its own
    // animations if one were.
    let answers = "\x1b[5;1R\x1b[5;1R\x1b[5;1R\x1b_Gi=31;OK\x1b\\\x1b[?62;c";
    let probe = answers::interpret(answers.as_bytes());
    let wanted = Wanted {
        run: 0,
        links_from_tmux: true,
        forced: None,
        colours: None,
        effort: Effort::DEFAULT,
        fallback: true,
        named: None,
    };
    let (caps, _) = profile(Capabilities::ansi(80), Some(&probe), None, &wanted);
    assert!(caps.draws_images());
    assert_eq!(caps.playback, Playback::Redraw);
    let without_colour = Capabilities {
        color: false,
        ..Capabilities::ansi(80)
    };
    let (caps, _) = profile(without_colour, Some(&probe), None, &wanted);
    assert!(!caps.draws_images());
    assert_eq!(caps.playback, Playback::None);
}

#[test]
fn sixel_alone_is_sixel_and_is_drawn_when_a_cell_size_is_known() {
    let caps = caps_from("\x1b[5;1R\x1b[5;1R\x1b[5;1R\x1b[?62;4;22c");
    assert_eq!(caps.graphics.name(), "sixel");
    // `caps_from` has no window and the answers tell no cell size.
    assert!(!caps.draws_images());
    // The probe says who would play; the profile takes it back where no
    // image is drawn (`the_profile_says_nobody_plays_where_no_image_is_drawn`).
    assert_eq!(caps.playback, Playback::Redraw);
    assert!(!caps.truecolor());
}

#[test]
fn tmux_passes_synchronized_output_only_where_it_does_not_buffer_it() {
    // From tmux 3.7 tmux buffers an application's synchronized update
    // itself, so passing it is neither yes nor no: `None`. Where it is not
    // known to buffer it, the wrapped bracket is sent: `Some(false)`.
    let pane = Pane::default();
    let passes = |name: Option<&str>| {
        tmux_carrier(&pane, name.map(str::to_owned)).passes_synchronized_output
    };
    assert_eq!(passes(Some("tmux 3.6a")), Some(false));
    assert_eq!(passes(Some("tmux 3.7")), None);
    assert_eq!(passes(Some("tmux 3.8")), None);
    assert_eq!(passes(Some("tmux next-3.8")), Some(false));
    assert_eq!(passes(Some("tmux")), Some(false));
    assert_eq!(passes(None), Some(false));
}

#[test]
fn behind_tmux_with_sixel_at_the_pane_s_place_the_terminal_does_not_scroll() {
    use crate::typeset::caps::PanePlace;
    // foot scrolls its screen right with sixel outside tmux; behind it, a
    // pane beside another is redrawn by tmux instead, and the pictures
    // placed in it would go.
    let probe = answers::interpret(b"\x1b[5;1R\x1b[5;1R\x1b[5;1R\x1b[?62;4;22c");
    let wanted = Wanted {
        run: 0,
        links_from_tmux: true,
        forced: None,
        colours: None,
        effort: Effort::DEFAULT,
        fallback: true,
        named: None,
    };
    let caps = Capabilities {
        cell_pixels: Some((10, 20)),
        ..Capabilities::ansi(80)
    };
    let pane = |place| Pane {
        client: Some("foot(1.28.0)".into()),
        place,
        ..Pane::default()
    };
    let placed = Some(PanePlace { row: 1, column: 1 });
    let (behind, _) = profile(caps.clone(), Some(&probe), Some(&pane(placed)), &wanted);
    assert!(behind.sixel_through_carrier());
    assert!(!behind.scroll);
    // Without the place nothing is placed, and foot scrolls as before.
    let (unplaced, _) = profile(caps.clone(), Some(&probe), Some(&pane(None)), &wanted);
    assert!(unplaced.scroll);
    let named =
        answers::interpret(b"\x1b[5;1R\x1b[5;1R\x1b[5;1R\x1bP>|foot(1.28.0)\x1b\\\x1b[?62;4;22c");
    let (alone, _) = profile(caps, Some(&named), None, &wanted);
    assert!(alone.scroll);
}

/// Capabilities from the recorded answers `answers` of the placeholder
/// query's round, as detection builds them outside tmux: the profile, with
/// the playback and the scroll it settles.
pub(crate) fn profiled(answers: &str) -> Capabilities {
    profiled_both(answers).0
}

/// The sending half the table gives zellij under kitty: the facts of the
/// placed path (a store limit, a loss on a resize) that the adapters' tests
/// of zellij take, so that they follow the rows.
pub(crate) fn zellij_placed() -> Sending {
    profiled_both(crate::term::testing::placeholders::ZELLIJ_IN_KITTY).1
}

/// [`profiled`] with both halves of the profile: the layout half and the
/// sending half.
pub(crate) fn profiled_both(answers: &str) -> (Capabilities, Sending) {
    let probe = answers::interpret(answers.as_bytes());
    let wanted = Wanted {
        run: 0,
        links_from_tmux: true,
        forced: None,
        colours: None,
        effort: Effort::DEFAULT,
        fallback: true,
        named: None,
    };
    profile(Capabilities::ansi(80), Some(&probe), None, &wanted)
}

/// The facts of the adapter that the encoder takes for a profile's two
/// halves.
fn adapter_facts((caps, sending): (Capabilities, Sending)) -> crate::present::adapter::Facts {
    crate::present::encoder::Encoder::with(sending, &caps).facts()
}

#[test]
fn zellij_under_xterm_gets_a_sixel_adapter_that_erases_with_spaces_and_pads_to_bands() {
    use crate::term::testing::placeholders::ZELLIJ_IN_XTERM;
    let facts = adapter_facts(profiled_both(ZELLIJ_IN_XTERM));
    assert!(facts.erase_keeps_pictures);
    assert_eq!(facts.rows_moved_by_picture, 2);
    // The same answers under xterm's name do neither.
    let xterm = ZELLIJ_IN_XTERM.replace("Zellij(4601)", "XTerm(411)");
    let facts = adapter_facts(profiled_both(&xterm));
    assert!(!facts.erase_keeps_pictures);
    assert_eq!(facts.rows_moved_by_picture, 1);
}

#[test]
fn forced_sixel_behind_tmux_in_zellij_with_no_probe_answer_takes_zellij_s_facts() {
    // `--mode sixel` in tmux, whose client is zellij, when the probe got no
    // answer: the pane's client names the terminal all the same.
    let wanted = Wanted {
        run: 0,
        links_from_tmux: true,
        forced: Some(ForcedGraphics::Sixel),
        colours: None,
        effort: Effort::DEFAULT,
        fallback: false,
        named: None,
    };
    let pane = Pane {
        client: Some("Zellij(4601)".into()),
        place: Some(crate::typeset::caps::PanePlace { row: 1, column: 1 }),
        ..Pane::default()
    };
    let caps = Capabilities {
        cell_pixels: Some((10, 20)),
        ..Capabilities::ansi(80)
    };
    let both = profile(caps, None, Some(&pane), &wanted);
    assert_eq!(both.0.graphics.name(), "sixel");
    let facts = adapter_facts(both);
    assert!(facts.erase_keeps_pictures);
    assert_eq!(facts.rows_moved_by_picture, 2);
}

#[test]
fn zellij_under_kitty_gets_a_placed_adapter_that_stores_a_limit_and_loses_its_images_on_resize() {
    use crate::present::kitty::placed::STORES;
    use crate::term::testing::placeholders::ZELLIJ_IN_KITTY;
    let facts = adapter_facts(profiled_both(ZELLIJ_IN_KITTY));
    assert_eq!(facts.stores_at_most, Some(STORES));
    assert!(facts.loses_on_resize);
}

#[test]
fn a_placed_terminal_the_table_does_not_name_has_no_store_limit_and_keeps_its_images() {
    // The same answers under a name the table has no row of these facts
    // for, as kitty's: nothing is known of its store or of a resize.
    let answers =
        crate::term::testing::placeholders::ZELLIJ_IN_KITTY.replace("Zellij(4601)", "foot(1.16.2)");
    let facts = adapter_facts(profiled_both(&answers));
    assert_eq!(facts.stores_at_most, None);
    assert!(!facts.loses_on_resize);
}

#[test]
fn zellij_under_kitty_and_ghostty_gets_images_placed_with_no_scroll_and_frames_drawn_by_kiri() {
    use crate::term::testing::placeholders::{ZELLIJ_IN_GHOSTTY, ZELLIJ_IN_KITTY};
    for answers in [ZELLIJ_IN_KITTY, ZELLIJ_IN_GHOSTTY] {
        let caps = profiled(answers);
        assert_eq!(caps.graphics.name(), "kitty");
        assert!(caps.draws_images());
        assert!(caps.places_images());
        assert_eq!(caps.max_image_cells(), MAX_CELLS);
        assert_eq!(caps.playback, Playback::Redraw);
        assert!(!caps.scroll);
        // Bands and the shade are placed as on kitty.
        assert!(caps.places_bands());
    }
}

#[test]
fn the_placed_path_never_scrolls_whatever_the_terminal_is_named() {
    // A name the table of facts says scrolls its screen right: a scroll
    // would move the placements with the text.
    let answers =
        crate::term::testing::placeholders::ZELLIJ_IN_KITTY.replace("Zellij(4601)", "foot(1.16.2)");
    let caps = profiled(&answers);
    assert!(caps.places_images());
    assert!(!caps.scroll);
    assert_eq!(caps.playback, Playback::Redraw);
}

#[test]
fn zellij_under_xterm_gets_sixel() {
    let caps = profiled(crate::term::testing::placeholders::ZELLIJ_IN_XTERM);
    assert_eq!(caps.graphics.name(), "sixel");
    assert!(!caps.places_images());
}

#[test]
fn zellij_under_gnome_terminal_gets_blocks_of_the_safe_set() {
    // As measured (the placing spike, third round, GNOME Terminal in
    // zellij): both graphics queries are rejected, the first with the same
    // message as under xterm, and the device attributes list no sixel,
    // `?62;52c`. The answers are the xterm recording's, changed in the
    // device attributes only: the name answer, `Zellij(4601)`, is the same
    // under both terminals.
    let answers =
        crate::term::testing::placeholders::ZELLIJ_IN_XTERM.replace("[?62;4;52c", "[?62;52c");
    let caps = profiled(&answers);
    // Nothing of kitty's or sixel's is drawn; blocks are, in the safe set, as
    // zellij's name is not one the table of facts lists.
    let Graphics::Blocks(blocks) = &caps.graphics else {
        panic!("block graphics: {:?}", caps.graphics);
    };
    assert_eq!(blocks.set, groups(&["half blocks", "quadrants"]));
    assert_eq!(blocks.terminal.as_deref(), Some("Zellij(4601)"));
    assert!(caps.draws_images());
    assert!(!caps.places_images());
}

#[test]
fn zellij_with_sixel_keeps_pictures_under_erased_cells() {
    use crate::term::testing::placeholders::ZELLIJ_IN_XTERM;
    // zellij under xterm: the device attributes list sixel, and the name
    // is zellij's, which keeps a sixel's pixels when cells are erased.
    let (caps, sending) = profiled_both(ZELLIJ_IN_XTERM);
    assert_eq!(caps.graphics.name(), "sixel");
    assert!(sending.erase_keeps_sixel);
    // Spaces are written over the erased cells, so no scaled text is drawn.
    assert!(!profiled(ZELLIJ_IN_XTERM).text_sizing);
    // The same answers under another name, as xterm's, do not.
    let xterm = ZELLIJ_IN_XTERM.replace("Zellij(4601)", "XTerm(411)");
    let (caps, sending) = profiled_both(&xterm);
    assert_eq!(caps.graphics.name(), "sixel");
    assert!(!sending.erase_keeps_sixel);
}

#[test]
fn zellij_with_sixel_pads_a_picture_to_bands() {
    use crate::term::testing::placeholders::ZELLIJ_IN_XTERM;
    let (caps, sending) = profiled_both(ZELLIJ_IN_XTERM);
    assert_eq!(caps.graphics.name(), "sixel");
    assert!(sending.pads_sixel_to_bands);
    let xterm = ZELLIJ_IN_XTERM.replace("Zellij(4601)", "XTerm(411)");
    let (caps, sending) = profiled_both(&xterm);
    assert_eq!(caps.graphics.name(), "sixel");
    assert!(!sending.pads_sixel_to_bands);
}

#[test]
fn kitty_and_ghostty_keep_their_placeholders() {
    use crate::term::testing::placeholders::{GHOSTTY_1_4_0, KITTY_0_48_2};
    for answers in [KITTY_0_48_2, GHOSTTY_1_4_0] {
        let caps = profiled(answers);
        assert!(caps.draws_images());
        assert!(!caps.places_images());
        assert!(matches!(
            &caps.graphics,
            Graphics::Kitty(KittyGraphics {
                showing: Showing::Placeholders,
                ..
            })
        ));
    }
}

#[test]
fn graphics_answered_ok_with_the_probe_silent_draws_blocks() {
    // WezTerm answers kitty's query and no placeholder query: kitty(0) drew
    // nothing, so this was alt text until blocks stood in for it, with the
    // sextants WezTerm draws and not the wedges it does not.
    let answers = "\x1b_Gi=31;OK\x1b\\\x1bP>|WezTerm 2024\x1b\\\x1b[?62;c";
    let caps = profiled(answers);
    assert_eq!(caps.graphics.name(), "blocks");
    assert!(caps.draws_images());
    assert!(!caps.places_images());
    let Graphics::Blocks(blocks) = &caps.graphics else {
        panic!("block graphics");
    };
    assert_eq!(
        blocks.set,
        groups(&["half blocks", "quadrants", "eighths", "sextants"])
    );
}

/// The groups `names`, as a set.
pub(crate) fn groups(names: &[&str]) -> Set {
    let all = crate::typeset::caps::Group::ALL;
    let chosen: Vec<_> = all
        .into_iter()
        .filter(|g| names.contains(&g.name()))
        .collect();
    Set::of(&chosen)
}
