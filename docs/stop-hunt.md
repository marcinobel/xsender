# Emergency stop hunt – 2026-12-12

What each way to stop does in each machine state, and the dangers found. Judged on
branch `feature/stop-without-job`, with the new Stop. No real router was used.
"Classic" is the official Grbl 1.1 source; the TTC450 Ultra's own firmware source
is not available, so its results are inferred from it.

**When the link is gone or xsender has crashed, only the physical emergency button
or the power switch stops the router.** A normal end of xsender and a disconnect
now stop the machine first (danger 1).

## The map

This map shows the state before the fixes. The list of dangers below says what is fixed.

✓ safe · ✗ number = danger below · ? not known · – nothing to stop.
C = classic Grbl (TTC450 Ultra), H = grblHAL. One sign counts for both.

| State | Hold | Stop job | Stop now | Stop jog | Cable lost | Board restart | xsender ends | Computer asleep |
|---|---|---|---|---|---|---|---|---|
| Cutting | ✓, rare ✗40, ✗31 (H) | ✓, ✗31 (H) | ✓, then ✗7 | – (C), ✗14 (H) | ✗1 | ✓, then ✗6 ✗7 | ✗1 ✗2 ✗3 | ✗5 |
| Hand move | ✓ (C), ✗15 (H) | ✓ | ✓ | ✓, rare ✗36 (C) | ✗4 | ? | ✗4 | ✗4 |
| Homing | ✗15 | ✓, ✗32 (H) | ✓ | ✗36 (C), ? (H) | ✓ ends itself | ✓, then ✗6 | ✓ ends itself | ✓ ends itself |
| Probing | ✓ | ✓, rare ✗37 | ✓, rare ✗37 | – (C), ? (H) | ✓ ends itself | ✓, then ✗6 | ✓ ends itself | ? |
| Tool change | ✗26 ✗27 | ✓, then ✗25, rare ✗38 | ✓, then ✗25, rare ✗38 | – (C), ? (H) | ✗1 spindle can be on | ✗6 | ✗1 spindle can be on | ✗5 spindle can be on |
| Start, pause, stop code | ✗26 | ✓, then ✗7 | ✓, then ✗7 | – (C), ? (H) | ✗1 | ✗6 ✗7 | ✗1 | ? |
| Macro | ✓, then ✗26 | ✓, rare ✗37 | ✓, rare ✗37 | – (C), ? (H) | ✗1 | ✓, then ✗6 | ✗1 | ? |
| Rotary | ? | ? | ? | ? | ✗4 | ? | ✗4 | ✗4 |
| Laser | ✓, test burn ✗12 | ✓ | ✓ | ✗29 | ✗1 ✗12 | ✓, then ✗6 | ✗1 ✗12 | ✗5 |
| Spindle on, still | ✗27 | ✓ | ✓ | – | ✗1 | ✓, then ✗6 | ✗1 | ? |
| Alarm | – (C), ? (H) | ✓, then ✗7, probe alarm ✗30 | ✓, then ✗7 | – | ? | ✓, then ✗6 | ? | ? |
| Paused | ✓, then ✗26 ✗28, rare ✗40 | ✓ | ✓ | – (C), ✗14 (H) | ✗1 ✗22 | ✗6 | ✗1 ✗22 | ? |

- The Pause button (or Space) with a pause code set: ✗18 while cutting.
- ✓ means: the stop works when it reaches the board. Dangers 11, 16, 17, 20 and 21
  keep it from getting there.
- A stop that resets a standing machine also runs the board's start-up lines (✗34).

A stop by an agent sends the same bytes as the same stop by a person. Extra
dangers there: 19, 24 and 28. Not known: if an agent program can send a stop while
its own slow call still runs.

## Dangers, worst first

