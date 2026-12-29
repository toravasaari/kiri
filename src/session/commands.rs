//! The pager's commands as data: each has its topic, its keys, its text in
//! the help panel and the action it sends. A new key is one entry in
//! [`COMMANDS`] and the pager's answer to its action; the help panel and
//! the lookup of keys read the same table.
//!
//! The pieces are `Action`, `COMMANDS` (topic, keys, help text, action and the
//! settings that change it), `action`, and `hint`, the key the status line
//! shows for an action. It reads `Key` from `src/present/keys.rs`.

use crate::present::keys::Key;
use crate::session::bands::Step;
use crate::session::view::Motion;

/// What a command is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Topic {
    Moving,
    Searching,
    /// Moving between files, which only several files have.
    Files,
    Links,
    /// The contents bar beside the document.
    Contents,
    View,
    Help,
}

/// Where a zoom key takes the zoom.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ZoomTo {
    /// The next step larger.
    Larger,
    /// The next step smaller.
    Smaller,
    /// 100 %.
    Normal,
}

/// What a key asks the pager to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Action {
    Move(Motion),
    /// Goes down a line, or follows the link selected on the screen: a
    /// jump to the place it names, or its address copied.
    Enter,
    /// Goes to line `n` of the file, or to page `n` of a PDF, counted from 1,
    /// as typed after a colon.
    GoTo(usize),
    /// Opens the search prompt.
    Search,
    /// Moves to the next match of the last search.
    Next,
    /// Moves to the previous match of the last search.
    Previous,
    /// Closes what is open, the innermost first: the help, the prompt,
    /// the colon, and at last the search's marks and the selected link.
    Dismiss,
    /// Moves to the start of the next file.
    NextFile,
    /// Moves to the start of the file the view is in, or of the one
    /// before when the view is there already.
    PreviousFile,
    /// Reads the document again.
    Reload,
    /// Opens the file the view is on in the reader's editor, at the line of
    /// the top of the view, or says why it cannot.
    Edit,
    /// Stops kiri, as Ctrl+Z stops a program; the shell brings it back.
    Suspend,
    /// Draws the screen again, with every image on it sent again.
    Redraw,
    /// Follows the document, from off to on to auto and back to off.
    Follow,
    /// Turns reading mode on or off.
    Reading,
    /// Shows the contents bar, or hides it.
    ToggleContents,
    /// Gives the focus to the contents bar, and shows it first when it
    /// is hidden.
    FocusContents,
    /// Gives the focus back to the document.
    FocusDocument,
    /// A key of the contents bar while it has the focus, which the bar
    /// answers itself (`sidebar::BarKey`): the help lists them, and no key
    /// of the table sends it.
    Bar,
    /// Scrolls a wide block sideways, a little or by most of its width.
    Sideways(Step),
    /// Copies the selected stop: the text of a code block, or the address of
    /// a link as written. With nothing selected on the screen, the first code
    /// block on it. The status line shows when there is nothing to copy.
    Copy,
    /// Selects the next or the previous link on the screen.
    SelectLink {
        back: bool,
    },
    /// Goes back to where the reader was before the last jump.
    Back,
    /// Opens again the file that going back left, where it was left.
    Forward,
    /// Pauses the animation selected, or the ones playing on the screen,
    /// or plays them again.
    Pause,
    /// Switches wide blocks between wrapping and scrolling.
    Wide,
    /// Fits the columns of a long table to all its rows, which the pager
    /// lays out a stretch at a time with the widths of the first.
    Widths,
    /// Starts headings on whole rows in reading mode, or stops.
    Snap,
    /// Zooms once so that a page of a PDF fills the window.
    FitPage,
    /// Makes reading mode's text and pictures, or the pages of a PDF, one step
    /// larger, or smaller, or 100 % again.
    Zoom(ZoomTo),
    /// Turns the page's background colour on or off.
    Background,
    /// Changes how the links of a PDF are marked, for this run: off, the
    /// frames the PDF asks for, or a thin frame on every link.
    PdfLinks,
    Help,
    Quit,
    /// The left button pressed at column `column` of row `row` of the
    /// window, counted from 1.
    Click {
        column: u16,
        row: u16,
    },
    /// A notch of the wheel, down or up, at `column` and `row`, with `ctrl`
    /// whether Ctrl was held: the document's [`Motion`] unless the pointer
    /// is over another area, and in reading mode, with Ctrl, a zoom step.
    Scroll {
        down: bool,
        ctrl: bool,
        column: u16,
        row: u16,
    },
    /// A notch of the sideways wheel, to the right or the left, or of
    /// the wheel with Shift, down or up, at `column` and `row`.
    Wheel {
        right: bool,
        shift: bool,
        column: u16,
        row: u16,
    },
}

