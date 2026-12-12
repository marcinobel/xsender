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

Found while fixing hazards H25 and H52 ([PR #2](https://github.com/marcinobel/xsender/pull/2)). The risks are described in [`docs/hazards.md`](hazards.md), "Residual risks".

| Item | Today | Recommended |
|---|---|---|
| Stop with no job running, for example during a jog or a homing | `Cmd::Stop` in `controller.rs` resets 0.3 s after the hold, moving or not. It also sleeps inside the controller task, which `SDLC.md` forbids (Async). During homing it sends only the hold, so homing goes on | Same rules as a job stop (H25): reset when a report from after the hold says Hold:0 or Idle, with the 10 s fallback and the homing rule, all in `on_tick` without a sleep |
| Offline rotary values | Not tied to a machine | Store the machine they were saved for |

## Weak spots in tests and tooling

Known, not planned yet. Ask the owner before you change the time limit of a test.

| Item | Today |
|---|---|
| `parity_rotary::rotary_surfacing_turns_the_stock_on_the_a_axis` | Uses about 115 s of its 120 s limit, so a slower computer can fail it |
| `parity_job::automations_run_at_start_pause_resume_and_stop` | Its 5 s wait for Z after the resume timed out once on a busy computer; the limit may be too short for the simulator |
| `scripts/ui-screenshots.sh` | No time limit for a single picture, so a window that hangs stops the script |
| `Cargo.toml` | Lists a workspace dependency `crates/xsender-api`, which does not exist; nothing uses it |
| `SDLC.md` | Nothing enforces its rules: there is no CI and no agent hook |
