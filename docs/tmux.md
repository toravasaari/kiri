# kiri inside tmux

What is particular to running kiri inside tmux: what kiri needs from tmux,
how pictures get through, how kiri notices that its pane moved or was redrawn,
and what is left for Ctrl+L. The settings are in
[config.md](config.md#passthrough) and the report that shows what kiri found
is `kiri --doctor` ([doctor.md](doctor.md)). How the code does it is in
[architecture.md](architecture.md).

## What kiri needs from tmux

- **`allow-passthrough`** on the pane. With `--passthrough detect`, the default,
  kiri turns it on in its own pane when it is `off`
  ([Passthrough](config.md#passthrough) has the settings), and does not turn it
  off again.
- **`set -g focus-events on`** in tmux.conf. kiri does not set it, as it is an
  option for every pane. With it, a window switch or a popup that closes
  redraws the pictures by itself. Without it, kiri looks for lost pictures at
  the next key you type, and Ctrl+L brings them back at once.
- tmux. 3.6 and 3.8 are the versions that were measured (see "What was
  measured"); others may work. `TMUX` and `TMUX_PANE` must be
  set, as they are in a pane. A popup has `TMUX` but no `TMUX_PANE`.

## Pictures

**kitty and Ghostty.** Pictures go through tmux's passthrough, and the pager
sends again the ones tmux dropped while the pane was hidden. Headings stay one
row high, as tmux cannot pass kitty's text sizing, and a picture that loads in
the background has no moving band below it. tmux also drops output when the
terminal cannot keep up, so after printing a document, and in the pager once
you have rested for 0.3 s, kiri asks kitty whether it holds the pictures and
sends again those it does not ("What kiri asks kitty", below). If kitty does not answer a printed document's check, as when the
pane is not shown, kiri waits half a second and goes on, and asks no more for
the other files it prints, so that `kiri *.md` does not wait for each of
them.

A picture that another one replaces is deleted once tmux has answered where the
cursor is. tmux answers that itself, to the pane that asked, after it has taken
in the new cells. If tmux may have dropped the delete, as in copy mode, it is
written again when kiri's pane is next asked about.

**Sixel (xterm, foot and others).** kiri does not rely on tmux's own sixel
support. It wraps each picture in a passthrough and moves the cursor to its
cell first, and to know the cell it asks tmux where the pane is on the
screen. That works in the pager only:

- The pager opens for every document except standard input, however short
  (`--paging auto` becomes `always`), since printed rows have nowhere to put
  the pictures. `-P` and `--paging never` print the
  pictures in block characters (alt text under `NO_COLOR` or on the Linux
  console), without reading mode. `--no-images` pages as
  it does elsewhere. See [Paging](config.md#paging).
- With no keys to read (`kiri doc.md &`), the document is printed with the
  pictures in block characters. `--images` keeps the blank cells.
- In a popup, which has no place of its own, and where tmux does not report
  the place, the pictures are drawn in block characters.
- A page down of a full window in reading mode, 80 by 24 cells of 10 by 20
  pixels, writes about 39 KB, nearly all of it the tiles of every row again.
  tmux 3.8 redraws each row an update touches, whole (3.7 is not
  measured), so a row's tiles go again whenever any of it is written.

With a tmux built with sixel support kiri still wraps, and accepts tmux's own
sixel answer.

## What kiri asks kitty

tmux types an answer of the terminal into the pane that is active when it
comes, whichever pane asked. An answer about kiri's pictures would then be on
the command line of the shell beside kiri, or in the text of an editor. So the
pager asks kitty or Ghostty only when the answer comes to kiri:

- It asks tmux first, except in a popup of its own, which is no pane that tmux
  could be asked about: there the focus alone decides. kiri's pane must be the active one of a window that a
  client shows, and in no mode, such as copy mode. tmux takes 3 to 5 ms to
  answer, and after 300 ms without an answer kiri takes it for a no.
- A popup or a menu takes the keys, but tmux still calls the pane under it the
  active one. It does report that the pane lost the focus, with `focus-events`
  off too, and kiri then asks nothing until the focus comes back or you type a
  key.
- What could not be asked waits. kiri asks when you are back in its pane: when
  the focus comes back, or at the first key when `focus-events` is off.
- tmux drops a question while its command prompt is open, and nobody answers.
  kiri waits 5 s for an answer and asks three times in all. It starts over when
  you type a key or come back.

The size of a cell in pixels, which a split or a new font may change, comes from
tmux (`client_cell_width` and `client_cell_height`), whichever pane is active.
kitty is asked only when tmux does not know it, by the same rule. tmux does not
for about 50 ms after a new font when the window tells it no pixels, as in the
shell of a container.

Four cases are left:

- The questions of kiri's start, by which it knows the terminal, are asked without
  asking tmux about the pane: started in a pane that is not active, their answers
  are typed into the active one.
- The pane may change between the question and the answer: a few milliseconds,
  or longer when the terminal is slow.
- A printed document (`-P`) asks without asking tmux about the pane.
- With `focus-events` off, a popup opens while another pane is active, and a
  command then makes kiri's pane the active one under it. tmux reports nothing
  of that.

## How kiri notices that the pane moved

tmux erases a sixel picture whenever it repaints the cells it was drawn over,
and does not notify the program. Where it can, kiri notices it through tmux
hooks.

While the pager is open behind tmux with sixel, kiri sets three hooks:
`pane-mode-changed` on its pane (it fires when a mode starts and when it
ends, and kiri signals only when no mode is on top, so when copy mode or
choose-tree ends), and `window-layout-changed` and
`window-pane-changed` on its window. Each is an array element, `[9000]` plus
the pane's number, so several kiri in one window do not replace each other and
your own hooks stay. Each runs `kill -USR1` on kiri. kiri takes the hooks away
when the pager closes, whether it quits, fails, is ended by a signal or
panics. Only a kill that cannot be caught (SIGKILL, the out-of-memory killer)
leaves them behind.

A hook signals a process only when `ps -p <pid> -o comm=` gives the name that
`ps` gave kiri's own process when the hooks were set, so a hook left behind by
a kiri that is gone does not signal a process that got its id. kiri writes
that name into the hook, so a renamed binary or a symlink still matches; a
name with a character that would break the quoting, one outside letters,
digits and `._+-/`, sets no hooks. Not tried on macOS, where `ps` may give a
path; kiri writes it as it is. Each hook costs a shell, `ps` and `grep` when
it runs. kiri ignores SIGUSR1 from the start of every run, so a stray signal
ends nothing, and uses it as the word "look again" only in the pager.

A signal makes the pager do what Ctrl+L does: it forgets which pictures are
on the screen, asks tmux for the pane's place once, and draws the page whole
there. It does this at every signal, as tmux repaints the pane at some of them
without moving it, and what tmux repainted cannot be read from outside.

| What happens | Noticed | Why |
|---|---|---|
| `swap-pane`, `rotate-window` (also `prefix {` and `}`) | yes | the window's layout or active pane changes |
| a split, a resize, a pane killed beside kiri's | yes | layout change; a resize reaches kiri as a size change too |
| copy mode or choose-tree ends | yes | `pane-mode-changed` fires at the start as well, and the hook sends no signal while a mode is on top, as entering needs no redraw |
| a neighbour zoomed or unzoomed | yes | layout change; see below |
| `select-pane` in kiri's window | yes, and redraws | the active pane changed; tmux 3.6 repaints only borders unless pane styles are set, so this redraw is wasted there. The cost is one more redraw |
| `break-pane`, `join-pane`, `move-pane` of kiri's pane to another window | by the old window's hook or by the resize | the hooks stay on the window kiri started in |
| a swap or rotation in the window kiri was moved to | no | hooks are not set again there; Ctrl+L |
| `refresh-client`, any `set-option` | no | tmux 3.6 and 3.8 repaint and fire no hook; Ctrl+L |
| `display-panes` | tmux 3.8: yes, twice; tmux 3.6: no | 3.8 repaints and fires `window-layout-changed`; 3.6 repaints and fires nothing. `display-message` is not measured |
| a `status-position` change | no | Ctrl+L |
| a window switch or a popup that closes | by focus events, if they are on | `focus-events` |

**Zoom.** When another pane is zoomed, kiri's pane is hidden, and tmux passes
a picture from a hidden pane to the client on top of the zoomed one when
`allow-passthrough` is `all`. So kiri asks tmux whether the window is zoomed and
its own pane is not the active one, and when it is, forgets its pictures and
draws nothing. When the pane is shown again, the layout signal comes and kiri
draws the page whole. Selecting kiri's pane while another is zoomed unzooms it
and kiri redraws as well.

**A window that is not shown.** With `allow-passthrough all`, tmux passes a
picture from a pane in another window to the client as well (with `on` it
drops it). kiri checks only for zoom, so a kiri in a window you have left,
with an animated picture running and focus events off, can draw over the
window in front. kiri does not check this. `allow-passthrough on`, which is
enough for kiri, drops such a picture, and with `focus-events` on kiri notices
that the window was left and stops its animation.

**Ctrl+L** stays for what is in the table with "no", and always works. It is
what `less` does for a screen that went wrong.

## What was measured

- **tmux 3.6** in a container: array hooks (`window-layout-changed[11]` and
  `[22]` both fire, and removing one leaves the other; the same for `-p` pane
  hooks), the hooks set and removed by a real kiri (`--mode sixel`, in a
  detached session, with the bytes kiri writes counted by `pipe-pane`), a whole
  new page after `split-window`, after copy mode ends and after `swap-pane`,
  nothing while another pane is zoomed and a whole page when it is unzoomed,
  the old window's hooks gone after `break-pane` and quit. A hook reaches kiri
  about 1 ms after tmux runs it; `pane-mode-changed` fires 7 to 23 ms after a
  mode starts and after it ends.
- **tmux 3.6 and 3.8** with a stand-in for kiri and an outer tmux as the
  terminal: which actions make tmux repaint a pane and which hooks fire (the
  table above), and that `window-layout-changed` fires for `swap-pane`,
  `move-pane`, `join-pane`, `break-pane` and `window-pane-changed` alone for
  `rotate-window`.
- **tmux 3.6 with kitty 0.47.1 and Ghostty 1.3.0-dev** on a virtual display,
  with `focus-events` on and off: what is typed into the pane beside kiri on a
  split, a new font and a save of the document that kiri follows; copy mode and
  a popup; the two formats for the size of a cell, also where the window tells
  tmux no pixels; and that kitty gets the
  delete of a replaced picture after the cells of the new one, also through a
  relay of 2 MB a second.
- **tmux 3.8 with kitty 0.48.2 and Ghostty 1.4.0** on a virtual display: what
  is typed into the pane beside kiri on a split and a save, in copy mode and
  under a popup, with `focus-events` on and off; and the two formats for the
  size of a cell after a new font, with `focus-events` on.
- **xterm and foot under tmux 3.6, and xterm under 3.8**: sixel drawn at the
  pane's place, in a split pane and with the status line at the top, in a
  spike before the code was written. The pictures were erased by
  `refresh-client`, copy mode and choose-tree.

## Not measured

- **A real xterm or foot** with the hooks, and whether foot or xterm erase the
  pictures when tmux 3.8 repaints on `select-pane`.
- **tmux 3.7**, and tmux built with sixel support.
- **`display-message`**: whether it repaints a pane, and whether a hook fires.
- **macOS**: the name `ps` gives, and so whether the hooks signal.
- **Several clients on one session** of different sizes, and a window bigger
  than its client (`window-size`): pictures may land off.
- **Whether a focus-in and a signal on the same action draw twice.**
- A tile on the client's last screen row; the status line takes the pane's
  last row, so it should not happen.

If pictures are gone after something that is not in the table, Ctrl+L brings
them back, and `kiri --doctor` shows what kiri found: the pane's place, the
carrier, and `allow-passthrough` and `focus-events`.