impl Action {
    /// Whether the action comes from the mouse, which does nothing while
    /// the help or the prompt is open.
    pub fn is_pointer(self) -> bool {
        matches!(
            self,
            Action::Click { .. } | Action::Scroll { .. } | Action::Wheel { .. }
        )
    }

    /// Whether the action moves between files, which a lone document has
    /// none of.
    pub fn is_file_move(self) -> bool {
        matches!(self, Action::NextFile | Action::PreviousFile)
    }
}

/// One command: the keys that send an action, and how the help panel
/// lists them.
#[derive(Debug)]
pub struct Command {
    pub topic: Topic,
    pub keys: &'static [Key],
    /// The keys most people use, shortest first. Empty for a command that
    /// the help panel lists in the row of the one before it, or not at
    /// all.
    pub names: &'static str,
    /// What the keys do.
    pub what: &'static str,
    pub(crate) action: Action,
    /// The settings, by their key in the configuration file, that change
    /// what the command does. Nothing reads them yet: the menu will, to
    /// show a command's settings beside it.
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "read by the menu, not yet built")
    )]
    pub settings: &'static [&'static str],
}

impl Command {
    /// A command that the help panel lists as `names`, `what`.
    const fn new(
        topic: Topic,
        keys: &'static [Key],
        names: &'static str,
        what: &'static str,
        action: Action,
    ) -> Self {
        Command {
            topic,
            keys,
            names,
            what,
            action,
            settings: &[],
        }
    }

    /// More keys for the command above, which its row of the help panel
    /// already names, as the other direction of a pair.
    const fn also(topic: Topic, keys: &'static [Key], action: Action) -> Self {
        Self::new(topic, keys, "", "", action)
    }

    const fn setting(self, settings: &'static [&'static str]) -> Self {
        Command { settings, ..self }
    }

    /// Whether the help panel has a row for the command.
    pub fn listed(&self) -> bool {
        !self.names.is_empty()
    }
}

/// The key that starts a command, as in `less`: the key after it is the
/// command's, as [`Key::Command`].
pub const COMMAND: Key = Key::Char(':');

/// How many lines a notch of the mouse wheel moves.
pub const WHEEL: usize = 3;

