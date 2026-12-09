# Open core follow-ups

The reviews of the UI redesign ([PR #1](https://github.com/marcinobel/xsender/pull/1), merged 2026-12-09) found these items. Each needs a change in `crates/xsender-core`, so each waits for the owner to decide. Until then the window guards some of them, but the CLI and MCP agents are not held by those guards.

Read this page before you change tool-change, zeroing or `set_position` code in core. Ask the owner which items to start.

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
