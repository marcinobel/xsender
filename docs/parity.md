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

**Total 298 · done 13 · open 285 · out of scope 0**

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
| conn-disconnect | Disconnect from the controller | done | crates/xsender-core/tests/parity_connection.rs::connect_disconnect_and_status_badge;apps/xsender-ui/tests/ui_connection.rs::top_bar_shows_target_firmware_and_state |
| conn-state-indicator | Connection status indicator and connection info (port, firmware) in top bar | done | apps/xsender-ui/tests/ui_connection.rs::top_bar_shows_target_firmware_and_state |
| conn-port-disconnected-alert | Alert when the port is lost unexpectedly | done | crates/xsender-core/tests/parity_connection.rs::lost_port_is_reported_as_event;apps/xsender-ui/tests/ui_connection.rs::lost_connection_shows_an_alert |
| conn-initial-config-read | On connect, read `$$`, `$#`, `$I`, `$G` to populate settings/state | done | crates/xsender-core/tests/parity_connection.rs::initial_read_and_grblhal_descriptions |
| conn-grblhal-setting-descriptions | Fetch and cache setting descriptions/groups from firmware (`$ES`/`$EG`-style) for the Config UI | done | crates/xsender-core/tests/parity_connection.rs::initial_read_and_grblhal_descriptions;crates/xsender-core/src/fwinfo.rs::parses_grblhal_enumerations |
| conn-serial-trace-log | Write serial traffic logs to disk for troubleshooting | done | crates/xsender-core/tests/parity_connection.rs::trace_log_writes_traffic_to_disk |

## 2. Machine status and DRO

