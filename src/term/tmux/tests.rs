use super::*;

use std::cell::RefCell;

/// The calls a fake tmux got, and what [`prepare`] found, when it
/// answers each call in turn from `answers`.
fn prepared(env: &Environment, answers: &[Option<&str>]) -> (Vec<Vec<String>>, Pane) {
    let calls = RefCell::new(Vec::new());
    let run = |args: &[&str]| {
        let mut calls = calls.borrow_mut();
        calls.push(args.iter().map(|arg| arg.to_string()).collect::<Vec<_>>());
        answers
            .get(calls.len() - 1)
            .copied()
            .flatten()
            .map(str::to_owned)
    };
    let pane = prepare(env, &run);
    (calls.into_inner(), pane)
}

fn pane_three() -> Environment {
    Environment {
        tmux: Some("/tmp/tmux-1000/default,1,0".into()),
        tmux_pane: Some("%3".into()),
        ..Environment::default()
    }
}

const ASK: &str = "#{client_termtype}|#{allow-passthrough}|#{focus-events}\
                       |#{client_termfeatures}|#{client_termname}\
                       |#{pane_top}|#{pane_left}|#{status}|#{status-position}";

#[test]
fn prepare_turns_passthrough_on_when_off() {
    let answers = [
        Some("kitty(0.47.1)|off|1|bpaste,clipboard,focus,title|xterm-kitty|0|0|on|bottom"),
        Some(""),
    ];
    let (calls, pane) = prepared(&pane_three(), &answers);
    assert_eq!(
        calls,
        [
            vec!["display-message", "-p", "-t", "%3", ASK],
            vec!["set-option", "-p", "-t", "%3", "allow-passthrough", "on"],
        ]
    );
    let expected = Pane {
        client: Some("kitty(0.47.1)".into()),
        passthrough: Some("off".into()),
        turned_on: true,
        focus_events: Some(true),
        hyperlinks: Some(false),
        rgb: Some(false),
        term_name: Some("xterm-kitty".into()),
        place: Some(PanePlace { row: 1, column: 1 }),
    };
    assert_eq!(pane, expected);
}

#[test]
fn prepare_tells_when_turning_passthrough_on_fails() {
    let (calls, pane) = prepared(&pane_three(), &[Some("kitty(0.47.1)|off"), None]);
    assert_eq!(calls.len(), 2);
    assert!(!pane.turned_on);
    assert_eq!(pane.passthrough.as_deref(), Some("off"));
}

#[test]
fn prepare_leaves_on_and_all_alone() {
    for value in ["on", "all"] {
        let answer = format!("kitty(0.47.1)|{value}");
        let (calls, pane) = prepared(&pane_three(), &[Some(&answer)]);
        assert_eq!(calls.len(), 1, "{value}");
        assert_eq!(pane.passthrough.as_deref(), Some(value));
        assert!(!pane.turned_on);
    }
}

#[test]
fn prepare_without_tmux_answers_nothing() {
    let (calls, pane) = prepared(&pane_three(), &[None]);
    assert_eq!(calls.len(), 1);
    assert_eq!(pane, Pane::default());
}

#[test]
fn prepare_tells_whether_the_terminal_outside_has_24_bit_colour() {
    for (features, rgb) in [
        ("bpaste,clipboard,RGB,focus,title", Some(true)),
        ("RGB", Some(true)),
        ("bpaste,clipboard,hyperlinks,focus,title", Some(false)),
        // Only the whole name counts.
        ("RGBX,xRGB", Some(false)),
        // Without a client, or in a tmux without the format.
        ("", None),
    ] {
        let answer = format!("kitty(0.47.1)|on|1|{features}|xterm-kitty");
        let (_, pane) = prepared(&pane_three(), &[Some(&answer)]);
        assert_eq!(pane.rgb, rgb, "{features:?}");
    }
    let (_, pane) = prepared(&pane_three(), &[Some("kitty(0.47.1)|on|1")]);
    assert_eq!(pane.rgb, None);
}

