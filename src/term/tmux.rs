//! Running `tmux` and reading what it reports about the pane kiri runs in, its
//! place on the screen among it: the platform side of running inside tmux.
//! The wrapping of graphics sequences for tmux is in `src/present/tmux.rs`,
//! with the `Pane` type.
//!
//! `run` runs `tmux`, `in_tmux` tells whether kiri runs inside it, and
//! `run_id` reads the process id, the clock and the OS's random seed.
//! `prepare` reads the environment, asks tmux about the pane and turns its
//! answer into a `Pane`; `place` asks a running pager's questions about the
//! pane, and `ask_place` may limit the time that takes. `Hooks` are the tmux
//! hooks that signal kiri when the pane may have moved.

use std::process::{Command, ExitStatus, Stdio};
use std::time::Duration;

use crate::child;
use crate::config::Environment;
use crate::present::tmux::Pane;
use crate::typeset::caps::{PanePlace, PaneView};

/// Runs `tmux` with the arguments: its output, trimmed, when it succeeds,
/// and `None` when it fails or cannot run.
pub type Run<'a> = &'a dyn Fn(&[&str]) -> Option<String>;

/// How long tmux may take to answer a running pager, which stands still
/// meanwhile: an answer takes 3 to 5 ms, so this leaves room for a busy
/// machine, and one that comes later is no answer.
const ANSWER: Duration = Duration::from_millis(300);

/// [`run`] for a pager that is on: waits at most [`ANSWER`] for a tmux that
/// hangs.
fn run_soon(args: &[&str]) -> Option<String> {
    answer_within(Command::new("tmux").args(args), ANSWER)
}

/// What `command` writes on standard output, trimmed, when it succeeds
/// within `limit`; it is ended when it takes longer.
fn answer_within(command: &mut Command, limit: Duration) -> Option<String> {
    use std::os::unix::process::CommandExt;

    let child = (command.stdin(Stdio::null()))
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()
        .ok()?;
    let (ended, out) = child::output(child, limit, Duration::ZERO).ok()?;
    answer_of(ended.status, out)
}

/// What a program that ended with `status` wrote, `out`, trimmed, when it
/// succeeded.
fn answer_of(status: ExitStatus, out: Vec<u8>) -> Option<String> {
    let text = String::from_utf8(out).ok()?;
    status.success().then(|| text.trim().to_owned())
}

/// Runs the `tmux` on `PATH`, as [`Run`] says.
pub fn run(args: &[&str]) -> Option<String> {
    let out = Command::new("tmux")
        .args(args)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    answer_of(out.status, out.stdout)
}

/// Something unique to this run of kiri, to mix into its image ids: every
/// pane of a kitty window shares kitty's images, and kiri runs in other
/// panes, also in other containers, whose process ids may be the same.
/// Print mode also starts its piece numbers from it (`Sending::print_start`),
/// on every run, tmux or not, so that two runs do not place one image under
/// the same number.
pub fn run_id() -> u64 {
    use std::hash::{BuildHasher, Hasher};
    // Each `RandomState` has keys of its own, random for each process.
    let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
    hasher.write_u32(std::process::id());
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    hasher.write_u128(now.map_or(0, |now| now.as_nanos()));
    hasher.finish()
}

/// Whether kiri runs inside tmux: `TMUX` set and not empty.
pub fn in_tmux(env: &Environment) -> bool {
    env.tmux.as_ref().is_some_and(|value| !value.is_empty())
}

/// What tmux is asked of the pane in a running pager: the pane's top and left
/// on the window and the status line, which tmux draws above the panes when
/// `status-position` is `top`; whether the window is zoomed and whether the
/// pane is the active one; how many clients show the window; how many
/// modes, such as copy mode, are on top of the pane; and the pixels of a cell
/// of the client's terminal, which are 0 when tmux does not know them and
/// empty without a client.
const PLACE: &str = "#{pane_top}|#{pane_left}|#{status}|#{status-position}\
                     |#{window_zoomed_flag}|#{pane_active}\
                     |#{window_active_clients}|#{pane_in_mode}\
                     |#{client_cell_width}|#{client_cell_height}";

/// The pane's place from the first four fields of [`PLACE`]: its row is
/// `pane_top` plus the status lines above it, plus 1, and its column
/// `pane_left` plus 1. `status` is `off`, `on`, or 2 to 5 lines. `pane_top`
/// already counts `pane-border-status top` and a zoomed pane. `None` when
/// a field is missing or not understood.
fn parse_place<'a>(mut fields: impl Iterator<Item = &'a str>) -> Option<PanePlace> {
    let top: u16 = fields.next()?.parse().ok()?;
    let left: u16 = fields.next()?.parse().ok()?;
    let lines: u16 = match fields.next()? {
        "off" => 0,
        "on" => 1,
        count => count.parse().ok().filter(|count| (2..=5).contains(count))?,
    };
    let above = match fields.next()? {
        "top" => lines,
        "bottom" => 0,
        _ => return None,
    };
    Some(PanePlace {
        row: top.checked_add(above)?.checked_add(1)?,
        column: left.checked_add(1)?,
    })
}