/// Every command the pager knows, in the order the help lists them.
pub const COMMANDS: &[Command] = {
    use Action::{
        Back, Background, Bar, Copy, Edit, Enter, FitPage, FocusContents, FocusDocument, Follow,
        Forward, GoTo, Help, Move, Next, NextFile, Pause, PdfLinks, Previous, PreviousFile, Quit,
        Reading, Redraw, Reload, Search, SelectLink, Sideways, Snap, Suspend, ToggleContents, Wide,
        Widths, Zoom,
    };
    use Key::{Char, Ctrl};
    use Motion::*;
    use Topic::{Contents, Files, Help as HelpTopic, Links, Moving, Searching, View};
    &[
        Command::new(
            Moving,
            &[Char('j'), Char('e'), Ctrl('e'), Ctrl('n'), Key::Down],
            "j ↓ Enter",
            "down a line",
            Move(Down(1)),
        ),
        Command::also(Moving, &[Key::Enter], Enter),
        Command::new(
            Moving,
            &[
                Char('k'),
                Char('y'),
                Ctrl('y'),
                Ctrl('p'),
                Ctrl('k'),
                Key::Up,
            ],
            "k ↑",
            "up a line",
            Move(Up(1)),
        ),
        Command::new(
            Moving,
            &[Char(' '), Char('f'), Ctrl('f'), Ctrl('v')],
            "Space f",
            "down a page",
            Move(TurnDown),
        ),
        Command::new(
            Moving,
            &[Char('b'), Ctrl('b')],
            "b",
            "up a page",
            Move(TurnUp),
        ),
        Command::new(
            Moving,
            &[Key::PageDown],
            "PgDn",
            "down a window",
            Move(PageDown),
        ),
        Command::new(Moving, &[Key::PageUp], "PgUp", "up a window", Move(PageUp)),
        Command::new(
            Moving,
            &[Char('d'), Ctrl('d')],
            "d",
            "down half a page",
            Move(HalfPageDown),
        ),
        Command::new(
            Moving,
            &[Char('u'), Ctrl('u')],
            "u",
            "up half a page",
            Move(HalfPageUp),
        ),
        Command::new(
            Moving,
            &[Char('g'), Char('<'), Key::Home],
            "g Home",
            "top",
            Move(Start),
        ),
        Command::new(
            Moving,
            &[Char('G'), Char('>'), Key::End],
            "G End",
            "bottom",
            Move(End),
        ),
        Command::also(Moving, &[Key::WheelUp], Move(Up(WHEEL))).setting(&["mouse"]),
        Command::also(Moving, &[Key::WheelDown], Move(Down(WHEEL))).setting(&["mouse"]),
        // The number is typed after the colon; the key of Enter sends it, so
        // the row has no key of its own, as Ctrl+wheel has none.
        Command::new(
            Moving,
            &[],
            ":12 Enter",
            "go to line 12, PDF: page 12",
            GoTo(0),
        ),
        Command::new(
            Files,
            &[Key::Command('n'), Key::ShiftPageDown],
            ":n Shift+PgDn",
            "next file",
            NextFile,
        ),
        Command::new(
            Files,
            &[Key::Command('p'), Key::ShiftPageUp],
            ":p Shift+PgUp",
            "previous file",
            PreviousFile,
        ),
        Command::new(Searching, &[Char('/')], "/", "search", Search).setting(&["search_case"]),
        Command::new(Searching, &[Char('n')], "n", "next match", Next).setting(&["search_case"]),
        Command::new(Searching, &[Char('N')], "N", "previous match", Previous)
            .setting(&["search_case"]),
        Command::new(
            Searching,
            &[Key::Escape],
            "Esc",
            "clear selection, search, pill",
            Action::Dismiss,
        ),
        Command::new(
            Contents,
            &[Char('T')],
            "T",
            "show or hide; toc at start",
            ToggleContents,
        ),
        Command::new(
            Contents,
            &[Char('t')],
            "t",
            "go to it; toc_preview scrolls",
            FocusContents,
        ),
        Command::new(
            Contents,
            &[Char('0')],
            "0",
            "back to the document",
            FocusDocument,
        ),
        Command::new(Contents, &[], "j k ↓ ↑", "move the selection", Bar),
        Command::new(Contents, &[], "h l ← →", "fold, open; ← goes up", Bar),
        Command::new(Contents, &[], "g G Home End", "first, last heading", Bar),
        Command::new(Contents, &[], "PgUp PgDn", "a page up, down", Bar),
        Command::new(Contents, &[], "Enter", "go to the heading", Bar),
        Command::new(Contents, &[], "wheel", "scrolls the list", Bar),
        Command::new(Contents, &[], "click", "heading: go there; ▾: fold", Bar),
        Command::new(Contents, &[], "drag", "the border sets the width", Bar),
        Command::new(
            Contents,
            &[],
            "scroll bar",
            "click: page; drag: scroll",
            Bar,
        ),
        Command::new(View, &[Char('p')], "p", "start or stop an animation", Pause)
            .setting(&["animation_plays"]),
        Command::new(View, &[Char('r')], "r", "reload the file", Reload),
        Command::new(
            View,
            &[Char('E')],
            "E",
            "open in editor, at this line",
            Edit,
        ),
        Command::new(View, &[Ctrl('l')], "Ctrl+L", "redraw the screen", Redraw),
        Command::new(
            View,
            &[Ctrl('z')],
            "Ctrl+Z",
            "stop kiri: fg brings it back",
            Suspend,
        ),
        Command::new(View, &[Char('F')], "F", "follow: on, auto, off", Follow)
            .setting(&["follow", "follow_jump"]),
        Command::new(View, &[Char('M')], "M", "reading mode: on, off", Reading),
        Command::new(
            View,
            &[Key::Left],
            "← →",
            "scroll a wide block",
            Sideways(Step::Left),
        ),
        Command::also(View, &[Key::Right], Sideways(Step::Right)),
        Command::new(
            View,
            &[Char('H')],
            "H L",
            "scroll it by its width",
            Sideways(Step::PageLeft),
        ),
        Command::also(View, &[Char('L')], Sideways(Step::PageRight)),
        Command::new(
            Links,
            &[Ctrl('i')],
            "Tab Shift+Tab",
            "select link, animation, code",
            SelectLink { back: false },
        ),
        Command::also(Links, &[Key::BackTab], SelectLink { back: true }),
        Command::new(
            Links,
            &[Char('A')],
            "A",
            "PDF links: off, document, all",
            PdfLinks,
        )
        .setting(&["pdf.links"]),
        Command::new(
            Links,
            &[Key::Backspace, Key::AltLeft, Key::MouseBack],
            "Backspace Alt+←",
            "go back",
            Back,
        ),
        Command::new(
            Links,
            &[Key::AltRight, Key::MouseForward],
            "Alt+→",
            "go forward",
            Forward,
        ),
        Command::new(
            Links,
            &[Char('c')],
            "c",
            "copy the selected; code first",
            Copy,
        ),
        Command::new(View, &[Char('W')], "W", "wide blocks: wrap, scroll", Wide),
        Command::new(
            View,
            &[Char('z')],
            "z Z",
            "reading, PDF: larger, smaller",
            Zoom(ZoomTo::Larger),
        )
        .setting(&["zoom"]),
        Command::also(View, &[Char('Z')], Zoom(ZoomTo::Smaller)),
        // No key to look up: `z` stays the hint for the zoom.
        Command::new(
            View,
            &[],
            "Ctrl+wheel",
            "reading, PDF: larger, smaller",
            Zoom(ZoomTo::Larger),
        )
        .setting(&["mouse"]),
        Command::new(View, &[Char('v')], "v", "PDF: zoom to fit a page", FitPage),
        Command::new(
            View,
            &[Char('V')],
            "V",
            "reading, PDF: 100 %",
            Zoom(ZoomTo::Normal),
        ),
        Command::new(
            View,
            &[Key::Command('s')],
            ":s",
            "headings on rows: on, off",
            Snap,
        )
        .setting(&["snap_to_rows"]),
        Command::new(
            View,
            &[Key::Command('w')],
            ":w",
            "long tables: fit all rows",
            Widths,
        ),
        Command::new(View, &[Char('B')], "B", "background: on, off", Background),
        Command::new(HelpTopic, &[Char('?'), Char('h')], "? h", "this help", Help),
        Command::new(
            HelpTopic,
            &[Char('q'), Char('Q'), Ctrl('c')],
            "q",
            "quit",
            Quit,
        ),
    ]
};