#[test]
fn prepare_tells_whether_tmux_passes_links() {
    for (features, links) in [
        ("bpaste,clipboard,hyperlinks,focus,title", Some(true)),
        ("hyperlinks", Some(true)),
        ("bpaste,clipboard,focus,title", Some(false)),
        // Only the whole name counts.
        ("nohyperlinks,hyperlinks2", Some(false)),
        // Without a client, or in a tmux without the format.
        ("", None),
    ] {
        let answer = format!("kitty(0.47.1)|on|1|{features}|xterm-kitty");
        let (_, pane) = prepared(&pane_three(), &[Some(&answer)]);
        assert_eq!(pane.hyperlinks, links, "{features:?}");
        assert_eq!(pane.term_name.as_deref(), Some("xterm-kitty"));
        assert_eq!(pane.focus_events, Some(true));
    }
    // An older answer, or one cut short, tells nothing about links.
    let (_, pane) = prepared(&pane_three(), &[Some("kitty(0.47.1)|on|1")]);
    assert_eq!(pane.hyperlinks, None);
    assert_eq!(pane.term_name, None);
    let (_, pane) = prepared(&pane_three(), &[Some("kitty(0.47.1)|on|1|hyperlinks|")]);
    assert_eq!(pane.hyperlinks, Some(true));
    assert_eq!(pane.term_name, None);
}

#[test]
fn prepare_tells_tmux_s_focus_events() {
    // A flag in a format is 1 or 0; older tmux may say on or off.
    for (value, focus) in [
        ("1", Some(true)),
        ("on", Some(true)),
        ("0", Some(false)),
        ("off", Some(false)),
        ("", None),
    ] {
        let answer = format!("kitty(0.47.1)|on|{value}");
        let (_, pane) = prepared(&pane_three(), &[Some(&answer)]);
        assert_eq!(pane.focus_events, focus, "{value:?}");
        assert_eq!(pane.passthrough.as_deref(), Some("on"));
    }
}

#[test]
fn empty_fields_are_not_known() {
    // Without a client attached, tmux has no client_termtype; an old
    // tmux without the option has no allow-passthrough either.
    let (calls, pane) = prepared(&pane_three(), &[Some("|")]);
    assert_eq!(calls.len(), 1);
    assert_eq!(pane.client, None);
    assert_eq!(pane.passthrough, None);
    let (_, pane) = prepared(&pane_three(), &[Some("|on")]);
    assert_eq!(pane.client, None);
    assert_eq!(pane.passthrough.as_deref(), Some("on"));
}

#[test]
fn an_empty_tmux_is_not_tmux() {
    assert!(in_tmux(&pane_three()));
    let empty = Environment {
        tmux: Some("".into()),
        ..pane_three()
    };
    assert!(!in_tmux(&empty));
    assert!(!in_tmux(&Environment::default()));
}

#[test]
fn without_tmux_pane_no_target_is_given() {
    let env = Environment {
        tmux_pane: None,
        ..pane_three()
    };
    let (calls, pane) = prepared(&env, &[Some("kitty(0.47.1)|off"), Some("")]);
    assert_eq!(
        calls,
        [
            vec!["display-message", "-p", ASK],
            vec!["set-option", "-p", "allow-passthrough", "on"],
        ]
    );
    assert!(pane.turned_on);
}

#[test]
fn a_tmux_that_fails_answers_nothing() {
    // Also when tmux is not on PATH at all.
    assert_eq!(run(&["-S", "/nonexistent/kiri-socket", "info"]), None);
}

const PLACE_ASK: &str = "#{pane_top}|#{pane_left}|#{status}|#{status-position}\
                         |#{window_zoomed_flag}|#{pane_active}\
                         |#{window_active_clients}|#{pane_in_mode}\
                         |#{client_cell_width}|#{client_cell_height}";

/// The answer to `prepare`'s question with the place's four fields.
fn answer_with(place: &str) -> String {
    format!("kitty(0.47.1)|on|1|hyperlinks|xterm-kitty|{place}")
}

