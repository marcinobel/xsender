# Hazards and guards

xsender lets AI agents drive a real CNC router through MCP and the CLI. A router
has a spinning cutter and strong motors. This page lists what can go wrong, the
guard for each hazard, where the guard lives, and the test that proves it.

All guards live in `crates/xsender-core`, below every front end, so the UI, CLI
and MCP server get them in the same way. Tests run against the patched grblHAL
simulator (`scripts/fetch-refs.sh sim`).

| # | Hazard | What can happen | Guard (in the core) | Test |
|---|--------|-----------------|---------------------|------|
| H1 | Wrong work zero | Job cuts in the wrong place, into clamps or the spoilboard, or air-cuts | Pre-run check warns when an axis zero was not set since homing (`zero_not_set_x/y/z`) and shows the envelope in work and machine coordinates; zero tracking in `ZeroTracker` | `safety::tests::warns_on_unset_zero_and_spindle`, `sim_service::preflight_blocks_out_of_bounds_and_reports_envelope` |
| H2 | Crash into stock, clamps or machine end | Toolpath leaves machine travel; motors stall or hit the frame | `safety::preflight` converts the file envelope to machine coordinates with the live work offset and compares it with travel (`$130-$132`, `$23`); out-of-bounds runs are **blocked** (`block_out_of_bounds`, default on). Agents can never `force` a blocked run. `goto` refuses targets outside travel. `job_outline` refuses an outline outside travel | `safety::tests::blocks_out_of_bounds`, `sim_service::preflight_blocks_out_of_bounds_and_reports_envelope`, `sim_service::agent_motion_waits_for_approval` |
| H3 | Runaway jog | A jog keeps going (lost key-up, lost network) or is far too long | Jogs are clamped to travel with a 0.5 mm inset (`safety::clamp_jog`); agents get distance jogs only, capped by `agent_max_jog_mm` (default 100 mm); continuous jog exists only for people and needs a keep-alive every 0.5 s, else a dead-man sends jog-cancel | `safety::tests::jog_clamp`, `sim_service::jog_is_clamped_to_travel`, `sim_service::continuous_jog_stops_without_keepalive`, `sim_service::agent_motion_waits_for_approval` |
| H4 | Lost connection mid-job | Controller keeps cutting what is buffered, or position becomes unknown | Missing status reports for 5 s or a closed link marks the machine disconnected and the job failed; nothing auto-resumes; the next pre-run check warns `connection_lost` until the machine is homed again | `sim_controller::lost_connection_is_reported` |
| H5 | Spindle on during setup | Hand near a spinning bit while probing, homing or jogging | `probe` and `home` refuse while the spindle runs; agent `jog`, `goto` and `job_outline` refuse while the spindle runs; spindle-on and coolant-on are motion-class actions that need approval for agents | `sim_service::probe_xyz_sets_zero_on_the_plate` (refusal part) |
| H6 | Agent acts without a person | An agent moves the machine while nobody watches | Every motion-class operation (jog, goto, home, run, resume, probe, spindle on, macro, motion console lines) from an agent waits for a person to approve it in the UI or with `xsender approve <id>` (`agent_confirm_motion`, default on, per machine). Settings changes from agents always need approval. Agents cannot call `approve`, `deny`, `policy_set` or `config_set` | `sim_service::agent_motion_waits_for_approval` |
| H7 | Hold or stop is late | Stop waits behind queued lines while the machine keeps moving | Real-time bytes (hold, resume, reset, jog cancel, overrides) use their own channel and are written before any queued line (`controller::Actor::run`, biased select). Stop = hold, wait for the hold to finish, then soft reset and drop the queue. Hold and stop never need approval | `sim_service::hold_and_reset_work_with_a_full_queue`, `sim_controller::stop_halts_and_resets` |
| H8 | Bad G-code mid-job | Controller rejects a line and the rest of the job runs out of context | A job line error holds the machine and pauses the job with the line number; `job_dry_run check=true` streams the file through controller check mode first | `sim_service::dry_run_check_mode_finds_bad_lines` |
| H9 | Probe misses the plate | Bit drives into the plate or stock | Probing uses `G38.2` with a bounded distance; no touch = alarm and the routine stops before setting any offset | `sim_service::probe_fails_cleanly_without_contact` |
| H10 | Start-from-line in the wrong state | Spindle off, wrong units or a plunge at the wrong place | Start-from-line restores units, plane, distance mode, WCS, feed, spindle and coolant, lifts to safe height, moves in XY, then plunges at feed | `sim_service::start_from_line_restores_state` |
| H11 | Unlock after a limit alarm | `$X` after a hard or soft limit leaves the controller waiting ("Reset to continue"), or a person unlocks a machine whose position is lost | `unlock` sends a soft reset first for alarms 1, 2 and 10; alarm 11 (homing required) offers Home instead of Unlock in the window | `parity_position::soft_limit_alarm_has_plain_description_and_unlock`, `parity_position::homing_required_alarm_is_reported`, `ui_info::alarm_shows_description_and_offers_unlock_or_home` |
| H12 | Wrong work offset after a job | M2/M30 switch grbl back to G54, so the next job in G55 cuts at the G54 zero | xsender puts back the work offset the job started in (option `revert_wcs_at_end` keeps the firmware behaviour) | `parity_position::work_offsets_select_and_restore_after_m30` |
| H13 | Stuck hold-to-jog in the window | A lost button or key release leaves a continuous jog running | The window sends `jog_stop` on release and keep-alives only while held; the core dead-man cancels the jog 0.5 s after the last keep-alive | `ui_jog::holding_a_button_jogs_until_release`, `ui_jog::keyboard_tap_steps_and_hold_jogs_continuously`, `sim_service::continuous_jog_stops_without_keepalive` |
| H14 | Feed faster than the machine | A typed or agent feed above the axis maximum stalls motors | Jog and go-to feeds are capped to the slowest of `$110-$112` | `parity_jog::a_axis_jog_is_sent_without_clamping` |
| H15 | A key meant for a text box acts on the machine | Escape pressed to leave a text box also ran the "stop job" shortcut; typed letters could jog | Shortcuts are skipped while a text box has focus and in the frame right after it loses focus | `ui_job::job_settings_check_on_load_and_automations` |
| H16 | Pause code runs while the machine still moves | A pause automation (for example lift Z) runs into lines still in the controller | With pause code set, xsender stops feeding lines, waits until every sent line is done and the machine is idle, then sends the pause code; the resume code finishes (`G4 P0` sync) before the job goes on | `parity_job::automations_run_at_start_pause_resume_and_stop` |
| H17 | Half-applied firmware settings | A person edits several related settings (for example steps and travel) and only some reach the board | Firmware setting edits wait until "Apply all"; leaving the page asks to apply or discard; restoring firmware defaults needs a second click | `ui_settings::typed_inputs_hold_changes_until_applied`, `ui_settings::leaving_with_changes_asks_first`, `ui_settings::snapshot_reset_one_and_firmware_reset` |
| H18 | Wrong cut depth after a tool change | A new tool of another length goes back into the work with the old Z zero | The helper refuses to continue until Z for the new tool is set (probe or zero), unless the person confirms a second time; Z is set from the reported touch point, so a probe that stops late does not shift it | `parity_toolchange::fixed_sensor_measures_both_tools_and_keeps_z`, `ui_toolchange::helper_walks_through_the_steps_and_guards_continue`, `ui_toolchange::skipping_needs_a_second_click_and_steps_can_hide` |
| H19 | Spindle not at speed when the job goes on after a tool change | The spindle was stopped for the change and the tool plunges while it spins up | On continue, the spindle is started at the old speed and xsender waits the spindle delay before moving down | `parity_toolchange::fixed_sensor_measures_both_tools_and_keeps_z` |
| H20 | Laser fires during an outline nobody watches | An agent traces the outline with the laser lit | A lit outline needs a person: agent calls wait for approval, and with approval off they are refused; the laser is lit only after the move to the start, on feed moves, and switched off (M5) at the end | `parity_extras::laser_outline_keeps_the_laser_on_at_low_power` |
| H21 | Rotary mode leaves the Y axis with rotary settings | A rotary on the Y port: rotary mode writes degree values into $101/$111 and switches limits; if they stay, the next flat job moves Y wrong by a large factor | The machine's own $101/$111/$20/$21 are read and saved before the swap and written back when rotary mode goes off; the mode needs Idle and no job | `parity_rotary::y_port_mode_swaps_settings_and_sends_a_as_y` |
| H22 | A 4-axis program turns the Y motor | A program moves A and Y together while the rotary sits on the Y port, so A moves would drive the Y motor | The pre-run check blocks the run (rotary_four_axis); the window warns at load | `parity_rotary::y_port_mode_swaps_settings_and_sends_a_as_y` |
| H23 | A moves go to Y on a board with its own A axis | gSender rewrote A as Y on plain grbl, which turned TTC450 Ultra Y motors | A is rewritten only for a Y-port rotary; Auto uses the A axis when the board reports one (AXS or $103) | `parity_rotary::a_axis_board_sends_a_as_a` |
| H24 | A machine profile writes wrong firmware values | A person or agent applies a profile to a machine that differs from it | Firmware values are written only on request (a second click in the window; `apply_settings` in CLI and MCP, a Settings-risk call that agents must have approved); the old values come back; values nobody published (steps per mm on the Ultra and 6050) are never written; no profile change while rotary mode is on | `parity_rotary::twotrees_ultra_profile_sets_travel_and_rotary` |
| H25 | Stopping a job loses the machine position | Stop sends a reset while the machine still moves (slow acceleration, heavy gantry): grbl goes to alarm and the home position is lost; the stop code then runs into the alarm | Stop sends feed hold and resets only when the machine reports it is at rest (Hold:0 or Idle), with a 10 s fallback; the stop code runs only when the machine is Idle; the job-stopped event goes out once | `parity_job::automations_run_at_start_pause_resume_and_stop` |
| H26 | Resume goes on past a rejected line | After a controller error pauses the job, a resume from a key or a second Resume button skips the bad line without asking; Space, meant to pause, resumes instead | Every resume path (top bar, action bar, program card, Big progress, Ctrl+8) goes through one function: an error pause asks "Skip line N?" and resumes only on "Yes, skip it"; a bare Space only pauses; Resume is off in alarm, with the door open and while a job stops; the hold toggle resumes only with no dialog open and no text box in use | `ui_job::every_resume_path_asks_before_skipping_a_rejected_line`, `ui_job::resume_waits_in_alarm_and_with_the_door_open`, `ui_safety::space_on_a_focused_button_presses_the_button_not_the_shortcut`, `ui_safety::hold_toggle_resumes_only_through_the_normal_checks` |
| H27 | Stop is behind a dialog | A confirm or approval dialog blocks the rest of the window, so Stop job and Stop now cannot be clicked while it is open | The safety buttons sit in a layer above every dialog, in the top bar and in the narrow action bar | `ui_safety::stop_job_and_stop_now_stay_clickable_with_every_dialog_open` |
| H28 | A stray Escape stops the job | Escape pressed to close something that already closed stops a running job | Escape stops a job only on a second press within 1 s ("Press Escape again to stop the job"); with no job it does nothing | `ui_safety::escape_stops_only_with_a_second_press_within_a_second`, `ui_safety::escape_closes_an_open_menu_without_stopping_the_job` |
| H29 | Undo of a zero shifts the zero | Undo re-typed the old reading at the current spot, so after a probe or a jog the restored zero is off by the distance moved | Undo restores the old work offset (machine position minus the old offset); it is dropped when the machine moves, the work offset or job state changes or the machine reconnects, and it is off while zero may not change | `ui_position::zero_undo_restores_the_old_offset_and_goes_when_the_machine_moves`, `ui_position::zero_undo_waits_while_zero_may_not_change`, `ui_probe::confirm_clears_the_circuit_test_and_the_result_card_can_undo`, `ui_probe::probe_undo_goes_once_the_machine_moves_and_the_key_start_has_an_undo` |
| H30 | An old tool-change answer opens Continue | The window shows the last tool change's finished steps, so Continue opens before Z is set for the new tool | The helper's state counts only when it is active and names this tool and line; a first-tool choice keeps Continue shut; step buttons and "Go on anyway" wait while a step runs or the controller holds | `ui_toolchange::an_old_tool_change_answer_never_opens_continue`, `ui_toolchange::a_first_tool_choice_keeps_continue_shut`, `ui_toolchange::step_buttons_and_go_on_anyway_wait_while_busy_or_held` |
| H31 | One tap jogs twice | A mouse or touch tap whose press and release fall in different frames sent a step and a second step | A tap that ended a press sends nothing more on its click | `ui_jog::a_mouse_tap_on_a_jog_key_sends_one_step` |
| H32 | The keyboard approves an agent's motion | Shift+Enter, meant for something else, allowed an agent request | Only a click allows; Enter denies when nothing is focused; Shift+Enter does nothing in the dialog | `ui_shell::the_keyboard_never_allows_an_agent_request`, `ui_shell::approval_enter_denies_and_allow_waits_for_a_free_machine` |
| H33 | A side control changes the machine mid-job | Firmware writes, Sleep or Reboot, the spindle picker, calibration moves, the outline, a console axis word or a disconnect act while a job runs or the machine moves | Each goes through the window's gates: writes and Sleep/Reboot need a quiet machine (and Sleep/Reboot a confirm); moves need a free machine; the spindle picker waits for the job; a console line that could move asks during a job; Disconnect asks while a job is active or the machine moves | `ui_settings::firmware_writes_and_section_tests_wait_for_a_quiet_machine`, `ui_settings::helper_moves_wait_while_the_machine_is_busy`, `ui_info::sleep_and_reboot_wait_for_the_job_and_can_be_cancelled`, `ui_spindle::active_spindle_choice_waits_for_the_job`, `ui_safety::console_asks_before_an_axis_word_during_a_paused_job`, `ui_shell::disconnect_asks_while_the_machine_moves_without_a_job`, `ui_rotary::rotary_page_cannot_be_hidden_with_rotary_on_during_a_job` |