/// What tmux says of the pane now, `None` without `TMUX_PANE`, as in a
/// popup (`display-message` would answer for the pane beneath it), or when
/// tmux does not answer. A place that is not understood leaves the rest of
/// the answer as it is.
pub fn place(env: &Environment, run: Run) -> Option<PaneView> {
    let pane = env.tmux_pane.as_deref()?.to_str()?;
    let answer = run(&["display-message", "-p", "-t", pane, PLACE])?;
    let fields: Vec<&str> = answer.split('|').collect();
    let field = |at: usize| fields.get(at).copied();
    // A flag in a format is 1 or 0.
    let (zoomed, active) = (field(4) == Some("1"), field(5));
    let clients = field(6).and_then(|count| count.parse::<u32>().ok());
    let pixels = |at| field(at)?.parse::<u16>().ok().filter(|&pixels| pixels > 0);
    Some(PaneView {
        place: parse_place(fields.iter().copied()),
        // Behind a zoomed pane: the window is zoomed and kiri's pane is not
        // the one.
        hidden: zoomed && active == Some("0"),
        active: active == Some("1")
            && clients.is_some_and(|clients| clients > 0)
            && field(7) == Some("0"),
        cells: pixels(8).zip(pixels(9)),
    })
}

/// [`place`] of the tmux kiri runs in, which with `soon` is waited for as
/// [`run_soon`] says.
pub fn ask_place(env: &Environment, soon: bool) -> Option<PaneView> {
    place(env, if soon { &run_soon } else { &run })
}

/// Asks tmux through `run` for the outer terminal, the pane's
/// `allow-passthrough`, `focus-events` and whether tmux passes links, and
/// turns `allow-passthrough` on when it is `off`, as
/// `kitten icat` does; `on` and `all` stay as they are. The pane is
/// `TMUX_PANE`, or tmux's current one without it, and in the same question
/// for the pane's place (as [`place`] asks it alone), which it takes only
/// with `TMUX_PANE`.
pub fn prepare(env: &Environment, run: Run) -> Pane {
    let pane = env.tmux_pane.as_deref().and_then(|pane| pane.to_str());
    let target: &[&str] = match pane {
        Some(pane) => &["-t", pane],
        None => &[],
    };
    let ask = "#{client_termtype}|#{allow-passthrough}|#{focus-events}\
               |#{client_termfeatures}|#{client_termname}|#{pane_top}|#{pane_left}\
               |#{status}|#{status-position}";
    let answer = run(&[&["display-message", "-p"], target, &[ask]].concat());
    let known = |field: &str| (!field.is_empty()).then(|| field.to_owned());
    let mut fields = answer.as_deref().map(|answer| answer.splitn(9, '|'));
    let mut next = || fields.as_mut().and_then(Iterator::next);
    let (client, passthrough) = match (next(), next()) {
        (Some(client), Some(passthrough)) => (known(client), known(passthrough)),
        _ => (None, None),
    };
    // A flag in a format is 1 or 0.
    let focus_events = match next() {
        Some("1" | "on") => Some(true),
        Some("0" | "off") => Some(false),
        _ => None,
    };
    // The features are a list such as `bpaste,clipboard,hyperlinks,focus`.
    let features = next().and_then(known);
    let has = |name: &str| {
        features
            .as_deref()
            .map(|features| features.split(',').any(|feature| feature == name))
    };
    let hyperlinks = has("hyperlinks");
    let rgb = has("RGB");
    let term_name = next().and_then(known);
    // A popup has no `TMUX_PANE`, and the answer is then the pane's beneath
    // it: no place.
    let place = match pane {
        Some(_) => fields.as_mut().and_then(parse_place),
        None => None,
    };
    let turned_on = passthrough.as_deref() == Some("off")
        && run(&[&["set-option", "-p"], target, &["allow-passthrough", "on"]].concat()).is_some();
    Pane {
        client,
        passthrough,
        turned_on,
        focus_events,
        hyperlinks,
        rgb,
        term_name,
        place,
    }
}
/// The first index of the array hooks kiri sets, so that a user's own hooks
/// at low indexes stay, and the pane's number is added to it, so that two
/// kiri in one window set hooks of their own.
const HOOK_BASE: u32 = 9000;

