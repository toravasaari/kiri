use super::*;
use crate::term::testing::{XTERM_407_LIMITS, ghostty_1_1_3, size, with_kitty};
use crate::typeset::caps::{MAX_CELLS, Set};
use crate::typeset::color::Color;

/// A tmux runner for tests where tmux must not run.
const NO_TMUX: Run = &|args| panic!("tmux was run: {args:?}");

/// The answers of a kitty 0.47.1 behind tmux 3.8, to a probe that
/// sends the graphics query wrapped: cursor reports and the version
/// come from tmux, the graphics answer from kitty.
const BEHIND_TMUX: &str = "\x1b[1;1R\x1b[1;1R\x1b[1;1R\x1b_Gi=31;OK\x1b\\\
                               \x1bP>|tmux 3.8\x1b\\\x1b[?1;2;4c";

/// The answers of a kitty 0.47.1 on its own.
const KITTY: &str = "\x1b[5;1R\x1b[5;3R\x1b[5;5R\x1b_Gi=31;OK\x1b\\\
                         \x1bP>|kitty(0.47.1)\x1b\\\x1b[?62;c";

/// [`examine_on`] on `tty` with the defaults: no width, no colours, the
/// default environment, passthrough detected, and no tmux.
fn examine_with(tty: &File, mode: Mode) -> Detection {
    examine_on(
        tty,
        mode,
        None,
        &Environment::default(),
        Passthrough::Detect,
        None,
        NO_TMUX,
    )
}

/// [`super::with_probe`] with no carrier.
fn with_probe(caps: Capabilities, probe: &answers::Probe) -> Capabilities {
    super::with_probe(caps, probe, &Carrier::none())
}

/// An environment inside tmux, in the pane `%3`.
fn in_tmux() -> Environment {
    Environment {
        tmux: Some("/tmp/tmux-1000/default,1,0".into()),
        tmux_pane: Some("%3".into()),
        ..Environment::default()
    }
}

/// What tmux was asked, which graphics query the probe was told to
/// send, if it was sent, and what detection found, in `mode` on a
/// terminal if `terminal`, where the probe gets `answers` and tmux
/// answers `client|allow-passthrough` with `pane`, and succeeds with
/// every other command.
fn detect_with_tmux(
    mode: Mode,
    env: &Environment,
    passthrough: Passthrough,
    terminal: bool,
    (answers, pane): (&str, &str),
) -> (Vec<String>, Option<GraphicsQuery>, Detection) {
    let calls = std::cell::RefCell::new(Vec::new());
    let run = |args: &[&str]| {
        calls.borrow_mut().push(args.join(" "));
        let display = args[0] == "display-message";
        Some(if display { pane } else { "" }.to_owned())
    };
    let mut sent = None;
    let ask = |_, graphics| {
        sent = Some(graphics);
        Some(answers.as_bytes().to_vec())
    };
    let found = detect(
        mode,
        None,
        env,
        passthrough,
        None,
        terminal,
        ask,
        &run,
        None,
    );
    (calls.into_inner(), sent, found)
}

#[test]
fn sixel_behind_tmux_with_no_place_is_not_drawn_and_blocks_stand_in() {
    // Both tmux's answer and the terminal outside's list sixel, and the
    // cells are known from the window of the terminal outside. The pane's
    // place is not known: sixel is not drawn, and blocks are.
    let answers =
        "\x1b[1;1R\x1b[1;1R\x1b[1;1R\x1bP>|tmux 3.8\x1b\\\x1b[?1;2;4c\x1b[?62;4c\x1b[6;20;10t";
    let (_, _, found) = detect_with_tmux(
        Mode::Auto,
        &in_tmux(),
        Passthrough::Detect,
        true,
        (answers, "foot|on"),
    );
    let caps = &found.caps;
    assert_eq!(caps.graphics.name(), "blocks");
    assert!(caps.cell_pixels.is_some());
    assert!(caps.carrier.wraps_graphics);
    assert!(caps.draws_images());
    assert!(!caps.draws_sixel());
    assert!(!caps.sixel_through_carrier());
}

#[test]
fn behind_tmux_the_carrier_has_tmux_s_name_and_the_terminal_the_clients() {
    let answers = (BEHIND_TMUX, "kitty(0.47.1)|on");
    let (_, _, found) =
        detect_with_tmux(Mode::Auto, &in_tmux(), Passthrough::Detect, true, answers);
    let carrier = &found.caps.carrier;
    assert_eq!(carrier.name.as_deref(), Some("tmux 3.8"));
    assert!(carrier.wraps_graphics && !carrier.passes_text_sizing);
    assert_eq!(
        carrier.passes_links,
        found.tmux.as_ref().unwrap().hyperlinks
    );
    let Graphics::Kitty(kitty) = &found.caps.graphics else {
        panic!("kitty graphics: {:?}", found.caps.graphics);
    };
    assert_eq!(kitty.terminal.as_deref(), Some("kitty(0.47.1)"));
    // Outside tmux there is no carrier.
    let (_, _, found) = detect_with_tmux(
        Mode::Auto,
        &Environment::default(),
        Passthrough::Detect,
        true,
        (BEHIND_TMUX, "|on"),
    );
    assert_eq!(found.caps.carrier, crate::typeset::caps::Carrier::none());
}

#[test]
fn forced_sixel_in_tmux_finds_the_pane_and_wraps_as_auto_mode_does() {
    // `--mode sixel` asks tmux as `--mode kitty` does: a pane is made, the
    // probe is wrapped, and the carrier is tmux's with the pane's place.
    let (_, sent, found) = detect_with_tmux(
        Mode::Sixel,
        &in_tmux(),
        Passthrough::Detect,
        true,
        (BEHIND_TMUX, "kitty(0.47.1)|on"),
    );
    assert_eq!(sent, Some(GraphicsQuery::Wrapped));
    assert!(found.tmux.is_some());
    let Graphics::Sixel(sixel) = &found.caps.graphics else {
        panic!("sixel graphics: {:?}", found.caps.graphics);
    };
    assert_eq!(sixel.terminal.as_deref(), Some("kitty(0.47.1)"));
    assert!(found.caps.carrier.wraps_graphics);
}

#[test]
fn forced_sixel_in_tmux_follows_each_passthrough() {
    let answers = (BEHIND_TMUX, "kitty(0.47.1)|on");
    // `tmux` wraps without asking: a pane with no client.
    let (_, sent, found) =
        detect_with_tmux(Mode::Sixel, &in_tmux(), Passthrough::Tmux, true, answers);
    assert_eq!(sent, Some(GraphicsQuery::Wrapped));
    assert!(found.caps.carrier.wraps_graphics);
    assert!(!found.caps.draws_images(), "no pane's place: alt text");
    // `none` gives raw sixel: nothing is wrapped and no pane is made.
    let (_, sent, found) =
        detect_with_tmux(Mode::Sixel, &in_tmux(), Passthrough::None, true, answers);
    assert_eq!(sent, Some(GraphicsQuery::Skip));
    assert!(found.tmux.is_none());
    assert!(!found.caps.carrier.wraps_graphics);
    assert!(matches!(found.caps.graphics, Graphics::Sixel(_)));
}

#[test]
fn inside_tmux_the_graphics_query_is_wrapped() {
    let answers = (BEHIND_TMUX, "kitty(0.47.1)|on");
    let (calls, sent, found) =
        detect_with_tmux(Mode::Auto, &in_tmux(), Passthrough::Detect, true, answers);
    assert_eq!(sent, Some(GraphicsQuery::Wrapped));
    assert_eq!(calls.len(), 1, "{calls:?}");
    let caps = &found.caps;
    assert!(caps.draws_images());
    assert_eq!(caps.max_image_cells(), MAX_CELLS);
    assert!(caps.carrier.wraps_graphics);
    assert!(caps.truecolor());
    // tmux cannot pass text sizing, and links and underline styles
    // need tmux features of their own.
    assert!(!caps.text_sizing);
    assert!(!caps.hyperlinks);
    assert!(!caps.styled_underlines);
    let pane = Pane {
        client: Some("kitty(0.47.1)".into()),
        passthrough: Some("on".into()),
        turned_on: false,
        focus_events: None,
        ..Pane::default()
    };
    assert_eq!(found.tmux, Some(pane));
}

#[test]
fn inside_tmux_the_cell_size_comes_from_the_terminal_outside() {
    // tmux gives a pane 16 x 32 pixels a cell when it does not know
    // the terminal's pixel size, as in a container whose terminal does
    // not pass it; kitty's cells are 10 x 21.
    let window = WindowSize {
        columns: 112,
        rows: 65,
        width: 112 * 16,
        height: 65 * 32,
    };
    let answers = BEHIND_TMUX.replace("\x1bP>|", "\x1b[6;21;10t\x1bP>|");
    let run = |args: &[&str]| {
        let display = args[0] == "display-message";
        Some(if display { "kitty(0.47.1)|on" } else { "" }.to_owned())
    };
    let mut asked = None;
    let ask = |cell_size, _| {
        asked = Some(cell_size);
        Some(answers.as_bytes().to_vec())
    };
    let found = detect(
        Mode::Auto,
        None,
        &in_tmux(),
        Passthrough::Detect,
        Some(window),
        true,
        ask,
        &run,
        None,
    );
    assert_eq!(asked, Some(true));
    assert_eq!(found.caps.cell_pixels, Some((10, 21)));
    assert_eq!(found.cell_size(), CellSize::Terminal(10, 21));
}

#[test]
fn inside_tmux_the_window_s_cell_size_stays_when_kitty_does_not_tell() {
    let window = WindowSize {
        columns: 112,
        rows: 65,
        width: 112 * 16,
        height: 65 * 32,
    };
    let run = |args: &[&str]| {
        let display = args[0] == "display-message";
        Some(if display { "kitty(0.47.1)|on" } else { "" }.to_owned())
    };
    let ask = |_, _| Some(BEHIND_TMUX.as_bytes().to_vec());
    let found = detect(
        Mode::Auto,
        None,
        &in_tmux(),
        Passthrough::Detect,
        Some(window),
        true,
        ask,
        &run,
        None,
    );
    assert_eq!(found.caps.cell_pixels, Some((16, 32)));
    assert_eq!(found.cell_size(), CellSize::Window(16, 32));
}

#[test]
fn each_run_through_tmux_has_image_ids_of_its_own() {
    let answers = (BEHIND_TMUX, "kitty(0.47.1)|on");
    let run = || {
        let (_, _, found) =
            detect_with_tmux(Mode::Auto, &in_tmux(), Passthrough::Detect, true, answers);
        found.sending.image_run
    };
    let (first, second) = (run(), run());
    assert!(first.is_some());
    assert_ne!(first, second);
    let (_, _, found) = detect_with_tmux(Mode::Kitty, &in_tmux(), Passthrough::Tmux, true, answers);
    assert!(found.sending.image_run.is_some());
    // Without tmux, ids stay the same on every run.
    let (_, _, found) = detect_with_tmux(
        Mode::Auto,
        &Environment::default(),
        Passthrough::Detect,
        true,
        (KITTY, ""),
    );
    assert_eq!(found.sending.image_run, None);
}

#[test]
fn inside_tmux_passthrough_off_is_turned_on() {
    let answers = (BEHIND_TMUX, "kitty(0.47.1)|off");
    let (calls, _, found) =
        detect_with_tmux(Mode::Auto, &in_tmux(), Passthrough::Detect, true, answers);
    let set = "set-option -p -t %3 allow-passthrough on";
    assert_eq!(calls.last().map(String::as_str), Some(set));
    assert!(found.tmux.unwrap().turned_on);
}