## Approval flow for agents

1. The agent calls a motion tool, for example `jog`.
2. xsender creates an approval request and shows it in the UI and in
   `xsender approvals`. The MCP call waits up to two minutes.
3. A person approves (UI button, or `xsender approve <id>`, which asks on the
   terminal) or denies.
4. If the wait ran out, the tool returns `APPROVAL_PENDING id=N`; the agent calls
   the same tool again with `approval_id: N` after the person approves.

To turn approval off for one machine (for example the simulator), a person runs:

```sh
xsender policy-off            # connected machine
```

## Residual risks

- **A local agent with shell access can reach the daemon socket directly** and so
  bypass the "agents cannot approve" rule. The rule stops an agent that uses the
  MCP tools as intended; it is not a sandbox. Run agents without shell access, or
  in a sandbox without access to `~/.xsender/xsender.sock`, when this matters.
- **Machine travel comes from firmware settings.** Wrong `$130-$132` or `$23`
  values make the bounds check wrong. Without homing, the check cannot run (the
  pre-run report says so).
- **Clamps and fixtures are invisible to xsender.** The envelope check protects
  the machine frame, not the clamps; the outline and dry-run report help a person
  check clearance.
- **Zero undo cannot see every outside change (H29).** The window drops an
  undo when the machine moves or the work offset changes from the window, but
  an agent or the CLI that sets the same axis's zero without moving it is not
  seen, and the window's Undo would then put back the offset from before both
  changes.
- **The emergency stop is the physical E-stop.** Software hold and reset depend on
  a working link.
- **Hold latency is proven only on the simulator.** xsender writes the hold byte
  within 100 ms even with a full queue (tested). The simulator itself reads
  real-time bytes slowly, so there the machine reaches Hold up to about 10 s
  later. Real boards act on the byte in milliseconds, but this is not tested on
  hardware here.
- **A board that never says what it is** is treated as the fallback firmware
  (default grbl). grblHAL-only features are then off; the Info tab marks the
  firmware as "assumed".
