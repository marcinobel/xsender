# Open follow-ups

Core and window changes that wait for the owner, then known weak spots in tests and
tooling. Open stop dangers are in [`stop-hunt.md`](stop-hunt.md), in the line "Still
open"; for danger 35 (a stop while a door closes) the owner must choose.

Read this page before you change stop, homing, rotary, tool-change, zeroing or `set_position` code in core. Ask the owner which items to start.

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
| Positions from a board that reports in inches (`$13=1`) | "Use current position" for the tool sensor and the change spot (`config_set`), and `surfacing_generate` with `from_current`, take them as mm. A saved spot is then 25.4 times too small, also after `$13=0` | Refuse them, as `park_set` does |
| `probe` at a tool change | With Pause or Run code in a G91 job, the plain `probe` operation leaves G90 behind, so the rest of the job goes to the wrong place. The window guards it; the command line and agents (after approval) are not held | Use the check of the tool-change steps (`tc_step_allowed`) |
| Probing in G93 | `probe`, `rotary_find_center` and `rotary_probe_z` send no G94, so on a board in G93 the feed counts as a time and the touch can be much too fast | Send G94 first, as the tool-change touch does |
| Undo offer after a typed position or a zero | The window offers Undo at once, also when the daemon then refuses the change | Offer it after the answer of the daemon |

## Weak spots in tests and tooling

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