Harm 1–4 (4 = serious injury or fire), chance 1–4, notice 1–3 (3 = no warning).
"Fixed" means: guarded by tests in `stop_ends_work.rs`
([PR #6](https://github.com/marcinobel/xsender/pull/6)), in `lost_link.rs`,
`daemon_end.rs` and `ui_daemon_link.rs`
([PR #7](https://github.com/marcinobel/xsender/pull/7)), or in
`tool_change_modes.rs` (branch `feature/inch-tool-change`).

**Still open:** 1 (broken cable or crash only), 4, 5, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 27, 29, 30, 31, 32, 34, 35, 36, 41, 42.

The order is their product, then harm. "Yours" = the owner's normal set-up.

| # | Danger | Harm | Chance | Notice | Yours | Proof | Fix idea |
|---|---|---|---|---|---|---|---|
| 18 | With a pause code set, Pause says "Paused" while the router still cuts what it has | 3 | 3 | 3 | no | test | Send Hold, or show "finishing moves" |
| 1 | **Partly fixed: not for a broken cable or a crash.** xsender ends, an agent disconnects (no approval needed), or the cable breaks in a job: the router cuts on, then the spindle (or an M3 laser) stays on | 4 | 3 | 2 | yes | partly | Hold and reset before xsender ends or disconnects; say "use the emergency button" |
| 24 | **Fixed.** An agent can use an old "yes" after a stop, or for another program | 4 | 2 | 3 | with agents | 2 tests | A stop, alarm, lost link or new file ends all approvals |
| 28 | **Fixed.** An agent can end a Hold with `~`, or hide a move behind `;` and a line break, with no approval | 4 | 2 | 3 | with agents | 2 tests | Treat `~` as motion; refuse line breaks and control characters |
| 5 | The computer sleeps in a job and the job goes on when it wakes | 4 | 2 | 3 | yes | partly | Pause after a time jump; xsender itself keeps the computer awake |
| 2 | **Fixed.** Stop commands say "done" with no machine connected | 3 | 2 | 3 | yes | 2 tests | Return an error |
| 7 | **Fixed.** The "job end or stop" code moves the router after Unlock | 3 | 2 | 3 | no | test | Cancel it on an alarm, reset or stop |
| 9 | **Fixed.** After a lost link the "home again" warning is gone, and Go to moves sideways without a lift when not homed | 3 | 3 | 2 | yes | 2 tests | Keep the warning until homing; refuse or warn |
| 14 | Stop jog in a job deletes program lines | 3 | 2 | 3 | no (H) | simulator | Do not send it in a job |
| 19 | A cancelled agent call or Ctrl+C does not stop a macro | 3 | 3 | 2 | yes | partly | End the sequence when the caller is gone |
| 23 | **Fixed.** Continue after a tool change uses old settings: wrong modes, spindle off | 3 | 3 | 2 | no | test | `hazards.md` H65: it asks the board for its modes at the tool change |
| 26 | **Fixed.** A move sent in Hold is reported as failed, and runs after Resume | 3 | 2 | 3 | yes | test | Refuse it in Hold |
| 29 | A hand move with the laser on leaves the beam on | 4 | 2 | 2 | with laser | partly | Refuse it, or send M5 first |
| 34 | A stop runs the board's start-up lines (`$N0`, `$N1`), which can start the spindle | 4 | 1 | 3 | only if set | simulator | Read and warn |
| 3 | **Fixed.** The window never finds a restarted xsender; its stop buttons are dead | 3 | 2 | 2 | yes | test | Link up again, clear the old status |
| 6 | **Fixed.** After a board restart xsender still trusts the old position; a job paused at a tool change can go on with it | 3 | 2 | 2 | yes | test | End the job, forget homing |
| 15 | Hold in homing (and in a hand move on H) does nothing, but says it was sent | 3 | 2 | 2 | yes | test | Refuse it and point to Stop now |
| 16 | An open file dialog of macOS blocks all stop buttons and keys | 3 | 2 | 2 | yes | not proven | Open dialogs without blocking |
| 22 | **Fixed.** After a link loss in Hold xsender cannot connect, so it cannot stop the spindle, which keeps turning | 3 | 2 | 2 | yes | test | Accept a held board; keep Stop now on |
| 36 | A hand move released in homing starts later | 3 | 2 | 2 | yes | test | Repeat the cancel; refuse hand moves in homing |
| 39 | **Fixed.** Cycle start skips the resume code: cutting with the spindle off | 3 | 2 | 2 | no | test | Use the same way as Resume |
| 27 | Stop spindle in Hold does nothing, then stops the spindle in the cut after Resume | 2 | 3 | 2 | yes | test | Use the board's own spindle-stop byte |
| 17 | After "Keyboard map", Escape twice does not stop the job | 2 | 2 | 3 | yes | test | Close the map with its page |
| 8 | **Fixed.** A link made while the router moves has no travel limits | 2 | 2 | 3 | yes | test | Ask again at rest |
| 11 | A stuck USB chip freezes xsender; the screen still looks normal | 3 | 1 | 3 | yes | partly | Write from a separate thread |
| 37 | **Fixed.** After a stop at a bad moment the rest of a macro runs | 3 | 1 | 3 | yes | test | End every sequence at a reset |
| 10 | On a network link, job lines arrive after xsender gave up | 3 | 1 | 3 | no | not proven | Drop unsent data on close |
| 21 | Ctrl+X does nothing on Linux | 3 | 1 | 3 | no | partly | Read the cut event too, but not on macOS |
| 12 | Laser test: the "off" line is not sent when the link breaks or after a long Hold | 4 | 1 | 2 | with laser | partly | Send all lines at once |
| 42 | Run from line goes down without turning the rotary first | 2 | 2 | 2 | with rotary | test | Turn A at the safe height |
| 33 | **Fixed.** Letters such as "ń" in a console line act as control bytes (safety door) | 2 | 2 | 2 | yes | test | Refuse them |
| 4 | A held hand move goes to the end of travel when the link breaks | 3 | 2 | 1 | yes | test | Send short pieces |
| 25 | **Fixed.** Continue after a stop at a tool change moves the router | 3 | 1 | 2 | no | test | Check that the job is paused |
| 38 | **Fixed.** Tool-change code runs after a stop at M6 | 3 | 1 | 2 | no | test | Check again after the wait |
| 40 | **Fixed.** A Resume just before Hold wins | 3 | 1 | 2 | yes | test | Hold ends a waiting Resume |
| 30 | Stop in a probe alarm leaves the spindle on | 3 | 1 | 2 | rare | test | Reset when the spindle is on |
| 31 | `M53 P0` in a program switches Hold off | 3 | 1 | 2 | no (H) | simulator | Refuse it |
| 35 | Stop while a door closes: the spindle starts first | 3 | 1 | 2 | possible | not proven | Reset at once |
| 20 | The window has no gentle Stop without a job | 2 | 3 | 1 | yes | test | Show Stop always |
| 13 | A new link runs half a line left from the old link | 2 | 1 | 2 | yes | test | Spoil the half line first |
| 32 | A wiped hand move makes a stop in homing up to 10 s late | 2 | 1 | 2 | no (H) | not tested | Forget the wiped line |
| 41 | A stop while connecting drops the link | 1 | 1 | 1 | yes | not tested | Ask again after the reset |

## Proofs

41 tests in `.local/stop-hunt/` (not in git, kept apart from the normal tests). Each
states what a safe xsender does, and was red when it was written; those of the
"Fixed" dangers are now in the normal tests named above. They ran on a fake board and on
the grblHAL simulator. To run them, copy `hunt_board.rs` to
`crates/xsender-core/tests/common/` (add `pub mod hunt_board;` to its `mod.rs`),
`hunt_core.rs` to `crates/xsender-core/tests/`, and the other two to `tests/` of
their app. Run them one at a time (`--test-threads=1`).

Known gaps of hazard H25 in `docs/hazards.md`: dangers 30, 31, 32 and 35. Update that
row with each fix.

## Not proven, and why

- **5 asleep:** shown: the clock of the lost-link check stands still in sleep. Not
  shown: that the USB link survives sleep. Needs one test with the real computer.
- **1, broken cable and laser:** tested for a disconnect and for xsender ending. A
  broken cable leaves the board in the same state, but no program can stop it then.
- **10 network:** a test on one computer cannot hold the bytes back on the way.
- **12, 19, 21:** tested for a lost link, for Ctrl+C and with a made-up key event. Not
  tested: a long Hold, a cancelled agent call, a real Linux computer.
- **35 door:** read in the Grbl source. A reset at once can lose the position, so the
  owner must choose.
- **32, 41:** read in the code, small harm, no test written.
- **11 stuck USB:** shown on a pseudo port: the 2 s limit does not end a blocked
  write. Not shown: that the Ultra's USB chip gets stuck like that.
- **16 file dialog:** a test cannot open a macOS dialog. Read in the library code.
- **29 laser:** shown: M3 stays active after the hand move. The beam itself follows
  from the Grbl source (`stepper.c:397`).

## What no software can stop

A hung board, a stuck relay or motor driver, a router switched on by hand, spindle
run-down, and a Z axis that drops without power. Use the emergency button, and
wait until the bit stands still.
