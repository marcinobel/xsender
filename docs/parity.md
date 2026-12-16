# gSender feature parity

Every user-facing gSender feature (v1.6.6, commit 19b19e3), found by reading the
gSender source (`src/`, `packages/`); the raw inventory with gSender file paths is
`docs/gsender-inventory.md`.

Status:
- **done** – xsender has it, and the named test proves it.
- **open** – not built yet.
- **out of scope** – the owner decided xsender will not do it (reason given).

Proof names a test as `path::test_name`. `cargo test -p xsender-core --test parity_doc`
fails if a done row has no proof or names a test that does not exist.
Simulator tests need `scripts/fetch-refs.sh sim`.

**Total 299 · done 245 · open 0 · out of scope 54**

## 1. Connection

| ID | Feature | Status | Proof / reason |
|---|---|---|---|
| conn-serial-port-list | List available USB/serial ports and connect with one click | done | crates/xsender-core/tests/parity_connection.rs::ports_list_reports_recognized_flag;apps/xsender-ui/tests/ui_connection.rs::usb_connect_lists_ports_and_sends_port_and_baud |
| conn-unrecognized-ports | Show "unrecognized" ports separately (non-CNC-looking devices) so they can still be chosen | done | crates/xsender-core/src/transport.rs::cnc_usb_vendors_are_recognized;apps/xsender-ui/tests/ui_connection.rs::usb_connect_lists_ports_and_sends_port_and_baud |
| conn-ethernet | Connect over Ethernet/Telnet to a configurable IP and port (default 192.168.5.1:23) | done | crates/xsender-core/tests/parity_connection.rs::connect_disconnect_and_status_badge;apps/xsender-ui/tests/ui_connection.rs::network_connect_uses_typed_address |
| conn-baud-rate | Choose serial baud rate (default 115200) | done | apps/xsender-ui/tests/ui_connection.rs::usb_connect_lists_ports_and_sends_port_and_baud |
| conn-auto-reconnect | Reconnect automatically to the last-used machine on startup | done | apps/xsender/tests/daemon.rs::daemon_reconnects_to_last_machine_on_start |
| conn-firmware-autodetect | Detect grbl vs grblHAL automatically on connect (banner, `0x87` probe, status report) | done | crates/xsender-core/tests/parity_connection.rs::grbl_banner_is_detected_and_silent_board_uses_fallback;crates/xsender-core/tests/parity_connection.rs::connect_disconnect_and_status_badge |
| conn-firmware-fallback | Choose fallback firmware type if the controller never identifies itself | done | crates/xsender-core/tests/parity_connection.rs::grbl_banner_is_detected_and_silent_board_uses_fallback |
| conn-disconnect | Disconnect from the controller | done | crates/xsender-core/tests/parity_connection.rs::connect_disconnect_and_status_badge;apps/xsender-ui/tests/ui_connection.rs::connection_pill_shows_target_firmware_and_holds_disconnect |
| conn-state-indicator | Connection status indicator and connection info (port, firmware) in top bar | done | apps/xsender-ui/tests/ui_connection.rs::connection_pill_shows_target_firmware_and_holds_disconnect |
| conn-port-disconnected-alert | Alert when the port is lost unexpectedly | done | crates/xsender-core/tests/parity_connection.rs::lost_port_is_reported_as_event;apps/xsender-ui/tests/ui_connection.rs::lost_connection_shows_an_alert |
| conn-initial-config-read | On connect, read `$$`, `$#`, `$I`, `$G` to populate settings/state | done | crates/xsender-core/tests/parity_connection.rs::initial_read_and_grblhal_descriptions |
| conn-grblhal-setting-descriptions | Fetch and cache setting descriptions/groups from firmware (`$ES`/`$EG`-style) for the Config UI | done | crates/xsender-core/tests/parity_connection.rs::initial_read_and_grblhal_descriptions;crates/xsender-core/src/fwinfo.rs::parses_grblhal_enumerations |
| conn-serial-trace-log | Write serial traffic logs to disk for troubleshooting | done | crates/xsender-core/tests/parity_connection.rs::trace_log_writes_traffic_to_disk |

## 2. Machine status and DRO