#[test]
fn the_place_is_the_panes_first_cell_below_a_status_line_at_the_top() {
    // (answer, row, column)
    for (place, row, column) in [
        // The status line at the bottom or off takes no row at the top.
        ("0|0|on|bottom", 1, 1),
        ("0|0|off|top", 1, 1),
        ("0|0|off|bottom", 1, 1),
        // At the top, a status line pushes the pane down by its lines.
        ("0|0|on|top", 2, 1),
        ("0|0|2|top", 3, 1),
        ("0|0|3|top", 4, 1),
        ("0|0|5|top", 6, 1),
        ("0|0|3|bottom", 1, 1),
        // A pane below and right of others.
        ("12|40|on|top", 14, 41),
        ("12|40|on|bottom", 13, 41),
    ] {
        let (_, pane) = prepared(&pane_three(), &[Some(&answer_with(place))]);
        assert_eq!(pane.place, Some(PanePlace { row, column }), "{place}");
    }
}

#[test]
fn a_popup_has_no_place_as_it_has_no_pane() {
    let popup = Environment {
        tmux: Some("/tmp/tmux-1000/default,1,0".into()),
        tmux_pane: None,
        ..Environment::default()
    };
    let (calls, pane) = prepared(&popup, &[Some(&answer_with("0|0|on|top"))]);
    // The other facts are still asked, of tmux's current pane.
    assert_eq!(calls[0][..2], ["display-message", "-p"]);
    assert_eq!(pane.client.as_deref(), Some("kitty(0.47.1)"));
    assert_eq!(pane.place, None);
}

#[test]
fn an_answer_without_a_place_gives_none() {
    for place in [
        "",
        "|||",
        "x|0|on|top",
        "0|y|on|top",
        "0|0|maybe|top",
        "0|0|on|middle",
        "0|0|on",
        // Status lines are 1 (`on`) or 2 to 5.
        "0|0|1|top",
        "0|0|6|top",
    ] {
        let (_, pane) = prepared(&pane_three(), &[Some(&answer_with(place))]);
        assert_eq!(pane.place, None, "{place:?}");
    }
    // An older answer, cut short.
    let (_, pane) = prepared(
        &pane_three(),
        &[Some("kitty(0.47.1)|on|1|hyperlinks|xterm-kitty")],
    );
    assert_eq!(pane.place, None);
}

#[test]
fn the_place_can_be_asked_again_alone() {
    let calls = RefCell::new(Vec::new());
    let run = |args: &[&str]| {
        calls
            .borrow_mut()
            .push(args.iter().map(|a| a.to_string()).collect::<Vec<_>>());
        Some("4|20|on|top|0|1|1|0||".to_owned())
    };
    assert_eq!(
        place(&pane_three(), &run),
        Some(PanePlace { row: 6, column: 21 }.into())
    );
    assert_eq!(
        calls.into_inner(),
        [vec!["display-message", "-p", "-t", "%3", PLACE_ASK]]
    );
    // Without a pane, a popup, nothing is asked.
    let popup = Environment {
        tmux: Some("x".into()),
        ..Environment::default()
    };
    assert_eq!(place(&popup, &|_| panic!("asked")), None);
    // tmux that fails tells no place.
    assert_eq!(place(&pane_three(), &|_| None), None);
}

#[test]
fn a_pane_is_hidden_when_the_window_is_zoomed_and_it_is_not_the_active_one() {
    let hidden = |answer: &'static str| {
        place(&pane_three(), &|_| Some(answer.to_owned())).map(|view| view.hidden)
    };
    assert_eq!(hidden("4|20|on|top|1|0"), Some(true));
    // Zoomed and kiri's pane is the one: it fills the window.
    assert_eq!(hidden("4|20|on|top|1|1"), Some(false));
    assert_eq!(hidden("4|20|on|top|0|0"), Some(false));
    // An answer without the flags, which tmux always gives, hides nothing.
    assert_eq!(hidden("4|20|on|top"), Some(false));
}