/// What `key` does; `None` for a key without a command. A click and the
/// wheels carry where they happened, and the wheel whether Ctrl was held,
/// so they are no entries of [`COMMANDS`]; the table has the wheel's notch
/// as [`Key::WheelUp`] and [`Key::WheelDown`], which [`notch`] gives back.
pub(crate) fn action(key: Key) -> Option<Action> {
    match key {
        Key::Click { column, row } => Some(Action::Click { column, row }),
        Key::Wheel {
            down,
            ctrl,
            column,
            row,
        } => Some(Action::Scroll {
            down,
            ctrl,
            column,
            row,
        }),
        Key::Sideways {
            right,
            shift,
            column,
            row,
        } => Some(Action::Wheel {
            right,
            shift,
            column,
            row,
        }),
        key => (COMMANDS.iter())
            .find(|command| command.keys.contains(&key))
            .map(|command| command.action),
    }
}

/// The notch of the wheel as the table of commands has it, without where
/// it was: `key` itself for any other key.
pub(crate) fn notch(key: Key) -> Key {
    match key {
        Key::Wheel { down: true, .. } => Key::WheelDown,
        Key::Wheel { down: false, .. } => Key::WheelUp,
        key => key,
    }
}

/// The key the status line shows for `action`: the first of the names
/// in the help panel's row for its command.
pub(crate) fn hint(action: Action) -> &'static str {
    (COMMANDS.iter())
        .find(|command| command.action == action && command.listed())
        .and_then(|command| command.names.split(' ').next())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::SETTINGS;

    #[test]
    fn the_status_line_hints_are_the_first_names_of_their_commands() {
        assert_eq!(hint(Action::Help), "?");
        assert_eq!(hint(Action::Quit), "q");
        assert_eq!(hint(Action::Follow), "F");
        assert_eq!(hint(Action::Reading), "M");
        // The row of Ctrl with the wheel has the same action and no key.
        assert_eq!(hint(Action::Zoom(ZoomTo::Larger)), "z");
        assert_eq!(hint(Action::FitPage), "v");
        assert_eq!(hint(Action::Zoom(ZoomTo::Normal)), "V");
    }

    #[test]
    fn a_key_is_in_one_command_only() {
        let mut seen: Vec<Key> = Vec::new();
        for command in COMMANDS {
            for key in command.keys {
                assert!(!seen.contains(key), "{key:?} twice");
                seen.push(*key);
            }
        }
    }

    #[test]
    fn the_settings_a_command_names_are_settings() {
        let keys: Vec<&str> = SETTINGS.iter().filter_map(|entry| entry.key).collect();
        for command in COMMANDS {
            for name in command.settings {
                assert!(keys.contains(name), "{name} of {}", command.names);
            }
        }
    }

    #[test]
    fn the_page_keys_say_that_pgdn_and_pgup_move_a_window_and_space_and_b_turn_a_page() {
        let text = |names: &str| {
            COMMANDS
                .iter()
                .find(|command| command.names == names)
                .map(|command| command.what)
        };
        assert_eq!(text("PgDn"), Some("down a window"));
        assert_eq!(text("PgUp"), Some("up a window"));
        assert_eq!(text("Space f"), Some("down a page"));
        assert_eq!(text("b"), Some("up a page"));
    }

    #[test]
    fn a_listed_command_has_its_text_and_an_unlisted_one_has_none() {
        for command in COMMANDS {
            assert_eq!(command.listed(), !command.what.is_empty(), "{command:?}");
        }
    }

    #[test]
    fn the_mouse_sends_actions_with_where_it_happened() {
        let click = Key::Click { column: 5, row: 3 };
        assert_eq!(action(click), Some(Action::Click { column: 5, row: 3 }));
        let wheel = Key::Sideways {
            right: true,
            shift: false,
            column: 1,
            row: 7,
        };
        assert_eq!(
            action(wheel),
            Some(Action::Wheel {
                right: true,
                shift: false,
                column: 1,
                row: 7
            })
        );
        assert!(action(click).is_some_and(Action::is_pointer));
        assert!(!action(Key::Char('j')).is_some_and(Action::is_pointer));
    }

    #[test]
    fn the_help_lists_ctrl_with_the_wheel_under_the_view_keys() {
        let row = COMMANDS
            .iter()
            .find(|command| command.names == "Ctrl+wheel");
        let row = row.expect("a row for Ctrl with the wheel");
        assert_eq!(row.topic, Topic::View);
        assert!(row.keys.is_empty());
        assert_eq!(row.settings, ["mouse"]);
    }

    #[test]
    fn the_wheel_sends_an_action_with_where_it_turned_and_a_notch_is_the_tables_key() {
        let wheel = Key::Wheel {
            down: true,
            ctrl: false,
            column: 4,
            row: 9,
        };
        assert_eq!(
            action(wheel),
            Some(Action::Scroll {
                down: true,
                ctrl: false,
                column: 4,
                row: 9
            })
        );
        assert!(action(wheel).is_some_and(Action::is_pointer));
        assert_eq!(notch(wheel), Key::WheelDown);
        assert_eq!(action(notch(wheel)), Some(Action::Move(Motion::Down(3))));
        assert_eq!(notch(Key::Char('j')), Key::Char('j'));
    }

    #[test]
    fn keys_move_as_in_less() {
        let moves = |keys: &[Key], motion| {
            for &key in keys {
                assert_eq!(action(key), Some(Action::Move(motion)), "{key:?}");
            }
        };
        let down = [
            Key::Char('j'),
            Key::Char('e'),
            Key::Ctrl('e'),
            Key::Ctrl('n'),
            Key::Down,
        ];
        moves(&down, Motion::Down(1));
        let up = [
            Key::Char('k'),
            Key::Char('y'),
            Key::Ctrl('y'),
            Key::Ctrl('p'),
            Key::Ctrl('k'),
            Key::Up,
        ];
        moves(&up, Motion::Up(1));
        let turn_down = [
            Key::Char(' '),
            Key::Char('f'),
            Key::Ctrl('f'),
            Key::Ctrl('v'),
        ];
        moves(&turn_down, Motion::TurnDown);
        moves(&[Key::Char('b'), Key::Ctrl('b')], Motion::TurnUp);
        moves(&[Key::PageDown], Motion::PageDown);
        moves(&[Key::PageUp], Motion::PageUp);
        moves(&[Key::Char('d'), Key::Ctrl('d')], Motion::HalfPageDown);
        moves(&[Key::Char('u'), Key::Ctrl('u')], Motion::HalfPageUp);
        moves(&[Key::Char('g'), Key::Char('<'), Key::Home], Motion::Start);
        moves(&[Key::Char('G'), Key::Char('>'), Key::End], Motion::End);
    }

    #[test]
    fn question_mark_and_h_open_the_help() {
        for key in [Key::Char('?'), Key::Char('h')] {
            assert_eq!(action(key), Some(Action::Help), "{key:?}");
        }
    }

    #[test]
    fn the_help_names_keys_of_their_own_binding() {
        // The bar's own keys are checked against `BarKey` in `sidebar`.
        let own = |c: &Command| !c.keys.is_empty();
        for (at, command) in (COMMANDS.iter().enumerate()).filter(|(_, c)| c.listed() && own(c)) {
            // The row also holds the keys of the commands after it that
            // have no row of their own.
            let row: Vec<Key> = COMMANDS[at..]
                .iter()
                .enumerate()
                .take_while(|&(i, c)| i == 0 || !c.listed())
                .flat_map(|(_, c)| c.keys.iter().copied())
                .collect();
            for name in command.names.split(' ') {
                let key = match name {
                    "↓" => Key::Down,
                    "↑" => Key::Up,
                    "←" => Key::Left,
                    "Alt+←" => Key::AltLeft,
                    "Alt+→" => Key::AltRight,
                    "→" => Key::Right,
                    "Tab" => Key::Ctrl('i'),
                    "Shift+Tab" => Key::BackTab,
                    "Enter" => Key::Enter,
                    "Backspace" => Key::Backspace,
                    "Esc" => Key::Escape,
                    "Space" => Key::Char(' '),
                    "PgDn" => Key::PageDown,
                    "PgUp" => Key::PageUp,
                    "Home" => Key::Home,
                    "End" => Key::End,
                    ":n" => Key::Command('n'),
                    ":p" => Key::Command('p'),
                    ":s" => Key::Command('s'),
                    ":w" => Key::Command('w'),
                    "Shift+PgDn" => Key::ShiftPageDown,
                    "Shift+PgUp" => Key::ShiftPageUp,
                    "Ctrl+L" => Key::Ctrl('l'),
                    "Ctrl+Z" => Key::Ctrl('z'),
                    name if name.chars().count() == 1 => Key::Char(name.chars().next().unwrap()),
                    name => panic!("unknown key name {name}"),
                };
                assert!(row.contains(&key), "{name} in {}", command.names);
            }
        }
        assert!(
            COMMANDS
                .iter()
                .any(|command| command.action == Action::Help)
        );
        assert!(
            COMMANDS
                .iter()
                .any(|command| command.action == Action::Quit)
        );
    }

    #[test]
    fn enter_and_the_wheel_have_actions_of_their_own() {
        assert_eq!(action(Key::Enter), Some(Action::Enter));
    }

    #[test]
    fn a_slash_searches_and_n_moves_between_matches() {
        assert_eq!(action(Key::Char('/')), Some(Action::Search));
        assert_eq!(action(Key::Char('n')), Some(Action::Next));
        assert_eq!(action(Key::Char('N')), Some(Action::Previous));
        assert_eq!(action(Key::Escape), Some(Action::Dismiss));
    }

    #[test]
    fn colon_n_and_colon_p_move_between_files() {
        assert_eq!(action(Key::Command('n')), Some(Action::NextFile));
        assert_eq!(action(Key::Command('p')), Some(Action::PreviousFile));
        // On its own, p is for animations, not for files.
        assert_eq!(action(Key::Char('p')), Some(Action::Pause));
        assert_eq!(action(COMMAND), None);
        assert_eq!(action(Key::Command('x')), None);
    }

    #[test]
    fn a_sends_the_action_that_marks_the_links_of_a_pdf() {
        assert_eq!(action(Key::Char('A')), Some(Action::PdfLinks));
        assert_eq!(hint(Action::PdfLinks), "A");
    }

    #[test]
    fn colon_s_sends_the_action_for_headings_on_rows() {
        assert_eq!(action(Key::Command('s')), Some(Action::Snap));
    }

    #[test]
    fn shift_page_down_and_shift_page_up_move_between_files() {
        assert_eq!(action(Key::ShiftPageDown), Some(Action::NextFile));
        assert_eq!(action(Key::ShiftPageUp), Some(Action::PreviousFile));
    }

    #[test]
    fn r_reloads_and_capital_f_follows() {
        assert_eq!(action(Key::Char('r')), Some(Action::Reload));
        assert_eq!(action(Key::Char('F')), Some(Action::Follow));
    }

    #[test]
    fn q_and_ctrl_c_quit() {
        for key in [Key::Char('q'), Key::Char('Q'), Key::Ctrl('c')] {
            assert_eq!(action(key), Some(Action::Quit), "{key:?}");
        }
    }

    #[test]
    fn backspace_goes_back() {
        assert_eq!(action(Key::Backspace), Some(Action::Back));
        assert_eq!(hint(Action::Back), "Backspace");
    }

    #[test]
    fn alt_left_and_the_back_button_go_back_and_alt_right_and_the_forward_button_go_forward() {
        for key in [Key::Backspace, Key::AltLeft, Key::MouseBack] {
            assert_eq!(action(key), Some(Action::Back), "{key:?}");
        }
        for key in [Key::AltRight, Key::MouseForward] {
            assert_eq!(action(key), Some(Action::Forward), "{key:?}");
        }
        assert_eq!(hint(Action::Forward), "Alt+→");
    }

    #[test]
    fn other_keys_do_nothing() {
        for key in [Key::Char('x'), Key::Other] {
            assert_eq!(action(key), None, "{key:?}");
        }
    }

    #[test]
    fn capital_e_opens_the_editor_and_ctrl_z_stops_kiri() {
        assert_eq!(action(Key::Char('E')), Some(Action::Edit));
        assert_eq!(action(Key::Ctrl('z')), Some(Action::Suspend));
        assert_eq!(action(Key::Char('e')), Some(Action::Move(Motion::Down(1))));
    }

    #[test]
    fn ctrl_l_redraws_and_the_wheel_moves_three_lines() {
        assert_eq!(action(Key::Ctrl('l')), Some(Action::Redraw));
        assert_eq!(action(Key::WheelDown), Some(Action::Move(Motion::Down(3))));
        assert_eq!(action(Key::WheelUp), Some(Action::Move(Motion::Up(3))));
    }

    #[test]
    fn what_the_terminal_sends_besides_keys_is_no_command() {
        for key in [
            Key::CellSize(10, 24),
            Key::FocusIn,
            Key::FocusOut,
            Key::Mouse,
            Key::Alt('q'),
            Key::Alt('j'),
        ] {
            assert_eq!(action(key), None, "{key:?}");
        }
    }
}