| ID | Feature | Status | Proof / reason |
|---|---|---|---|
| status-state-badge | Show machine state (Idle, Running, Hold, Jogging, Check, Homing, Sleep, Alarm, Tool Change, Door) | open |  |
| status-alarm-description | Show alarm code with plain-language description | open |  |
| status-unlock | Unlock button for Alarm/Hold (`$X` or cycle start) | open |  |
| status-home-on-homing-alarm | When alarm requires homing, button offers Home instead of Unlock | open |  |
| status-machine-info-panel | Machine info panel: active modals (WCS, plane, units, distance, feed, spindle, coolant, probe) | open |  |
| status-pin-states | Live input pin indicators (X/Y/Z/A limit, probe/TLS, door, cycle start, hold, reset) | open |  |
| status-current-tool | Show current tool number | open |  |
| status-pin-info-panel | Pin the machine-info panel open | open |  |
| status-lock-steppers | Toggle "lock stepper motors" (keeps motors energised, `$1=255`) | open |  |
| status-spindle-laser-indicator | Top-bar indicator showing spindle/laser on state and speed | open |  |
| status-realtime-report | Request a full realtime report (shortcut `` ` ``) | open |  |
| status-soft-reset | Soft reset the controller (Ctrl-X; shortcut `%`) | open |  |
| status-sleep | Put controller to sleep (`$SLP`) | open |  |
| status-reboot | Reboot controller (`$REBOOT`) | open |  |
| dro-work-machine-pos | DRO shows work position and machine position for X/Y/Z(/A) | open |  |
| dro-decimal-places | Configure DRO decimal places (1–4) | open |  |
| dro-units-toggle | Switch display units mm/inch from the DRO unit badge | open |  |
| dro-a-axis | Show A-axis row when a 4th axis/rotary is present | open |  |

## 3. Jogging

| ID | Feature | Status | Proof / reason |
|---|---|---|---|
| jog-xy-buttons | On-screen jog pad: X±, Y± and four diagonal moves | open |  |
| jog-z-buttons | Z+/Z- jog buttons | open |  |
| jog-a-buttons | A+/A- jog buttons (rotary) | open |  |
| jog-step-mode | Single click/tap = one step move of the set distance | open |  |
| jog-continuous-hold | Press and hold = continuous jog after a configurable delay (default 250 ms) | open |  |
| jog-distance-feed-inputs | Edit XY/Z/A step distance and jog feed rate with +/- inputs | open |  |
| jog-presets | Rapid / Normal / Precise speed presets (distance + feed per preset) | open |  |
| jog-presets-config | Configure per-preset XY/Z/A distances and feed rates | open |  |
| jog-stop-button | Stop jog button (cancels continuous jog) | open |  |
| jog-keyboard | Jog with keyboard (Shift+arrows, Shift+PgUp/PgDn; Ctrl+4/6 for A); hold for continuous | open |  |
| jog-keyboard-diagonals | Bindable keyboard diagonal jogs and "stop continuous jog" | open |  |
| jog-preset-shortcuts | Shortcuts to select Rapid/Normal/Precise and cycle presets (Shift+V/C/X/Z) | open |  |
| jog-prevent-past-limits | "Stop jogging past limits": clamp jogs to machine travel | open |  |
| jog-keepout-warning | Warn when jogging inside the ATC keep-out zone | open |  |
| jog-imperial-conversion | Jog values follow chosen display units | open |  |

## 4. Zeroing, homing and work coordinates

| ID | Feature | Status | Proof / reason |
|---|---|---|---|
| zero-axis | Zero a single axis (X/Y/Z/A) at current position (`G10 L20 P0`) | open |  |
| zero-all | Zero all axes at once | open |  |
| zero-set-typed-value | Type a value into the DRO to set the current work position to it | open |  |
| zero-goto-axis-zero | Go to X, Y, Z, A or XY zero (with safe Z retract) | open |  |
| zero-goto-location | "Go To" dialog: move to typed coordinates, absolute or relative | open |  |
| zero-safe-height | Safe height Z retract before XY go-tos (offset from top when homing enabled) | open |  |
| zero-warn-on-zero | Optional confirmation before setting zero | open |  |
| zero-wcs-select | Select work coordinate system G54–G59 | open |  |
| zero-revert-workspace | Let M2/M30 reset the workspace back to G54 at job end | open |  |
| home-all | Home the machine (`$H`; shortcut Ctrl+Alt+Cmd+H) | open |  |
| home-single-axis | Toggle DRO into "Home" mode to home individual axes (`$HX` etc.) | open |  |
| home-corner-rapids | Rapid to machine corners (back-left, back-right, front-left, front-right) | open |  |
| home-park | Go to a saved park location; set it in Config | open |  |

## 5. Probing

| ID | Feature | Status | Proof / reason |
|---|---|---|---|
| probe-routines | Probe routines: Z, XYZ, XY, X, Y | open |  |
| probe-touchplate-standard | Standard touch block (configurable Z and XY thickness) | open |  |
| probe-touchplate-autozero | AutoZero touch plate with Auto/Tip bit-diameter detection | open |  |
| probe-touchplate-zprobe | Z-only probe puck | open |  |
| probe-touchplate-3d | 3D touch probe with tip diameter, XY retract, Z offset | open |  |
| probe-touchplate-bitzero | BitZero plate (XYZ and Z-only thickness) | open |  |
| probe-corner-select | Choose probing corner (BL/TL/TR/BR) | open |  |
| probe-bit-diameter | Select bit diameter (list, custom value, or Auto/Tip) | open |  |
| probe-plate-switcher | Optional quick switcher between touch-plate types on the Probe tab | open |  |
| probe-connection-test | Continuity check: confirm probe circuit before running | open |  |
| probe-pin-status | Live probe pin indicator in Config | open |  |
| probe-settings | Fast/slow find feed, retraction, probe distance, movement speed, final Z retract | open |  |
| probe-preview-animation | Animated preview of the selected routine before running | open |  |
| probe-run-confirm | Run/confirm probe dialog; probe-related keyboard shortcuts | open |  |
| probe-invert-pin | Probe pin invert and related firmware settings in Config | open |  |

## 6. File loading and file info

| ID | Feature | Status | Proof / reason |
|---|---|---|---|
| file-load | Load a G-code file from disk (shortcut Shift+L) | open |  |
| file-unload | Unload/close the current file (Shift+K) | open |  |
| file-reload | Reload the current file from disk | open |  |
| file-recent | Recent files list for quick reopening | open |  |
| file-info-summary | File info: estimated run time, feed rates, spindle speeds, tools used | open |  |
| file-info-bounds | Job size and min/max bounds per axis | open |  |
| file-time-estimate | Time estimate computed from parsed G-code and machine accel/feeds | open |  |
| file-gcode-editor | Built-in G-code editor with search and save back to file | open |  |
| file-check-on-load | Optionally run Check Mode (`$C`) validation whenever a file is loaded | open |  |
| file-warn-bad-file | Warn about invalid/unsupported commands found when opening | open |  |
| file-warn-soft-limits | Warn if the toolpath exceeds machine limits from current zero | open |  |
| file-rotary-detect | Detect rotary/4-axis files and prompt to switch to rotary mode | open |  |
| file-watch-directory | Watch a folder for G-code files (server API; UI component present but not mounted) | open |  |
| file-gcode-download | Download the currently loaded G-code via API | open |  |

## 7. Visualizer

| ID | Feature | Status | Proof / reason |
|---|---|---|---|
| vis-3d-toolpath | 3D toolpath preview (three.js) with grid, limits box, axes | open |  |
| vis-camera-views | Preset views: 3D, Top, Front, Left, Right | open |  |
| vis-zoom-pan-rotate | Zoom in/out/fit, pan, rotate, reset view (mouse + shortcuts) | open |  |
| vis-cycle-views | Shortcut to cycle views | open |  |
| vis-live-progress | Live cutting-tool position and processed path highlighting during job | open |  |
| vis-laser-pointer | Laser-dot pointer instead of end mill in laser mode | open |  |
| vis-hide-processed | Hide already-processed lines | open |  |
| vis-lightweight-mode | Lightweight mode (feather): Light = 2D/SVG view, Everything = visualizer off | open |  |
| vis-theme | Visualizer colour theme Light/Dark (independent of app theme) | open |  |
| vis-tool-colours | Colour toolpath segments per tool change | open |  |
| vis-rotary-render | Render rotary jobs as cylinder; optional diameter offset for non-centre-zero files | open |  |
| vis-file-name | Show loaded file name overlay | open |  |
| vis-web-worker-parse | Parse/render large files in a background worker with loading progress | open |  |

## 8. Job run and control

| ID | Feature | Status | Proof / reason |
|---|---|---|---|
| job-start | Start job (shortcut `~`) | open |  |
| job-pause | Pause/feed hold (shortcut `!`) | open |  |
| job-resume | Resume from pause/hold | open |  |
| job-stop | Stop job (shortcut `@`) | open |  |
| job-progress | Progress bar, percent, elapsed and remaining time, line counts | open |  |
| job-start-from-line | Start from line with safe height; suggests last stopped line minus 10; restores modal state first | open |  |
| job-outline | Run outline of the job area | open |  |
| job-outline-style | Outline style: Detailed, Square, Rapidless Square | open |  |
| job-outline-speed | Outline feed rate (0 = rapid) | open |  |
| job-check-mode | Check mode / test run: toggle `$C`, run file without motion, return to normal | open |  |
| job-m0-m1-pause | Pause on M0/M1 with a dialog to continue or stop | open |  |
| job-invalid-line-warning | Warn about invalid lines during a run | open |  |
| job-streaming | Buffered/character-counting G-code streaming with queue handling | open |  |
| job-automations | Automations: G-code run at File start, pause, resume, stop/end | open |  |
| job-end-summary | Job end summary popup (time, status) | open |  |
| job-global-stop-hold | Feed-hold toggle shortcut (Ctrl+8, virtual stop toggle) | open |  |
| job-clear-error | Clear error shortcut (`*`) | open |  |
| job-woodcutting-progress | Alternate "woodcutting" progress display | open |  |

## 9. Overrides

| ID | Feature | Status | Proof / reason |
|---|---|---|---|
| ovr-feed-slider | Feed override slider during job | open |  |
| ovr-feed-steps | Feed override +/-1% and +/-10% and reset to 100% (bindable shortcuts) | open |  |
| ovr-spindle-slider | Spindle/laser power override slider | open |  |
| ovr-spindle-steps | Spindle override +/-1%, +/-10%, reset (bindable shortcuts) | open |  |
| ovr-rapid | Rapid override (server command) | open |  |

## 10. Spindle and laser

| ID | Feature | Status | Proof / reason |
|---|---|---|---|
| spindle-cw-ccw-stop | Spindle CW (M3), CCW (M4), stop (M5) buttons and shortcuts | open |  |
| spindle-speed-set | Set spindle speed with slider or typed number (input type configurable) | open |  |
| spindle-min-max | Min/max spindle speed (synced to `$30/$31`) | open |  |
| spindle-dwell | Insert dwell after spindle start commands | open |  |
| spindle-tab-toggle | Show/hide Spindle/Laser tab | open |  |
| spindle-select | Select active spindle from firmware's spindle list (`M104 Q`, `$spindles`) | open |  |
| spindle-test-wizard | Spindle test buttons in Config (M3/M4/M5) | open |  |
| spindle-pwm-settings | Spindle PWM settings in Config (`$9`, `$16`, `$33-$36`, `$709`) | open |  |
| spindle-modbus-settings | Modbus/VFD spindle settings in Config (`$340`, `$374`, `$375`, `$462-$479`) | open |  |
| laser-mode-toggle | Switch between spindle and laser mode (toggles `$32`, swaps min/max, applies laser offset) | open |  |
| laser-power | Set laser power and turn laser on/off | open |  |
| laser-test-fire | Laser test fire at chosen power for a set duration | open |  |
| laser-offset | Laser X/Y offset from spindle, applied to WCS on mode switch | open |  |
| laser-min-max-power | Laser min/max power settings | open |  |
| laser-outline-on | Keep laser on (low power) during outline | open |  |
| laser-config-test | Laser test button in Config | open |  |

## 11. Coolant and accessory outputs

| ID | Feature | Status | Proof / reason |
|---|---|---|---|
| coolant-mist | Mist coolant on (M7) button and shortcut | open |  |
| coolant-flood | Flood coolant on (M8) button and shortcut | open |  |
| coolant-off | Coolant off (M9) | open |  |
| coolant-state | Show active coolant state from modal | open |  |
| coolant-tab-toggle | Show/hide Coolant tab | open |  |
| aux-output-test | Test accessory outputs (M7/M8/M9) from Config | open |  |
| aux-output-settings | Aux output/pin mapping settings (`$456-$459`, `$673`, `$754-$769`) | open |  |

## 12. Tool change

| ID | Feature | Status | Proof / reason |
|---|---|---|---|
| tc-strategy-ignore | Tool change strategy: Ignore (skip M6) | open |  |
| tc-strategy-pause | Strategy: Pause and wait for user | open |  |
| tc-strategy-standard | Strategy: Standard Re-zero wizard (manual change and re-probe Z) | open |  |
| tc-strategy-flexible | Strategy: Flexible Re-zero (touch plate offset kept off-workpiece) | open |  |
| tc-strategy-fixed-sensor | Strategy: Fixed Tool Sensor with configurable sensor location | open |  |
| tc-strategy-code | Strategy: Code – run user G-code before/after tool change | open |  |
| tc-passthrough | Passthrough: send M6/T as-is to firmware | open |  |
| tc-skip-dialog | Skip confirmation dialogs for Pause/Code strategies | open |  |
| tc-first-tool | First tool behaviour: full wizard / prompt / probe length only | open |  |
| tc-manual-location | Move to a convenient manual tool-change location | open |  |
| tc-probe-tool-length | Probe tool length wizard | open |  |
| tc-ack-shortcut | Acknowledge tool change (shortcut Ctrl+Alt+Cmd+A) | open |  |
| tc-helper-wizard-ui | Step-by-step helper panel for tool change (minimise, cancel, resume-job notice) | open |  |
| tc-firmware-dialog | Show dialogs requested by firmware-side ATC macros | open |  |

## 13. ATC and accessory installers

| ID | Feature | Status | Proof / reason |
|---|---|---|---|
| atc-enable | Enable ATC controls (or auto when firmware reports ATC) | open |  |
| atc-tool-table | Tool table: tools in rack vs manually loaded, probed status, offsets | open |  |
| atc-load-unload | Load, unload, load-and-save-to-rack, release tool (`M6 T`, `G65 P900/P901`) | open |  |
| atc-tool-names | Name tools (nicknames) | open |  |
| atc-tool-timeline | Timeline of tool changes in the loaded file | open |  |
| atc-start-validation | Validate tools before job start (missing/unprobed tools) | open |  |
| atc-keepout | Keep-out zone toggle and settings (`$683-$689`), warn on home | open |  |
| atc-config | ATC config: TLS position, manual load position, rack, templates | open |  |
| atc-status | ATC/tool-change status indicator | open |  |
| acc-install-hub | Accessory installation hub with guided wizards | open |  |
| acc-install-atc | Sienci ATC setup wizard (macros to SD, controller setup, rehome, rack and TLS positions, spindle setup, templates) | open |  |
| acc-install-tls | Sienci TLS (tool length sensor) setup wizard | open |  |
| acc-install-spindle | Sienci spindle (Modbus) setup wizard | open |  |

## 14. Macros

| ID | Feature | Status | Proof / reason |
|---|---|---|---|
| macro-run | Run a macro with one click | open |  |
| macro-add-edit-delete | Add, edit, delete macros (name, description, G-code) | open |  |
| macro-variables | Insert variables/expressions (`%wait`, `[posx]`, globals, JS logic) | open |  |
| macro-import-export | Import/export macros as a file | open |  |
| macro-reorder | Drag macros between/within columns | open |  |
| macro-shortcut | Bind macros to keyboard/gamepad shortcuts | open |  |
| macro-portrait-bar | Quick-access macro bar in portrait layout | open |  |

## 15. Console

| ID | Feature | Status | Proof / reason |
|---|---|---|---|
| console-terminal | Terminal showing controller output | open |  |
| console-send | Send typed commands (MDI) | open |  |
| console-history | Up/down arrow command history | open |  |
| console-copy-clear | Copy recent output and clear console | open |  |
| console-popout | Open console in a separate window | open |  |
| console-mdi-api | Saved MDI command list (server API) | open |  |

## 16. Settings (app and firmware)

| ID | Feature | Status | Proof / reason |
|---|---|---|---|
| set-config-page | Config page with section menu, search and per-section wizards | open |  |
| set-modified-filter | Show only settings changed from defaults | open |  |
| set-apply-pending | Edit many settings, then apply all at once; unsaved-changes prompt on navigation | open |  |
| set-eeprom-editing | View/edit firmware `$` settings with typed inputs (bitfield, axis mask, decimal, IP, password, etc.) | open |  |
| set-eeprom-reset-one | Reset one firmware setting to default | open |  |
| set-machine-profile | Choose machine profile (Sienci LongMill/AltMill/Mill One variants, Generic, Shapeoko, X-Carve, Onefinity, etc.) | open |  |
| set-restore-defaults | Restore firmware defaults from selected machine profile | open |  |
| set-eeprom-import-export | Import/export firmware settings to a file | open |  |
| set-app-import-export-reset | Import/export/reset gSender app preferences | open |  |
| set-backup-schedule | Automatic settings backup (on update/daily/weekly/monthly) | open |  |
| set-motors-axes | Per-axis steps/mm, max rate, accel, max travel; inline jog test per axis | open |  |
| set-homing-limits | Homing/limits settings with live limit-switch indicators | open |  |
| set-advanced-motors | Advanced motor settings (`$0-$4`, `$29`, `$140+`, Trinamic/driver settings) | open |  |
| set-more-settings | Misc firmware settings (`$10-$19`, `$28`, `$39-$65`, `$341-$398`, ...) | open |  |
| set-ethernet | Ethernet/network firmware settings (`$70`, `$300-$308`, `$535`) | open |  |
| set-status-lights | Status light settings (`$664/$665`) | open |  |
| set-action-buttons | Physical action-button mapping (`$450-$455` remapped) | open |  |
| set-grblcore-remap | Map renumbered settings on newer grblHAL core (e.g. `$450`→`$590`), board-aware | open |  |
| set-firmware-reset | Reset firmware settings to firmware defaults (`$FM`/`$RST`) | open |  |
| set-not-connected-warning | Firmware settings disabled with warning when disconnected | open |  |

## 17. Firmware flashing

| ID | Feature | Status | Proof / reason |
|---|---|---|---|
| flash-dialog | Flash firmware dialog: pick port and firmware type | open |  |
| flash-grbl-avr | Flash grbl to Arduino Uno with bundled LongMill MK1/MK2 image | open |  |
| flash-grblhal-dfu | Flash grblHAL via STM32 DFU (sends `$DFU` first) | open |  |
| flash-grblhal-uf2 | Flash RP2350 boards via UF2 (sends `$UF2` first) | open |  |
| flash-custom-file | Flash a user-supplied `.hex` or `.uf2` file | open |  |
| flash-progress | Flashing progress and error display | open |  |

## 18. Calibration tools

| ID | Feature | Status | Proof / reason |
|---|---|---|---|
| cal-movement-tuning | Movement Tuning wizard: move axis, measure, compute and apply new steps/mm (`$100-$102`) | open |  |
| cal-xy-squaring | XY Squaring wizard: mark triangle, measure diagonals, report skew and fixes | open |  |
| cal-squaring-from-config | Launch squaring from Config Motors section | open |  |
| cal-jog-in-wizard | Inline jog controls within calibration wizards | open |  |

## 19. Surfacing and generators

| ID | Feature | Status | Proof / reason |
|---|---|---|---|
| gen-surfacing | Surfacing generator: width/length, depth & max depth, bit, stepover, feed, RPM | open |  |
| gen-surfacing-pattern | Zig-zag or spiral pattern, start position, cut direction | open |  |
| gen-surfacing-options | Spindle dwell, mist/flood coolant options | open |  |
| gen-surfacing-preview | Preview toolpath and G-code; copy G-code; load into main view and run | open |  |
| gen-surfacing-machine-pos | Use current machine position as surfacing start | open |  |

## 20. Rotary

| ID | Feature | Status | Proof / reason |
|---|---|---|---|
| rot-mode-toggle | Toggle rotary mode (workspace switches to A-axis behaviour; Ctrl+5) | open |  |
| rot-tab-toggle | Show/hide Rotary tab | open |  |
| rot-y-to-a-translation | On grbl, translate A moves into Y (rotary on Y-axis port) | open |  |
| rot-grbl-a-axis | Use real A-axis on 4-axis grbl builds | open |  |
| rot-settings | Rotary resolution (steps/deg) and max speed; firmware swap on mode change | open |  |
| rot-force-limits | Force soft/hard limits when entering rotary mode | open |  |
| rot-probe-z | Rotary Z-axis probing routine | open |  |
| rot-y-alignment | Rotary Y-axis alignment routine | open |  |
| rot-mounting-setup | Mounting setup: generate drilling job for rotary track mounting holes | open |  |
| rot-surfacing | Rotary surfacing: turn square stock round (length, start/final diameter, stepdown, rehoming) | open |  |
| rot-a-jog-config | A-axis jog test in Config | open |  |

## 21. SD card (grblHAL)

| ID | Feature | Status | Proof / reason |
|---|---|---|---|
| sd-mount-list | Mount SD card and list files | open |  |
| sd-run-file | Run a file from the SD card with progress | open |  |
| sd-delete-file | Delete a file on SD | open |  |
| sd-upload | Upload files to SD (YModem over USB, drag-and-drop, progress, cancel) | open |  |
| sd-ftp | FTP file transfer to networked controllers | open |  |

## 22. Keyboard shortcuts and gamepad

| ID | Feature | Status | Proof / reason |
|---|---|---|---|
| kb-shortcut-table | Shortcut table with category filter for ~90 actions | open |  |
| kb-edit-shortcut | Assign, edit, delete a shortcut per action | open |  |
| kb-enable-disable | Enable/disable individual shortcuts; enable all / disable all | open |  |
| kb-import-export | Import/export shortcut sets | open |  |
| kb-print | Print shortcut list | open |  |
| kb-toggle-all | Toggle all shortcuts on/off (`^`) | open |  |
| kb-map-overlay | Keyboard map overlay showing bound keys | open |  |
| kb-default-bindings | Default bindings: zero (Shift+Q/W/E/R/Y), go-to-zero (Shift+A/S/D/F/T), views and zoom (Shift+B/N/P/O/I), lightweight (Shift+M), load/unload (Shift+L/K) | open |  |
| kb-ui-shortcuts | Bindable UI actions: open notifications, machine info, helper, probe popup, rotary dialogs | open |  |
| gp-profiles | Gamepad profiles: add, delete, import, export; pre-made profiles | open |  |
| gp-button-mapping | Map gamepad buttons and combos to actions, with second action and lockout button | open |  |
| gp-analog-jog | Analog stick jogging with per-axis assignment, invert, dead zone, distance override | open |  |
| gp-mpg-mode | Stick rotation as MPG-style handwheel jogging | open |  |
| gp-availability | Detect connected gamepad; button press indicator; help | open |  |

## 23. Remote, headless and server

| ID | Feature | Status | Proof / reason |
|---|---|---|---|
| remote-enable | Enable wireless/remote control on a chosen IP and port (app restarts) | open |  |
| remote-qr | QR code to open remote UI on a phone | open |  |
| remote-mobile-ui | Mobile UI with Control (DRO, jog, WCS), Workflow (file/job), Tools (probe, macros, spindle, coolant, rotary), Info, Config | open |  |
| remote-indicator | Remote-active indicator in top bar | open |  |
| headless-cli | Run headless server with `--host`, `--port`, `--remote`, `--allow-remote-access`, `--controller`, `--kiosk`, `--mount` | open |  |
| headless-docker-pi | Docker images incl. Raspberry Pi | open |  |
| remote-auth | Optional user accounts and JWT sign-in for remote access | open |  |
| remote-multi-client | Multiple clients see shared state over Socket.IO | open |  |

## 24. Job history, stats and maintenance

| ID | Feature | Status | Proof / reason |
|---|---|---|---|
| stats-overview | Totals: jobs run, cutting time, average and longest job | open |  |
| stats-per-cnc | Jobs and run time per CNC (by port) | open |  |
| stats-job-history | Job history table with completed/cancelled pie chart; clear history | open |  |
| stats-alarm-history | Alarm and error history; clear | open |  |
| stats-maintenance | Maintenance tasks: add, edit, delete, reset timer, track run-time | open |  |
| stats-maintenance-alert | Maintenance due alert at job end | open |  |
| stats-machine-summary | Machine config summary (axes, soft limits, homing, home location, report inches) | open |  |
| stats-diagnostics | Generate diagnostics ZIP (PDF report, EEPROM, settings, recent alarms, loaded G-code) | open |  |
| stats-about | About page: version, release notes, resource/community/GitHub links | open |  |

## 25. Alarms, errors, help and recovery

| ID | Feature | Status | Proof / reason |
|---|---|---|---|
| help-alarm-error-text | Built-in alarm/error code descriptions for grbl and grblHAL | open |  |
| help-grblhal-alarm-details | Read alarm/error descriptions from firmware | open |  |
| help-info-helper | Info helper panel with contextual tips (alarms, visualizer issues) | open |  |
| help-limit-reset | Clear limit alarm (soft reset + `$X`) | open |  |
| help-confirm-dialog | Generic confirmation dialog for risky actions | open |  |
| help-tooltips | Tooltips with descriptions and defaults on controls and settings | open |  |

## 26. Notifications

| ID | Feature | Status | Proof / reason |
|---|---|---|---|
| notif-center | Notification centre with tabs All / Errors / Info / Success; clear all | open |  |
| notif-toasts | Pop-up toasts with configurable duration (or until closed / disabled) | open |  |
| notif-audio-cues | Audio cues for job complete, alarm, tool change, probe success | open |  |

## 27. UI, units, themes and preferences

| ID | Feature | Status | Proof / reason |
|---|---|---|---|
| ui-dark-mode | Dark mode for the app | open |  |
| ui-units | Carve screen units mm/inch (Config always metric) | open |  |
| ui-tool-tabs | Tools area tabs: Probe, Macros, Spindle/Laser, ATC, Coolant, Rotary, Console (hidden by feature toggles) | open |  |
| ui-navbar | Pages: Carve, Stats, Tools, Config; collapsible sidebar | open |  |
| ui-tools-hub | Tools page with cards for each tool/wizard | open |  |
| ui-prompt-exit | Confirm before exiting the app | open |  |
| ui-power-saving | Allow/prevent screen sleep | open |  |
| ui-display-scale | App display scale | open |  |
| ui-a11y-announcements | Screen-reader announcements for machine status and job progress (with increment) | open |  |
| ui-a11y-focus | Focus rings, focus trapping, reduced motion | open |  |
| ui-a11y-visualizer-keys | Keyboard control of the visualizer and text job summary | open |  |
| ui-responsive-portrait | Portrait/tablet layout | open |  |

## 28. Updates and telemetry

| ID | Feature | Status | Proof / reason |
|---|---|---|---|
| upd-auto-update | Check for updates, download with progress, install | open |  |
| upd-badge | Update-available badge linking to About | open |  |
| upd-version-check | Latest-version check API | open |  |
| tel-usage-consent | Usage data opt-in dialog and setting | open |  |
| tel-posthog | Product analytics events (PostHog) | open |  |
| tel-sentry | Crash/error reporting (Sentry) in production builds | open |  |
| tel-usage-metrics | Send machine/usage metrics when opted in | open |  |

## 29. Plugins

| ID | Feature | Status | Proof / reason |
|---|---|---|---|
| plugin-sdk | Plugin SDK package placeholder (no source, only lockfile) | open |  |