#[test]
fn an_answer_reaches_kiri_when_its_pane_is_active_in_a_window_shown_and_in_no_mode() {
    let active = |answer: &'static str| {
        place(&pane_three(), &|_| Some(answer.to_owned())).map(|view| view.active)
    };
    assert_eq!(active("4|20|on|top|0|1|1|0"), Some(true));
    // Zoomed, and with two clients that show the window.
    assert_eq!(active("4|20|on|top|1|1|2|0"), Some(true));
    for (why, answer) in [
        ("another pane is active", "4|20|on|top|0|0|1|0"),
        ("no client shows the window", "4|20|on|top|0|1|0|0"),
        ("copy mode", "4|20|on|top|0|1|1|1"),
        ("an answer cut short", "4|20|on|top|0|1"),
    ] {
        assert_eq!(active(answer), Some(false), "{why}");
    }
    // A place that is not understood takes nothing from the rest.
    let answer = |_: &[&str]| Some("4|20|maybe|top|0|1|1|0".to_owned());
    let view = place(&pane_three(), &answer).unwrap();
    assert_eq!((view.place, view.active), (None, true));
}

#[test]
fn the_cells_are_those_of_the_client_when_tmux_knows_both_sides() {
    let cells = |answer: &'static str| {
        place(&pane_three(), &|_| Some(answer.to_owned())).and_then(|view| view.cells)
    };
    assert_eq!(cells("4|20|on|top|0|1|1|0|9|18"), Some((9, 18)));
    // Whichever pane is active.
    assert_eq!(cells("4|20|on|top|0|0|1|0|9|18"), Some((9, 18)));
    for (why, answer) in [
        ("the terminal did not tell tmux", "4|20|on|top|0|1|1|0|0|0"),
        ("one side", "4|20|on|top|0|1|1|0|9|0"),
        ("no client", "4|20|on|top|0|1|0|0||"),
        ("an answer cut short", "4|20|on|top|0|1|1|0"),
    ] {
        assert_eq!(cells(answer), None, "{why}");
    }
}

#[test]
fn a_tmux_that_hangs_is_no_answer_once_the_time_is_up() {
    let sh = |script: &str, limit| {
        let mut command = Command::new("sh");
        answer_within(command.args(["-c", script]), limit)
    };
    let long = Duration::from_secs(10);
    assert_eq!(sh("echo ' 1|0 '", long).as_deref(), Some("1|0"));
    assert_eq!(sh("echo 1; exit 1", long), None);
    let start = std::time::Instant::now();
    assert_eq!(sh("echo 1; sleep 60", Duration::from_millis(50)), None);
    assert!(
        start.elapsed() < Duration::from_secs(30),
        "it was not waited for"
    );
}

/// What a fake tmux does with the calls it gets.
#[derive(Clone, Copy)]
enum Tmux {
    /// Answers all, the window as `@7`.
    Works,
    /// Refuses all.
    Refuses,
    /// Tells the window and refuses to set a hook.
    RefusesHooks,
}

/// The calls a fake tmux gets while hooks are set for process 42, which
/// `ps` names `comm`, and then dropped, and whether they were set.
fn hooked_as(env: &Environment, comm: &str, tmux: Tmux) -> (Vec<Vec<String>>, bool) {
    let calls = std::rc::Rc::new(RefCell::new(Vec::new()));
    let seen = std::rc::Rc::clone(&calls);
    let run: RunBox = Box::new(move |args| {
        seen.borrow_mut()
            .push(args.iter().map(|arg| arg.to_string()).collect::<Vec<_>>());
        match (tmux, args[0]) {
            (Tmux::Refuses, _) | (Tmux::RefusesHooks, "set-hook") => None,
            (_, "display-message") => Some("@7".to_owned()),
            _ => Some(String::new()),
        }
    });
    let set = Hooks::set(env, 42, comm, run).is_some();
    let calls = calls.borrow().clone();
    (calls, set)
}

fn hooked(env: &Environment, works: bool) -> (Vec<Vec<String>>, bool) {
    let tmux = if works { Tmux::Works } else { Tmux::Refuses };
    hooked_as(env, "kiri", tmux)
}