| ID | Feature | Status | Proof / reason |
|---|---|---|---|
| status-state-badge | Show machine state (Idle, Running, Hold, Jogging, Check, Homing, Sleep, Alarm, Tool Change, Door) | done | apps/xsender-ui/tests/ui_info.rs::state_chip_names_every_controller_state;apps/xsender-ui/tests/ui_connection.rs::connection_pill_shows_target_firmware_and_holds_disconnect |
| status-alarm-description | Show alarm code with plain-language description | done | crates/xsender-core/tests/parity_position.rs::soft_limit_alarm_has_plain_description_and_unlock;apps/xsender-ui/tests/ui_info.rs::alarm_shows_description_and_offers_unlock_or_home |
| status-unlock | Unlock button for Alarm/Hold (`$X` or cycle start) | done | crates/xsender-core/tests/parity_position.rs::soft_limit_alarm_has_plain_description_and_unlock;apps/xsender-ui/tests/ui_info.rs::alarm_shows_description_and_offers_unlock_or_home;apps/xsender-ui/tests/ui_info.rs::hold_offers_resume |
| status-home-on-homing-alarm | When alarm requires homing, button offers Home instead of Unlock | done | crates/xsender-core/tests/parity_position.rs::homing_required_alarm_is_reported;apps/xsender-ui/tests/ui_info.rs::alarm_shows_description_and_offers_unlock_or_home |
| status-machine-info-panel | Machine info panel: active modals (WCS, plane, units, distance, feed, spindle, coolant, probe) | done | apps/xsender-ui/tests/ui_info.rs::info_tab_shows_modes_pins_tool_and_controller_actions;apps/xsender-ui/src/app/info.rs::modal_line_reads_in_plain_words |
| status-pin-states | Live input pin indicators (X/Y/Z/A limit, probe/TLS, door, cycle start, hold, reset) | done | apps/xsender-ui/tests/ui_info.rs::info_tab_shows_modes_pins_tool_and_controller_actions |
| status-current-tool | Show current tool number | done | apps/xsender-ui/tests/ui_info.rs::info_tab_shows_modes_pins_tool_and_controller_actions |
| status-pin-info-panel | Pin the machine-info panel open | done | apps/xsender-ui/tests/ui_info.rs::info_tab_shows_modes_pins_tool_and_controller_actions |
| status-lock-steppers | Toggle "lock stepper motors" (keeps motors energised, `$1=255`) | done | crates/xsender-core/tests/parity_connection.rs::steppers_lock_sleep_full_report_and_reboot;apps/xsender-ui/tests/ui_info.rs::info_tab_shows_modes_pins_tool_and_controller_actions |
| status-spindle-laser-indicator | Top-bar indicator showing spindle/laser on state and speed | done | apps/xsender-ui/tests/ui_info.rs::spindle_or_laser_chip_in_top_bar |
| status-realtime-report | Request a full realtime report (shortcut `` ` ``) | done | crates/xsender-core/tests/parity_connection.rs::steppers_lock_sleep_full_report_and_reboot;apps/xsender-ui/tests/ui_keys.rs::default_bindings_follow_gsender |
| status-soft-reset | Soft reset the controller (Ctrl-X; shortcut `%`) | done | crates/xsender-core/tests/sim_service.rs::hold_and_reset_work_with_a_full_queue;apps/xsender-ui/tests/ui_shell.rs::stop_now_is_a_live_button_in_every_machine_state;apps/xsender-ui/tests/ui_keys.rs::default_bindings_follow_gsender |
| status-sleep | Put controller to sleep (`$SLP`) | done | crates/xsender-core/tests/parity_connection.rs::sleep_is_sent_to_a_grbl_board;apps/xsender-ui/tests/ui_info.rs::info_tab_shows_modes_pins_tool_and_controller_actions |
| status-reboot | Reboot controller (`$REBOOT`) | done | crates/xsender-core/tests/parity_connection.rs::steppers_lock_sleep_full_report_and_reboot;apps/xsender-ui/tests/ui_info.rs::reboot_needs_grblhal |
| dro-work-machine-pos | DRO shows work position and machine position for X/Y/Z(/A) | done | apps/xsender-ui/tests/ui_position.rs::dro_shows_work_and_machine_position_with_chosen_decimals;crates/xsender-core/tests/parity_position.rs::zero_typed_position_and_goto_variants |
| dro-decimal-places | Configure DRO decimal places (1–4) | done | apps/xsender-ui/tests/ui_position.rs::dro_shows_work_and_machine_position_with_chosen_decimals;apps/xsender-ui/tests/ui_prefs.rs::general_options_are_saved |
| dro-units-toggle | Switch display units mm/inch from the DRO unit badge | out of scope | Owner decision 2026-12-13: metric only, inch support removed |
| dro-a-axis | Show A-axis row when a 4th axis/rotary is present | done | apps/xsender-ui/tests/ui_position.rs::a_axis_row_and_jog_buttons_appear_with_a_fourth_axis |

## 3. Jogging

| ID | Feature | Status | Proof / reason |
|---|---|---|---|
| jog-xy-buttons | On-screen jog pad: X±, Y± and four diagonal moves | done | apps/xsender-ui/tests/ui_jog.rs::pad_buttons_step_in_every_direction |
| jog-z-buttons | Z+/Z- jog buttons | done | apps/xsender-ui/tests/ui_jog.rs::pad_buttons_step_in_every_direction |
| jog-a-buttons | A+/A- jog buttons (rotary) | done | apps/xsender-ui/tests/ui_position.rs::a_axis_row_and_jog_buttons_appear_with_a_fourth_axis;crates/xsender-core/tests/parity_jog.rs::a_axis_jog_is_sent_without_clamping |
| jog-step-mode | Single click/tap = one step move of the set distance | done | apps/xsender-ui/tests/ui_jog.rs::pad_buttons_step_in_every_direction |
| jog-continuous-hold | Press and hold = continuous jog after a configurable delay (default 250 ms) | done | apps/xsender-ui/tests/ui_jog.rs::holding_a_button_jogs_until_release;crates/xsender-core/tests/parity_jog.rs::diagonal_continuous_jog_moves_two_axes_and_stops;crates/xsender-core/tests/sim_service.rs::continuous_jog_stops_without_keepalive |
| jog-distance-feed-inputs | Edit XY/Z/A step distance and jog feed rate with +/- inputs | done | apps/xsender-ui/tests/ui_jog.rs::presets_and_step_inputs_change_the_jog |
| jog-presets | Rapid / Normal / Precise speed presets (distance + feed per preset) | done | apps/xsender-ui/tests/ui_jog.rs::presets_and_step_inputs_change_the_jog |
| jog-presets-config | Configure per-preset XY/Z/A distances and feed rates | done | apps/xsender-ui/tests/ui_prefs.rs::machine_safe_height_and_jog_presets_are_saved |
| jog-stop-button | Stop jog button (cancels continuous jog) | done | apps/xsender-ui/tests/ui_jog.rs::pad_buttons_step_in_every_direction |
| jog-keyboard | Jog with keyboard (Shift+arrows, Shift+PgUp/PgDn; Ctrl+4/6 for A); hold for continuous | done | apps/xsender-ui/tests/ui_jog.rs::keyboard_tap_steps_and_hold_jogs_continuously;apps/xsender-ui/tests/ui_jog.rs::every_motion_key_and_button_works_on_a_free_machine;apps/xsender-ui/tests/ui_keys.rs::default_bindings_follow_gsender |
| jog-keyboard-diagonals | Bindable keyboard diagonal jogs and "stop continuous jog" | done | apps/xsender-ui/tests/ui_jog.rs::keyboard_diagonals_and_presets_are_bindable |
| jog-preset-shortcuts | Shortcuts to select Rapid/Normal/Precise and cycle presets (Shift+V/C/X/Z) | done | apps/xsender-ui/tests/ui_jog.rs::keyboard_diagonals_and_presets_are_bindable |
| jog-prevent-past-limits | "Stop jogging past limits": clamp jogs to machine travel | done | crates/xsender-core/tests/sim_service.rs::jog_is_clamped_to_travel;apps/xsender-ui/tests/ui_prefs.rs::safety_rules_turn_on_at_once_and_off_after_a_confirm |
| jog-keepout-warning | Warn when jogging inside the ATC keep-out zone | out of scope | Owner decision 2026-12-07: Sienci-only hardware; none here to test |
| jog-imperial-conversion | Jog values follow chosen display units | out of scope | Owner decision 2026-12-13: metric only, inch support removed |

## 4. Zeroing, homing and work coordinates

| ID | Feature | Status | Proof / reason |
|---|---|---|---|
| zero-axis | Zero a single axis (X/Y/Z/A) at current position (`G10 L20 P0`) | done | crates/xsender-core/tests/parity_position.rs::zero_typed_position_and_goto_variants;apps/xsender-ui/tests/ui_control.rs::zero_axis_buttons_send_zero |
| zero-all | Zero all axes at once | done | crates/xsender-core/tests/parity_position.rs::zero_typed_position_and_goto_variants;apps/xsender-ui/tests/ui_safety.rs::zero_all_asks_first_and_undo_restores_every_axis;apps/xsender-ui/tests/ui_control.rs::zero_axis_buttons_send_zero |
| zero-set-typed-value | Type a value into the DRO to set the current work position to it | done | crates/xsender-core/tests/parity_position.rs::zero_typed_position_and_goto_variants;apps/xsender-ui/tests/ui_position.rs::typed_value_sets_the_current_position |
| zero-goto-axis-zero | Go to X, Y, Z, A or XY zero (with safe Z retract) | done | crates/xsender-core/tests/parity_position.rs::zero_typed_position_and_goto_variants;apps/xsender-ui/tests/ui_keys.rs::default_bindings_follow_gsender |
| zero-goto-location | "Go To" dialog: move to typed coordinates, absolute or relative | done | crates/xsender-core/tests/parity_position.rs::zero_typed_position_and_goto_variants;apps/xsender-ui/tests/ui_position.rs::goto_dialog_sends_absolute_and_relative_moves |
| zero-safe-height | Safe height Z retract before XY go-tos (offset from top when homing enabled) | done | crates/xsender-core/tests/parity_position.rs::zero_typed_position_and_goto_variants;apps/xsender-ui/tests/ui_prefs.rs::machine_safe_height_and_jog_presets_are_saved |
| zero-warn-on-zero | Optional confirmation before setting zero | done | apps/xsender-ui/tests/ui_position.rs::zero_asks_first_when_that_option_is_on;apps/xsender-ui/tests/ui_position.rs::confirm_zero_covers_the_zero_keys_and_cancel_sends_nothing;apps/xsender-ui/tests/ui_prefs.rs::safety_rules_turn_on_at_once_and_off_after_a_confirm |
| zero-wcs-select | Select work coordinate system G54–G59 | done | crates/xsender-core/tests/parity_position.rs::work_offsets_select_and_restore_after_m30;apps/xsender-ui/tests/ui_position.rs::work_offset_menu_selects_g55 |
| zero-revert-workspace | Let M2/M30 reset the workspace back to G54 at job end | done | crates/xsender-core/tests/parity_position.rs::work_offsets_select_and_restore_after_m30;apps/xsender-ui/tests/ui_prefs.rs::general_options_are_saved |
| home-all | Home the machine (`$H`; shortcut Ctrl+Alt+Cmd+H) | done | crates/xsender-core/tests/parity_position.rs::homing_required_alarm_is_reported;apps/xsender-ui/tests/ui_info.rs::alarm_shows_description_and_offers_unlock_or_home;apps/xsender-ui/tests/ui_keys.rs::default_bindings_follow_gsender |
| home-single-axis | Toggle DRO into "Home" mode to home individual axes (`$HX` etc.) | done | crates/xsender-core/tests/parity_position.rs::single_axis_homing_and_corners;apps/xsender-ui/tests/ui_position.rs::home_row_homes_single_axes_and_corners_rapid |
| home-corner-rapids | Rapid to machine corners (back-left, back-right, front-left, front-right) | done | crates/xsender-core/tests/parity_position.rs::single_axis_homing_and_corners;apps/xsender-ui/tests/ui_position.rs::home_row_homes_single_axes_and_corners_rapid |
| home-park | Go to a saved park location; set it in Config | done | crates/xsender-core/tests/parity_position.rs::zero_typed_position_and_goto_variants;apps/xsender-ui/tests/ui_position.rs::home_row_homes_single_axes_and_corners_rapid |

## 5. Probing

| ID | Feature | Status | Proof / reason |
|---|---|---|---|
| probe-routines | Probe routines: Z, XYZ, XY, X, Y | done | crates/xsender-core/tests/sim_service.rs::probe_xyz_sets_zero_on_the_plate;crates/xsender-core/tests/parity_probe.rs::single_axis_routines_touch_one_wall;crates/xsender-core/tests/parity_probe.rs::corner_choice_sets_zero_at_that_corner;apps/xsender-ui/tests/ui_probe.rs::routines_corners_and_bits_go_into_the_probe_call |
| probe-touchplate-standard | Standard touch block (configurable Z and XY thickness) | done | crates/xsender-core/tests/sim_service.rs::probe_xyz_sets_zero_on_the_plate;apps/xsender-ui/tests/ui_probe.rs::plate_switcher_limits_routines_and_shows_plate_sizes |
| probe-touchplate-autozero | AutoZero touch plate with Auto/Tip bit-diameter detection | out of scope | Owner decision 2026-12-07: Sienci-only hardware; none here to test |
| probe-touchplate-zprobe | Z-only probe puck | done | crates/xsender-core/tests/parity_probe.rs::z_puck_and_3d_probe_plates;apps/xsender-ui/tests/ui_probe.rs::plate_switcher_limits_routines_and_shows_plate_sizes |
| probe-touchplate-3d | 3D touch probe with tip diameter, XY retract, Z offset | done | crates/xsender-core/tests/parity_probe.rs::z_puck_and_3d_probe_plates;crates/xsender-core/src/generators.rs::plate_kinds_change_the_routine;apps/xsender-ui/tests/ui_probe.rs::plate_switcher_limits_routines_and_shows_plate_sizes |
| probe-touchplate-bitzero | BitZero plate (XYZ and Z-only thickness) | out of scope | Owner decision 2026-12-07: Sienci-only hardware; none here to test |
| probe-corner-select | Choose probing corner (BL/TL/TR/BR) | done | crates/xsender-core/tests/parity_probe.rs::corner_choice_sets_zero_at_that_corner;apps/xsender-ui/tests/ui_probe.rs::routines_corners_and_bits_go_into_the_probe_call |
| probe-bit-diameter | Select bit diameter (list, custom value, or Auto/Tip) | done | apps/xsender-ui/tests/ui_probe.rs::routines_corners_and_bits_go_into_the_probe_call;crates/xsender-core/tests/sim_service.rs::probe_xyz_sets_zero_on_the_plate |
| probe-plate-switcher | Optional quick switcher between touch-plate types on the Probe tab | done | apps/xsender-ui/tests/ui_probe.rs::plate_switcher_limits_routines_and_shows_plate_sizes |
| probe-connection-test | Continuity check: confirm probe circuit before running | done | crates/xsender-core/tests/parity_probe.rs::plan_shows_the_routine_without_moving_and_circuit_test_reads_the_pin;apps/xsender-ui/tests/ui_probe.rs::circuit_test_reports_and_pin_state_shows |
| probe-pin-status | Live probe pin indicator in Config | done | apps/xsender-ui/tests/ui_probe.rs::circuit_test_reports_and_pin_state_shows;apps/xsender-ui/tests/ui_info.rs::info_tab_shows_modes_pins_tool_and_controller_actions |
| probe-settings | Fast/slow find feed, retraction, probe distance, movement speed, final Z retract | done | crates/xsender-core/tests/parity_probe.rs::probe_settings_travel_feed_and_final_lift;apps/xsender-ui/tests/ui_probe.rs::probe_settings_are_saved |
| probe-preview-animation | Animated preview of the selected routine before running | done | crates/xsender-core/tests/parity_probe.rs::plan_shows_the_routine_without_moving_and_circuit_test_reads_the_pin;apps/xsender-ui/tests/ui_probe.rs::preview_plays_once_then_rests_on_numbered_steps |
| probe-run-confirm | Run/confirm probe dialog; probe-related keyboard shortcuts | done | apps/xsender-ui/tests/ui_probe.rs::routines_corners_and_bits_go_into_the_probe_call;apps/xsender-ui/tests/ui_probe.rs::probe_shortcuts_open_and_start |
| probe-invert-pin | Probe pin invert and related firmware settings in Config | done | apps/xsender-ui/tests/ui_probe.rs::probe_pin_invert_is_a_firmware_checkbox |

## 6. File loading and file info

| ID | Feature | Status | Proof / reason |
|---|---|---|---|
| file-load | Load a G-code file from disk (shortcut Shift+L) | done | crates/xsender-core/tests/parity_job.rs::file_load_reload_recent_and_check_on_load;apps/xsender-ui/tests/ui_job.rs::program_menu_opens_recent_files_reloads_and_closes;apps/xsender-ui/src/keymap.rs::every_default_binding_parses_and_has_an_action |
| file-unload | Unload/close the current file (Shift+K) | done | crates/xsender-core/tests/parity_job.rs::file_load_reload_recent_and_check_on_load;apps/xsender-ui/tests/ui_job.rs::program_menu_opens_recent_files_reloads_and_closes |
| file-reload | Reload the current file from disk | done | crates/xsender-core/tests/parity_job.rs::file_load_reload_recent_and_check_on_load;apps/xsender-ui/tests/ui_job.rs::program_menu_opens_recent_files_reloads_and_closes |
| file-recent | Recent files list for quick reopening | done | crates/xsender-core/tests/parity_job.rs::file_load_reload_recent_and_check_on_load;apps/xsender-ui/tests/ui_job.rs::program_menu_opens_recent_files_reloads_and_closes |
| file-info-summary | File info: estimated run time, feed rates, spindle speeds, tools used | done | crates/xsender-gcode/tests/gsender_oracle.rs::line_counts_and_bounds_match_gsender;apps/xsender-ui/tests/ui_job.rs::facts_fit_check_on_load_and_test_run |
| file-info-bounds | Job size and min/max bounds per axis | done | crates/xsender-gcode/tests/gsender_oracle.rs::line_counts_and_bounds_match_gsender;apps/xsender-ui/tests/ui_job.rs::facts_fit_check_on_load_and_test_run |
| file-time-estimate | Time estimate computed from parsed G-code and machine accel/feeds | done | crates/xsender-gcode/src/interp.rs::linear_bounds_and_time;apps/xsender-ui/tests/ui_job.rs::facts_fit_check_on_load_and_test_run |
| file-gcode-editor | Built-in G-code editor with search and save back to file | done | apps/xsender-ui/tests/ui_job.rs::editor_finds_text_and_saves_the_program |
| file-check-on-load | Optionally run Check Mode (`$C`) validation whenever a file is loaded | done | crates/xsender-core/tests/parity_job.rs::file_load_reload_recent_and_check_on_load;apps/xsender-ui/tests/ui_job.rs::job_settings_check_on_load_and_automations |
| file-warn-bad-file | Warn about invalid/unsupported commands found when opening | done | crates/xsender-gcode/src/parse.rs::invalid_token_flagged;apps/xsender-ui/tests/ui_job.rs::facts_fit_check_on_load_and_test_run |
| file-warn-soft-limits | Warn if the toolpath exceeds machine limits from current zero | done | crates/xsender-core/tests/sim_service.rs::preflight_blocks_out_of_bounds_and_reports_envelope;apps/xsender-ui/tests/ui_job.rs::facts_fit_check_on_load_and_test_run |
| file-rotary-detect | Detect rotary/4-axis files and prompt to switch to rotary mode | done | crates/xsender-gcode/src/interp.rs::a_moves_kinds_and_cylinder_diameter;crates/xsender-core/tests/parity_rotary.rs::a_axis_board_sends_a_as_a;apps/xsender-ui/tests/ui_rotary.rs::rotary_file_prompt_and_shortcut;apps/xsender-ui/tests/ui_rotary.rs::y_port_rotary_shows_an_a_row_and_four_axis_warning |
| file-watch-directory | Watch a folder for G-code files (server API; UI component present but not mounted) | done | crates/xsender-core/tests/parity_extras.rs::watch_folder_lists_gcode_newest_first;apps/xsender-ui/tests/ui_display.rs::watched_folder_menu_and_laser_outline_power |
| file-gcode-download | Download the currently loaded G-code via API | done | crates/xsender-core/tests/parity_job.rs::file_load_reload_recent_and_check_on_load |

## 7. Visualizer

| ID | Feature | Status | Proof / reason |
|---|---|---|---|
| vis-3d-toolpath | 3D toolpath preview (three.js) with grid, limits box, axes – xsender: orthographic 3D drawn with egui | done | apps/xsender-ui/tests/ui_view.rs::draws_the_program_with_progress_tool_colours_and_name;apps/xsender-ui/tests/ui_job.rs::facts_fit_check_on_load_and_test_run |
| vis-camera-views | Preset views: 3D, Top, Front, Left, Right | done | apps/xsender-ui/src/viewport.rs::preset_views_look_along_the_right_axes;apps/xsender-ui/tests/ui_view.rs::view_buttons_zoom_cycle_and_options |
| vis-zoom-pan-rotate | Zoom in/out/fit, pan, rotate, reset view (mouse + shortcuts) | done | apps/xsender-ui/tests/ui_view.rs::mouse_rotates_pans_and_zooms;apps/xsender-ui/tests/ui_view.rs::view_buttons_zoom_cycle_and_options |
| vis-cycle-views | Shortcut to cycle views | done | apps/xsender-ui/src/viewport.rs::preset_views_look_along_the_right_axes;apps/xsender-ui/tests/ui_view.rs::view_buttons_zoom_cycle_and_options |
| vis-live-progress | Live cutting-tool position and processed path highlighting during job | done | apps/xsender-ui/tests/ui_view.rs::draws_the_program_with_progress_tool_colours_and_name |
| vis-laser-pointer | Laser-dot pointer instead of end mill in laser mode | done | apps/xsender-ui/tests/ui_view.rs::lightweight_levels_and_laser_dot |
| vis-hide-processed | Hide already-processed lines | done | apps/xsender-ui/tests/ui_view.rs::draws_the_program_with_progress_tool_colours_and_name;apps/xsender-ui/tests/ui_view.rs::view_buttons_zoom_cycle_and_options |
| vis-lightweight-mode | Lightweight mode (feather): Light = 2D/SVG view, Everything = visualizer off | done | apps/xsender-ui/tests/ui_view.rs::lightweight_levels_and_laser_dot;apps/xsender-ui/tests/ui_keys.rs::default_bindings_follow_gsender |
| vis-theme | Visualizer colour theme Light/Dark (independent of app theme) | done | apps/xsender-ui/tests/ui_view.rs::draws_the_program_with_progress_tool_colours_and_name |
| vis-tool-colours | Colour toolpath segments per tool change | done | apps/xsender-ui/tests/ui_view.rs::view_buttons_zoom_cycle_and_options |
| vis-rotary-render | Render rotary jobs as cylinder; optional diameter offset for non-centre-zero files | done | apps/xsender-ui/src/viewport.rs::rotary_moves_wrap_around_x;apps/xsender-ui/tests/ui_rotary.rs::rotary_file_wraps_around_x_in_the_3d_view |
| vis-file-name | Show loaded file name overlay | done | apps/xsender-ui/tests/ui_view.rs::draws_the_program_with_progress_tool_colours_and_name |
| vis-web-worker-parse | Parse/render large files in a background worker with loading progress – xsender: background thread with a "Reading the program…" note, no percentage | done | apps/xsender-ui/tests/ui_view.rs::reading_note_while_the_program_loads |

## 8. Job run and control

| ID | Feature | Status | Proof / reason |
|---|---|---|---|
| job-start | Start job (shortcut `~`) | done | apps/xsender/tests/mcp_e2e.rs::agent_runs_a_job_through_mcp_alone;apps/xsender-ui/tests/ui_safety.rs::run_key_runs_a_program_that_fits;apps/xsender-ui/tests/ui_job.rs::run_outline_style_and_speed |
| job-pause | Pause/feed hold (shortcut `!`) | done | apps/xsender/tests/mcp_e2e.rs::agent_runs_a_job_through_mcp_alone;apps/xsender-ui/tests/ui_job.rs::hold_toggle_clear_error_and_override_shortcuts |
| job-resume | Resume from pause/hold | done | apps/xsender/tests/mcp_e2e.rs::agent_runs_a_job_through_mcp_alone;apps/xsender-ui/tests/ui_job.rs::program_pause_explains_and_resumes_with_one_click;apps/xsender-ui/tests/ui_shell.rs::top_bar_resume_resumes_a_paused_job |
| job-stop | Stop job (shortcut `@`) | done | crates/xsender-core/tests/sim_controller.rs::stop_halts_and_resets;apps/xsender-ui/tests/ui_shell.rs::hold_and_stops_call_the_right_operations;apps/xsender-ui/tests/ui_job.rs::program_pause_explains_and_resumes_with_one_click |
| job-progress | Progress bar, percent, elapsed and remaining time, line counts | done | crates/xsender-core/tests/sim_controller.rs::home_zero_run_pause_resume_complete;apps/xsender-ui/tests/ui_job.rs::big_progress_shows_percent_and_time_left |
| job-start-from-line | Start from line with safe height; suggests last stopped line minus 10; restores modal state first | done | crates/xsender-core/tests/sim_service.rs::start_from_line_restores_state;apps/xsender-ui/tests/ui_job.rs::summary_at_job_end_and_restart_near_the_stop_line |
| job-outline | Run outline of the job area | done | crates/xsender-core/tests/sim_service.rs::outline_traces_bounds;apps/xsender-ui/tests/ui_job.rs::run_outline_style_and_speed |
| job-outline-style | Outline style: Detailed, Square, Rapidless Square | done | crates/xsender-core/src/generators.rs::outline_square_and_hull;apps/xsender-ui/tests/ui_job.rs::run_outline_style_and_speed |
| job-outline-speed | Outline feed rate (0 = rapid) | done | crates/xsender-core/tests/sim_service.rs::outline_traces_bounds;apps/xsender-ui/tests/ui_job.rs::run_outline_style_and_speed |
| job-check-mode | Check mode / test run: toggle `$C`, run file without motion, return to normal | done | crates/xsender-core/tests/sim_service.rs::dry_run_check_mode_finds_bad_lines;apps/xsender-ui/tests/ui_job.rs::facts_fit_check_on_load_and_test_run |
| job-m0-m1-pause | Pause on M0/M1 with a dialog to continue or stop | done | crates/xsender-core/tests/parity_job.rs::m0_pauses_and_bad_lines_stop_the_job_with_the_line_number;apps/xsender-ui/tests/ui_job.rs::program_pause_explains_and_resumes_with_one_click |
| job-invalid-line-warning | Warn about invalid lines during a run | done | crates/xsender-core/tests/parity_job.rs::m0_pauses_and_bad_lines_stop_the_job_with_the_line_number;apps/xsender-ui/tests/ui_job.rs::error_pause_shows_the_rejected_line_and_skips_on_a_second_click |
| job-streaming | Buffered/character-counting G-code streaming with queue handling | done | crates/xsender-core/tests/sim_service.rs::hold_and_reset_work_with_a_full_queue;apps/xsender/tests/mcp_e2e.rs::agent_runs_a_job_through_mcp_alone |
| job-automations | Automations: G-code run at File start, pause, resume, stop/end | done | crates/xsender-core/tests/parity_job.rs::automations_run_at_start_pause_resume_and_stop;apps/xsender-ui/tests/ui_job.rs::job_settings_check_on_load_and_automations |
| job-end-summary | Job end summary popup (time, status) | done | crates/xsender-core/tests/parity_job.rs::finished_job_is_recorded_and_overrides_step_by_one_and_ten;apps/xsender-ui/tests/ui_job.rs::summary_at_job_end_and_restart_near_the_stop_line |
| job-global-stop-hold | Feed-hold toggle shortcut (Ctrl+8, virtual stop toggle) | done | apps/xsender-ui/tests/ui_job.rs::hold_toggle_clear_error_and_override_shortcuts |
| job-clear-error | Clear error shortcut (`*`) | done | apps/xsender-ui/tests/ui_job.rs::hold_toggle_clear_error_and_override_shortcuts |
| job-woodcutting-progress | Alternate "woodcutting" progress display | done | apps/xsender-ui/tests/ui_job.rs::big_progress_shows_percent_and_time_left |

## 9. Overrides

| ID | Feature | Status | Proof / reason |
|---|---|---|---|
| ovr-feed-slider | Feed override slider during job | done | apps/xsender-ui/tests/ui_job.rs::override_sliders_and_one_percent_steps;crates/xsender-core/tests/sim_service.rs::overrides_change_status |
| ovr-feed-steps | Feed override +/-1% and +/-10% and reset to 100% (bindable shortcuts) | done | crates/xsender-core/tests/parity_job.rs::finished_job_is_recorded_and_overrides_step_by_one_and_ten;apps/xsender-ui/tests/ui_job.rs::override_sliders_and_one_percent_steps |
| ovr-spindle-slider | Spindle/laser power override slider | done | apps/xsender-ui/tests/ui_job.rs::override_sliders_and_one_percent_steps;crates/xsender-core/tests/sim_service.rs::overrides_change_status |
| ovr-spindle-steps | Spindle override +/-1%, +/-10%, reset (bindable shortcuts) | done | crates/xsender-core/tests/parity_job.rs::finished_job_is_recorded_and_overrides_step_by_one_and_ten;apps/xsender-ui/tests/ui_job.rs::override_sliders_and_one_percent_steps |
| ovr-rapid | Rapid override (server command) | done | crates/xsender-core/tests/parity_job.rs::finished_job_is_recorded_and_overrides_step_by_one_and_ten;apps/xsender-ui/tests/ui_job.rs::override_sliders_and_one_percent_steps |

## 10. Spindle and laser

| ID | Feature | Status | Proof / reason |
|---|---|---|---|
| spindle-cw-ccw-stop | Spindle CW (M3), CCW (M4), stop (M5) buttons and shortcuts | done | crates/xsender-core/tests/parity_spindle.rs::spindle_buttons_and_jobs_wait_for_spindle_speed;apps/xsender-ui/tests/ui_spindle.rs::spindle_speed_direction_stop_and_range;apps/xsender-ui/tests/ui_spindle.rs::spindle_and_coolant_shortcuts |
| spindle-speed-set | Set spindle speed with slider or typed number (input type configurable) | done | apps/xsender-ui/tests/ui_spindle.rs::spindle_speed_direction_stop_and_range;apps/xsender-ui/tests/ui_spindle.rs::speed_slider_option |
| spindle-min-max | Min/max spindle speed (synced to `$30/$31`) | done | apps/xsender-ui/tests/ui_spindle.rs::spindle_speed_direction_stop_and_range;crates/xsender-core/tests/parity_spindle.rs::laser_mode_swaps_ranges_applies_offset_and_test_fires |
| spindle-dwell | Insert dwell after spindle start commands | done | crates/xsender-core/tests/parity_spindle.rs::spindle_buttons_and_jobs_wait_for_spindle_speed;apps/xsender-ui/tests/ui_spindle.rs::panels_can_be_hidden_and_settings_are_saved |
| spindle-tab-toggle | Show/hide Spindle/Laser tab | done | apps/xsender-ui/tests/ui_spindle.rs::panels_can_be_hidden_and_settings_are_saved |
| spindle-select | Select active spindle from firmware's spindle list (`M104 Q`, `$spindles`) | done | crates/xsender-core/tests/parity_spindle.rs::spindles_are_listed_and_selected;apps/xsender-ui/tests/ui_spindle.rs::active_spindle_choice_on_grblhal |
| spindle-test-wizard | Spindle test buttons in Config (M3/M4/M5) | done | apps/xsender-ui/tests/ui_settings.rs::section_tools_test_spindle_outputs_limits_and_axes |
| spindle-pwm-settings | Spindle PWM settings in Config (`$9`, `$16`, `$33-$36`, `$709`) | done | apps/xsender-ui/tests/ui_settings.rs::sections_search_and_changed_only;apps/xsender-ui/tests/ui_settings.rs::typed_inputs_hold_changes_until_applied |
| spindle-modbus-settings | Modbus/VFD spindle settings in Config (`$340`, `$374`, `$375`, `$462-$479`) | done | apps/xsender-ui/tests/ui_settings.rs::typed_inputs_hold_changes_until_applied;crates/xsender-core/tests/parity_settings.rs::grbl_boards_get_groups_and_input_types |
| laser-mode-toggle | Switch between spindle and laser mode (toggles `$32`, swaps min/max, applies laser offset) | done | crates/xsender-core/tests/parity_spindle.rs::laser_mode_swaps_ranges_applies_offset_and_test_fires;apps/xsender-ui/tests/ui_spindle.rs::laser_mode_power_and_test_fire |
| laser-power | Set laser power and turn laser on/off | done | apps/xsender-ui/tests/ui_spindle.rs::laser_mode_power_and_test_fire |
| laser-test-fire | Laser test fire at chosen power for a set duration | done | crates/xsender-core/tests/parity_spindle.rs::laser_mode_swaps_ranges_applies_offset_and_test_fires;apps/xsender-ui/tests/ui_spindle.rs::laser_mode_power_and_test_fire |
| laser-offset | Laser X/Y offset from spindle, applied to WCS on mode switch | done | crates/xsender-core/tests/parity_spindle.rs::laser_mode_swaps_ranges_applies_offset_and_test_fires;apps/xsender-ui/tests/ui_spindle.rs::panels_can_be_hidden_and_settings_are_saved |
| laser-min-max-power | Laser min/max power settings | done | crates/xsender-core/tests/parity_spindle.rs::laser_mode_swaps_ranges_applies_offset_and_test_fires;apps/xsender-ui/tests/ui_spindle.rs::laser_mode_power_and_test_fire |
| laser-outline-on | Keep laser on (low power) during outline | done | crates/xsender-core/tests/parity_extras.rs::laser_outline_keeps_the_laser_on_at_low_power;apps/xsender-ui/tests/ui_display.rs::watched_folder_menu_and_laser_outline_power |
| laser-config-test | Laser test button in Config | done | apps/xsender-ui/tests/ui_settings.rs::section_tools_test_spindle_outputs_limits_and_axes |

## 11. Coolant and accessory outputs

| ID | Feature | Status | Proof / reason |
|---|---|---|---|
| coolant-mist | Mist coolant on (M7) button and shortcut | done | crates/xsender-core/tests/parity_spindle.rs::coolant_mist_flood_and_off;apps/xsender-ui/tests/ui_spindle.rs::coolant_buttons_and_state |
| coolant-flood | Flood coolant on (M8) button and shortcut | done | crates/xsender-core/tests/parity_spindle.rs::coolant_mist_flood_and_off;apps/xsender-ui/tests/ui_spindle.rs::coolant_buttons_and_state;apps/xsender-ui/tests/ui_spindle.rs::spindle_and_coolant_shortcuts |
| coolant-off | Coolant off (M9) | done | crates/xsender-core/tests/parity_spindle.rs::coolant_mist_flood_and_off;apps/xsender-ui/tests/ui_spindle.rs::coolant_buttons_and_state |
| coolant-state | Show active coolant state from modal | done | crates/xsender-core/tests/parity_spindle.rs::coolant_mist_flood_and_off;apps/xsender-ui/tests/ui_spindle.rs::coolant_buttons_and_state |
| coolant-tab-toggle | Show/hide Coolant tab | done | apps/xsender-ui/tests/ui_spindle.rs::panels_can_be_hidden_and_settings_are_saved |
| aux-output-test | Test accessory outputs (M7/M8/M9) from Config | done | apps/xsender-ui/tests/ui_settings.rs::coolant_section_tests_the_outputs |
| aux-output-settings | Aux output/pin mapping settings (`$456-$459`, `$673`, `$754-$769`) | done | apps/xsender-ui/tests/ui_settings.rs::section_tools_test_spindle_outputs_limits_and_axes |

## 12. Tool change

| ID | Feature | Status | Proof / reason |
|---|---|---|---|
| tc-strategy-ignore | Tool change strategy: Ignore (skip M6) | done | crates/xsender-core/tests/parity_toolchange.rs::code_pause_and_ignore_strategies;crates/xsender-core/src/config.rs::tool_change_strategies_map_to_controller_modes |
| tc-strategy-pause | Strategy: Pause and wait for user | done | crates/xsender-core/tests/parity_toolchange.rs::code_pause_and_ignore_strategies;crates/xsender-core/tests/sim_controller.rs::tool_change_pauses_then_resumes |
| tc-strategy-standard | Strategy: Standard Re-zero wizard (manual change and re-probe Z) | done | crates/xsender-core/tests/parity_toolchange.rs::flexible_and_standard_set_z_for_the_new_tool;apps/xsender-ui/tests/ui_toolchange.rs::skipping_needs_a_second_click_and_steps_can_hide |
| tc-strategy-flexible | Strategy: Flexible Re-zero (touch plate offset kept off-workpiece) | done | crates/xsender-core/tests/parity_toolchange.rs::flexible_and_standard_set_z_for_the_new_tool;apps/xsender-ui/tests/ui_toolchange.rs::helper_walks_through_the_steps_and_guards_continue |
| tc-strategy-fixed-sensor | Strategy: Fixed Tool Sensor with configurable sensor location | done | crates/xsender-core/tests/parity_toolchange.rs::fixed_sensor_measures_both_tools_and_keeps_z;apps/xsender-ui/tests/ui_toolchange.rs::settings_choose_strategy_positions_first_tool_and_code |
| tc-strategy-code | Strategy: Code – run user G-code before/after tool change | done | crates/xsender-core/tests/parity_toolchange.rs::code_pause_and_ignore_strategies;apps/xsender-ui/tests/ui_toolchange.rs::settings_choose_strategy_positions_first_tool_and_code |
| tc-passthrough | Passthrough: send M6/T as-is to firmware | done | crates/xsender-core/src/config.rs::tool_change_strategies_map_to_controller_modes;apps/xsender-ui/tests/ui_toolchange.rs::settings_choose_strategy_positions_first_tool_and_code |
| tc-skip-dialog | Skip confirmation dialogs for Pause/Code strategies | done | crates/xsender-core/tests/parity_toolchange.rs::code_pause_and_ignore_strategies;apps/xsender-ui/tests/ui_toolchange.rs::settings_choose_strategy_positions_first_tool_and_code |
| tc-first-tool | First tool behaviour: full wizard / prompt / probe length only | done | crates/xsender-core/tests/parity_toolchange.rs::fixed_sensor_measures_both_tools_and_keeps_z;apps/xsender-ui/tests/ui_toolchange.rs::first_tool_choice;apps/xsender-ui/tests/ui_toolchange.rs::settings_choose_strategy_positions_first_tool_and_code |
| tc-manual-location | Move to a convenient manual tool-change location | done | crates/xsender-core/tests/parity_toolchange.rs::fixed_sensor_measures_both_tools_and_keeps_z;apps/xsender-ui/tests/ui_toolchange.rs::settings_choose_strategy_positions_first_tool_and_code |
| tc-probe-tool-length | Probe tool length wizard | done | crates/xsender-core/tests/parity_toolchange.rs::fixed_sensor_measures_both_tools_and_keeps_z;apps/xsender-ui/tests/ui_toolchange.rs::settings_choose_strategy_positions_first_tool_and_code |
| tc-ack-shortcut | Acknowledge tool change (shortcut Ctrl+Alt+Cmd+A) | done | apps/xsender-ui/tests/ui_toolchange.rs::acknowledge_shortcut_only_in_tool_state;crates/xsender-core/tests/parity_toolchange.rs::code_pause_and_ignore_strategies |
| tc-helper-wizard-ui | Step-by-step helper panel for tool change (minimise, cancel, resume-job notice) | done | apps/xsender-ui/tests/ui_toolchange.rs::helper_walks_through_the_steps_and_guards_continue;apps/xsender-ui/tests/ui_toolchange.rs::skipping_needs_a_second_click_and_steps_can_hide |
| tc-firmware-dialog | Show dialogs requested by firmware-side ATC macros | out of scope | Owner decision 2026-12-07 (Sienci-only hardware): the dialogs come from Sienci ATC macros ([MSG:ATCI:…]), not generic grblHAL |

## 13. ATC and accessory installers

| ID | Feature | Status | Proof / reason |
|---|---|---|---|
| atc-enable | Enable ATC controls (or auto when firmware reports ATC) | out of scope | Owner decision 2026-12-07: Sienci-only hardware; none here to test |
| atc-tool-table | Tool table: tools in rack vs manually loaded, probed status, offsets | out of scope | Owner decision 2026-12-07: Sienci-only hardware; none here to test |
| atc-load-unload | Load, unload, load-and-save-to-rack, release tool (`M6 T`, `G65 P900/P901`) | out of scope | Owner decision 2026-12-07: Sienci-only hardware; none here to test |
| atc-tool-names | Name tools (nicknames) | out of scope | Owner decision 2026-12-07: Sienci-only hardware; none here to test |
| atc-tool-timeline | Timeline of tool changes in the loaded file | out of scope | Owner decision 2026-12-07: Sienci-only hardware; none here to test |
| atc-start-validation | Validate tools before job start (missing/unprobed tools) | out of scope | Owner decision 2026-12-07: Sienci-only hardware; none here to test |
| atc-keepout | Keep-out zone toggle and settings (`$683-$689`), warn on home | out of scope | Owner decision 2026-12-07: Sienci-only hardware; none here to test |
| atc-config | ATC config: TLS position, manual load position, rack, templates | out of scope | Owner decision 2026-12-07: Sienci-only hardware; none here to test |
| atc-status | ATC/tool-change status indicator | out of scope | Owner decision 2026-12-07: Sienci-only hardware; none here to test |
| acc-install-hub | Accessory installation hub with guided wizards | out of scope | Owner decision 2026-12-07: Sienci-only hardware; none here to test |
| acc-install-atc | Sienci ATC setup wizard (macros to SD, controller setup, rehome, rack and TLS positions, spindle setup, templates) | out of scope | Owner decision 2026-12-07: Sienci-only hardware; none here to test |
| acc-install-tls | Sienci TLS (tool length sensor) setup wizard | out of scope | Owner decision 2026-12-07: Sienci-only hardware; none here to test |
| acc-install-spindle | Sienci spindle (Modbus) setup wizard | out of scope | Owner decision 2026-12-07: Sienci-only hardware; none here to test |

## 14. Macros

| ID | Feature | Status | Proof / reason |
|---|---|---|---|
| macro-run | Run a macro with one click | done | crates/xsender-core/tests/parity_macros.rs::macros_with_math_globals_conditions_and_waits_run_on_the_machine;apps/xsender-ui/tests/ui_macros.rs::run_move_and_delete_with_a_confirm;apps/xsender-ui/tests/ui_macros.rs::macros_are_running_only_when_idle |
| macro-add-edit-delete | Add, edit, delete macros (name, description, G-code) | done | crates/xsender-core/tests/parity_macros.rs::macros_are_checked_renamed_moved_exported_and_deleted;apps/xsender-ui/tests/ui_macros.rs::add_and_edit_with_rename_and_variables;apps/xsender-ui/tests/ui_macros.rs::run_move_and_delete_with_a_confirm |
| macro-variables | Insert variables/expressions (`%wait`, `[posx]`, globals, JS logic) – xsender: a small safe language (math, `%if`/`%else`, globals), no JavaScript | done | crates/xsender-core/src/macros.rs::expressions_globals_conditions_and_waits;crates/xsender-core/src/macros.rs::mistakes_are_reported_with_the_line;crates/xsender-core/tests/parity_macros.rs::macros_with_math_globals_conditions_and_waits_run_on_the_machine;apps/xsender-ui/tests/ui_macros.rs::add_and_edit_with_rename_and_variables |
| macro-import-export | Import/export macros as a file | done | crates/xsender-core/tests/parity_macros.rs::macros_are_checked_renamed_moved_exported_and_deleted |
| macro-reorder | Drag macros between/within columns | done | crates/xsender-core/tests/parity_macros.rs::macros_are_checked_renamed_moved_exported_and_deleted;apps/xsender-ui/tests/ui_macros.rs::run_move_and_delete_with_a_confirm |
| macro-shortcut | Bind macros to keyboard/gamepad shortcuts – keyboard only (gamepad out of scope) | done | apps/xsender-ui/tests/ui_macros.rs::macro_shortcut_runs_the_macro |
| macro-portrait-bar | Quick-access macro bar in portrait layout | done | apps/xsender-ui/tests/ui_macros.rs::quick_macro_bar |

## 15. Console

| ID | Feature | Status | Proof / reason |
|---|---|---|---|
| console-terminal | Terminal showing controller output | done | crates/xsender-core/tests/parity_macros.rs::console_sends_lines_keeps_saved_commands_and_clears;apps/xsender-ui/tests/ui_macros.rs::console_send_history_saved_commands_copy_clear_and_pop_out |
| console-send | Send typed commands (MDI) | done | crates/xsender-core/tests/parity_macros.rs::console_sends_lines_keeps_saved_commands_and_clears;apps/xsender-ui/tests/ui_macros.rs::console_send_history_saved_commands_copy_clear_and_pop_out |
| console-history | Up/down arrow command history | done | apps/xsender-ui/tests/ui_macros.rs::console_send_history_saved_commands_copy_clear_and_pop_out |
| console-copy-clear | Copy recent output and clear console | done | crates/xsender-core/tests/parity_macros.rs::console_sends_lines_keeps_saved_commands_and_clears;apps/xsender-ui/tests/ui_macros.rs::console_send_history_saved_commands_copy_clear_and_pop_out |
| console-popout | Open console in a separate window – xsender: a movable, resizable window inside the app | done | apps/xsender-ui/tests/ui_macros.rs::console_send_history_saved_commands_copy_clear_and_pop_out |
| console-mdi-api | Saved MDI command list (server API) | done | crates/xsender-core/tests/parity_macros.rs::console_sends_lines_keeps_saved_commands_and_clears;apps/xsender-ui/tests/ui_macros.rs::console_send_history_saved_commands_copy_clear_and_pop_out |

## 16. Settings (app and firmware)

| ID | Feature | Status | Proof / reason |
|---|---|---|---|
| set-config-page | Config page with section menu, search and per-section wizards | done | apps/xsender-ui/tests/ui_settings.rs::sections_search_and_changed_only;crates/xsender-core/tests/parity_settings.rs::grbl_boards_get_groups_and_input_types |
| set-modified-filter | Show only settings changed from defaults | done | crates/xsender-core/tests/parity_settings.rs::snapshot_shows_changes_and_resets_one_setting;apps/xsender-ui/tests/ui_settings.rs::sections_search_and_changed_only |
| set-apply-pending | Edit many settings, then apply all at once; unsaved-changes prompt on navigation | done | crates/xsender-core/tests/parity_settings.rs::apply_many_export_import_and_firmware_reset;apps/xsender-ui/tests/ui_settings.rs::typed_inputs_hold_changes_until_applied;apps/xsender-ui/tests/ui_settings.rs::leaving_with_changes_asks_first |
| set-eeprom-editing | View/edit firmware `$` settings with typed inputs (bitfield, axis mask, decimal, IP, password, etc.) | done | apps/xsender-ui/tests/ui_settings.rs::typed_inputs_hold_changes_until_applied;apps/xsender-ui/tests/ui_settings.rs::ip_and_password_inputs;crates/xsender-core/tests/parity_settings.rs::grbl_boards_get_groups_and_input_types |
| set-eeprom-reset-one | Reset one firmware setting to default | done | crates/xsender-core/tests/parity_settings.rs::snapshot_shows_changes_and_resets_one_setting;apps/xsender-ui/tests/ui_settings.rs::snapshot_reset_one_and_firmware_reset |
| set-machine-profile | Choose machine profile (Sienci LongMill/AltMill/Mill One variants, Generic, Shapeoko, X-Carve, Onefinity, etc.) | done | crates/xsender-core/tests/parity_rotary.rs::twotrees_ultra_profile_sets_travel_and_rotary;apps/xsender-ui/tests/ui_machine.rs::profile_suggested_chosen_and_written_after_a_confirm;crates/xsender-core/src/profiles.rs::profiles_are_unique_and_suggested_by_travel |
| set-restore-defaults | Restore firmware defaults from selected machine profile | done | crates/xsender-core/tests/parity_rotary.rs::twotrees_ultra_profile_sets_travel_and_rotary;apps/xsender-ui/tests/ui_machine.rs::profile_suggested_chosen_and_written_after_a_confirm |
| set-eeprom-import-export | Import/export firmware settings to a file | done | crates/xsender-core/tests/parity_settings.rs::apply_many_export_import_and_firmware_reset |
| set-app-import-export-reset | Import/export/reset gSender app preferences | done | crates/xsender-core/tests/parity_settings.rs::preferences_export_import_reset_and_backup_schedule;apps/xsender-ui/tests/ui_settings.rs::backup_schedule_and_preference_reset |
| set-backup-schedule | Automatic settings backup (on update/daily/weekly/monthly) | done | crates/xsender-core/tests/parity_settings.rs::preferences_export_import_reset_and_backup_schedule;apps/xsender-ui/tests/ui_settings.rs::backup_schedule_and_preference_reset |
| set-motors-axes | Per-axis steps/mm, max rate, accel, max travel; inline jog test per axis | done | apps/xsender-ui/tests/ui_settings.rs::section_tools_test_spindle_outputs_limits_and_axes;crates/xsender-core/tests/parity_settings.rs::grbl_boards_get_groups_and_input_types |
| set-homing-limits | Homing/limits settings with live limit-switch indicators | done | apps/xsender-ui/tests/ui_settings.rs::section_tools_test_spindle_outputs_limits_and_axes |
| set-advanced-motors | Advanced motor settings (`$0-$4`, `$29`, `$140+`, Trinamic/driver settings) | done | apps/xsender-ui/tests/ui_settings.rs::sections_search_and_changed_only;crates/xsender-core/tests/parity_settings.rs::grbl_boards_get_groups_and_input_types |
| set-more-settings | Misc firmware settings (`$10-$19`, `$28`, `$39-$65`, `$341-$398`, ...) | done | apps/xsender-ui/tests/ui_settings.rs::sections_search_and_changed_only;crates/xsender-core/tests/parity_settings.rs::grbl_boards_get_groups_and_input_types |
| set-ethernet | Ethernet/network firmware settings (`$70`, `$300-$308`, `$535`) | done | apps/xsender-ui/tests/ui_settings.rs::ip_and_password_inputs |
| set-status-lights | Status light settings (`$664/$665`) | out of scope | Owner decision 2026-12-07: Sienci-only hardware; none here to test |
| set-action-buttons | Physical action-button mapping (`$450-$455` remapped) | out of scope | Owner decision 2026-12-07: Sienci-only hardware; none here to test |
| set-grblcore-remap | Map renumbered settings on newer grblHAL core (e.g. `$450`→`$590`), board-aware | out of scope | Owner decision 2026-12-07: Sienci-only hardware; none here to test |
| set-firmware-reset | Reset firmware settings to firmware defaults (`$FM`/`$RST`) | done | crates/xsender-core/tests/parity_settings.rs::apply_many_export_import_and_firmware_reset;apps/xsender-ui/tests/ui_settings.rs::snapshot_reset_one_and_firmware_reset |
| set-not-connected-warning | Firmware settings disabled with warning when disconnected | done | apps/xsender-ui/tests/ui_settings.rs::not_connected_shows_a_warning |

## 17. Firmware flashing

| ID | Feature | Status | Proof / reason |
|---|---|---|---|
| flash-dialog | Flash firmware dialog: pick port and firmware type | out of scope | Owner decision 2026-12-07: flashing can brick a board and cannot be tested here; use the board maker's tool |
| flash-grbl-avr | Flash grbl to Arduino Uno with bundled LongMill MK1/MK2 image | out of scope | Owner decision 2026-12-07: flashing can brick a board and cannot be tested here; use the board maker's tool |
| flash-grblhal-dfu | Flash grblHAL via STM32 DFU (sends `$DFU` first) | out of scope | Owner decision 2026-12-07: flashing can brick a board and cannot be tested here; use the board maker's tool |
| flash-grblhal-uf2 | Flash RP2350 boards via UF2 (sends `$UF2` first) | out of scope | Owner decision 2026-12-07: flashing can brick a board and cannot be tested here; use the board maker's tool |
| flash-custom-file | Flash a user-supplied `.hex` or `.uf2` file | out of scope | Owner decision 2026-12-07: flashing can brick a board and cannot be tested here; use the board maker's tool |
| flash-progress | Flashing progress and error display | out of scope | Owner decision 2026-12-07: flashing can brick a board and cannot be tested here; use the board maker's tool |

## 18. Calibration tools

| ID | Feature | Status | Proof / reason |
|---|---|---|---|
| cal-movement-tuning | Movement Tuning wizard: move axis, measure, compute and apply new steps/mm (`$100-$102`) | done | crates/xsender-core/tests/parity_settings.rs::calibration_saves_steps_and_measures_squareness;apps/xsender-ui/tests/ui_settings.rs::movement_tuning_helper |
| cal-xy-squaring | XY Squaring wizard: mark triangle, measure diagonals, report skew and fixes | done | crates/xsender-core/tests/parity_settings.rs::calibration_saves_steps_and_measures_squareness;apps/xsender-ui/tests/ui_settings.rs::xy_squaring_helper |
| cal-squaring-from-config | Launch squaring from Config Motors section | done | apps/xsender-ui/tests/ui_settings.rs::xy_squaring_helper |
| cal-jog-in-wizard | Inline jog controls within calibration wizards | done | apps/xsender-ui/tests/ui_settings.rs::movement_tuning_helper |

## 19. Surfacing and generators

| ID | Feature | Status | Proof / reason |
|---|---|---|---|
| gen-surfacing | Surfacing generator: width/length, depth & max depth, bit, stepover, feed, RPM | done | crates/xsender-core/src/generators.rs::surfacing_stays_inside_and_reaches_depth;crates/xsender-core/tests/parity_tools.rs::surfacing_from_the_current_position_runs_to_the_end;apps/xsender-ui/tests/ui_tools.rs::surfacing_choices_preview_copy_and_load |
| gen-surfacing-pattern | Zig-zag or spiral pattern, start position, cut direction | done | crates/xsender-core/src/generators.rs::surfacing_start_direction_and_origin;apps/xsender-ui/tests/ui_tools.rs::surfacing_choices_preview_copy_and_load |
| gen-surfacing-options | Spindle dwell, mist/flood coolant options | done | crates/xsender-core/src/generators.rs::surfacing_start_direction_and_origin;crates/xsender-core/tests/parity_tools.rs::surfacing_from_the_current_position_runs_to_the_end |
| gen-surfacing-preview | Preview toolpath and G-code; copy G-code; load into main view and run | done | apps/xsender-ui/tests/ui_tools.rs::surfacing_choices_preview_copy_and_load;crates/xsender-core/tests/parity_tools.rs::surfacing_from_the_current_position_runs_to_the_end |
| gen-surfacing-machine-pos | Use current machine position as surfacing start | done | crates/xsender-core/tests/parity_tools.rs::surfacing_from_the_current_position_runs_to_the_end;crates/xsender-core/src/generators.rs::surfacing_start_direction_and_origin |

## 20. Rotary

| ID | Feature | Status | Proof / reason |
|---|---|---|---|
| rot-mode-toggle | Toggle rotary mode (workspace switches to A-axis behaviour; Ctrl+5) | done | crates/xsender-core/tests/parity_rotary.rs::y_port_mode_swaps_settings_and_sends_a_as_y;apps/xsender-ui/tests/ui_rotary.rs::rotary_file_prompt_and_shortcut |
| rot-tab-toggle | Show/hide Rotary tab | done | apps/xsender-ui/tests/ui_rotary.rs::rotary_page_shows_on_request_and_sends_its_actions |
| rot-y-to-a-translation | On grbl, translate A moves into Y (rotary on Y-axis port) | done | crates/xsender-core/tests/parity_rotary.rs::y_port_mode_swaps_settings_and_sends_a_as_y;crates/xsender-core/src/service/rotary.rs::a_words_become_y_words |
| rot-grbl-a-axis | Use real A-axis on 4-axis grbl builds | done | crates/xsender-core/tests/parity_rotary.rs::a_axis_board_sends_a_as_a |
| rot-settings | Rotary resolution (steps/deg) and max speed; firmware swap on mode change | done | crates/xsender-core/tests/parity_rotary.rs::a_axis_board_sends_a_as_a;crates/xsender-core/tests/parity_rotary.rs::y_port_mode_swaps_settings_and_sends_a_as_y;apps/xsender-ui/tests/ui_rotary.rs::rotary_page_shows_on_request_and_sends_its_actions |
| rot-force-limits | Force soft/hard limits when entering rotary mode | done | crates/xsender-core/tests/parity_rotary.rs::y_port_mode_swaps_settings_and_sends_a_as_y |
| rot-probe-z | Rotary Z-axis probing routine | done | crates/xsender-core/tests/parity_rotary.rs::rotary_probe_z_sets_zero_at_the_axis_centre |
| rot-y-alignment | Rotary Y-axis alignment routine | done | crates/xsender-core/tests/parity_rotary.rs::find_center_touches_both_sides_and_sets_y_and_z;apps/xsender-ui/tests/ui_rotary.rs::centre_finder_waits_while_a_y_port_rotary_is_on |
| rot-mounting-setup | Mounting setup: generate drilling job for rotary track mounting holes | done | crates/xsender-core/tests/parity_rotary.rs::track_holes_bore_each_hole;apps/xsender-ui/tests/ui_rotary.rs::rotary_tools_surfacing_centre_and_track_holes |
| rot-surfacing | Rotary surfacing: turn square stock round (length, start/final diameter, stepdown, rehoming) | done | crates/xsender-core/tests/parity_rotary.rs::rotary_surfacing_turns_the_stock_on_the_a_axis;apps/xsender-ui/tests/ui_rotary.rs::rotary_tools_surfacing_centre_and_track_holes |
| rot-a-jog-config | A-axis jog test in Config | done | crates/xsender-core/tests/parity_rotary.rs::a_axis_board_sends_a_as_a;apps/xsender-ui/tests/ui_rotary.rs::rotary_page_shows_on_request_and_sends_its_actions |

## 21. SD card (grblHAL)

| ID | Feature | Status | Proof / reason |
|---|---|---|---|
| sd-mount-list | Mount SD card and list files | out of scope | Owner decision 2026-12-08: the simulator has no SD card and no board is here |
| sd-run-file | Run a file from the SD card with progress | out of scope | Owner decision 2026-12-08: the simulator has no SD card and no board is here |
| sd-delete-file | Delete a file on SD | out of scope | Owner decision 2026-12-08: the simulator has no SD card and no board is here |
| sd-upload | Upload files to SD (YModem over USB, drag-and-drop, progress, cancel) | out of scope | Owner decision 2026-12-08: the simulator has no SD card and no board is here |
| sd-ftp | FTP file transfer to networked controllers | out of scope | Owner decision 2026-12-08: the simulator has no SD card and no board is here |

## 22. Keyboard shortcuts and gamepad

| ID | Feature | Status | Proof / reason |
|---|---|---|---|
| kb-shortcut-table | Shortcut table with category filter for ~90 actions | done | apps/xsender-ui/tests/ui_keys.rs::shortcut_table_filters_records_clears_and_toggles;apps/xsender-ui/src/keymap.rs::every_default_binding_parses_and_has_an_action |
| kb-edit-shortcut | Assign, edit, delete a shortcut per action | done | apps/xsender-ui/tests/ui_keys.rs::shortcut_table_filters_records_clears_and_toggles |
| kb-enable-disable | Enable/disable individual shortcuts; enable all / disable all | done | apps/xsender-ui/tests/ui_keys.rs::shortcuts_can_be_switched_off_one_by_one_or_all;apps/xsender-ui/tests/ui_keys.rs::shortcut_table_filters_records_clears_and_toggles |
| kb-import-export | Import/export shortcut sets | done | crates/xsender-core/tests/parity_jog.rs::shortcuts_export_import_and_printable_list |
| kb-print | Print shortcut list | done | crates/xsender-core/tests/parity_jog.rs::shortcuts_export_import_and_printable_list |
| kb-toggle-all | Toggle all shortcuts on/off (`^`) | done | apps/xsender-ui/tests/ui_keys.rs::shortcuts_can_be_switched_off_one_by_one_or_all |
| kb-map-overlay | Keyboard map overlay showing bound keys | done | apps/xsender-ui/tests/ui_keys.rs::shortcut_table_filters_records_clears_and_toggles |
| kb-default-bindings | Default bindings: zero (Shift+Q/W/E/R/Y), go-to-zero (Shift+A/S/D/F/T), views and zoom (Shift+B/N/P/O/I), lightweight (Shift+M), load/unload (Shift+L/K) | done | apps/xsender-ui/tests/ui_keys.rs::default_bindings_follow_gsender;apps/xsender-ui/src/keymap.rs::chords_round_trip |
| kb-ui-shortcuts | Bindable UI actions: open notifications, machine info, helper, probe popup, rotary dialogs | done | apps/xsender-ui/tests/ui_keys.rs::window_actions_are_bindable |
| gp-profiles | Gamepad profiles: add, delete, import, export; pre-made profiles | out of scope | Owner decision 2026-12-07: phone web UI and gamepad left out; daemon, CLI and MCP cover remote control |
| gp-button-mapping | Map gamepad buttons and combos to actions, with second action and lockout button | out of scope | Owner decision 2026-12-07: phone web UI and gamepad left out; daemon, CLI and MCP cover remote control |
| gp-analog-jog | Analog stick jogging with per-axis assignment, invert, dead zone, distance override | out of scope | Owner decision 2026-12-07: phone web UI and gamepad left out; daemon, CLI and MCP cover remote control |
| gp-mpg-mode | Stick rotation as MPG-style handwheel jogging | out of scope | Owner decision 2026-12-07: phone web UI and gamepad left out; daemon, CLI and MCP cover remote control |
| gp-availability | Detect connected gamepad; button press indicator; help | out of scope | Owner decision 2026-12-07: phone web UI and gamepad left out; daemon, CLI and MCP cover remote control |

## 23. Remote, headless and server

| ID | Feature | Status | Proof / reason |
|---|---|---|---|
| remote-enable | Enable wireless/remote control on a chosen IP and port (app restarts) | out of scope | Owner decision 2026-12-07: phone web UI and gamepad left out; daemon, CLI and MCP cover remote control |
| remote-qr | QR code to open remote UI on a phone | out of scope | Owner decision 2026-12-07: phone web UI and gamepad left out; daemon, CLI and MCP cover remote control |
| remote-mobile-ui | Mobile UI with Control (DRO, jog, WCS), Workflow (file/job), Tools (probe, macros, spindle, coolant, rotary), Info, Config | out of scope | Owner decision 2026-12-07: phone web UI and gamepad left out; daemon, CLI and MCP cover remote control |
| remote-indicator | Remote-active indicator in top bar | out of scope | Owner decision 2026-12-07: phone web UI and gamepad left out; daemon, CLI and MCP cover remote control |
| headless-cli | Run headless server with `--host`, `--port`, `--remote`, `--allow-remote-access`, `--controller`, `--kiosk`, `--mount` – xsender: `xsender daemon --socket --connect --firmware`; the web-server flags belong to the remote web UI (out of scope) | done | apps/xsender/tests/daemon.rs::headless_flags_and_clients_share_one_machine;apps/xsender/src/main.rs::connect_targets;apps/xsender/tests/daemon.rs::daemon_reconnects_to_last_machine_on_start |
| headless-docker-pi | Docker images incl. Raspberry Pi | out of scope | Owner decision 2026-12-07: phone web UI and gamepad left out; daemon, CLI and MCP cover remote control |
| remote-auth | Optional user accounts and JWT sign-in for remote access | out of scope | Owner decision 2026-12-07: phone web UI and gamepad left out; daemon, CLI and MCP cover remote control |
| remote-multi-client | Multiple clients see shared state over Socket.IO – xsender: window, CLI and MCP agents share one daemon over a local socket; network clients out of scope with the remote UI | done | apps/xsender/tests/daemon.rs::headless_flags_and_clients_share_one_machine;apps/xsender/tests/mcp_e2e.rs::agent_motion_waits_for_a_person_by_default |

## 24. Job history, stats and maintenance

| ID | Feature | Status | Proof / reason |
|---|---|---|---|
| stats-overview | Totals: jobs run, cutting time, average and longest job | done | crates/xsender-core/tests/parity_stats.rs::jobs_alarms_maintenance_summary_and_diagnostics;apps/xsender-ui/tests/ui_stats.rs::statistics_show_totals_split_per_machine_and_setup |
| stats-per-cnc | Jobs and run time per CNC (by port) | done | crates/xsender-core/tests/parity_stats.rs::jobs_alarms_maintenance_summary_and_diagnostics;apps/xsender-ui/tests/ui_stats.rs::statistics_show_totals_split_per_machine_and_setup |
| stats-job-history | Job history table with completed/cancelled pie chart; clear history | done | crates/xsender-core/tests/parity_stats.rs::jobs_alarms_maintenance_summary_and_diagnostics;apps/xsender-ui/tests/ui_stats.rs::history_lists_jobs_and_alarms_and_clears_each_after_a_confirm;apps/xsender-ui/tests/ui_stats.rs::statistics_show_totals_split_per_machine_and_setup |
| stats-alarm-history | Alarm and error history; clear | done | crates/xsender-core/tests/parity_stats.rs::jobs_alarms_maintenance_summary_and_diagnostics;apps/xsender-ui/tests/ui_stats.rs::history_lists_jobs_and_alarms_and_clears_each_after_a_confirm |
| stats-maintenance | Maintenance tasks: add, edit, delete, reset timer, track run-time | done | crates/xsender-core/tests/parity_stats.rs::jobs_alarms_maintenance_summary_and_diagnostics;apps/xsender-ui/tests/ui_stats.rs::maintenance_tasks_add_reset_change_and_delete |
| stats-maintenance-alert | Maintenance due alert at job end | done | crates/xsender-core/tests/parity_stats.rs::jobs_alarms_maintenance_summary_and_diagnostics;apps/xsender-ui/tests/ui_stats.rs::notices_are_kept_listed_by_kind_and_cleared |
| stats-machine-summary | Machine config summary (axes, soft limits, homing, home location) | done | crates/xsender-core/tests/parity_stats.rs::jobs_alarms_maintenance_summary_and_diagnostics;apps/xsender-ui/tests/ui_stats.rs::statistics_show_totals_split_per_machine_and_setup |
| stats-report-inches | Machine config summary: whether the board reports in inches | out of scope | Owner decision 2026-12-13: metric only, inch support removed |
| stats-diagnostics | Generate diagnostics ZIP (PDF report, EEPROM, settings, recent alarms, loaded G-code) – xsender: plain-text report instead of PDF | done | crates/xsender-core/tests/parity_stats.rs::jobs_alarms_maintenance_summary_and_diagnostics;crates/xsender-core/src/ziplite.rs::crc_matches_the_standard_value;apps/xsender-ui/tests/ui_stats.rs::about_shows_version_and_diagnostics |
| stats-about | About page: version, release notes, resource/community/GitHub links – xsender: version, license, data folder, agent entry points; no release-notes feed (updates out of scope) | done | apps/xsender-ui/tests/ui_stats.rs::about_shows_version_and_diagnostics |

## 25. Alarms, errors, help and recovery

| ID | Feature | Status | Proof / reason |
|---|---|---|---|
| help-alarm-error-text | Built-in alarm/error code descriptions for grbl and grblHAL | done | crates/xsender-core/tests/parity_position.rs::soft_limit_alarm_has_plain_description_and_unlock;apps/xsender-ui/tests/ui_info.rs::alarm_shows_description_and_offers_unlock_or_home |
| help-grblhal-alarm-details | Read alarm/error descriptions from firmware | done | crates/xsender-core/tests/parity_connection.rs::initial_read_and_grblhal_descriptions;crates/xsender-core/src/fwinfo.rs::parses_grblhal_enumerations |
| help-info-helper | Info helper panel with contextual tips (alarms, visualizer issues) | done | apps/xsender-ui/tests/ui_display.rs::tips_follow_the_machine_state |
| help-limit-reset | Clear limit alarm (soft reset + `$X`) | done | crates/xsender-core/tests/parity_position.rs::soft_limit_alarm_has_plain_description_and_unlock;apps/xsender-ui/tests/ui_info.rs::alarm_shows_description_and_offers_unlock_or_home |
| help-confirm-dialog | Generic confirmation dialog for risky actions | done | apps/xsender-ui/tests/ui_settings.rs::snapshot_reset_one_and_firmware_reset;apps/xsender-ui/tests/ui_macros.rs::run_move_and_delete_with_a_confirm;apps/xsender-ui/tests/ui_stats.rs::history_lists_jobs_and_alarms_and_clears_each_after_a_confirm;apps/xsender-ui/tests/ui_position.rs::zero_asks_first_when_that_option_is_on |
| help-tooltips | Tooltips with descriptions and defaults on controls and settings | done | apps/xsender-ui/tests/ui_display.rs::look_size_motion_and_tooltips |

## 26. Notifications

| ID | Feature | Status | Proof / reason |
|---|---|---|---|
| notif-center | Notification centre with tabs All / Errors / Info / Success; clear all | done | apps/xsender-ui/tests/ui_stats.rs::notices_are_kept_listed_by_kind_and_cleared |
| notif-toasts | Pop-up toasts with configurable duration (or until closed / disabled) | done | apps/xsender-ui/tests/ui_stats.rs::popups_follow_the_chosen_mode;apps/xsender-ui/tests/ui_stats.rs::sound_cues_play_for_events_and_respect_the_settings |
| notif-audio-cues | Audio cues for job complete, alarm, tool change, probe success | done | apps/xsender-ui/tests/ui_stats.rs::sound_cues_play_for_events_and_respect_the_settings |

## 27. UI, units, themes and preferences

| ID | Feature | Status | Proof / reason |
|---|---|---|---|
| ui-dark-mode | Dark mode for the app | done | apps/xsender-ui/tests/ui_display.rs::look_size_motion_and_tooltips |
| ui-units | Carve screen units mm/inch (Config always metric) | out of scope | Owner decision 2026-12-13: metric only, inch support removed |
| ui-tool-tabs | Tools area tabs: Probe, Macros, Spindle/Laser, ATC, Coolant, Rotary, Console (hidden by feature toggles) | done | apps/xsender-ui/tests/ui_display.rs::tools_hub_opens_each_tool;apps/xsender-ui/tests/ui_spindle.rs::panels_can_be_hidden_and_settings_are_saved |
| ui-navbar | Pages: Carve, Stats, Tools, Config; collapsible sidebar | done | apps/xsender-ui/tests/ui_display.rs::panel_hides_and_stacks_in_narrow_layout;apps/xsender-ui/tests/ui_keys.rs::window_actions_are_bindable |
| ui-tools-hub | Tools page with cards for each tool/wizard | done | apps/xsender-ui/tests/ui_display.rs::tools_hub_opens_each_tool |
| ui-prompt-exit | Confirm before exiting the app | done | apps/xsender-ui/tests/ui_display.rs::closing_asks_first_and_warns_about_a_running_job |
| ui-power-saving | Allow/prevent screen sleep | done | apps/xsender-ui/tests/ui_display.rs::screen_stays_awake_only_while_a_job_runs |
| ui-display-scale | App display scale | done | apps/xsender-ui/tests/ui_display.rs::look_size_motion_and_tooltips |
| ui-a11y-announcements | Screen-reader announcements for machine status and job progress (with increment) | done | apps/xsender-ui/tests/ui_display.rs::screen_reader_hears_state_and_progress_in_steps |
| ui-a11y-focus | Focus rings, focus trapping, reduced motion – xsender: Tab focus order and egui focus rings, "Reduce motion" setting; dialogs are egui modals that block the rest of the window | done | apps/xsender-ui/tests/ui_display.rs::keyboard_focus_moves_with_tab;apps/xsender-ui/tests/ui_display.rs::look_size_motion_and_tooltips |
| ui-a11y-visualizer-keys | Keyboard control of the visualizer and text job summary – xsender: bindable view keys (view_top/front/left/right/iso/cycle/zoom) and the program card's text facts | done | apps/xsender-ui/tests/ui_view.rs::view_buttons_zoom_cycle_and_options;apps/xsender-ui/tests/ui_job.rs::facts_fit_check_on_load_and_test_run |
| ui-responsive-portrait | Portrait/tablet layout – xsender: narrow or tall windows stack the panels (Settings → Display → Layout); touch input is egui's | done | apps/xsender-ui/tests/ui_display.rs::panel_hides_and_stacks_in_narrow_layout |

## 28. Updates and telemetry

| ID | Feature | Status | Proof / reason |
|---|---|---|---|
| upd-auto-update | Check for updates, download with progress, install | out of scope | Owner decision 2026-12-07: no release server or analytics; plugin SDK is an empty placeholder in gSender |
| upd-badge | Update-available badge linking to About | out of scope | Owner decision 2026-12-07: no release server or analytics; plugin SDK is an empty placeholder in gSender |
| upd-version-check | Latest-version check API | out of scope | Owner decision 2026-12-07: no release server or analytics; plugin SDK is an empty placeholder in gSender |
| tel-usage-consent | Usage data opt-in dialog and setting | out of scope | Owner decision 2026-12-07: no release server or analytics; plugin SDK is an empty placeholder in gSender |
| tel-posthog | Product analytics events (PostHog) | out of scope | Owner decision 2026-12-07: no release server or analytics; plugin SDK is an empty placeholder in gSender |
| tel-sentry | Crash/error reporting (Sentry) in production builds | out of scope | Owner decision 2026-12-07: no release server or analytics; plugin SDK is an empty placeholder in gSender |
| tel-usage-metrics | Send machine/usage metrics when opted in | out of scope | Owner decision 2026-12-07: no release server or analytics; plugin SDK is an empty placeholder in gSender |

## 29. Plugins

| ID | Feature | Status | Proof / reason |
|---|---|---|---|
| plugin-sdk | Plugin SDK package placeholder (no source, only lockfile) | out of scope | Owner decision 2026-12-07: no release server or analytics; plugin SDK is an empty placeholder in gSender |