/// A way to run `tmux` that the hooks keep to take themselves away.
pub type RunBox = Box<dyn Fn(&[&str]) -> Option<String>>;

/// The hooks that tell a kiri behind tmux with sixel, by `SIGUSR1`, that its
/// pane may have moved or that its pictures were erased: `pane-mode-changed`
/// on the pane when it is back to no mode (copy mode and choose-tree erase
/// the pictures), and `window-layout-changed` and `window-pane-changed` on
/// its window (a swap, a move, a join, a break and a rotation). They are
/// array elements of their own, taken away again when this is dropped, from
/// the window they were set on, which the pane may have left.
///
/// A hook runs `kill -USR1` only for a process that `ps` names as it names
/// kiri's own (`ps -p <pid> -o comm=`, asked when the hooks are set), so
/// that one left behind by a kiri that was killed does not signal another
/// process that got its id, and a renamed binary or a path as macOS gives it
/// still matches. Not tried on macOS.
pub struct Hooks {
    run: RunBox,
    pane: String,
    /// The window the hooks were set on, by id: the pane may be in another
    /// window when they are taken away.
    window: String,
    index: u32,
}

/// The name `ps` gives the process `pid`: the command's name on Linux, its
/// path on macOS.
fn own_name(pid: u32) -> Option<String> {
    let out = Command::new("ps")
        .args(["-p", &pid.to_string(), "-o", "comm="])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()
        .filter(|out| out.status.success())?;
    Some(String::from_utf8(out.stdout).ok()?.trim().to_owned())
}

impl Hooks {
    /// Sets the hooks for this process, running the `tmux` on `PATH`.
    pub fn for_this_process(env: &Environment) -> Option<Self> {
        let pid = std::process::id();
        Self::set(env, pid, &own_name(pid)?, Box::new(run))
    }

    /// Sets the hooks for the process `pid`, in the pane `TMUX_PANE`; `None`
    /// without one, as in a popup, when `comm` is empty or has a character
    /// outside letters, digits and `._+-/` (the hook's quoting could not
    /// hold it), or when tmux refuses them.
    pub fn set(env: &Environment, pid: u32, comm: &str, run: RunBox) -> Option<Self> {
        // The name goes into a command inside two kinds of quotes: one that
        // would break them sets no hook.
        let plain = |c: char| c.is_ascii_alphanumeric() || "._+-/".contains(c);
        if comm.is_empty() || !comm.chars().all(plain) {
            return None;
        }
        let pane = env.tmux_pane.as_deref()?.to_str()?.to_owned();
        let number: u32 = pane.strip_prefix('%')?.parse().ok()?;
        let window = run(&["display-message", "-p", "-t", &pane, "#{window_id}"])
            .filter(|id| id.starts_with('@'))?;
        let hooks = Self {
            run,
            pane,
            window,
            index: HOOK_BASE.checked_add(number)?,
        };
        let signal = format!(
            "run-shell -b \"ps -p {pid} -o comm= | grep -qxF -e {comm} && kill -USR1 {pid}\""
        );
        let idle = format!("if-shell -F \"#{{==:#{{pane_mode}},}}\" '{signal}'");
        let name = |hook: &str| format!("{hook}[{}]", hooks.index);
        let (mode, layout, changed) = (
            name("pane-mode-changed"),
            name("window-layout-changed"),
            name("window-pane-changed"),
        );
        let pane = hooks.pane.as_str();
        let window = hooks.window.as_str();
        let args = [
            ["set-hook", "-p", "-t", pane, mode.as_str(), idle.as_str()],
            [
                "set-hook",
                "-w",
                "-t",
                window,
                layout.as_str(),
                signal.as_str(),
            ],
            [
                "set-hook",
                "-w",
                "-t",
                window,
                changed.as_str(),
                signal.as_str(),
            ],
        ]
        .join(&";");
        // Dropped when tmux refuses any, which takes back what was set.
        (hooks.run)(&args).map(|_| hooks)
    }
}

impl Drop for Hooks {
    fn drop(&mut self) {
        let name = |hook: &str| format!("{hook}[{}]", self.index);
        let (mode, layout, changed) = (
            name("pane-mode-changed"),
            name("window-layout-changed"),
            name("window-pane-changed"),
        );
        let pane = self.pane.as_str();
        // One call each: a failing one, such as for a pane that has gone,
        // would end the rest of a list.
        let window = self.window.as_str();
        for (flag, target, hook) in [
            ("-pu", pane, mode),
            ("-wu", window, layout),
            ("-wu", window, changed),
        ] {
            (self.run)(&["set-hook", flag, "-t", target, &hook]);
        }
    }
}

#[cfg(test)]
mod tests;
