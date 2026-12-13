# Open follow-ups

Core changes that wait for the owner, then known weak spots in tests and tooling.

Read this page before you change stop, homing, rotary, tool-change, zeroing or `set_position` code in core. Ask the owner which items to start.

## From the UI redesign

The reviews of the UI redesign ([PR #1](https://github.com/marcinobel/xsender/pull/1), merged 2026-12-09) found these items. All but the last need a change in `crates/xsender-core`, so each waits for the owner to decide. Until then the window guards some of them, but the CLI and MCP agents are not held by those guards.

| Item | Today | Recommended |
|---|---|---|
| Daemon guards for `zero`, `set_position`, `wcs_select`, `job_resume`, `file_unload`, `disconnect` | Guarded in the window only (`docs/ui-enhancement-plan.md` section 3, P4) | Add the guards in `service.rs` |
| Pause and Run code tool-change strategies | Continue resumes from where the tool is now, not from where the job stopped | Return to the stop position, as Standard does |
| "Set Z before Continue" for Pause and Run code | Enforced in the window only ([`docs/hazards.md`](hazards.md) H39, H51); the daemon's `toolchange_continue` checks Z for the other strategies only | Check it in the daemon for Pause and Run code too |
| "My after-change code sets Z" | No such setting | Add a setting for the Run code strategy |
| G20 in `set_position` | The window converts inches itself; the daemon does not | Convert in the daemon |
| A axis in `set_position` | No A field, so typing an A value fails | Add A |
| Status reported in inches (`$13=1`) | Not handled | Handle it |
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
| Start of a tool change | The task in `service.rs` that starts `tc_begin` reads the state right after the "paused" event, which goes out just before the new state. If it is too early, the spindle stop and the safe lift do not run (suspected, rare) | Wait for the paused state, as the end of a job does |
| `settings_list` in a hold, grblHAL board | Before the board's texts were read once, it still asks for them (`ensure_fwinfo`); the board is silent in a hold, so this can take 40 s | Skip it in a hold |

## From the reviews of "lost link"

Older faults next to that change, found by reading the code. No test shows them yet.

| Item | Today | Recommended |
|---|---|---|
| **Tool change in an inch program** (fixed sensor, or "go to the change position") | `tc_begin`, `tc_to_sensor`, `tc_lift` and the step `manual_location` in `service/toolchange.rs` send `G53 G0 Z...` in millimetres while the board can still be in G20, so a lift to -10 mm goes down towards -254 mm | Send `G21` before the first move; the modes of the job are put back at the end already |
| Link to a board that still works through a full input buffer | Classic Grbl drops bytes that do not fit, so a question of xsender can get lost and later answers are matched to the wrong line: jogs "time out" and no job starts. Stop, reset and disconnect work and clear it | When the board rests and old questions stay unanswered for 2 s, forget them and ask again |
| New daemon right after `kill` | The old daemon keeps its socket until the machine rests (up to about 20 s), so the new one ends with "already running" | Let the new daemon wait for it |

## Weak spots in tests and tooling

Known, not planned yet. Ask the owner before you change the time limit of a test.

| Item | Today |
|---|---|
| `parity_rotary::rotary_surfacing_turns_the_stock_on_the_a_axis` | Uses about 115 s of its 120 s limit, so a slower computer can fail it |
| `parity_job::automations_run_at_start_pause_resume_and_stop` | Its 5 s wait for Z after the resume timed out once on a busy computer; the limit may be too short for the simulator |
| `sim_controller::connect_reads_firmware_and_settings` | Fails at times on a busy computer (6 of 288 runs before the stop change, 7 of 288 after it): the link counts as connected before the answer to `$G` is there. Likely cause, not proven: the `ok` for the empty line sent at connect is counted as the answer to the first question |
| `Sim::start_axes` in `crates/xsender-core/src/sim.rs` | Picks a free port, releases it, then starts the simulator on it. When another program takes the port in between, the simulator exits at once and the test fails after 10 s with "simulator did not open port" (1 full run on 2026-12-13; the exit is confirmed by hand with a taken port). Recommended: when the simulator exits early, try a new port |
| `scripts/ui-screenshots.sh` | No time limit for a single picture, so a window that hangs stops the script |
| `Cargo.toml` | Lists a workspace dependency `crates/xsender-api`, which does not exist; nothing uses it |
| `SDLC.md` | Nothing enforces its rules: there is no CI and no agent hook |