#[test]
fn an_old_kitty_behind_tmux_gets_no_placeholders_and_blocks_instead() {
    let answers = (BEHIND_TMUX, "kitty(0.27.0)|on");
    let (_, _, found) =
        detect_with_tmux(Mode::Auto, &in_tmux(), Passthrough::Detect, true, answers);
    // No placeholders: kitty's images are not drawn (`kitty(0)`), and block
    // characters, which any terminal shows, are.
    assert_eq!(found.caps.graphics.name(), "blocks");
    assert!(found.caps.draws_images() && !found.caps.draws_fine_images());
    assert_eq!(found.caps.carrier.name.as_deref(), Some("tmux 3.8"));
}

#[test]
fn ghostty_behind_tmux_draws_images() {
    // tmux names Ghostty 1.1.3 so, and Ghostty answers the wrapped
    // graphics query as kitty does.
    let answers = (BEHIND_TMUX, "ghostty 1.1.3-1.fc43|on");
    let (_, _, found) =
        detect_with_tmux(Mode::Auto, &in_tmux(), Passthrough::Detect, true, answers);
    assert!(found.caps.draws_images());
    assert_eq!(found.caps.max_image_cells(), MAX_CELLS);
    assert!(!found.caps.text_sizing);
}

#[test]
fn behind_tmux_without_an_answer_from_kitty_no_image_is_drawn_but_blocks() {
    // Passthrough stayed off: kitty never saw the graphics query.
    let answers = (
        "\x1b[1;1R\x1bP>|tmux 3.8\x1b\\\x1b[?1;2;4c",
        "kitty(0.47.1)|off",
    );
    let (_, _, found) =
        detect_with_tmux(Mode::Auto, &in_tmux(), Passthrough::Detect, true, answers);
    // Kitty's graphics are not drawn; blocks, in the set of the name tmux
    // gave for the terminal outside, are.
    let Graphics::Blocks(blocks) = &found.caps.graphics else {
        panic!("block graphics: {:?}", found.caps.graphics);
    };
    assert_eq!(blocks.set, Set::ALL);
    assert!(found.caps.draws_images() && !found.caps.draws_fine_images());
    assert!(found.caps.carrier.wraps_graphics);
}

#[test]
fn tmux_with_passthrough_none_sends_no_graphics_query() {
    let answers = (BEHIND_TMUX, "kitty(0.47.1)|on");
    let (calls, sent, found) =
        detect_with_tmux(Mode::Auto, &in_tmux(), Passthrough::None, true, answers);
    assert_eq!(sent, Some(GraphicsQuery::Skip));
    assert_eq!(calls, Vec::<String>::new());
    assert!(!found.caps.carrier.wraps_graphics);
    assert_eq!(found.tmux, None);
}

#[test]
fn outside_tmux_detect_changes_nothing() {
    let env = Environment::default();
    let answers = (KITTY, "");
    let (calls, sent, found) =
        detect_with_tmux(Mode::Auto, &env, Passthrough::Detect, true, answers);
    assert_eq!(sent, Some(GraphicsQuery::Plain));
    assert_eq!(calls, Vec::<String>::new());
    // What it is the same as, apart from the version kitty tells.
    let mut kitty = Capabilities::kitty(80);
    if let Graphics::Kitty(g) = &mut kitty.graphics {
        g.terminal = Some("kitty(0.47.1)".into());
    }
    assert_eq!(found.caps, kitty);
    assert_eq!(found.tmux, None);
    // An empty TMUX is no tmux either.
    let empty = Environment {
        tmux: Some("".into()),
        ..in_tmux()
    };
    let (calls, sent, _) = detect_with_tmux(Mode::Auto, &empty, Passthrough::Detect, true, answers);
    assert_eq!(sent, Some(GraphicsQuery::Plain));
    assert_eq!(calls, Vec::<String>::new());
}

#[test]
fn passthrough_tmux_wraps_without_asking_tmux() {
    let env = Environment::default();
    let answers = (BEHIND_TMUX, "kitty(0.47.1)|off");
    let (calls, sent, found) = detect_with_tmux(Mode::Auto, &env, Passthrough::Tmux, true, answers);
    assert_eq!(sent, Some(GraphicsQuery::Wrapped));
    assert_eq!(calls, Vec::<String>::new());
    assert!(found.caps.carrier.wraps_graphics);
    // Without tmux's word on the terminal, kitty's answer decides.
    assert!(found.caps.draws_images());
    let pane = Pane {
        client: None,
        passthrough: None,
        turned_on: false,
        focus_events: None,
        ..Pane::default()
    };
    assert_eq!(found.tmux, Some(pane));
}

#[test]
fn the_carrier_has_the_panes_place_only_with_a_pane() {
    use crate::typeset::caps::PanePlace;
    let answers = (
        BEHIND_TMUX,
        "kitty(0.47.1)|on|1|hyperlinks|xterm-kitty|4|20|on|top",
    );
    let pane = Environment {
        tmux: Some("/tmp/tmux-1000/default,1,0".into()),
        tmux_pane: Some("%3".into()),
        ..Environment::default()
    };
    let (_, _, found) = detect_with_tmux(Mode::Auto, &pane, Passthrough::Detect, true, answers);
    assert_eq!(
        found.caps.carrier.place,
        Some(PanePlace { row: 6, column: 21 })
    );
    assert_eq!(found.tmux.unwrap().place, found.caps.carrier.place);
    // A popup: `TMUX` set, `TMUX_PANE` not.
    let popup = Environment {
        tmux_pane: None,
        ..pane
    };
    let (_, _, found) = detect_with_tmux(Mode::Auto, &popup, Passthrough::Detect, true, answers);
    assert!(found.caps.carrier.wraps_graphics);
    assert_eq!(found.caps.carrier.place, None);
    // `--passthrough tmux` does not ask, so there is no place.
    let pane = Environment {
        tmux_pane: Some("%3".into()),
        ..popup
    };
    let (_, _, found) = detect_with_tmux(Mode::Auto, &pane, Passthrough::Tmux, true, answers);
    assert_eq!(found.caps.carrier.place, None);
}

#[test]
fn a_pipe_inside_tmux_runs_no_tmux_command() {
    for passthrough in [Passthrough::Detect, Passthrough::Tmux] {
        let answers = (BEHIND_TMUX, "kitty(0.47.1)|off");
        let (calls, sent, found) =
            detect_with_tmux(Mode::Auto, &in_tmux(), passthrough, false, answers);
        assert_eq!(sent, None);
        assert_eq!(calls, Vec::<String>::new());
        assert_eq!(found.caps, Capabilities::plain(80));
        assert_eq!(found.tmux, None);
    }
}

#[test]
fn plain_and_ansi_modes_inside_tmux_run_no_tmux_command() {
    for mode in [Mode::Plain, Mode::Ansi] {
        let answers = (BEHIND_TMUX, "kitty(0.47.1)|off");
        let (calls, sent, found) =
            detect_with_tmux(mode, &in_tmux(), Passthrough::Detect, true, answers);
        assert_eq!(sent, None);
        assert_eq!(calls, Vec::<String>::new());
        assert!(!found.caps.carrier.wraps_graphics);
    }
}

