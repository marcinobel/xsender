# Open follow-ups

Core and window changes that wait for the owner, then known weak spots in tests and
tooling. Open stop dangers are in [`stop-hunt.md`](stop-hunt.md), in the line "Still
open"; for danger 35 (a stop while a door closes) the owner must choose.

Read this page before you change stop, homing, probing, pause and resume, rotary, tool-change, zeroing or `set_position` code in core. Ask the owner which items to start.

## From the UI redesign

The reviews of the UI redesign ([PR #1](https://github.com/marcinobel/xsender/pull/1), merged 2026-12-09) found these items. All but the last need a change in `crates/xsender-core`, so each waits for the owner to decide. Until then the window guards some of them, but the CLI and MCP agents are not held by those guards.

| Item | Today | Recommended |
|---|---|---|
| Daemon guards for `zero`, `set_position`, `wcs_select`, `job_resume`, `file_unload`, `disconnect` | Guarded in the window only (`docs/ui-enhancement-plan.md` section 3, P4). One part is done: at a tool change with Standard, Flexible or Fixed sensor, `job_resume` goes the way of `toolchange_continue` | Add the guards in `service.rs` |
| Pause and Run code tool-change strategies | Continue resumes from where the tool is now, not from where the job stopped | Return to the stop position, as Standard does |
| "Set Z before Continue" for Pause and Run code | Enforced in the window only ([`docs/hazards.md`](hazards.md) H39, H51); the daemon's `toolchange_continue` checks Z for the other strategies only | Check it in the daemon for Pause and Run code too |
| "My after-change code sets Z" | No such setting | Add a setting for the Run code strategy |
| A axis in `set_position` | No A field, so typing an A value fails | Add A |
| Fit check and Run | Run is allowed while the fit check is pending; the daemon re-checks | Make Run wait for the current file's check |
| Pixel snapshot tests | Structural snapshots only | Enable the `egui_kittest` `snapshot` and `wgpu` features (new crates, needs approval) |

Question for the owner: a run from a later line (`job_run` with `start_line`) first moves to work Z = the larger of the program's top and `safe_height` (`crates/xsender-core/src/service.rs`), so `safe_height` is used as a work Z value. Is this intended?

## From the first real-machine session

Found while fixing hazard H52 ([PR #2](https://github.com/marcinobel/xsender/pull/2)). The risk is described in [`docs/hazards.md`](hazards.md), "Residual risks".

| Item | Today | Recommended |
|---|---|---|
| `jog_stop` can pass its own jog | One cancel goes out, at once; if it comes before the jog line (`jog_continuous`) or before the board jogs, the jog runs on to the travel limit without a dead-man (H13) | Repeat the cancel while a later report still says Jog, as Stop does; number the jogs, and refuse the line of one that has ended |
| Work offset and stop code after a job | Two separate tasks in `service.rs` select the job's offset again and send the stop code, so a stop code such as `G0 X0 Y0` can run in G54 | One task: first the offset, then the code |
| Work offset shown with `revert_wcs_at_end` on | xsender sends no `$G` after the job, so the old offset stays on screen | Send `$G` after every job end |
| Offline rotary values | Not tied to a machine | Store the machine they were saved for |

## From the second real-machine session (2026-12-15)

Found on the owner's TTC450 Ultra; details in [`docs/twotrees.md`](twotrees.md), "Checked on a real machine (2026-12-15)". Fixed on branch `feature/real-machine-fixes`: the probe and the tool change now count the board's G92 shift and tool length offset (hazard H66); the Allow box lets a person allow an agent's resume by the window's own rules, and a resume request ends when the job already went on (H68); the probe test says when a board does not show its probe input; the fake TTC450 board copies the habits of this session (H67). Still open:

| Item | Today | Recommended |
|---|---|---|
| Allow is grey for other agent requests in a pause | An agent's `probe`, `tool_length_probe` and `toolchange_step` in a paused job still need a free machine in the Allow box (`App::approval_gate`), though the window's own buttons allow them there | Give each its window gate; `probe_gate` reads the routine from the tab, so it needs the agent's `kind` |
| Soft limits after the board unlocked itself | After a stop during homing the TTC450 reports Idle with soft limits on (`$20=1`) at a position it does not know. xsender refuses sideways go-to (H4), but jogs are still sent | Refuse or slow jogs while not homed on a board with `$22=1`, or warn in the window |
| `[MSG:Pgm End]` after a reset in a job | The TTC450 sent it before its banner. xsender showed no harm | Copy it into the fake board if a test ever needs it |
| A resume request in the first status report after a resume | A request is ended when nothing waits to go on, read from the job state and the last status. For up to one report (about 200 ms) after a person resumes, the status can still say `Hold`, so an Allow in that moment still sends the agent's resume (inferred from the code; no test forces it) | Count a running job as already gone on, whatever the status says |
| An agent's resume when nothing waits | A `cycle_start` or console `~` asked when nothing is held now ends at once, with the reason "the job already went on"; at grblHAL's `Tool` state outside a job too | Say "nothing waits to go on" in that case |
| The Allow box does not say why it is closed | Allow is grey, but the box shows no reason (`App::approval_gate` has one, for example "Continue job in the tool change card"). Tests can check only that Allow is off | Show the gate's reason under the buttons |
| Probe input label on the TTC450 | The Probe card still shows "Probe input: off" on a board that never reports the pin | Hide the label when the board does not report the probe |
| Fake TTC450 board gaps | It takes G-code in an alarm (Grbl answers `error:9`), and `G10 L2/L20` always write G54, whatever `P` says. No test depends on this yet | Answer `error:9` in an alarm and honour `P` before a test needs them |

## From the reviews of "no motion after a stop"

Older faults, found by reading the code. No test shows them yet.

| Item | Today | Recommended |
|---|---|---|
| `settings_list` in a hold, grblHAL board | Before the board's texts were read once, it still asks for them (`ensure_fwinfo`); the board is silent in a hold, so this can take 40 s | Skip it in a hold |

## From the reviews of "lost link"

Older faults next to that change, found by reading the code. No test shows them yet.

| Item | Today | Recommended |
|---|---|---|
| Link to a board that still works through a full input buffer | Classic Grbl drops bytes that do not fit, so a question of xsender can get lost and later answers are matched to the wrong line: jogs "time out" and no job starts. Stop, reset and disconnect work and clear it | When the board rests and old questions stay unanswered for 2 s, forget them and ask again |
| New daemon right after `kill` | The old daemon keeps its socket until the machine rests (up to about 20 s), so the new one ends with "already running" | Let the new daemon wait for it |

## From the reviews of "millimetres only" and the tool change

Found by reading the code. No test shows them yet.

| Item | Today | Recommended |
|---|---|---|
| Feed per turn (G95) after a tool change | grblHAL names the feed as a whole number, so after a touch xsender does not know a feed such as 0.1 mm per turn. The job then pauses with "undefined feed rate" at the next move without its own F | Take the feed from the program text |
| Board that never answers `$G` at a tool change | The spindle stops only after three tries, up to 90 s | Stop the spindle after the first try |
| Moves while a job waits | In a G91 job that is paused, or at a tool change with Pause or Run code, these leave G90 behind, so the rest of the job goes to the wrong place: `goto` and `goto_zero` to a work position, `job_outline`, and `park` or a machine go-to on a machine that is not homed (its lift sends G90). The command line and agents (after approval) can start them | Refuse them while a job waits, or put the mode of the job back after the move |
| Modes after the other tool-change steps | With Standard, Flexible and Fixed sensor, Continue puts back the feed mode, mm and the distance mode, but not G0 or G1: a job line without its own G1 after the change runs as a rapid. Most CAM programs write G1 again | Put the motion mode back too, as a probe in a pause does |
| Failed way back, then Continue | A plain `probe` at a Standard, Flexible or Fixed sensor tool change whose way back fails leaves the way back owed. Continue then goes to where the job stopped, and after that the owed way back moves Z to where the probe started, so the job can go on at the wrong height. Found by reading the code; no test | Drop the owed way back at Continue with these strategies, which go back by themselves; start with a test that fails |
| Plate step with Run code | A probe through the helper's plate step with the Run code strategy keeps and puts back the modes as with Pause, but only the Pause strategy has a test | Add a test for `TcStrategy::Code` |
| Agent approval text for a probe in a pause | The approval box does not say that a probe in a waiting job also sets Z zero, moves the tool back and puts back the modes of the job | Add one line to the approval summary |
| Units check before the approval wait | The check that positions are in mm runs before an agent's approval wait, not again after it | Check again after the approval |
| One wrong poll on a board that reports WPos | Just after `$13` flips, one status report can still carry the old unit | Clear the mark only on a report that came after the flip was acked |
| Other moves with a feed in G93 | `goto` and `job_outline` with a feed send no G94, and a start from a later line of a G93 program plunges in G93: the feed counts as a time, so the move can be at full speed | Send G94 first; plunge in G94, then set G93 |
| Positions without a known `$13` | When the board did not tell its settings (a link during a hold), its positions count as mm. "Use current position" also works without a link and saves the last known place | Need a link and a known `$13` before a position is saved |
| Undo offer after a typed position or a zero | The window offers Undo at once, also when the daemon then refuses the change | Offer it after the answer of the daemon |

## From the review swarm of the UI plan (2026-12-16)

Found by the reviewers of `docs/ui-plan-2026-12-16.md` and left for later
(the fix round handled the serious findings).

- **The daemon takes no snapshot before a bulk firmware write.** The window
  saves one before Restore defaults and Import (H80), but
  `settings_restore_defaults` and `settings_import` from the CLI, MCP or an
  approved agent do not. Moving the snapshot into the core ops would cover
  every front end and remove the window's two-call dance. Owner call: it
  changes daemon behaviour.
- **A tool sensor on the grblHAL tool-setter input (pin T).** The circuit
  test and xsender's probe moves watch the probe input (P). A sensor wired to
  T reads "open" in the test, and a probe move would not stop on it. The
  sensor wording should say so when the board reports T but not P.
- **Window state kept in loose fields and strings** (architecture review):
  page names are `&'static str` matched in several places, and some page
  changes skip the Firmware "unsaved changes" ask (`job.rs` Safety link,
  `shell.rs` Safety chip); one-shot scroll flags and eight confirmation
  flags should each be one enum; three copies of the undo offer (zero,
  maintenance, console) should be one `UndoOffer<T>`; the alarm-code classes
  and the `$22` homing rule live in several places and disagree on an
  unknown `$22`.
- **Narrow layout gaps.** At 800×900 a rejected-line pause cuts the program
  card's progress row at the card edge; in shop floor at 800×1000 with a
  banner the tool-change card can have no room (checked: no panic, but the
  card's buttons are not proven reachable).
- **Sideways moves the position mark does not hold** (H70, H81): console
  lines, macros, XY probing and rotary find-center, for the window and for
  agents; and the window's own tool-change helper steps and
  `toolchange_continue` (reachable with the mark on only when the job was
  started outside the window). Owner call: hold them too, or keep the list.
- **The position mark is worked out from count rises between drawn
  frames** (review of fix round 2). Missed when the window does not watch:
  an alarm the board unlocks by itself (TTC450 alarm 8) before the window's
  first frame on a link, or an alarm and a homing both while the window is
  minimised (mark stays on: safe side). Fix: the core keeps the order
  (`PositionAlarms.homings_at`) and the window decides from the state, not
  the rises.
- **The agent `toolchange_step` gate reads the window's copy of the
  settings**, fetched once. A strategy changed outside the window (CLI
  `config_set`) is not seen until the window starts again. Fix: treat the
  three measuring steps as machine positions whatever the strategy, or fetch
  the settings when such an approval appears.
- **Two alarm lists in the core:** `controller.rs` clears `homed` after
  alarms 1, 3, 6–10; `codes::loses_position` (the window's mark) uses 1, 2,
  3, 6–11. Kept apart on purpose for now (the homed flag means "homing was
  lost"); one list would refuse Park and the corners after alarm 2 or 11.
- **Audit items no plan card took up:** mode chips to the right of the state
  pill; overrides folded to one line at 100 %; the work offset (G54) always
  visible; the status bar's "Controller Idle" next to a more precise pill;
  notification rows that tell their kind by colour only; history rows with
  no action and the raw machine string; the firmware backup schedule that
  defaults to Never; the accent fill equal to the Running colour (E6); a
  probe failure banner with a generic next step.

## Weak spots in tests and tooling

- **`sim_controller` under a full run (2026-12-16, UI plan wave 5).** Two
  full runs at b57e48f each failed in this file only, with different tests:
  `probe_reports_touch` and `tool_change_pauses_then_resumes` ("machine must
  be Idle to start a job (now Home)") in the first, the known
  `connect_reads_firmware_and_settings` in the second. The file passed 3 of
  3 runs alone. Not proven to be load only; count failures over many runs
  before and after the next change to `controller.rs`.

- **A copied tree that shares the target folder.** Checking a test against
  an older commit in a copy (`git archive`, README) with the same
  `CARGO_TARGET_DIR` makes cargo trust stale builds in both. Give the copy
  its own `CARGO_TARGET_DIR`.

Known, not planned yet. Ask the owner before you change the time limit of a test.

| Item | Today |
|---|---|
| `parity_rotary::rotary_surfacing_turns_the_stock_on_the_a_axis` | Uses about 115 s of its 120 s limit, so a slower computer can fail it |
| `parity_job::automations_run_at_start_pause_resume_and_stop` | Its 5 s wait for Z after the resume timed out once on a busy computer; the limit may be too short for the simulator |
| `sim_controller::connect_reads_firmware_and_settings` | Fails at times on a busy computer (6 of 288 runs before the stop change, 7 of 288 after it): the link counts as connected before the answer to `$G` is there. Likely cause, not proven: the `ok` for the empty line sent at connect is counted as the answer to the first question |
| `parity_jog::diagonal_continuous_jog_moves_two_axes_and_stops`, `parity_rotary::find_center_touches_both_sides_and_sets_y_and_z`, `sim_service::hold_and_reset_work_with_a_full_queue` | Can fail in a full run on a busy computer. Likely cause, not proven: the simulator gets too little processor time. Run the test alone; if it fails there too, the fault is real. The last one guards H7, so do not wave it away |
| `Sim::start_axes` in `crates/xsender-core/src/sim.rs` | Picks a free port, releases it, then starts the simulator on it. When another program takes the port in between, the simulator exits at once and the test fails after 10 s with "simulator did not open port" (seen in full runs; the exit is confirmed by hand with a taken port). Recommended: when the simulator exits early, try a new port |
| `scripts/ui-screenshots.sh` | No time limit for a single picture, so a window that hangs stops the script |
| `Cargo.toml` | Lists a workspace dependency `crates/xsender-api`, which does not exist; nothing uses it |
| `SDLC.md` | Nothing enforces its rules: there is no CI and no agent hook |
