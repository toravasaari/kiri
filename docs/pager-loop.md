# The pager's loop

A video that works on your own machine can go on for four seconds after you quit
it over a slow connection. Nothing in the code warns of that.

This page is for those who add something to kiri that works in the background or
draws all the time. It shows when a result gets to the screen, how much may be
on its way to the terminal, and what happens to unfinished work when the reader
moves on.

One loop does all of it:

![The loop in the middle: it gets keys from the terminal and results from the background, asks the state engine what to do, and writes to the terminal](assets/loop-parts.svg)

- **The loop** reads the keys and draws the screen. Nothing else in kiri writes
  to the terminal.
- **The state engine** decides. It gets what came and the time, and gives back a
  list of things to do, such as "draw this" or "read the file again".
- **The background** reads pictures, draws PDF pages and runs programs. It
  leaves its results where the loop finds them, and never calls the loop. Laying
  the page out and writing to the terminal stay in the loop.

*In the code:* `src/pager/mod.rs`, `src/session/step.rs`, `src/load/`.

## You scroll while a picture loads

![Two timelines: a picture is ready at 30 ms; with a key at 70 ms both show then, and without one the picture shows at 100 ms](assets/loop-turn.svg)

The picture, just below the window, is ready at 30 ms, and nothing happens: the
loop hears only the terminal. At 70 ms you press the down arrow, and the same
turn that scrolls finds the picture. Without a key the loop looks around by
itself every 100 ms, or sooner when something on the screen is due to change.
While a picture on a line of its own that you would see is loading, or the size of any picture is
being read, it looks every 20 ms. A diagram drawn for the first time in reading
mode is the exception: its source is shown until it comes, and the loop goes on
looking every 100 ms.

### The order of a turn

1. The keys
2. The files kiri watches
3. What the background has finished
4. The size of the window
5. Drawing, if anything changed

**Not yet:** the background cannot start a turn. A web page in the pager would
need that. An animation does not, as the loop knows when its next frame is due.

### When the page is laid out again

A picture that came, a new window size or a key such as `?` needs a new layout.
The turn then ends where it is, and the next one starts with the new layout. The
keys behind such a key in the same read are lost: when `?`, which opens the
help, and a down arrow come at once, the help opens but does not scroll.

## When the terminal is slow

You watch an animation over a slow connection and press `q` to quit. kiri is
done in 5 milliseconds. On your screen the animation plays on for four more
seconds.

![Two timelines of the same animation: above, the frames queue up and q waits behind them; below, one frame is on the way at a time and q goes through at once](assets/loop-slow-terminal.svg)

Each blue line is a frame, from when kiri sent it to when the screen showed it.
In the upper timeline kiri sends 2.3 MB a second and the terminal takes 1 MB.
The rest queues on the way, such as in the buffers of ssh, and `q` takes effect
only after it. If the buffers fill up, the loop too stands still until its write
goes through.

### One frame at a time

In the lower timeline kiri asks for the cursor's position after each frame, and
sends the next frame when the answer comes. The terminal handles everything in
order, so the answer means that the frame is done. Frames that fall due
meanwhile are dropped. A still picture never is.

| | Every frame | One at a time |
|---|---|---|
| Frames sent in three seconds | 44 | 15 |
| Frames on the way when you press `q` | 26 | 1 |
| From `q` to an empty screen | 4.2 s | 0.14 s |

### Which terminals have it

| Terminal | One at a time |
|---|---|
| sixel, block characters | Yes. After a second without an answer, kiri goes on. Behind tmux it is tmux that answers |
| kitty | Not needed: it gets all the frames once and plays them itself |
| Ghostty, zellij | **Not yet**: the upper timeline |

Ghostty keeps the frames of a GIF that fits its 128 MB, so the queue ends with
the first round. A video sends new frames until it ends, and needs the rule.

*Measured* with a stand-in for a terminal, which takes 1 MB a second behind a
buffer of 4 MB. At 2 MB a second behind 1 MB, the upper `q` took 0.6 s.

*In the code:* `Traffic` and `FrameSignal` in `src/present/adapter.rs`,
`Animator::asked` in `src/session/animation.rs`.

## The life of a picture

![Five bars on one timeline: the loads read the picture, the store keeps its pixels, the loads prepare it, the encoder holds it until it is sent, and the terminal keeps it](assets/loop-picture.svg)

This is a picture in kitty. Scrolling away deletes nothing, so coming back is
instant. The picture goes when others need the room, the ones shown longest ago
first.

### Did the picture arrive?

tmux may drop a picture on its way, and a terminal drops old ones when it holds
too many. So when you have rested for 0.3 s, kiri asks the terminal whether it
holds the pictures, and sends again those it does not. Behind tmux an answer is
typed into whichever pane is active when it comes. kiri therefore asks tmux
first, and when the answer would go elsewhere, the question waits until you are
back ([tmux.md](tmux.md#what-kiri-asks-kitty)).

*In the code:* `src/session/rest.rs`, `src/pager/away.rs`.

### Results that come too late

Say you jump to the end of the document while a picture near the start is being
prepared. kiri stops the work, but it may be done already. Every piece of work
has a number, and a result whose number nobody waits for is thrown away.

*In the code:* `src/load/loads.rs`, `src/load/stills.rs`,
`src/session/eviction.rs`, `src/present/ledger.rs`.

## Adding a video

Everything that goes on in the background has to know what to do when the reader
does something else. These are the answers of a GIF:

- **You scroll.** It stops and goes back to its first frame.
- **You open a link over it.** It stops, and so does the building of its frames.
- **The file is read again.** It is on its first frame again.
- **You press Ctrl+Z or open the editor.** kiri takes its pictures off the
  terminal. When you come back, the GIF is on its first frame.
- **tmux hides the pane.** kitty pauses it, and it is on its first frame when
  you come back. A GIF that kiri draws itself plays on unseen.
- **You quit.** The building of its frames ends with kiri. A program, such as
  one that draws a diagram, gets half a second to end by itself.
- **The terminal is slow.** Its frames go [one at a time](#one-frame-at-a-time),
  where the terminal has it.

A video answers the same questions, and one is harder for it: when you scroll
away or the pane is hidden, does the sound go on?