#[test]
fn kitty_mode_inside_tmux_wraps_without_text_sizing() {
    let answers = (BEHIND_TMUX, "kitty(0.47.1)|off");
    let (calls, sent, found) =
        detect_with_tmux(Mode::Kitty, &in_tmux(), Passthrough::Detect, true, answers);
    assert_eq!(sent, None);
    assert_eq!(calls.len(), 2, "{calls:?}");
    // The answers name no tmux, so the carrier is taken not to buffer
    // synchronized output: `Some(false)`, not `Carrier::tmux()`'s `None`.
    let expected = Capabilities {
        text_sizing: false,
        hyperlinks: false,
        styled_underlines: false,
        carrier: Carrier {
            passes_synchronized_output: Some(false),
            ..Carrier::tmux()
        },
        ..Capabilities::kitty(80)
    };
    assert_eq!(found.caps, expected);
    assert!(found.tmux.unwrap().turned_on);
    // With none, kitty mode stays as it is.
    let (calls, _, found) =
        detect_with_tmux(Mode::Kitty, &in_tmux(), Passthrough::None, true, answers);
    assert_eq!(calls, Vec::<String>::new());
    assert_eq!(found.caps, Capabilities::kitty(80));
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
fn kitty_behind_tmux_plays_animations_itself() {
    let answers = (BEHIND_TMUX, "kitty(0.47.1)|on");
    let (_, _, found) =
        detect_with_tmux(Mode::Auto, &in_tmux(), Passthrough::Detect, true, answers);
    assert!(found.caps.draws_images());
    assert_eq!(found.caps.playback, Playback::Terminal);
}

#[test]
fn ghostty_behind_tmux_redraws_the_frames_of_an_animation() {
    let answers = (BEHIND_TMUX, "ghostty 1.1.3-1.fc43|on");
    let (_, _, found) =
        detect_with_tmux(Mode::Auto, &in_tmux(), Passthrough::Detect, true, answers);
    assert!(found.caps.draws_images());
    assert_eq!(found.caps.playback, Playback::Redraw);
}

/// What tmux answers to the version query, as the probe gets it, for each
/// name tmux may give; `None` is a tmux that does not answer it.
fn behind_tmux_named(name: Option<&str>) -> String {
    let version = name.map_or_else(String::new, |name| format!("\x1bP>|{name}\x1b\\"));
    format!("\x1b[1;1R\x1b[1;1R\x1b[1;1R\x1b_Gi=31;OK\x1b\\{version}\x1b[?1;2;4c")
}

#[test]
fn who_plays_an_animation_is_pinned_for_each_terminal_behind_each_carrier() {
    use Playback::{Redraw, Terminal};
    // The terminal that tmux says is outside it: Ghostty has its frames
    // redrawn, behind any tmux too, as the bracket of a redrawn frame goes
    // through tmux before 3.7; every other terminal that has placeholders,
    // or none named, plays itself.
    let terminals = [
        ("ghostty 1.1.3-1.fc43", Redraw, Redraw),
        ("ghostty 1.4.0", Redraw, Redraw),
        ("kitty(0.47.1)", Terminal, Terminal),
        ("", Terminal, Terminal),
    ];
    // What tmux names itself, and what it does not.
    let tmuxes = [
        Some("tmux 3.8"),
        Some("tmux 3.8a"),
        Some("tmux 3.6"),
        Some("tmux 3.5a"),
        Some("tmux next-3.8"),
        Some("tmux"),
        None,
    ];
    for (client, _, behind) in terminals {
        for tmux in tmuxes {
            let answers = behind_tmux_named(tmux);
            let (_, _, found) = detect_with_tmux(
                Mode::Auto,
                &in_tmux(),
                Passthrough::Detect,
                true,
                (&answers, &format!("{client}|on")),
            );
            assert!(found.caps.draws_images(), "{client:?} in {tmux:?}");
            assert_eq!(found.caps.carrier.name.as_deref(), tmux);
            assert_eq!(found.caps.playback, behind, "{client:?} in {tmux:?}");
        }
    }
    // The same terminals on their own.
    for (name, alone, _) in terminals.into_iter().filter(|(name, ..)| !name.is_empty()) {
        let answers =
            format!("\x1b[5;1R\x1b[5;3R\x1b[5;5R\x1b_Gi=31;OK\x1b\\\x1bP>|{name}\x1b\\\x1b[?62;c");
        let caps = with_probe(
            Capabilities::ansi(80),
            &answers::interpret(answers.as_bytes()),
        );
        assert_eq!(caps.playback, alone, "{name:?}");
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

#[test]
fn examining_a_window_without_pixels_asks_the_terminal_for_the_cell_size() {
    let (seen, found) = with_kitty(size(80, 24, 0, 0), |tty| examine_with(tty, Mode::Auto));
    assert!(seen.contains("\x1b[16t"), "{seen:?}");
    assert_eq!(found.cell_size(), CellSize::Terminal(9, 19));
    assert_eq!(found.caps.cell_pixels, Some((9, 19)));
    assert_eq!(found.terminal().as_deref(), Some("kitty(0.47.1)"));
    assert_eq!(
        found.window,
        Some(WindowSize {
            columns: 80,
            rows: 24,
            width: 0,
            height: 0,
        })
    );
    assert!(found.caps.draws_images());
    assert_eq!(found.caps.width, 80);
    let answers = String::from_utf8(found.answers.unwrap()).unwrap();
    assert!(answers.ends_with("\x1b[6;19;9t\x1b[?62;c"), "{answers:?}");
}

#[test]
fn examining_a_window_with_pixels_takes_the_cell_size_from_it() {
    let (seen, found) = with_kitty(size(80, 24, 800, 480), |tty| {
        let env = Environment::default();
        examine_on(
            tty,
            Mode::Auto,
            Some(60),
            &env,
            Passthrough::Detect,
            None,
            NO_TMUX,
        )
    });
    assert!(!seen.contains("\x1b[16t"), "{seen:?}");
    assert_eq!(found.cell_size(), CellSize::Window(10, 20));
    assert_eq!(found.caps.width, 60);
    // The colours the terminal tells go into the capabilities.
    assert_eq!(found.caps.foreground, Some(Color::Rgb(0xdd, 0xdd, 0xdd)));
    assert_eq!(found.caps.background, Some(Color::Rgb(0x1e, 0x1e, 0x2e)));
    assert_eq!(found.caps.palette[4], Some(Color::Rgb(0, 0, 0xee)));
}

#[test]
fn a_terminal_that_does_not_answer_leaves_the_cell_size_unknown() {
    let window = WindowSize {
        columns: 80,
        rows: 24,
        width: 0,
        height: 0,
    };
    let found = detect(
        Mode::Auto,
        None,
        &Environment::default(),
        Passthrough::Detect,
        Some(window),
        true,
        |_, _| None,
        NO_TMUX,
        None,
    );
    assert_eq!(found.cell_size(), CellSize::Unknown);
    assert_eq!(found.terminal(), None);
    assert_eq!(found.answers, None);
    // A terminal that said nothing draws pictures in blocks of the safe set,
    // and nothing else is known of it.
    let blocks = Graphics::Blocks(BlockGraphics::for_terminal(Depth::C256, None));
    assert_eq!(
        found.caps,
        Capabilities {
            graphics: blocks,
            playback: Playback::Redraw,
            ..with_window(Capabilities::ansi(80), Some(window))
        }
    );
}

#[test]
fn only_the_auto_mode_asks_a_terminal() {
    let env = Environment::default();
    let never = |_, _| -> Option<Vec<u8>> { panic!("the terminal was asked") };
    let detect = |mode, width, terminal| {
        detect(
            mode,
            width,
            &env,
            Passthrough::Detect,
            None,
            terminal,
            never,
            NO_TMUX,
            None,
        )
    };
    let found = detect(Mode::Kitty, None, true);
    assert_eq!(found.caps, Capabilities::kitty(80));
    assert_eq!(found.cell_size(), CellSize::Unknown);
    let found = detect(Mode::Auto, Some(70), false);
    assert_eq!(found.caps, Capabilities::plain(70));
}

#[test]
fn takes_the_height_and_the_cell_size_from_the_window() {
    let window = WindowSize {
        columns: 80,
        rows: 24,
        width: 800,
        height: 480,
    };
    let caps = with_window(Capabilities::kitty(60), Some(window));
    assert_eq!(caps.height, Some(24));
    assert_eq!(caps.cell_pixels, Some((10, 20)));
    // The width given on the command line stays.
    assert_eq!(caps.width, 60);
    let without_pixels = WindowSize {
        width: 0,
        height: 0,
        ..window
    };
    let caps = with_window(Capabilities::kitty(60), Some(without_pixels));
    assert_eq!(caps.height, Some(24));
    assert_eq!(caps.cell_pixels, None);
    assert_eq!(
        with_window(Capabilities::kitty(60), None),
        Capabilities::kitty(60)
    );
}

#[test]
fn a_window_of_no_rows_gives_its_width_and_no_height() {
    let window = WindowSize {
        columns: 120,
        rows: 0,
        width: 0,
        height: 0,
    };
    let found = detect(
        Mode::Ansi,
        None,
        &Environment::default(),
        Passthrough::Detect,
        Some(window),
        true,
        |_, _| None,
        NO_TMUX,
        None,
    );
    assert_eq!(found.caps.width, 120);
    assert_eq!(found.caps.height, None);
}

#[test]
fn a_width_given_apart_from_the_window_leaves_the_window_its_columns() {
    let window = WindowSize {
        columns: 120,
        rows: 40,
        width: 0,
        height: 0,
    };
    let env = Environment::default();
    let found = |mode, width, window| {
        let found = detect(
            mode,
            width,
            &env,
            Passthrough::Detect,
            window,
            true,
            |_, _| None,
            NO_TMUX,
            None,
        );
        (found.caps.width, found.caps.window_width)
    };
    for mode in [Mode::Auto, Mode::Kitty, Mode::Ansi, Mode::Plain] {
        assert_eq!(found(mode, Some(40), Some(window)), (40, 120), "{mode:?}");
    }
    assert_eq!(found(Mode::Kitty, None, Some(window)), (120, 120));
    assert_eq!(found(Mode::Kitty, Some(40), None), (40, 40));
}

fn env_with(set: impl Fn(&mut Environment)) -> Environment {
    let mut env = Environment::default();
    set(&mut env);
    env
}

#[test]
fn no_color_needs_a_value() {
    let colours_off =
        |value: Option<&str>| no_color(&env_with(|env| env.no_color = value.map(Into::into)));
    assert!(!colours_off(None));
    assert!(!colours_off(Some("")));
    assert!(colours_off(Some("1")));
    assert!(colours_off(Some("0")));
}

#[test]
fn the_image_compression_level_is_a_whole_number_from_0_to_9() {
    let level = |value: Option<&str>| {
        image_compression(&env_with(|env| {
            env.kiri_image_compression = value.map(Into::into);
        }))
    };
    assert_eq!(level(None), None);
    assert_eq!(level(Some("")), None);
    assert_eq!(level(Some("0")), Some(0));
    assert_eq!(level(Some("2")), Some(2));
    assert_eq!(level(Some("9")), Some(9));
    // Anything else is left out, and the medium decides.
    assert_eq!(level(Some("10")), None);
    assert_eq!(level(Some("-1")), None);
    assert_eq!(level(Some("fast")), None);
    assert_eq!(level(Some("2.5")), None);
}

#[test]
fn capabilities_carry_the_image_compression_level_in_every_mode() {
    let asked = env_with(|env| env.kiri_image_compression = Some("4".into()));
    for mode in [Mode::Plain, Mode::Ansi, Mode::Kitty] {
        let sending = |env| capabilities(mode, Some(40), env, Passthrough::None, None).1;
        assert_eq!(sending(&asked).effort, Effort::new(4), "{mode:?}");
        assert_eq!(
            sending(&Environment::default()).effort,
            Effort::DEFAULT,
            "{mode:?}"
        );
    }
}

#[test]
fn no_color_turns_colours_off_in_the_forced_modes() {
    let without_colours = env_with(|env| env.no_color = Some("1".into()));
    for mode in [Mode::Plain, Mode::Ansi, Mode::Kitty] {
        assert!(
            !capabilities(mode, Some(40), &without_colours, Passthrough::None, None)
                .0
                .color,
            "{mode:?}"
        );
    }
    let env = Environment::default();
    assert!(
        capabilities(Mode::Ansi, Some(40), &env, Passthrough::None, None)
            .0
            .color
    );
    assert!(
        capabilities(Mode::Kitty, Some(40), &env, Passthrough::None, None)
            .0
            .color
    );
}

#[test]
fn a_forced_mode_takes_the_width_it_is_given() {
    let env = Environment::default();
    assert_eq!(
        capabilities(Mode::Plain, Some(40), &env, Passthrough::None, None).0,
        Capabilities::plain(40)
    );
    assert_eq!(
        capabilities(Mode::Ansi, Some(40), &env, Passthrough::None, None).0,
        Capabilities::ansi(40)
    );
    assert_eq!(
        capabilities(Mode::Kitty, Some(40), &env, Passthrough::None, None)
            .0
            .width,
        40
    );
}

#[test]
fn colorterm_tells_of_24_bit_colour() {
    for (value, truecolor) in [
        (None, false),
        (Some("truecolor"), true),
        (Some("24bit"), true),
        (Some("yes"), false),
    ] {
        let env = env_with(|env| env.colorterm = value.map(Into::into));
        let caps = with_environment(Capabilities::ansi(80), &env);
        assert_eq!(caps.truecolor(), truecolor, "{value:?}");
    }
}

#[test]
fn term_tells_16_colours_for_the_console_and_ansi_and_256_otherwise() {
    for (term, depth) in [
        (None, Depth::C256),
        (Some("xterm-256color"), Depth::C256),
        (Some("tmux-256color"), Depth::C256),
        (Some("linux"), Depth::C16),
        (Some("vt100"), Depth::C16),
        (Some("vt220"), Depth::C16),
        (Some("vt52"), Depth::C16),
        (Some("vte"), Depth::C256),
        (Some("vte-256color"), Depth::C256),
        (Some("ansi"), Depth::C16),
    ] {
        let env = env_with(|env| env.term = term.map(Into::into));
        let caps = with_environment(Capabilities::ansi(80), &env);
        assert_eq!(caps.colours, depth, "{term:?}");
    }
}

#[test]
fn colorterm_says_24_bit_colour_whatever_the_terminal_type() {
    let env = env_with(|env| {
        env.colorterm = Some("truecolor".into());
        env.term = Some("linux".into());
    });
    let caps = with_environment(Capabilities::ansi(80), &env);
    assert_eq!(caps.colours, Depth::True);
}

#[test]
fn the_probe_says_24_bit_colour_on_a_console_too() {
    let linux = env_with(|env| env.term = Some("linux".into()));
    let answers = crate::present::answers::interpret(crate::term::testing::XTERM_407.as_bytes());
    assert!(answers.truecolor);
    let caps = with_environment(Capabilities::ansi(80), &linux);
    let caps = with_probe(caps, &answers);
    assert_eq!(caps.colours, Depth::True);
}

#[test]
fn known_terminals_get_hyperlinks() {
    let hyperlinks = |set: &dyn Fn(&mut Environment)| {
        with_environment(Capabilities::ansi(80), &env_with(set)).hyperlinks
    };
    assert!(!hyperlinks(&|_| {}));
    assert!(hyperlinks(&|env| env.term_program = Some("WezTerm".into())));
    assert!(!hyperlinks(
        &|env| env.term_program = Some("Apple_Terminal".into())
    ));
    assert!(hyperlinks(&|env| env.vte_version = Some("5000".into())));
    assert!(!hyperlinks(&|env| env.vte_version = Some("4999".into())));
    assert!(!hyperlinks(&|env| env.vte_version = Some("new".into())));
}

/// tmux's answer for kitty 0.47.1 behind it, with the client's terminal
/// `features`.
fn kitty_with(features: &str) -> String {
    format!("kitty(0.47.1)|on|1|{features}|xterm-kitty")
}

#[test]
fn inside_tmux_links_are_drawn_when_tmux_passes_them() {
    for mode in [Mode::Auto, Mode::Kitty] {
        let pane = kitty_with("bpaste,clipboard,hyperlinks,focus,title");
        let answers = (BEHIND_TMUX, pane.as_str());
        let (_, _, found) = detect_with_tmux(mode, &in_tmux(), Passthrough::Detect, true, answers);
        assert!(found.caps.hyperlinks, "{mode:?}");
        // Underline styles still need a feature of their own.
        assert!(!found.caps.styled_underlines, "{mode:?}");
        assert_eq!(found.tmux.unwrap().hyperlinks, Some(true));
    }
}

#[test]
fn inside_tmux_links_are_not_drawn_when_tmux_does_not_pass_them() {
    for mode in [Mode::Auto, Mode::Kitty] {
        let pane = kitty_with("bpaste,clipboard,focus,title");
        let answers = (BEHIND_TMUX, pane.as_str());
        let (_, _, found) = detect_with_tmux(mode, &in_tmux(), Passthrough::Detect, true, answers);
        assert!(!found.caps.hyperlinks, "{mode:?}");
        assert_eq!(found.tmux.unwrap().hyperlinks, Some(false));
    }
}

#[test]
fn inside_tmux_links_are_not_drawn_when_tmux_does_not_tell() {
    for mode in [Mode::Auto, Mode::Kitty] {
        for pane in ["", "kitty(0.47.1)|on|1"] {
            let answers = (BEHIND_TMUX, pane);
            let (_, _, found) =
                detect_with_tmux(mode, &in_tmux(), Passthrough::Detect, true, answers);
            assert!(!found.caps.hyperlinks, "{mode:?} {pane:?}");
        }
    }
}

#[test]
fn inside_tmux_only_tmux_tells_of_links() {
    // A variable inherited from outside tmux says nothing about whether
    // tmux passes links.
    let env = Environment {
        vte_version: Some("7600".into()),
        term_program: Some("WezTerm".into()),
        ..in_tmux()
    };
    for mode in [Mode::Auto, Mode::Kitty] {
        for (pane, links) in [
            (kitty_with("bpaste,focus"), false),
            (kitty_with("bpaste,hyperlinks,focus"), true),
            // tmux did not answer.
            (String::new(), false),
        ] {
            let answers = (BEHIND_TMUX, pane.as_str());
            let (_, _, found) = detect_with_tmux(mode, &env, Passthrough::Detect, true, answers);
            assert_eq!(found.caps.hyperlinks, links, "{mode:?} {pane:?}");
        }
    }
    // Also when the probe gets no answer.
    for (features, links) in [("bpaste,focus", false), ("hyperlinks", true)] {
        let pane = kitty_with(features);
        let run = |args: &[&str]| {
            let display = args[0] == "display-message";
            Some(if display { pane.as_str() } else { "" }.to_owned())
        };
        let no_answer = |_, _| None;
        let found = detect(
            Mode::Auto,
            None,
            &env,
            Passthrough::Detect,
            None,
            true,
            no_answer,
            &run,
            None,
        );
        assert_eq!(found.caps.hyperlinks, links, "no answer, {features:?}");
    }
}

#[test]
fn with_passthrough_tmux_links_follow_the_environment_in_auto_mode_only() {
    // tmux is not asked, so its features do not count.
    let pane = kitty_with("hyperlinks");
    let answers = (BEHIND_TMUX, pane.as_str());
    let (calls, _, found) =
        detect_with_tmux(Mode::Auto, &in_tmux(), Passthrough::Tmux, true, answers);
    assert_eq!(calls, Vec::<String>::new());
    assert!(!found.caps.hyperlinks);
    let env = Environment {
        vte_version: Some("7600".into()),
        ..in_tmux()
    };
    let (_, _, found) = detect_with_tmux(Mode::Auto, &env, Passthrough::Tmux, true, answers);
    assert!(found.caps.hyperlinks);
    let (_, _, found) = detect_with_tmux(Mode::Kitty, &env, Passthrough::Tmux, true, answers);
    assert!(!found.caps.hyperlinks);
}

#[test]
fn inside_tmux_links_follow_tmux_also_when_the_probe_gets_no_answer() {
    for (features, links) in [("bpaste,hyperlinks,focus", true), ("bpaste,focus", false)] {
        let pane = kitty_with(features);
        let run = |args: &[&str]| {
            let display = args[0] == "display-message";
            Some(if display { pane.as_str() } else { "" }.to_owned())
        };
        let no_answer = |_, _| None;
        let found = detect(
            Mode::Auto,
            None,
            &in_tmux(),
            Passthrough::Detect,
            None,
            true,
            no_answer,
            &run,
            None,
        );
        assert_eq!(found.caps.hyperlinks, links, "{features:?}");
    }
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
fn the_profile_says_nobody_plays_where_no_image_is_drawn() {
    // kitty's graphics without placeholders: blocks are drawn instead, and
    // kiri redraws their frames. Where the output takes no colour, none is
    // drawn, and the terminal names nothing, so it would play its own
    // animations if one were.
    let answers = "\x1b[5;1R\x1b[5;1R\x1b[5;1R\x1b_Gi=31;OK\x1b\\\x1b[?62;c";
    let probe = answers::interpret(answers.as_bytes());
    let wanted = Wanted {
        passthrough: Passthrough::Detect,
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
fn doctor_says_the_first_frame_only_where_no_image_is_drawn() {
    // kitty's graphics without placeholders, as detection makes the profile.
    let answers = "\x1b[5;1R\x1b[5;1R\x1b[5;1R\x1b_Gi=31;OK\x1b\\\x1b[?62;c";
    let probe = answers::interpret(answers.as_bytes());
    let wanted = Wanted {
        passthrough: Passthrough::Detect,
        forced: None,
        colours: None,
        effort: Effort::DEFAULT,
        fallback: true,
        named: None,
    };
    // Without colour no block is drawn either: `NO_COLOR`.
    let without_colour = Capabilities {
        color: false,
        ..Capabilities::ansi(80)
    };
    let (caps, sending) = profile(without_colour, Some(&probe), None, &wanted);
    let detection = Detection {
        caps,
        sending,
        window: None,
        answers: None,
        background: false,
        tmux: None,
        named: None,
    };
    let env = Environment::default();
    let report = doctor_report(&detection, &env);
    assert!(
        report.contains("| Plays animations | the first frame only |"),
        "{report}"
    );
    assert!(
        report.contains("| Adapter | none: images show their alt text |"),
        "{report}"
    );
}

#[test]
fn doctor_says_kiri_redraws_the_frames_for_xterm_with_sixel() {
    let ask = |_, _| Some(crate::term::testing::XTERM_407.as_bytes().to_vec());
    let env = Environment::default();
    let window = Some(XTERM_WINDOW);
    let detection = detect(
        Mode::Auto,
        None,
        &env,
        Passthrough::Detect,
        window,
        true,
        ask,
        NO_TMUX,
        None,
    );
    let options = crate::config::Options::default();
    let choices = crate::config::choose(&options, &env, &Default::default());
    let facts = crate::doctor::Facts {
        env: &env,
        detection: &detection,
        choices: &choices,
        theme: &crate::typeset::theme::Theme::default(),
        config_error: None,
        theme_error: None,
        output: crate::doctor::Output::Markdown,
    };
    let report = crate::doctor::report(&facts);
    assert!(
        report.contains("| Plays animations | not played by the terminal: kiri redraws the frames in the pager |"),
        "{report}"
    );
}

#[test]
fn a_sixel_terminal_gets_its_frames_redrawn() {
    let caps = detected(
        Mode::Auto,
        "\x1b[5;1R\x1b[5;1R\x1b[5;1R\x1b[?62;4;22c",
        XTERM_WINDOW,
    );
    assert!(caps.draws_sixel());
    assert_eq!(caps.playback, Playback::Redraw);
    let caps = detected(
        Mode::Sixel,
        "\x1b[1;1R\x1b[1;1R\x1b[1;1R\x1b[?62;c",
        XTERM_WINDOW,
    );
    assert_eq!(caps.playback, Playback::Redraw);
}

#[test]
fn forced_sixel_behind_tmux_plays_nothing_for_a_frame_is_too_much_for_it() {
    let answers = "\x1b[1;1R\x1b[1;1R\x1b[1;1R\x1b[?62;c";
    let ask = |_, _| Some(answers.as_bytes().to_vec());
    let run = |_: &[&str]| Some("kitty(0.47.1)|on|1||xterm-kitty|0|0|off|top".to_owned());
    let (passthrough, window) = (Passthrough::Detect, Some(XTERM_WINDOW));
    let found = detect(
        Mode::Sixel,
        None,
        &in_tmux(),
        passthrough,
        window,
        true,
        ask,
        &run,
        None,
    );
    // Drawn, and not played.
    assert!(found.caps.draws_sixel());
    assert_eq!(found.caps.playback, Playback::None);
    // Outside tmux the same mode plays.
    let found = detected(Mode::Sixel, answers, XTERM_WINDOW);
    assert_eq!(found.playback, Playback::Redraw);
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
fn the_protocols_found_are_listed_from_the_answers() {
    use crate::term::testing::{KITTY_BEHIND_TMUX, TMUX_3_6, TMUX_3_8, kitty_0_47_1};
    let found = |answers: Option<String>| {
        Detection {
            caps: Capabilities::plain(80),
            sending: Sending::default(),
            window: None,
            answers: answers.map(String::into_bytes),
            background: false,
            tmux: None,
            named: None,
        }
        .protocols()
    };
    assert_eq!(found(Some(kitty_0_47_1(false))), Some(vec!["kitty"]));
    let behind = format!("{TMUX_3_8}{KITTY_BEHIND_TMUX}");
    assert_eq!(found(Some(behind)), Some(vec!["kitty"]));
    let behind_3_6 = format!("{TMUX_3_6}{KITTY_BEHIND_TMUX}");
    assert_eq!(found(Some(behind_3_6)), Some(vec!["kitty"]));
    let sixel = format!("{TMUX_3_8}\x1b[?65;4;22c");
    assert_eq!(found(Some(sixel)), Some(vec!["sixel"]));
    assert_eq!(found(None), None);
}

/// A window of xterm's, 100 × 30 cells of 12 × 23 pixels and its border.
const XTERM_WINDOW: WindowSize = WindowSize {
    columns: 100,
    rows: 30,
    width: 1204,
    height: 694,
};

/// Detection in `mode` of a terminal in a window of `window`, which
/// gave `answers`, outside tmux.
fn detected(mode: Mode, answers: &str, window: WindowSize) -> Capabilities {
    detection_of(mode, answers, window).caps
}

/// [`detected`] with the whole detection, the sending half too.
fn detection_of(mode: Mode, answers: &str, window: WindowSize) -> Detection {
    let ask = |_, _| Some(answers.as_bytes().to_vec());
    let env = Environment::default();
    let (passthrough, window) = (Passthrough::Detect, Some(window));
    detect(
        mode,
        None,
        &env,
        passthrough,
        window,
        true,
        ask,
        NO_TMUX,
        None,
    )
}

#[test]
fn ghostty_foot_and_xterm_scroll_the_screen_and_other_terminals_do_not() {
    let ghostty = crate::term::testing::ghostty_1_1_3(true);
    let foot = "\x1b[1;1R\x1b[1;1R\x1b[1;1R\x1bP>|foot(1.16.2)\x1b\\\x1b[?62;4c";
    let foot_text = foot.replace("?62;4c", "?62;c");
    let wezterm = "\x1b[1;1R\x1b[1;1R\x1b[1;1R\x1bP>|WezTerm 20240203\x1b\\\x1b[?65;c";
    let cases = [
        // kitty can show the next row of a page's picture in the status
        // row after a scroll, which no test of kiri's output catches.
        ("kitty, until its ghost is understood", KITTY, false),
        ("ghostty", ghostty.as_str(), true),
        ("foot as text", foot_text.as_str(), true),
        // foot keeps every sixel it is sent in its grid, with no count
        // limit, so xterm's 16 graphics do not apply.
        ("foot drawing sixel", foot, true),
        ("wezterm", wezterm, false),
        (
            "a terminal that does not tell its name",
            "\x1b[?62;c",
            false,
        ),
    ];
    for (name, answers, scrolls) in cases {
        let caps = detected(Mode::Auto, answers, XTERM_WINDOW);
        assert_eq!(caps.scroll, scrolls, "{name}");
    }
}

#[test]
fn nothing_scrolls_where_the_terminal_was_not_asked() {
    let ask = |_, _| None;
    let env = Environment::default();
    let (passthrough, window) = (Passthrough::Detect, Some(XTERM_WINDOW));
    for mode in [Mode::Plain, Mode::Ansi, Mode::Kitty, Mode::Auto] {
        let caps = detect(
            mode,
            None,
            &env,
            passthrough,
            window,
            true,
            ask,
            NO_TMUX,
            None,
        )
        .caps;
        assert!(!caps.scroll, "{mode:?}");
    }
}

#[test]
fn inside_tmux_the_terminal_outside_decides_whether_the_screen_scrolls() {
    for (client, scrolls) in [
        ("ghostty 1.1.3|on", true),
        ("kitty(0.47.1)|on", false),
        ("foot(1.16.2)|on", true),
        ("WezTerm 20240203|on", false),
        ("|on", false),
    ] {
        let answers = (BEHIND_TMUX, client);
        let (_, _, found) =
            detect_with_tmux(Mode::Auto, &in_tmux(), Passthrough::Detect, true, answers);
        assert_eq!(found.caps.scroll, scrolls, "{client}");
    }
}

#[test]
fn xterm_scrolls_as_text_but_not_while_it_draws_sixel() {
    // xterm keeps only 16 sixel graphics when it draws its window
    // again, which kiri is not told of: rows a scroll kept would stay
    // blank. Without sixel the screen is text and scrolls.
    let sixel = detected(Mode::Auto, crate::term::testing::XTERM_407, XTERM_WINDOW);
    assert_eq!(sixel.graphics.name(), "sixel");
    assert!(!sixel.scroll);
    let forced = detected(Mode::Sixel, crate::term::testing::XTERM_407, XTERM_WINDOW);
    assert!(!forced.scroll);
    // foot keeps its sixel, so forcing the mode it has anyway costs no
    // scroll.
    let foot = "\x1b[1;1R\x1b[1;1R\x1b[1;1R\x1bP>|foot(1.16.2)\x1b\\\x1b[?62;4c";
    for mode in [Mode::Auto, Mode::Sixel] {
        let caps = detected(mode, foot, XTERM_WINDOW);
        assert_eq!(caps.graphics.name(), "sixel");
        assert!(caps.scroll, "foot, {mode:?}");
    }
    let text = crate::term::testing::XTERM_407.replace("?63;4;22c", "?63;22c");
    let caps = detected(Mode::Auto, &text, XTERM_WINDOW);
    assert_eq!(caps.graphics.name(), "blocks");
    assert!(caps.scroll);
}

#[test]
fn behind_tmux_the_outside_terminal_s_rgb_feature_gives_24_bit_colour() {
    // tmux's own TERM says 256 colours; the terminal outside tells in tmux's
    // `client_termfeatures`, and no probe answers here.
    for (features, depth) in [
        ("bpaste,RGB,focus", Depth::True),
        ("bpaste,clipboard,focus", Depth::C256),
    ] {
        let mut env = in_tmux();
        env.term = Some("tmux-256color".into());
        let answer = format!("kitty(0.47.1)|on|1|{features}|xterm-kitty|0|0|off|bottom");
        let run = |args: &[&str]| {
            let display = args[0] == "display-message";
            Some(if display {
                answer.clone()
            } else {
                String::new()
            })
        };
        let found = detect(
            Mode::Auto,
            None,
            &env,
            Passthrough::Detect,
            Some(XTERM_WINDOW),
            true,
            |_, _| None,
            &run,
            None,
        );
        assert_eq!(found.caps.colours, depth, "{features:?}");
    }
}

#[test]
fn a_colour_depth_the_user_chose_wins_over_tmux_s_rgb_feature() {
    let mut env = in_tmux();
    env.term = Some("tmux-256color".into());
    let answer = "kitty(0.47.1)|on|1|bpaste,RGB,focus|xterm-kitty|0|0|off|bottom";
    let run = |args: &[&str]| {
        Some(if args[0] == "display-message" {
            answer.to_string()
        } else {
            String::new()
        })
    };
    let found = detect(
        Mode::Auto,
        None,
        &env,
        Passthrough::Detect,
        Some(XTERM_WINDOW),
        true,
        |_, _| None,
        &run,
        Some(Depth::C256),
    );
    assert_eq!(found.caps.colours, Depth::C256);
}

#[test]
fn a_colour_depth_the_user_chose_wins_over_what_the_terminal_says() {
    // XTERM_407 keeps 24-bit colour, and COLORTERM says so as well.
    let env = env_with(|env| env.colorterm = Some("truecolor".into()));
    let ask = |_, _| Some(crate::term::testing::XTERM_407.as_bytes().to_vec());
    let depth = |colours| {
        let (passthrough, window) = (Passthrough::Detect, Some(XTERM_WINDOW));
        detect(
            Mode::Auto,
            None,
            &env,
            passthrough,
            window,
            true,
            ask,
            NO_TMUX,
            colours,
        )
        .caps
        .colours
    };
    assert_eq!(depth(Some(Depth::C16)), Depth::C16);
    assert_eq!(depth(Some(Depth::C256)), Depth::C256);
    assert_eq!(depth(None), Depth::True);
}

#[test]
fn xterm_has_24_bit_colour_though_its_environment_says_nothing() {
    let caps = detected(Mode::Auto, crate::term::testing::XTERM_407, XTERM_WINDOW);
    assert!(caps.truecolor());
    // The answer is what tells, not a variable: without it, as in a
    // terminal that rounds colours, there is no 24-bit colour.
    let rounded = crate::term::testing::XTERM_407.replace("38:2::1:2:3", "38:5:16");
    assert!(!detected(Mode::Auto, &rounded, XTERM_WINDOW).truecolor());
}

#[test]
fn detection_reads_the_limits_of_sixel_and_draws_it() {
    let caps = detected(Mode::Auto, crate::term::testing::XTERM_407, XTERM_WINDOW);
    let Graphics::Sixel(sixel) = &caps.graphics else {
        panic!("{:?}", caps.graphics);
    };
    assert_eq!(sixel.terminal.as_deref(), Some("XTerm(407)"));
    assert_eq!((sixel.max_width, sixel.registers), (1000, 256));
    assert!(caps.draws_images());
    assert!(caps.draws_sixel());
    assert_eq!(caps.max_image_cells(), u16::MAX);
    assert_eq!(caps.cell_pixels, Some((12, 23)));
}

#[test]
fn mode_sixel_draws_sixel_whether_or_not_the_terminal_lists_it() {
    let answers = "\x1b[1;1R\x1b[1;1R\x1b[1;1R\x1b[?62;c";
    let caps = detected(Mode::Sixel, answers, XTERM_WINDOW);
    assert_eq!(caps.graphics.name(), "sixel");
    assert!(caps.draws_images());
    assert_eq!(caps.max_image_cells(), u16::MAX);
    // The limits are the defaults for an unanswered question.
    let Graphics::Sixel(sixel) = &caps.graphics else {
        unreachable!()
    };
    assert_eq!((sixel.max_width, sixel.registers), (1000, 256));
}

#[test]
fn mode_sixel_takes_the_limits_a_terminal_tells_that_does_not_list_sixel() {
    use crate::term::testing::with_unlisted_sixel_terminal;
    let limits = XTERM_407_LIMITS.replace("1000;1000", "640;480");
    let (seen, found) = with_unlisted_sixel_terminal(&limits, |tty| examine_with(tty, Mode::Sixel));
    assert!(seen.contains(probe::SIXEL_GEOMETRY), "{seen:?}");
    assert!(seen.contains(probe::SIXEL_REGISTERS), "{seen:?}");
    let Graphics::Sixel(sixel) = &found.caps.graphics else {
        panic!("{:?}", found.caps.graphics);
    };
    assert_eq!((sixel.max_width, sixel.registers), (640, 256));
}

#[test]
fn mode_sixel_on_a_terminal_without_sixel_asks_and_takes_the_defaults() {
    use crate::term::testing::with_kitty_and_a_second_round;
    let (seen, found) = with_kitty_and_a_second_round(|tty| examine_with(tty, Mode::Sixel));
    assert!(seen.contains(probe::SIXEL_GEOMETRY), "{seen:?}");
    assert!(seen.contains(probe::SIXEL_REGISTERS), "{seen:?}");
    let Graphics::Sixel(sixel) = &found.caps.graphics else {
        panic!("{:?}", found.caps.graphics);
    };
    assert_eq!((sixel.max_width, sixel.registers), (1000, 256));
}

#[test]
fn mode_auto_on_a_terminal_without_sixel_does_not_ask_for_the_limits() {
    use crate::term::testing::with_kitty_and_a_second_round;
    let (seen, _) = with_kitty_and_a_second_round(|tty| examine_with(tty, Mode::Auto));
    assert!(!seen.contains(probe::SIXEL_GEOMETRY), "{seen:?}");
    assert!(!seen.contains(probe::SIXEL_REGISTERS), "{seen:?}");
}

#[test]
fn mode_sixel_needs_the_cell_size_to_draw() {
    // No window, and the terminal does not tell its cells.
    let ask = |_, _| Some(b"\x1b[?62;4c".to_vec());
    let env = Environment::default();
    let caps = detect(
        Mode::Sixel,
        None,
        &env,
        Passthrough::Detect,
        None,
        true,
        ask,
        NO_TMUX,
        None,
    )
    .caps;
    assert_eq!(caps.graphics.name(), "sixel");
    assert!(!caps.draws_images());
}

#[test]
fn mode_sixel_in_a_pipe_is_plain_text() {
    let ask = |_, _| panic!("a pipe is not asked");
    let env = Environment::default();
    let caps = detect(
        Mode::Sixel,
        None,
        &env,
        Passthrough::Detect,
        None,
        false,
        ask,
        NO_TMUX,
        None,
    )
    .caps;
    assert_eq!(caps, Capabilities::plain(80));
}

/// What detection made of a run, as one line: the facts that decide what
/// kiri draws, how an animation plays and what the encoder is given.
fn pinned(found: &Detection) -> String {
    let caps = &found.caps;
    let playback = match caps.playback {
        Playback::Terminal => "terminal",
        Playback::Redraw => "redraw",
        Playback::None => "none",
    };
    format!(
        "{} cells={} plays={playback} sizing={} links={} underlines={} scroll={} \
         carrier={:?}/{}/{:?} run={} effort={:?}",
        caps.graphics.name(),
        caps.max_image_cells(),
        caps.text_sizing,
        caps.hyperlinks,
        caps.styled_underlines,
        caps.scroll,
        caps.carrier.name,
        caps.carrier.wraps_graphics,
        caps.carrier.passes_links,
        found.sending.image_run.is_some(),
        found.sending.effort,
    )
}

/// What [`pinned`] says of the cases of the test below, one line each.
const PINNED: &str = "\
kitty: kitty cells=297 plays=terminal sizing=true links=true underlines=true scroll=false carrier=None/false/None run=false effort=Effort(2)\n\
ghostty: kitty cells=297 plays=redraw sizing=false links=true underlines=true scroll=true carrier=None/false/None run=false effort=Effort(2)\n\
tmux kitty: kitty cells=297 plays=terminal sizing=false links=false underlines=false scroll=false carrier=Some(\"tmux 3.8\")/true/None run=true effort=Effort(2)\n\
tmux ghostty: kitty cells=297 plays=redraw sizing=false links=false underlines=false scroll=true carrier=Some(\"tmux 3.8\")/true/None run=true effort=Effort(2)\n\
tmux kitty 0.27: blocks cells=65535 plays=redraw sizing=false links=false underlines=false scroll=false carrier=Some(\"tmux 3.8\")/true/None run=true effort=Effort(2)\n\
tmux no client: kitty cells=297 plays=terminal sizing=false links=false underlines=false scroll=false carrier=Some(\"tmux 3.8\")/true/None run=true effort=Effort(2)\n\
tmux foot sixel: blocks cells=65535 plays=redraw sizing=false links=false underlines=false scroll=false carrier=Some(\"tmux 3.8\")/true/None run=true effort=Effort(2)\n\
tmux passthrough none: blocks cells=65535 plays=redraw sizing=false links=true underlines=true scroll=false carrier=None/false/None run=false effort=Effort(2)\n\
passthrough tmux: kitty cells=297 plays=terminal sizing=false links=false underlines=false scroll=false carrier=Some(\"tmux 3.8\")/true/None run=true effort=Effort(2)\n\
mode kitty in tmux: kitty cells=297 plays=terminal sizing=false links=false underlines=false scroll=false carrier=None/true/None run=true effort=Effort(2)\n\
mode kitty passthrough tmux: kitty cells=297 plays=terminal sizing=false links=false underlines=false scroll=false carrier=None/true/None run=true effort=Effort(2)\n\
mode sixel in tmux: sixel cells=0 plays=none sizing=false links=false underlines=false scroll=false carrier=Some(\"tmux 3.8\")/true/None run=true effort=Effort(2)\n\
tmux no answers: blocks cells=65535 plays=redraw sizing=false links=false underlines=false scroll=false carrier=None/true/None run=true effort=Effort(2)\n\
mode sixel no answers: sixel cells=0 plays=none sizing=false links=false underlines=false scroll=false carrier=None/false/None run=false effort=Effort(2)\n\
compression 4: kitty cells=297 plays=terminal sizing=true links=true underlines=true scroll=false carrier=None/false/None run=false effort=Effort(4)\n\
        ";

/// A case: its name, the mode, the environment, the passthrough, and the
/// probe's answers with tmux's.
type Case<'a> = (
    &'a str,
    Mode,
    &'a Environment,
    Passthrough,
    (&'a str, &'a str),
);

#[allow(clippy::too_many_lines)]
#[test]
fn what_detection_makes_of_each_terminal_and_carrier_is_pinned() {
    let tmux = in_tmux();
    let plain = Environment::default();
    let ghostty = ghostty_1_1_3(true);
    let foot = "\x1b[1;1R\x1b[1;1R\x1b[1;1R\x1bP>|tmux 3.8\x1b\\\x1b[?1;2;4c\x1b[?62;4c";
    let cases: [Case; 12] = [
        (
            "kitty",
            Mode::Auto,
            &plain,
            Passthrough::Detect,
            (KITTY, ""),
        ),
        (
            "ghostty",
            Mode::Auto,
            &plain,
            Passthrough::Detect,
            (&ghostty, ""),
        ),
        (
            "tmux kitty",
            Mode::Auto,
            &tmux,
            Passthrough::Detect,
            (BEHIND_TMUX, "kitty(0.47.1)|on"),
        ),
        (
            "tmux ghostty",
            Mode::Auto,
            &tmux,
            Passthrough::Detect,
            (BEHIND_TMUX, "ghostty 1.1.3-1.fc43|on"),
        ),
        (
            "tmux kitty 0.27",
            Mode::Auto,
            &tmux,
            Passthrough::Detect,
            (BEHIND_TMUX, "kitty(0.27.0)|on"),
        ),
        (
            "tmux no client",
            Mode::Auto,
            &tmux,
            Passthrough::Detect,
            (BEHIND_TMUX, "|on"),
        ),
        (
            "tmux foot sixel",
            Mode::Auto,
            &tmux,
            Passthrough::Detect,
            (foot, "foot|on"),
        ),
        (
            "tmux passthrough none",
            Mode::Auto,
            &tmux,
            Passthrough::None,
            (BEHIND_TMUX, "kitty(0.47.1)|on"),
        ),
        (
            "passthrough tmux",
            Mode::Auto,
            &plain,
            Passthrough::Tmux,
            (BEHIND_TMUX, ""),
        ),
        (
            "mode kitty in tmux",
            Mode::Kitty,
            &tmux,
            Passthrough::Detect,
            (BEHIND_TMUX, "kitty(0.47.1)|on"),
        ),
        (
            "mode kitty passthrough tmux",
            Mode::Kitty,
            &plain,
            Passthrough::Tmux,
            ("", ""),
        ),
        (
            "mode sixel in tmux",
            Mode::Sixel,
            &tmux,
            Passthrough::Detect,
            (foot, "foot|on"),
        ),
    ];
    let mut seen = String::new();
    for (name, mode, env, passthrough, answers) in cases {
        let (_, _, found) = detect_with_tmux(mode, env, passthrough, true, answers);
        seen.push_str(&format!("{name}: {}\n", pinned(&found)));
    }
    let ask = |_, _| None;
    let found = detect(
        Mode::Auto,
        None,
        &tmux,
        Passthrough::Detect,
        None,
        true,
        ask,
        &|_| None,
        None,
    );
    seen.push_str(&format!("tmux no answers: {}\n", pinned(&found)));
    let found = detect(
        Mode::Sixel,
        None,
        &plain,
        Passthrough::Detect,
        None,
        true,
        ask,
        NO_TMUX,
        None,
    );
    seen.push_str(&format!("mode sixel no answers: {}\n", pinned(&found)));
    let asked = env_with(|env| env.kiri_image_compression = Some("4".into()));
    let (_, _, found) =
        detect_with_tmux(Mode::Auto, &asked, Passthrough::Detect, true, (KITTY, ""));
    seen.push_str(&format!("compression 4: {}\n", pinned(&found)));
    assert_eq!(seen, PINNED);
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
fn a_tmux_that_answers_no_version_is_taken_not_to_buffer_the_update() {
    // No name, so `holds` is false and the bracket is sent: the safe side,
    // since for a tmux that does buffer it the extra bracket costs bytes
    // and does no harm.
    let answers = behind_tmux_named(None);
    let (_, _, found) = detect_with_tmux(
        Mode::Auto,
        &in_tmux(),
        Passthrough::Detect,
        true,
        (&answers, "ghostty 1.1.3-1.fc43|on"),
    );
    assert_eq!(found.caps.carrier.name, None);
    assert_eq!(found.caps.carrier.passes_synchronized_output, Some(false));
    assert_eq!(found.caps.playback, Playback::Redraw);
}

#[test]
fn behind_tmux_with_sixel_at_the_pane_s_place_the_terminal_does_not_scroll() {
    use crate::typeset::caps::PanePlace;
    // foot scrolls its screen right with sixel outside tmux; behind it, a
    // pane beside another is redrawn by tmux instead, and the pictures
    // placed in it would go.
    let probe = answers::interpret(b"\x1b[5;1R\x1b[5;1R\x1b[5;1R\x1b[?62;4;22c");
    let wanted = Wanted {
        passthrough: Passthrough::Detect,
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

#[test]
fn sixel_behind_tmux_3_6_and_3_8_is_drawn_at_the_pane_s_place_with_scroll_off() {
    use crate::term::testing::{SIXEL_FOOT_BEHIND_TMUX, TMUX_3_6, TMUX_3_8, XTERM_407_LIMITS};
    use crate::typeset::caps::PanePlace;
    // The answers of tmux itself, those of the terminal outside to the
    // wrapped round (foot's device attributes), its limits, and the cells.
    let pane = "foot(1.28.0)|on|1|hyperlinks|foot|4|20|on|top";
    for tmux in [TMUX_3_6, TMUX_3_8] {
        for terminal in [SIXEL_FOOT_BEHIND_TMUX, "\x1b[?63;4;22c"] {
            let answers = format!("{tmux}{terminal}{XTERM_407_LIMITS}\x1b[6;20;10t");
            let (_, _, found) = detect_with_tmux(
                Mode::Auto,
                &in_tmux(),
                Passthrough::Detect,
                true,
                (&answers, pane),
            );
            let caps = &found.caps;
            let what = format!("{tmux:?} {terminal:?}");
            assert_eq!(caps.graphics.name(), "sixel", "{what}");
            assert_eq!(
                caps.carrier.place,
                Some(PanePlace { row: 6, column: 21 }),
                "{what}"
            );
            assert!(caps.draws_images(), "{what}");
            assert!(!caps.scroll, "{what}");
        }
    }
}

/// Capabilities from the recorded answers `answers` of the placeholder
/// query's round, as detection builds them outside tmux: the profile, with
/// the playback and the scroll it settles.
fn profiled(answers: &str) -> Capabilities {
    let probe = answers::interpret(answers.as_bytes());
    let wanted = Wanted {
        passthrough: Passthrough::Detect,
        forced: None,
        colours: None,
        effort: Effort::DEFAULT,
        fallback: true,
        named: None,
    };
    profile(Capabilities::ansi(80), Some(&probe), None, &wanted).0
}

/// [`profiled`] with both halves of the profile: the layout half and the
/// sending half.
fn profiled_both(answers: &str) -> (Capabilities, Sending) {
    let probe = answers::interpret(answers.as_bytes());
    let wanted = Wanted {
        passthrough: Passthrough::Detect,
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
        passthrough: Passthrough::Detect,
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
    assert!(profiled_both(ZELLIJ_IN_XTERM).1.erase_keeps_sixel);
    // Spaces are written over the erased cells, so no scaled text is drawn.
    assert!(!profiled(ZELLIJ_IN_XTERM).text_sizing);
    // The same answers under another name, as xterm's, do not.
    let xterm = ZELLIJ_IN_XTERM.replace("Zellij(4601)", "XTerm(411)");
    assert!(!profiled_both(&xterm).1.erase_keeps_sixel);
}

#[test]
fn forced_sixel_on_zellij_keeps_pictures_under_erased_cells() {
    use crate::term::testing::placeholders::ZELLIJ_IN_XTERM;
    // `--mode sixel` on the same answers gives the same sixel facts as
    // the probe does.
    let detection = detection_of(Mode::Sixel, ZELLIJ_IN_XTERM, XTERM_WINDOW);
    assert_eq!(detection.caps.graphics.name(), "sixel");
    assert!(detection.sending.erase_keeps_sixel);
}

#[test]
fn zellij_with_sixel_pads_a_picture_to_bands() {
    use crate::term::testing::placeholders::ZELLIJ_IN_XTERM;
    assert!(profiled_both(ZELLIJ_IN_XTERM).1.pads_sixel_to_bands);
    let xterm = ZELLIJ_IN_XTERM.replace("Zellij(4601)", "XTerm(411)");
    assert!(!profiled_both(&xterm).1.pads_sixel_to_bands);
}

#[test]
fn forced_sixel_in_zellij_pads_a_picture_to_bands_too() {
    use crate::term::testing::placeholders::ZELLIJ_IN_XTERM;
    let detection = detection_of(Mode::Sixel, ZELLIJ_IN_XTERM, XTERM_WINDOW);
    assert_eq!(detection.caps.graphics.name(), "sixel");
    assert!(detection.sending.pads_sixel_to_bands);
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
fn kitty_behind_tmux_keeps_its_placeholders_and_a_rejection_does_not_place_behind_tmux() {
    let answers = (BEHIND_TMUX, "kitty(0.47.1)|on");
    let (_, _, found) =
        detect_with_tmux(Mode::Auto, &in_tmux(), Passthrough::Detect, true, answers);
    assert!(found.caps.draws_images());
    assert!(!found.caps.places_images());
    // The same probe as zellij's, behind a carrier that wraps graphics.
    let probe = answers::interpret(crate::term::testing::placeholders::ZELLIJ_IN_KITTY.as_bytes());
    assert!(probe.placeholders_rejected);
    let caps = super::with_probe(Capabilities::ansi(80), &probe, &Carrier::tmux());
    assert!(!caps.places_images());
    assert!(!caps.draws_images());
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

#[test]
fn doctor_says_images_are_placed_for_zellij_and_that_kiri_redraws_the_frames() {
    let caps = profiled(crate::term::testing::placeholders::ZELLIJ_IN_KITTY);
    let detection = Detection {
        caps,
        sending: Sending::default(),
        window: None,
        answers: None,
        background: false,
        tmux: None,
        named: None,
    };
    let env = Environment::default();
    let options = crate::config::Options::default();
    let choices = crate::config::choose(&options, &env, &Default::default());
    let facts = crate::doctor::Facts {
        env: &env,
        detection: &detection,
        choices: &choices,
        theme: &crate::typeset::theme::Theme::default(),
        config_error: None,
        theme_error: None,
        output: crate::doctor::Output::Markdown,
    };
    let report = crate::doctor::report(&facts);
    assert!(
        report.contains("| Graphics | yes, kitty's protocol: every image row is placed directly"),
        "{report}"
    );
    assert!(
        report.contains(
            "| Plays animations | not played by the terminal: kiri redraws the frames in the pager |"
        ),
        "{report}"
    );
    assert!(
        report.contains("| Adapter | kitty's graphics protocol, placed row by row"),
        "{report}"
    );
}

/// Detection in `--mode blocks` of a terminal that gave `answers`, with
/// `env` and the colour depth the user chose, outside tmux.
fn blocks_detected(answers: &str, env: &Environment, colours: Option<Depth>) -> Detection {
    let ask = |_, _| Some(answers.as_bytes().to_vec());
    detect(
        Mode::Blocks,
        None,
        env,
        Passthrough::Detect,
        Some(XTERM_WINDOW),
        true,
        ask,
        NO_TMUX,
        colours,
    )
}

#[test]
fn forced_blocks_draw_pictures_in_every_group_in_the_depth_found() {
    let env = env_with(|env| env.colorterm = Some("truecolor".into()));
    let found = blocks_detected(KITTY, &env, None).caps;
    let Graphics::Blocks(blocks) = &found.graphics else {
        panic!("block graphics: {:?}", found.graphics);
    };
    assert_eq!(blocks.set, crate::typeset::caps::Set::ALL);
    assert_eq!(blocks.colours, Depth::True);
    assert_eq!(blocks.terminal.as_deref(), Some("kitty(0.47.1)"));
    assert!(found.draws_images() && !found.draws_fine_images());
    assert_eq!(found.playback, Playback::Redraw);
    // The terminal's own cell size and colours are read as in auto mode.
    assert!(found.cell_pixels.is_some());
}

#[test]
fn forced_blocks_take_the_colour_depth_from_the_terminal_or_the_setting() {
    // A terminal that says nothing of its colours.
    let silent = "\x1b[?62;c";
    let depth = |env: &Environment, colours| match blocks_detected(silent, env, colours).caps {
        Capabilities {
            graphics: Graphics::Blocks(blocks),
            colours: caps,
            ..
        } => {
            assert_eq!(blocks.colours, caps, "the graphics and the caps agree");
            caps
        }
        other => panic!("block graphics: {:?}", other.graphics),
    };
    let plain = Environment::default();
    assert_eq!(depth(&plain, None), Depth::C256);
    assert_eq!(depth(&plain, Some(Depth::C16)), Depth::C16);
    let linux = env_with(|env| env.term = Some("linux".into()));
    assert_eq!(depth(&linux, None), Depth::C16);
    let rgb = env_with(|env| env.colorterm = Some("24bit".into()));
    assert_eq!(depth(&rgb, None), Depth::True);
}

#[test]
fn forced_blocks_without_colour_draw_no_pictures_and_play_nothing() {
    let env = env_with(|env| env.no_color = Some("1".into()));
    let found = blocks_detected(KITTY, &env, None).caps;
    assert!(matches!(found.graphics, Graphics::Blocks(_)));
    assert!(!found.draws_images());
    assert_eq!(found.playback, Playback::None);
}

#[test]
fn forced_blocks_on_something_that_is_no_terminal_are_plain_text() {
    let ask = |_, _| None;
    let found = detect(
        Mode::Blocks,
        None,
        &Environment::default(),
        Passthrough::Detect,
        None,
        false,
        ask,
        NO_TMUX,
        None,
    );
    assert_eq!(found.caps, Capabilities::plain(80));
}

#[test]
fn forced_blocks_in_tmux_find_the_pane_and_redraw_their_frames() {
    let (_, sent, found) = detect_with_tmux(
        Mode::Blocks,
        &in_tmux(),
        Passthrough::Detect,
        true,
        (BEHIND_TMUX, "kitty(0.47.1)|on"),
    );
    assert_eq!(sent, Some(GraphicsQuery::Wrapped));
    assert!(found.tmux.is_some());
    let Graphics::Blocks(blocks) = &found.caps.graphics else {
        panic!("block graphics: {:?}", found.caps.graphics);
    };
    // Behind tmux the probe's name is tmux's, and the pane's client the
    // terminal's.
    assert_eq!(blocks.terminal.as_deref(), Some("kitty(0.47.1)"));
    assert!(found.caps.draws_images());
    // Blocks are text, which tmux carries as it does any: tmux 3.6 passed a
    // window-sized animation at its ten frames a second (step 5's
    // measurement), so kiri redraws the frames behind it, as outside.
    assert_eq!(found.caps.playback, Playback::Redraw);
}

/// The `--doctor` report of `detection` in `env`.
fn doctor_report(detection: &Detection, env: &Environment) -> String {
    doctor_report_of(detection, env, None)
}

/// The `--doctor` report of `detection` in `env` and with `--mode` `mode`.
fn doctor_report_of(detection: &Detection, env: &Environment, mode: Option<Mode>) -> String {
    let options = crate::config::Options {
        mode: mode
            .map(|mode| crate::config::Setting::new(mode, crate::config::Origin::Flag("--mode"))),
        ..crate::config::Options::default()
    };
    let choices = crate::config::choose(&options, env, &Default::default());
    let facts = crate::doctor::Facts {
        env,
        detection,
        choices: &choices,
        theme: &crate::typeset::theme::Theme::default(),
        config_error: None,
        theme_error: None,
        output: crate::doctor::Output::Markdown,
    };
    crate::doctor::report(&facts)
}

/// Auto mode on a terminal that gave `answers` in `env`, outside tmux.
fn auto_detected(answers: &str, env: &Environment) -> Detection {
    let ask = |_, _| Some(answers.as_bytes().to_vec());
    detect(
        Mode::Auto,
        None,
        env,
        Passthrough::Detect,
        Some(XTERM_WINDOW),
        true,
        ask,
        NO_TMUX,
        None,
    )
}

/// What Alacritty 0.15 answers to the probe, as step 0 measured it: the
/// device attributes only, no version.
const ALACRITTY: &str = "\x1b[?6c";

#[test]
fn the_environment_names_alacritty_vte_and_konsole() {
    let named = |set: &dyn Fn(&mut Environment)| terminal_from_environment(&env_with(set));
    assert_eq!(
        named(&|env| env.term = Some("alacritty".into())).as_deref(),
        Some("Alacritty")
    );
    assert_eq!(
        named(&|env| env.alacritty_window_id = Some("94000000".into())).as_deref(),
        Some("Alacritty")
    );
    assert_eq!(
        named(&|env| env.vte_version = Some("8400".into())).as_deref(),
        Some("VTE(8400)")
    );
    assert_eq!(
        named(&|env| env.konsole_version = Some("251203".into())).as_deref(),
        Some("Konsole")
    );
}

#[test]
fn the_environment_names_no_other_terminal() {
    let named = |set: &dyn Fn(&mut Environment)| terminal_from_environment(&env_with(set));
    assert_eq!(named(&|_| {}), None);
    assert_eq!(named(&|env| env.term = Some("xterm-256color".into())), None);
    assert_eq!(
        named(&|env| env.term = Some("alacritty-direct".into())),
        None
    );
    assert_eq!(
        named(&|env| env.term_program = Some("WezTerm".into())),
        None
    );
    assert_eq!(
        named(&|env| env.alacritty_window_id = Some("".into())),
        None
    );
    assert_eq!(named(&|env| env.vte_version = Some("".into())), None);
}

#[test]
fn an_alacritty_that_answers_no_version_is_named_in_the_detection() {
    let env = env_with(|env| env.term = Some("alacritty".into()));
    let found = auto_detected(ALACRITTY, &env);
    assert_eq!(found.terminal(), None);
    assert_eq!(found.named.as_deref(), Some("Alacritty"));
    // Its window id alone says it too, as under a TERM of the user's own.
    let env = env_with(|env| {
        env.term = Some("xterm-256color".into());
        env.alacritty_window_id = Some("1".into());
    });
    assert_eq!(
        auto_detected(ALACRITTY, &env).named.as_deref(),
        Some("Alacritty")
    );
}

#[test]
fn the_environment_names_a_terminal_only_where_nothing_else_does() {
    let env = env_with(|env| {
        env.term = Some("alacritty".into());
        env.vte_version = Some("8400".into());
    });
    // A terminal that answers its version is named by the answer.
    assert_eq!(auto_detected(KITTY, &env).named, None);
    // Not where the terminal was not asked: plain, ansi and a pipe.
    for mode in [Mode::Plain, Mode::Ansi, Mode::Kitty] {
        let ask = |_, _| None;
        let found = detect(
            mode,
            None,
            &env,
            Passthrough::Detect,
            None,
            true,
            ask,
            NO_TMUX,
            None,
        );
        assert_eq!(found.named, None, "{mode:?}");
    }
    // Not inside tmux, where the environment may be that of the terminal the
    // server was started in.
    let in_tmux = Environment {
        vte_version: Some("8400".into()),
        ..in_tmux()
    };
    let (_, _, found) = detect_with_tmux(
        Mode::Auto,
        &in_tmux,
        Passthrough::Detect,
        true,
        (BEHIND_TMUX, "|on"),
    );
    assert_eq!(found.named, None);
}

#[test]
fn doctor_says_alacritty() {
    let env = env_with(|env| env.term = Some("alacritty".into()));
    let report = doctor_report(&auto_detected(ALACRITTY, &env), &env);
    assert!(
        report.contains("| Terminal | `Alacritty`, from the environment, `TERM=alacritty` |"),
        "{report}"
    );
}

/// What GNOME Terminal (VTE 8400) answers to the probe, as step 0 measured
/// it: it ignores the text sizing tests and the graphics query, names itself
/// and lists no sixel. Its answer to the cell size query is none.
const GNOME_TERMINAL: &str = "\x1b[5;1R\x1b[5;1R\x1b[5;1R\
     \x1bP>|VTE(8400)\x1b\\\x1b[?61;1;21;22;28c";

/// What Konsole 25.12.3 answers: kitty's graphics query without
/// placeholders, its name, and sixel in the device attributes.
const KONSOLE: &str = "\x1b_Gi=31;OK\x1b\\\x1b[5;1R\x1b[5;1R\x1b[5;1R\
     \x1bP>|Konsole 25.12.3\x1b\\\x1b[?62;1;4c";

/// What WezTerm 20240203 answers: the same shape, with its own name and
/// attributes.
const WEZTERM: &str = "\x1b_Gi=31;OK\x1b\\\x1b[5;1R\x1b[5;1R\x1b[5;1R\
     \x1bP>|WezTerm 20240203-110809-5046fc22\x1b\\\x1b[?65;4;6;18;22c";

/// WezTerm's answers with the device attributes of a terminal that lists no
/// sixel, as the pinned case of the profile has had them: kitty's graphics
/// answered, no placeholders and nothing else to draw with.
const WEZTERM_NO_SIXEL: &str = "\x1b_Gi=31;OK\x1b\\\x1b[5;1R\x1b[5;1R\x1b[5;1R\
     \x1bP>|WezTerm 20240203-110809-5046fc22\x1b\\\x1b[?62;c";

/// An unnamed xterm-like terminal: it answers the device attributes only.
const UNKNOWN: &str = "\x1b[5;1R\x1b[5;1R\x1b[5;1R\x1b[?62;22c";

/// The environment of a terminal of `term` that says `COLORTERM=truecolor`.
fn truecolor_env(term: &str) -> Environment {
    env_with(|env| {
        env.term = Some(term.into());
        env.colorterm = Some("truecolor".into());
    })
}

/// The block graphics detection chose in auto mode, or `None` for another
/// graphics.
fn auto_blocks(answers: &str, env: &Environment) -> Option<BlockGraphics> {
    match auto_detected(answers, env).caps.graphics {
        Graphics::Blocks(blocks) => Some(blocks),
        _ => None,
    }
}

/// The groups `names`, as a set.
fn groups(names: &[&str]) -> Set {
    let all = crate::typeset::caps::Group::ALL;
    let chosen: Vec<_> = all
        .into_iter()
        .filter(|g| names.contains(&g.name()))
        .collect();
    Set::of(&chosen)
}

#[test]
fn gnome_terminal_draws_pictures_in_blocks_of_every_group() {
    let env = truecolor_env("xterm-256color");
    let found = auto_detected(GNOME_TERMINAL, &env);
    let Graphics::Blocks(blocks) = &found.caps.graphics else {
        panic!("block graphics: {:?}", found.caps.graphics);
    };
    assert_eq!(blocks.set, Set::ALL);
    assert_eq!(blocks.colours, Depth::True);
    assert_eq!(blocks.terminal.as_deref(), Some("VTE(8400)"));
    assert!(found.caps.draws_images() && !found.caps.draws_fine_images());
    assert_eq!(found.caps.playback, Playback::Redraw);
}

#[test]
fn konsole_and_wezterm_keep_sixel_and_blocks_get_their_sets_when_forced() {
    let env = truecolor_env("xterm-256color");
    for (answers, name) in [(KONSOLE, "Konsole"), (WEZTERM, "WezTerm")] {
        // As before: their device attributes list sixel, which draws.
        let found = auto_detected(answers, &env);
        assert_eq!(found.caps.graphics.name(), "sixel", "{name}");
    }
    let forced = |answers: &str| match blocks_detected(answers, &env, None).caps.graphics {
        Graphics::Blocks(blocks) => blocks.set,
        other => panic!("block graphics: {other:?}"),
    };
    // Konsole draws no octants, WezTerm no wedges either.
    assert_eq!(
        forced(KONSOLE),
        groups(&["half blocks", "quadrants", "eighths", "sextants", "wedges"])
    );
    assert_eq!(
        forced(WEZTERM),
        groups(&["half blocks", "quadrants", "eighths", "sextants"])
    );
}

#[test]
fn wezterm_that_answers_kitty_s_query_and_draws_nothing_gets_blocks_with_sextants() {
    // The case `graphics_answered_ok_with_the_probe_silent_stays_alt_text`
    // pinned: kitty(0), nothing drawn. Blocks draw it now.
    let env = truecolor_env("xterm-256color");
    let found = auto_detected(WEZTERM_NO_SIXEL, &env);
    let Graphics::Blocks(blocks) = &found.caps.graphics else {
        panic!("block graphics: {:?}", found.caps.graphics);
    };
    assert_eq!(
        blocks.set,
        groups(&["half blocks", "quadrants", "eighths", "sextants"])
    );
    assert!(found.caps.draws_images());
}

#[test]
fn alacritty_draws_blocks_with_sextants_and_no_wedges() {
    let env = truecolor_env("alacritty");
    let blocks = auto_blocks(ALACRITTY, &env).expect("block graphics");
    assert_eq!(
        blocks.set,
        groups(&["half blocks", "quadrants", "eighths", "sextants"])
    );
    assert_eq!(blocks.terminal.as_deref(), Some("Alacritty"));
    assert_eq!(blocks.colours, Depth::True);
}

#[test]
fn a_terminal_not_named_gets_blocks_of_half_blocks_and_quadrants() {
    let env = Environment::default();
    let safe = groups(&["half blocks", "quadrants"]);
    for answers in [UNKNOWN, "\x1bP>|XTerm(411)\x1b\\\x1b[?64;1;2;6c"] {
        let blocks = auto_blocks(answers, &env).expect("block graphics");
        assert_eq!(blocks.set, safe, "{answers:?}");
        assert_eq!(blocks.colours, Depth::C256, "no word of 24-bit colour");
    }
    // One that did not answer at all, though it is a terminal.
    let ask = |_, _| None;
    let found = detect(
        Mode::Auto,
        None,
        &env,
        Passthrough::Detect,
        Some(XTERM_WINDOW),
        true,
        ask,
        NO_TMUX,
        None,
    );
    let Graphics::Blocks(blocks) = &found.caps.graphics else {
        panic!("block graphics: {:?}", found.caps.graphics);
    };
    assert_eq!(blocks.set, safe);
}

#[test]
fn the_console_and_no_color_and_the_text_modes_draw_no_blocks() {
    let env = truecolor_env("xterm-256color");
    // Where blocks are chosen at all, the same answers give them ...
    assert!(auto_blocks(GNOME_TERMINAL, &env).is_some());
    // ... not on the Linux console,
    let linux = env_with(|env| env.term = Some("linux".into()));
    let found = auto_detected(GNOME_TERMINAL, &linux);
    assert_eq!(found.caps.graphics, Graphics::None);
    assert!(!found.caps.draws_images());
    // not with NO_COLOR, which the cells' colours are the picture of,
    let no_color = env_with(|env| {
        env.term = Some("xterm-256color".into());
        env.no_color = Some("1".into());
    });
    let found = auto_detected(GNOME_TERMINAL, &no_color);
    assert_eq!(found.caps.graphics, Graphics::None);
    assert_eq!(found.caps.playback, Playback::None);
    // and not in the modes that ask for no pictures: plain text, and
    // colours and attributes only.
    for mode in [Mode::Plain, Mode::Ansi] {
        let ask = |_, _| Some(GNOME_TERMINAL.as_bytes().to_vec());
        let found = detect(
            mode,
            None,
            &env,
            Passthrough::Detect,
            Some(XTERM_WINDOW),
            true,
            ask,
            NO_TMUX,
            None,
        );
        assert_eq!(found.caps.graphics, Graphics::None, "{mode:?}");
    }
    // The condition is one function of the capabilities.
    assert!(auto_detected(GNOME_TERMINAL, &env).caps.fits_blocks());
    assert!(!auto_detected(GNOME_TERMINAL, &linux).caps.fits_blocks());
    assert!(!auto_detected(GNOME_TERMINAL, &no_color).caps.fits_blocks());
}

#[test]
fn a_sixel_terminal_that_waits_for_its_cell_size_keeps_sixel() {
    // Sixel that does not draw yet for want of a cell size is not a case of
    // nothing to draw with: the pager learns the cells later.
    use crate::term::testing::XTERM_407;
    let env = Environment::default();
    let ask = |_, _| Some(XTERM_407.as_bytes().to_vec());
    let found = detect(
        Mode::Auto,
        None,
        &env,
        Passthrough::Detect,
        None,
        true,
        ask,
        &|_| None,
        None,
    );
    assert_eq!(found.caps.graphics.name(), "sixel");
    assert_eq!(found.caps.cell_pixels, None);
}

/// The answers of GNOME Terminal behind tmux 3.8: tmux's own and then the
/// device attributes of the terminal outside, to the wrapped query.
fn gnome_behind_tmux() -> String {
    format!("{}\x1b[?61;1;21;22;28c", crate::term::testing::TMUX_3_8)
}

#[test]
fn tmux_in_gnome_terminal_draws_blocks_with_the_set_of_the_client_s_name() {
    let answers = gnome_behind_tmux();
    let (_, _, found) = detect_with_tmux(
        Mode::Auto,
        &in_tmux(),
        Passthrough::Detect,
        true,
        (&answers, "VTE(8400)|on"),
    );
    let Graphics::Blocks(blocks) = &found.caps.graphics else {
        panic!("block graphics: {:?}", found.caps.graphics);
    };
    assert_eq!(blocks.set, Set::ALL);
    assert_eq!(blocks.terminal.as_deref(), Some("VTE(8400)"));
    assert!(found.caps.draws_images());
    assert_eq!(found.caps.playback, Playback::Redraw);
    // tmux says nothing of the terminal outside: the safe set.
    let (_, _, unnamed) = detect_with_tmux(
        Mode::Auto,
        &in_tmux(),
        Passthrough::Detect,
        true,
        (&answers, "|on"),
    );
    let Graphics::Blocks(blocks) = &unnamed.caps.graphics else {
        panic!("block graphics: {:?}", unnamed.caps.graphics);
    };
    assert_eq!(blocks.set, groups(&["half blocks", "quadrants"]));
}

#[test]
fn blocks_behind_tmux_take_no_placed_path() {
    use crate::session::plan::{Route, for_placed_sixel};
    use crate::session::settings::{ImageMode, Paging};
    let answers = gnome_behind_tmux();
    let (_, _, found) = detect_with_tmux(
        Mode::Auto,
        &in_tmux(),
        Passthrough::Detect,
        true,
        (&answers, "VTE(8400)|on|1|hyperlinks|VTE(8400)|4|20|on|top"),
    );
    let caps = &found.caps;
    assert_eq!(caps.graphics.name(), "blocks");
    assert!(caps.carrier.wraps_graphics);
    assert!(!caps.sixel_through_carrier());
    assert!(!caps.places_bands());
    // Paging is left as it is: nothing is placed after a frame.
    for paging in [Paging::Auto, Paging::Always, Paging::Never] {
        let paged = for_placed_sixel(paging, Route::One, caps, ImageMode::Auto, true);
        assert_eq!(paged, paging);
    }
}

#[test]
fn doctor_says_blocks_were_chosen_and_why_the_set_is_what_it_is() {
    let env = truecolor_env("xterm-256color");
    let report = doctor_report(&auto_detected(GNOME_TERMINAL, &env), &env);
    assert!(
        report.contains("| Blocks chosen | automatically: no image protocol draws here |"),
        "{report}"
    );
    assert!(
        report.contains(
            "| Block characters | half blocks, quadrants, eighths, sextants, wedges, octants |"
        ),
        "{report}"
    );
    assert!(report.contains("| Block colours | 24-bit |"), "{report}");
    assert!(
        report.contains("| Block characters, why | `VTE(8400)`: The octants (Unicode 16)"),
        "{report}"
    );
    // Alacritty stops before the wedges, which run over the cell, and its
    // name comes from the environment.
    let env = truecolor_env("alacritty");
    let report = doctor_report(&auto_detected(ALACRITTY, &env), &env);
    assert!(
        report.contains("| Block characters | half blocks, quadrants, eighths, sextants |"),
        "{report}"
    );
    assert!(
        report.contains("| Block characters, why | `Alacritty`: The wedges are drawn"),
        "{report}"
    );
    // A terminal that told no name has the safe set, and the reason says so.
    let env = Environment::default();
    let report = doctor_report(&auto_detected(UNKNOWN, &env), &env);
    assert!(
        report.contains("| Block characters | half blocks, quadrants |"),
        "{report}"
    );
    assert!(
        report.contains(
            "| Block characters, why | the terminal told no name: Half blocks and quadrants"
        ),
        "{report}"
    );
    // `--mode blocks` says it was asked for.
    let forced = detect(
        Mode::Blocks,
        None,
        &env,
        Passthrough::Detect,
        Some(XTERM_WINDOW),
        true,
        |_, _| Some(UNKNOWN.as_bytes().to_vec()),
        NO_TMUX,
        None,
    );
    let report = doctor_report_of(&forced, &env, Some(Mode::Blocks));
    assert!(
        report.contains("| Blocks chosen | by `--mode blocks` |"),
        "{report}"
    );
}