#[test]
fn hooks_signal_the_process_from_the_pane_and_its_window_and_go_with_it() {
    let (calls, set) = hooked(&pane_three(), true);
    assert!(set);
    let signal = "run-shell -b \"ps -p 42 -o comm= | grep -qxF -e kiri && kill -USR1 42\"";
    // The pane hook wraps the command in single quotes: none inside.
    assert!(!signal.contains('\''), "{signal}");
    let idle = format!("if-shell -F \"#{{==:#{{pane_mode}},}}\" '{signal}'");
    let expected: Vec<String> = [
        [
            "set-hook",
            "-p",
            "-t",
            "%3",
            "pane-mode-changed[9003]",
            &idle,
        ],
        [
            "set-hook",
            "-w",
            "-t",
            "@7",
            "window-layout-changed[9003]",
            signal,
        ],
        [
            "set-hook",
            "-w",
            "-t",
            "@7",
            "window-pane-changed[9003]",
            signal,
        ],
    ]
    .join(&";")
    .iter()
    .map(|arg| arg.to_string())
    .collect();
    assert_eq!(
        calls[0],
        ["display-message", "-p", "-t", "%3", "#{window_id}"]
    );
    assert_eq!(calls[1], expected);
    // Taken away one by one when dropped, from the window they were set on
    // by its id, though the pane may be in another window by then.
    assert_eq!(
        calls[2..],
        [
            vec!["set-hook", "-pu", "-t", "%3", "pane-mode-changed[9003]"],
            vec!["set-hook", "-wu", "-t", "@7", "window-layout-changed[9003]"],
            vec!["set-hook", "-wu", "-t", "@7", "window-pane-changed[9003]"],
        ]
    );
}

#[test]
fn two_panes_hook_apart_and_a_popup_or_a_refusal_sets_none() {
    let other = Environment {
        tmux_pane: Some("%12".into()),
        ..pane_three()
    };
    let (calls, _) = hooked(&other, true);
    assert!(calls[1].iter().any(|arg| arg == "pane-mode-changed[9012]"));
    // A popup has no pane: nothing is run.
    let popup = Environment {
        tmux_pane: None,
        ..pane_three()
    };
    assert_eq!(hooked(&popup, true), (Vec::new(), false));
    // Not even the window is known: nothing was set, and nothing is taken away.
    let (calls, set) = hooked(&pane_three(), false);
    assert!(!set);
    assert_eq!(calls.len(), 1);
}

#[test]
fn a_refused_hook_takes_back_what_may_have_been_set() {
    let (calls, set) = hooked_as(&pane_three(), "kiri", Tmux::RefusesHooks);
    assert!(!set);
    // The window, the set that was refused, and the three removals.
    assert_eq!(calls.len(), 5, "{calls:?}");
    assert_eq!(
        calls[2..],
        [
            vec!["set-hook", "-pu", "-t", "%3", "pane-mode-changed[9003]"],
            vec!["set-hook", "-wu", "-t", "@7", "window-layout-changed[9003]"],
            vec!["set-hook", "-wu", "-t", "@7", "window-pane-changed[9003]"],
        ]
    );
}

#[test]
fn the_guard_names_the_process_as_ps_does_and_a_name_that_breaks_quoting_sets_none() {
    // A renamed binary, a path as macOS's `ps` gives it, a name that starts
    // with a dash, which `grep` would read as an option without `-e`.
    for comm in ["kiri-test", "/usr/local/bin/kiri", "kiri_2+x.y", "-kiri"] {
        let (calls, set) = hooked_as(&pane_three(), comm, Tmux::Works);
        assert!(set, "{comm}");
        let guard = format!("ps -p 42 -o comm= | grep -qxF -e {comm} && kill -USR1 42");
        assert!(calls[1].iter().any(|arg| arg.contains(&guard)), "{calls:?}");
    }
    // Anything the quoting of the hook's command cannot hold: nothing is run.
    for comm in ["", "a'b", "a\"b", "a b", "a$b", "a;b", "a\\b", "a`b", "a#b"] {
        assert_eq!(
            hooked_as(&pane_three(), comm, Tmux::Works),
            (Vec::new(), false),
            "{comm:?}"
        );
    }
}

#[test]
fn the_name_ps_gives_is_the_test_binarys_own() {
    let name = own_name(std::process::id()).expect("ps names this process");
    let exe = std::env::current_exe().unwrap();
    let file = exe.file_name().unwrap().to_str().unwrap();
    // Linux cuts the name to 15 bytes; macOS gives the path.
    assert!(
        !name.is_empty() && (file.starts_with(&name) || exe.to_str() == Some(&name)),
        "{name:?} is not the name of {exe:?}"
    );
}
