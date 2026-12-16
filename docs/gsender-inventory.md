# gSender v1.6.6 – user-facing feature inventory

Source: gSender v1.6.6, commit 19b19e3 (shallow clone). Paths are relative to the repo root. `src/app/src` = React client, `src/server` = Node server, `src/main.js` + `src/electron-app` = Electron shell.

Notes column legend:
- **both** – works with grbl and grblHAL
- **grbl-only** / **grblHAL-only** – depends on firmware type
- **Sienci** – tied to Sienci Labs hardware (LongMill, AltMill, Mill One, SLB / SLB Lite board, AutoZero, Sienci ATC/TLS/spindle/rotary)
- **Electron** – desktop shell only (not in browser/headless client)
- **cloud** – talks to an external service

Settings keys like `workspace.x` refer to the app config store (`src/app/src/store/defaultState/index.ts`). `$N` = firmware EEPROM setting.

Code folders with no user-facing feature of their own (checked by
`parity_doc::inventory_covers_every_gsender_feature_folder`):
- `src/app/src/features/Location` – only places the DRO and Jogging panels together (sections 2 and 3).
- `src/app/src/features/WidgetConfig` – stores panel settings; no feature of its own.

---

## 1. Connection

| ID | Feature | gSender evidence | Notes |
|---|---|---|---|
| conn-serial-port-list | List available USB/serial ports and connect with one click | src/app/src/features/Connection/components/PortListings.tsx | both |
| conn-unrecognized-ports | Show "unrecognized" ports separately (non-CNC-looking devices) so they can still be chosen | src/app/src/features/Connection/components/PortListings.tsx | both |
| conn-ethernet | Connect over Ethernet/Telnet to a configurable IP and port (default 192.168.5.1:23) | src/app/src/features/Connection/components/PortListings.tsx; src/server/lib/Connection.js; SettingsMenu.ts "Ethernet" | grblHAL-only in practice (network-capable boards, e.g. SLB) |
| conn-baud-rate | Choose serial baud rate (default 115200) | src/app/src/features/Config/assets/SettingsMenu.ts (`widgets.connection.baudrate`) | both |
| conn-auto-reconnect | Reconnect automatically to the last-used machine on startup | SettingsMenu.ts (`widgets.connection.autoReconnect`) | both |
| conn-firmware-autodetect | Detect grbl vs grblHAL automatically on connect (banner, `0x87` probe, status report) | src/server/lib/FirmwareDetector.js | both |
| conn-firmware-fallback | Choose fallback firmware type if the controller never identifies itself | src/app/src/features/Connection/components/FirmwareSelector.tsx; SettingsMenu.ts (`workspace.defaultFirmware`) | both |
| conn-disconnect | Disconnect from the controller | src/app/src/features/Connection/components/DisconnectButton.tsx | both |
| conn-state-indicator | Connection status indicator and connection info (port, firmware) in top bar | src/app/src/features/Connection/components/ConnectionStateIndicator.tsx, ConnectionInfo.tsx | both |
| conn-port-disconnected-alert | Alert when the port is lost unexpectedly | src/app/src/store/redux/sagas/controllerSagas.tsx ("Port Disconnected") | both |
| conn-initial-config-read | On connect, read `$$`, `$#`, `$I`, `$G` to populate settings/state | src/server/controllers/Grblhal/GrblHalController.js (`populateConfig`); src/server/controllers/Grbl/GrblController.js | both |
| conn-grblhal-setting-descriptions | Fetch and cache setting descriptions/groups from firmware (`$ES`/`$EG`-style) for the Config UI | src/server/controllers/Grblhal/GrblHalDescriptionCache.js, GrblHalLineParserResultSettingDescription.js | grblHAL-only |
| conn-serial-trace-log | Write serial traffic logs to disk for troubleshooting | src/server/lib/serialTrace.js; src/electron-app/grblLogs.js | both; Electron |

## 2. Machine status and DRO

| ID | Feature | gSender evidence | Notes |
|---|---|---|---|
| status-state-badge | Show machine state (Idle, Running, Hold, Jogging, Check, Homing, Sleep, Alarm, Tool Change, Door) | src/app/src/features/MachineStatus/MachineStatus.tsx | both; Tool state grblHAL-only |
| status-alarm-description | Show alarm code with plain-language description | src/app/src/features/MachineStatus/AlarmDescriptionIcon.tsx; src/app/src/definitions/alarms_errors.ts | both (grblHAL alarm text from firmware when available) |
| status-unlock | Unlock button for Alarm/Hold (`$X` or cycle start) | src/app/src/features/UnlockButton/index.tsx; src/app/src/features/MachineStatus/UnlockButton.tsx | both |
| status-home-on-homing-alarm | When alarm requires homing, button offers Home instead of Unlock | src/app/src/features/MachineStatus/UnlockButton.tsx; src/app/src/features/Visualizer/UnlockAlarmButton.jsx | both |
| status-machine-info-panel | Machine info panel: active modals (WCS, plane, units, distance, feed, spindle, coolant, probe) | src/app/src/features/MachineInfo/MachineInfoDisplay.tsx | both |
| status-pin-states | Live input pin indicators (X/Y/Z/A limit, probe/TLS, door, cycle start, hold, reset) | src/app/src/features/MachineInfo/MachineInfoDisplay.tsx, PinRow.tsx | both (pin set varies by firmware) |
| status-current-tool | Show current tool number | src/app/src/features/MachineInfo/MachineInfoDisplay.tsx | grblHAL-only (tool reported in status) |
| status-pin-info-panel | Pin the machine-info panel open | src/app/src/features/MachineInfo/MachineInfoDisplay.tsx | both |
| status-lock-steppers | Toggle "lock stepper motors" (keeps motors energised, `$1=255`) | src/app/src/features/MachineInfo/MachineInfoDisplay.tsx | both |
| status-spindle-laser-indicator | Top-bar indicator showing spindle/laser on state and speed | src/app/src/components/SpindleLaserStatus | both |
| status-realtime-report | Request a full realtime report (shortcut `` ` ``) | src/app/src/workspace/index.tsx (`CONTROLLER_COMMAND_REALTIME_REPORT`) | grblHAL-only (`0x87`) |
| status-soft-reset | Soft reset the controller (Ctrl-X; shortcut `%`) | src/app/src/workspace/index.tsx (`CONTROLLER_COMMAND_RESET`) | both |
| status-sleep | Put controller to sleep (`$SLP`) | src/server/controllers/Grblhal/GrblHalController.js (`sleep`) | both (server command) |
| status-reboot | Reboot controller (`$REBOOT`) | src/server/controllers/Grblhal/GrblHalController.js (`restart`) | grblHAL-only |
| dro-work-machine-pos | DRO shows work position and machine position for X/Y/Z(/A) | src/app/src/features/DRO/component/AxisRow.tsx | both |
| dro-decimal-places | Configure DRO decimal places (1–4) | SettingsMenu.ts (`workspace.customDecimalPlaces`) | both |
| dro-units-toggle | Switch display units mm/inch from the DRO unit badge | src/app/src/features/DRO/component/UnitBadge.tsx; SettingsMenu.ts (`workspace.units`) | both |
| dro-a-axis | Show A-axis row when a 4th axis/rotary is present | src/app/src/features/DRO/index.tsx | both (grbl needs rotary/A option) |

## 3. Jogging

| ID | Feature | gSender evidence | Notes |
|---|---|---|---|
| jog-xy-buttons | On-screen jog pad: X±, Y± and four diagonal moves | src/app/src/features/Jogging/components/JogWheel.tsx | both |
| jog-z-buttons | Z+/Z- jog buttons | src/app/src/features/Jogging/components/ZJog.tsx, TabJog.tsx | both |
| jog-a-buttons | A+/A- jog buttons (rotary) | src/app/src/features/Jogging/components/AJog.tsx | both (grbl: translated to Y unless A-axis grbl enabled) |
| jog-step-mode | Single click/tap = one step move of the set distance | src/app/src/features/Jogging/utils/Jogging.ts, jogHelper.ts | both |
| jog-continuous-hold | Press and hold = continuous jog after a configurable delay (default 250 ms) | src/app/src/features/Jogging/utils/jogHelper.ts; SettingsMenu.ts (`widgets.axes.jog.threshold`) | both (`$J=` + jog cancel `0x85`) |
| jog-distance-feed-inputs | Edit XY/Z/A step distance and jog feed rate with +/- inputs | src/app/src/features/Jogging/components/JogInput.tsx | both |
| jog-presets | Rapid / Normal / Precise speed presets (distance + feed per preset) | src/app/src/features/Jogging/components/SpeedSelector.tsx; SettingsMenu.ts "Jogging Presets" | both |
| jog-presets-config | Configure per-preset XY/Z/A distances and feed rates | src/app/src/features/Config/components/SettingInputs/JogInput.tsx | both |
| jog-stop-button | Stop jog button (cancels continuous jog) | src/app/src/features/Jogging/components/StopButton.tsx | both |
| jog-keyboard | Jog with keyboard (Shift+arrows, Shift+PgUp/PgDn; Ctrl+4/6 for A); hold for continuous | src/app/src/features/Jogging/index.tsx (`JOG_X_P` etc.) | both |
| jog-keyboard-diagonals | Bindable keyboard diagonal jogs and "stop continuous jog" | src/app/src/features/Jogging/index.tsx | both |
| jog-preset-shortcuts | Shortcuts to select Rapid/Normal/Precise and cycle presets (Shift+V/C/X/Z) | src/app/src/features/Jogging/components/SpeedSelector.tsx | both |
| jog-prevent-past-limits | "Stop jogging past limits": clamp jogs to machine travel | SettingsMenu.ts (`workspace.preventJoggingPastLimits`) | both (needs homing + `$130-132`) |
| jog-keepout-warning | Warn when jogging inside the ATC keep-out zone | src/app/src/store/redux/sagas/controllerSagas.tsx ("Jogging Inside Keepout Area") | grblHAL-only; Sienci ATC |
| jog-imperial-conversion | Jog values follow chosen display units | src/app/src/features/Jogging/utils/units.ts | both |

## 4. Zeroing, homing and work coordinates

| ID | Feature | gSender evidence | Notes |
|---|---|---|---|
| zero-axis | Zero a single axis (X/Y/Z/A) at current position (`G10 L20 P0`) | src/app/src/features/DRO/utils/DRO.ts (`zeroWCS`) | both |
| zero-all | Zero all axes at once | src/app/src/features/DRO/utils/DRO.ts; DRO/index.tsx | both |
| zero-set-typed-value | Type a value into the DRO to set the current work position to it | src/app/src/features/DRO/component/WCSInput.tsx | both |
| zero-goto-axis-zero | Go to X, Y, Z, A or XY zero (with safe Z retract) | src/app/src/features/DRO/utils/DRO.ts (`gotoZero`) | both |
| zero-goto-location | "Go To" dialog: move to typed coordinates, absolute or relative | src/app/src/features/DRO/component/GoTo.tsx | both |
| zero-safe-height | Safe height Z retract before XY go-tos (offset from top when homing enabled) | SettingsMenu.ts (`workspace.safeRetractHeight`) | both |
| zero-warn-on-zero | Optional confirmation before setting zero | SettingsMenu.ts (`workspace.shouldWarnZero`) | both |
| zero-wcs-select | Select work coordinate system G54–G59 | src/app/src/features/WorkspaceSelector/index.tsx | both |
| zero-revert-workspace | Let M2/M30 reset the workspace back to G54 at job end | SettingsMenu.ts (`workspace.revertWorkspace`) | both |
| home-all | Home the machine (`$H`; shortcut Ctrl+Alt+Cmd+H) | src/app/src/workspace/index.tsx (`CONTROLLER_COMMAND_HOMING`) | both (needs `$22`) |
| home-single-axis | Toggle DRO into "Home" mode to home individual axes (`$HX` etc.) | src/app/src/features/DRO/component/HomingSwitch.tsx; DRO/utils/DRO.ts (`homeAxis`) | both when firmware supports single-axis homing |
| home-corner-rapids | Rapid to machine corners (back-left, back-right, front-left, front-right) | src/app/src/features/DRO/component/RapidPositionButtons.tsx, RapidPosition.tsx; src/server/lib/homing.js | both (requires homing) |
| home-park | Go to a saved park location; set it in Config | src/app/src/features/DRO/component/Parking.tsx; SettingsMenu.ts (`workspace.park`) | both |

## 5. Probing

| ID | Feature | gSender evidence | Notes |
|---|---|---|---|
| probe-routines | Probe routines: Z, XYZ, XY, X, Y | src/app/src/features/Probe/index.tsx; src/app/src/lib/Probing.ts | both |
| probe-touchplate-standard | Standard touch block (configurable Z and XY thickness) | src/app/src/lib/constants.ts (`Standard Block`); Probing.ts | both |
| probe-touchplate-autozero | AutoZero touch plate with Auto/Tip bit-diameter detection | src/app/src/lib/Probing.ts (`get3AxisAutoRoutine`, `...AutoTipRoutine`, `...AutoDiameterRoutine`) | both; Sienci AutoZero |
| probe-touchplate-zprobe | Z-only probe puck | src/app/src/lib/constants.ts (`Z Probe`) | both |
| probe-touchplate-3d | 3D touch probe with tip diameter, XY retract, Z offset | src/app/src/lib/constants.ts (`3D Probe`); SettingsMenu.ts (`widgets.probe.tipDiameter3D`) | both |
| probe-touchplate-bitzero | BitZero plate (XYZ and Z-only thickness) | src/app/src/lib/Probing.ts (`get3AxisBitZeroRoutine`) | both; third-party (Carbide 3D BitZero) |
| probe-corner-select | Choose probing corner (BL/TL/TR/BR) | src/app/src/lib/Probing.ts (`probeDirections`); SettingsMenu.ts (`widgets.probe.direction`) | both |
| probe-bit-diameter | Select bit diameter (list, custom value, or Auto/Tip) | src/app/src/features/Probe/ProbeDiameter.tsx | both |
| probe-plate-switcher | Optional quick switcher between touch-plate types on the Probe tab | SettingsMenu.ts (`widgets.probe.touchplateTypeSwitcher`) | both |
| probe-connection-test | Continuity check: confirm probe circuit before running | src/app/src/features/Probe/ProbeCircuitStatus.tsx; SettingsMenu.ts (`widgets.probe.connectivityTest`) | both |
| probe-pin-status | Live probe pin indicator in Config | src/app/src/features/Config/components/wizards/ProbePinStatus.tsx | both |
| probe-settings | Fast/slow find feed, retraction, probe distance, movement speed, final Z retract | SettingsMenu.ts "Probe" section | both |
| probe-preview-animation | Animated preview of the selected routine before running | src/app/src/features/Probe/ProbeImage.tsx, assets/*.gif | both |
| probe-run-confirm | Run/confirm probe dialog; probe-related keyboard shortcuts | src/app/src/features/Probe/RunProbe.tsx, Probe.tsx | both |
| probe-invert-pin | Probe pin invert and related firmware settings in Config | SettingsMenu.ts (`$6`, `$668`) | both (`$668` grblHAL-only) |

## 6. File loading and file info

| ID | Feature | gSender evidence | Notes |
|---|---|---|---|
| file-load | Load a G-code file from disk (shortcut Shift+L) | src/app/src/features/FileControl/ButtonControlGroup.tsx; src/server/api/api.file.js | both |
| file-unload | Unload/close the current file (Shift+K) | src/app/src/features/FileControl/ButtonControlGroup.tsx | both |
| file-reload | Reload the current file from disk | src/app/src/features/FileControl/components/ReloadFileAlert.tsx | both; Electron (needs file path) |
| file-recent | Recent files list for quick reopening | src/app/src/features/FileControl/utils/recentfiles.ts; src/electron-app/RecentFiles.js | both; Electron |
| file-info-summary | File info: estimated run time, feed rates, spindle speeds, tools used | src/app/src/features/FileControl/FileInformation/Info.tsx | both |
| file-info-bounds | Job size and min/max bounds per axis | src/app/src/features/FileControl/FileInformation/Size.tsx | both |
| file-time-estimate | Time estimate computed from parsed G-code and machine accel/feeds | src/app/src/lib/GCodeVirtualizer.ts; src/server controllers (`updateEstimateData`) | both |
| file-gcode-editor | Built-in G-code editor with search and save back to file | src/app/src/features/Visualizer/GcodeEditor.tsx | both (save disabled while running) |
| file-check-on-load | Optionally run Check Mode (`$C`) validation whenever a file is loaded | SettingsMenu.ts (`widgets.visualizer.checkFile`); src/app/src/features/Visualizer/Visualizer.jsx | both |
| file-warn-bad-file | Warn about invalid/unsupported commands found when opening | SettingsMenu.ts (`widgets.visualizer.showWarning`) | both |
| file-warn-soft-limits | Warn if the toolpath exceeds machine limits from current zero | src/app/src/features/Visualizer/SoftLimitsWarningArea.jsx; src/app/src/lib/SoftLimits.js | both (needs homing + soft limits) |
| file-rotary-detect | Detect rotary/4-axis files and prompt to switch to rotary mode | src/server/lib/rotary.js; controllerSagas.tsx ("Rotary File Loaded", "4 Axis File Loaded") | both |
| file-watch-directory | Watch a folder for G-code files (server API; UI component present but not mounted) | src/server/services/monitor/FSMonitor.js; src/server/api/api.watch.js; src/app/src/features/Visualizer/WatchDirectory.jsx | both; legacy |
| file-gcode-download | Download the currently loaded G-code via API | src/server/api/api.gcode.js | both |

## 7. Visualizer

| ID | Feature | gSender evidence | Notes |
|---|---|---|---|
| vis-3d-toolpath | 3D toolpath preview (three.js) with grid, limits box, axes | src/app/src/features/Visualizer/Visualizer.jsx, GridLine.js, Cuboid.js, CoordinateAxes.js | both |
| vis-camera-views | Preset views: 3D, Top, Front, Left, Right | src/app/src/features/Visualizer/CameraDisplay/CameraDisplay.jsx | both |
| vis-zoom-pan-rotate | Zoom in/out/fit, pan, rotate, reset view (mouse + shortcuts) | src/app/src/features/Visualizer/index.tsx (`VISUALIZER_ZOOM_*`, `VIEW_RESET`) | both |
| vis-cycle-views | Shortcut to cycle views | src/app/src/features/Visualizer/index.tsx (`VISUALIZER_VIEW_CYCLE`) | both |
| vis-live-progress | Live cutting-tool position and processed path highlighting during job | src/app/src/features/Visualizer/CuttingPointer.jsx | both |
| vis-laser-pointer | Laser-dot pointer instead of end mill in laser mode | src/app/src/features/Visualizer/LaserPointer.jsx | both |
| vis-hide-processed | Hide already-processed lines | SettingsMenu.ts (`widgets.visualizer.hideProcessedLines`) | both |
| vis-lightweight-mode | Lightweight mode (feather): Light = 2D/SVG view, Everything = visualizer off | src/app/src/features/Visualizer/SVGVisualizer.jsx; SettingsMenu.ts (`liteOption`) | both |
| vis-theme | Visualizer colour theme Light/Dark (independent of app theme) | SettingsMenu.ts (`widgets.visualizer.theme`); src/app/src/lib/getVisualizerTheme.ts | both |
| vis-tool-colours | Colour toolpath segments per tool change | src/app/src/features/ATC/utils/ATCFunctions.ts (`getToolpathColor`) | both |
| vis-rotary-render | Render rotary jobs as cylinder; optional diameter offset for non-centre-zero files | SettingsMenu.ts (`widgets.visualizer.rotaryDiameterOffsetEnabled`) | both |
| vis-file-name | Show loaded file name overlay | store default `widgets.visualizer.gcode.displayName` | both |
| vis-web-worker-parse | Parse/render large files in a background worker with loading progress | src/app/src/workers; src/app/src/features/Visualizer/Loading.jsx | both |

## 8. Job run and control

| ID | Feature | gSender evidence | Notes |
|---|---|---|---|
| job-start | Start job (shortcut `~`) | src/app/src/features/JobControl/ControlButton.tsx (`START_JOB`) | both |
| job-pause | Pause/feed hold (shortcut `!`) | src/app/src/features/JobControl/ControlButton.tsx (`PAUSE_JOB`) | both |
| job-resume | Resume from pause/hold | src/app/src/features/JobControl/ControlButton.tsx (`gcode:resume`) | both |
| job-stop | Stop job (shortcut `@`) | src/app/src/features/JobControl/ControlButton.tsx (`STOP_JOB`) | both |
| job-progress | Progress bar, percent, elapsed and remaining time, line counts | src/app/src/features/JobControl/ProgressArea.tsx | both |
| job-start-from-line | Start from line with safe height; suggests last stopped line minus 10; restores modal state first | src/app/src/features/JobControl/StartFromLine.tsx; GrblHalController.js (`gcode:start` with line, zMax, safeHeight) | both |
| job-outline | Run outline of the job area | src/app/src/features/JobControl/OutlineButton.tsx | both |
| job-outline-style | Outline style: Detailed, Square, Rapidless Square | SettingsMenu.ts (`workspace.outlineMode`) | both |
| job-outline-speed | Outline feed rate (0 = rapid) | SettingsMenu.ts (`workspace.outlineSpeed`) | both |
| job-check-mode | Check mode / test run: toggle `$C`, run file without motion, return to normal | src/app/src/features/JobControl/ControlButton.tsx; Visualizer.jsx (`$C` prompt) | both |
| job-m0-m1-pause | Pause on M0/M1 with a dialog to continue or stop | GrblHalController.js (M0/M1 handling); controllerSagas.tsx ("M0/M1 Pause") | both |
| job-invalid-line-warning | Warn about invalid lines during a run | SettingsMenu.ts (`widgets.visualizer.showLineWarnings`); controllerSagas.tsx ("Invalid Line") | both |
| job-streaming | Buffered/character-counting G-code streaming with queue handling | src/server/lib/Sender.js, Feeder.js, Workflow.js | both |
| job-automations | Automations: G-code run at File start, pause, resume, stop/end | SettingsMenu.ts "Automations"; src/server/lib/EventTrigger.js; src/server/api/api.events.js | both |
| job-end-summary | Job end summary popup (time, status) | src/app/src/workspace/Alerts/JobEndModal.tsx; SettingsMenu.ts (`jobEndModal`) | both |
| job-global-stop-hold | Feed-hold toggle shortcut (Ctrl+8, virtual stop toggle) | src/app/src/workspace/index.tsx (`CONTROLLER_COMMAND_VIRTUAL_STOP_TOGGLE`) | grblHAL-only (`0x88`) |
| job-clear-error | Clear error shortcut (`*`) | src/app/src/workspace/index.tsx (`CONTROLLER_COMMAND_ERROR_CLEAR`) | grblHAL-only |
| job-woodcutting-progress | Alternate "woodcutting" progress display | src/app/src/features/JobControl/WoodcuttingProgress.tsx | both |

## 9. Overrides

| ID | Feature | gSender evidence | Notes |
|---|---|---|---|
| ovr-feed-slider | Feed override slider during job | src/app/src/features/JobControl/FeedOverride.tsx | both |
| ovr-feed-steps | Feed override +/-1% and +/-10% and reset to 100% (bindable shortcuts) | src/app/src/features/Visualizer/index.tsx (`FEEDRATE_OVERRIDE_P/PP/M/MM/RESET`) | both |
| ovr-spindle-slider | Spindle/laser power override slider | src/app/src/features/JobControl/FeedOverride.tsx | both |
| ovr-spindle-steps | Spindle override +/-1%, +/-10%, reset (bindable shortcuts) | src/app/src/features/Visualizer/index.tsx (`SPINDLE_OVERRIDE_*`) | both |
| ovr-rapid | Rapid override (server command) | src/server/controllers/Grblhal/GrblHalController.js (`rapidOverride`); src/server/controllers/runOverride.js | both; no visible UI control found |

## 10. Spindle and laser

| ID | Feature | gSender evidence | Notes |
|---|---|---|---|
| spindle-cw-ccw-stop | Spindle CW (M3), CCW (M4), stop (M5) buttons and shortcuts | src/app/src/features/Spindle/components/SpindleControls.tsx; workspace/index.tsx (`CW_LASER_ON` etc.) | both |
| spindle-speed-set | Set spindle speed with slider or typed number (input type configurable) | src/app/src/features/Spindle/components/Slider.tsx; SettingsMenu.ts "Spindle speed input type" | both |
| spindle-min-max | Min/max spindle speed (synced to `$30/$31`) | SettingsMenu.ts (`widgets.spindle.spindleMin/Max`, hybrid `$30/$31`) | both |
| spindle-dwell | Insert dwell after spindle start commands | SettingsMenu.ts (`widgets.spindle.delay`) | both |
| spindle-tab-toggle | Show/hide Spindle/Laser tab | SettingsMenu.ts (`workspace.spindleFunctions`) | both |
| spindle-select | Select active spindle from firmware's spindle list (`M104 Q`, `$spindles`) | src/app/src/features/Spindle/components/SpindleSelector.tsx; GrblHalLineParserResultSpindle.js | grblHAL-only |
| spindle-test-wizard | Spindle test buttons in Config (M3/M4/M5) | src/app/src/features/Config/components/wizards/SpindleWizard.tsx | both |
| spindle-pwm-settings | Spindle PWM settings in Config (`$9`, `$16`, `$33-$36`, `$709`) | SettingsMenu.ts "Spindle PWM" | grblHAL-only for most |
| spindle-modbus-settings | Modbus/VFD spindle settings in Config (`$340`, `$374`, `$375`, `$462-$479`) | SettingsMenu.ts "Spindle Modbus" | grblHAL-only |
| laser-mode-toggle | Switch between spindle and laser mode (toggles `$32`, swaps min/max, applies laser offset) | src/app/src/features/Spindle/components/ModalToggle.tsx; Spindle/index.tsx | both |
| laser-power | Set laser power and turn laser on/off | src/app/src/features/Spindle/components/LaserControls.tsx | both |
| laser-test-fire | Laser test fire at chosen power for a set duration | src/app/src/features/Spindle/components/LaserControls.tsx; server `lasertest:on` | both |
| laser-offset | Laser X/Y offset from spindle, applied to WCS on mode switch | SettingsMenu.ts "Laser X/Y offset"; Spindle/index.tsx | both; SLB laser reads offsets from EEPROM (Sienci) |
| laser-min-max-power | Laser min/max power settings | SettingsMenu.ts "Laser" | both |
| laser-outline-on | Keep laser on (low power) during outline | SettingsMenu.ts "Laser on during outline" | both |
| laser-config-test | Laser test button in Config | src/app/src/features/Config/components/wizards/LaserWizard.tsx | both |

## 11. Coolant and accessory outputs

| ID | Feature | gSender evidence | Notes |
|---|---|---|---|
| coolant-mist | Mist coolant on (M7) button and shortcut | src/app/src/features/Coolant/index.tsx; utils/actions.ts | both |
| coolant-flood | Flood coolant on (M8) button and shortcut | src/app/src/features/Coolant/index.tsx | both |
| coolant-off | Coolant off (M9) | src/app/src/features/Coolant/utils/actions.ts | both |
| coolant-state | Show active coolant state from modal | src/app/src/features/Coolant/index.tsx | both |
| coolant-tab-toggle | Show/hide Coolant tab | SettingsMenu.ts (`workspace.coolantFunctions`) | both |
| aux-output-test | Test accessory outputs (M7/M8/M9) from Config | src/app/src/features/Config/components/wizards/AccessoryOutputWizard.tsx | both |
| aux-output-settings | Aux output/pin mapping settings (`$456-$459`, `$673`, `$754-$769`) | SettingsMenu.ts "Accessory Outputs" | grblHAL-only; several are SLB-specific |

## 12. Tool change

| ID | Feature | gSender evidence | Notes |
|---|---|---|---|
| tc-strategy-ignore | Tool change strategy: Ignore (skip M6) | SettingsMenu.ts (`workspace.toolChangeOption`) | both |
| tc-strategy-pause | Strategy: Pause and wait for user | SettingsMenu.ts; src/server/lib/ToolChanger.js | both |
| tc-strategy-standard | Strategy: Standard Re-zero wizard (manual change and re-probe Z) | src/app/src/wizards/manualToolchange.tsx | both |
| tc-strategy-flexible | Strategy: Flexible Re-zero (touch plate offset kept off-workpiece) | src/app/src/wizards/semiautoToolchange.tsx | both |
| tc-strategy-fixed-sensor | Strategy: Fixed Tool Sensor with configurable sensor location | src/app/src/wizards/automaticToolchange.tsx; SettingsMenu.ts (`workspace.toolChangePosition`) | both |
| tc-strategy-code | Strategy: Code – run user G-code before/after tool change | SettingsMenu.ts (`workspace.toolChangeHooks.preHook/postHook`) | both |
| tc-passthrough | Passthrough: send M6/T as-is to firmware | SettingsMenu.ts (`workspace.toolChange.passthrough`) | both (useful mainly for grblHAL) |
| tc-skip-dialog | Skip confirmation dialogs for Pause/Code strategies | SettingsMenu.ts (`workspace.toolChange.skipDialog`) | both |
| tc-first-tool | First tool behaviour: full wizard / prompt / probe length only | SettingsMenu.ts (`firstToolBehaviour`); src/app/src/wizards/firstToolchangePrompt.tsx | both |
| tc-manual-location | Move to a convenient manual tool-change location | SettingsMenu.ts (`moveToManualPosition`, `manualPosition`) | both |
| tc-probe-tool-length | Probe tool length wizard | src/app/src/wizards/probeToolLength.tsx | both |
| tc-ack-shortcut | Acknowledge tool change (shortcut Ctrl+Alt+Cmd+A) | src/app/src/workspace/index.tsx; GrblHalController.js (`toolchange:acknowledge`) | grblHAL-only (`0xA3`) |
| tc-helper-wizard-ui | Step-by-step helper panel for tool change (minimise, cancel, resume-job notice) | src/app/src/features/Helper/Wizard.tsx, components/* | both |
| tc-firmware-dialog | Show dialogs requested by firmware-side ATC macros | controllerSagas.tsx ("ATC requested a dialog.") | grblHAL-only |

## 13. ATC and accessory installers

| ID | Feature | gSender evidence | Notes |
|---|---|---|---|
| atc-enable | Enable ATC controls (or auto when firmware reports ATC) | SettingsMenu.ts (`workspace.atcEnabled`); src/app/src/features/Tools/index.tsx | grblHAL-only; Sienci ATC |
| atc-tool-table | Tool table: tools in rack vs manually loaded, probed status, offsets | src/app/src/features/ATC/components/ToolTable.tsx, ToolDisplay*.tsx | grblHAL-only; Sienci ATC |
| atc-load-unload | Load, unload, load-and-save-to-rack, release tool (`M6 T`, `G65 P900/P901`) | src/app/src/features/ATC/utils/ATCFunctions.ts; components/LoadToolPopover.tsx | grblHAL-only; Sienci ATC |
| atc-tool-names | Name tools (nicknames) | src/app/src/features/ATC/components/ToolNameInput.tsx | grblHAL-only; Sienci ATC |
| atc-tool-timeline | Timeline of tool changes in the loaded file | src/app/src/features/ATC/components/ToolTimeline | grblHAL-only; Sienci ATC |
| atc-start-validation | Validate tools before job start (missing/unprobed tools) | src/app/src/features/ATC/components/ATCStartValidations.tsx | grblHAL-only; Sienci ATC |
| atc-keepout | Keep-out zone toggle and settings (`$683-$689`), warn on home | src/app/src/features/ATC/components/KeepOut/KeepOutToggle.tsx; SettingsMenu.ts "Keepout" | grblHAL-only; Sienci ATC |
| atc-config | ATC config: TLS position, manual load position, rack, templates | src/app/src/features/ATC/components/Configuration | grblHAL-only; Sienci ATC |
| atc-status | ATC/tool-change status indicator | src/app/src/features/ATC/components/ATCStatusButton.tsx, TCStatusIndicator.tsx | grblHAL-only; Sienci ATC |
| acc-install-hub | Accessory installation hub with guided wizards | src/app/src/features/AccessoryInstaller | Sienci |
| acc-install-atc | Sienci ATC setup wizard (macros to SD, controller setup, rehome, rack and TLS positions, spindle setup, templates) | src/app/src/features/AccessoryInstaller/Wizards/atc/ATC.tsx | grblHAL-only; Sienci ATC |
| acc-install-tls | Sienci TLS (tool length sensor) setup wizard | src/app/src/features/AccessoryInstaller/Wizards/tls/TLS.tsx | Sienci |
| acc-install-spindle | Sienci spindle (Modbus) setup wizard | src/app/src/features/AccessoryInstaller/Wizards/spindle/Spindle.tsx | grblHAL-only; Sienci spindle |

## 14. Macros

| ID | Feature | gSender evidence | Notes |
|---|---|---|---|
| macro-run | Run a macro with one click | src/app/src/features/Macros/MacroItem.tsx; server `macro:run` | both |
| macro-add-edit-delete | Add, edit, delete macros (name, description, G-code) | src/app/src/features/Macros/MacroForm.tsx, MacroItem.tsx; src/server/api/api.macros.js | both |
| macro-variables | Insert variables/expressions (`%wait`, `[posx]`, globals, JS logic) | src/app/src/features/Macros/constants.ts; src/server/lib/evaluate-expression.js, translate-expression.js | both |
| macro-import-export | Import/export macros as a file | src/app/src/features/Macros/index.tsx | both |
| macro-reorder | Drag macros between/within columns | src/app/src/features/Macros/DroppableColumn.tsx | both |
| macro-shortcut | Bind macros to keyboard/gamepad shortcuts | src/app/src/lib/useKeybinding.ts (`MACRO_CATEGORY`) | both |
| macro-portrait-bar | Quick-access macro bar in portrait layout | src/app/src/workspace/PortraitMacroBar; SettingsMenu.ts (`workspace.portraitMacroBar`) | both |

## 15. Console

| ID | Feature | gSender evidence | Notes |
|---|---|---|---|
| console-terminal | Terminal showing controller output | src/app/src/features/Console/Terminal.tsx | both |
| console-send | Send typed commands (MDI) | src/app/src/features/Console/TerminalInput.tsx | both |
| console-history | Up/down arrow command history | src/app/src/features/Console/TerminalInput.tsx | both |
| console-copy-clear | Copy recent output and clear console | src/app/src/features/Console/TerminalInput.tsx | both |
| console-popout | Open console in a separate window | src/app/src/features/Console/components/ConsolePopout.tsx; src/electron-app/WindowManager.js | both; Electron |
| console-mdi-api | Saved MDI command list (server API) | src/server/api/api.mdi.js | both; no current UI found |

## 16. Settings (app and firmware)

| ID | Feature | gSender evidence | Notes |
|---|---|---|---|
| set-config-page | Config page with section menu, search and per-section wizards | src/app/src/features/Config/index.tsx, components/Menu.tsx, Search.tsx | both |
| set-modified-filter | Show only settings changed from defaults | src/app/src/features/Config/components/FilterDefaultToggle.tsx | both |
| set-apply-pending | Edit many settings, then apply all at once; unsaved-changes prompt on navigation | src/app/src/features/Config/components/ProfileBar.tsx; src/app/src/features/navbar/index.tsx | both |
| set-eeprom-editing | View/edit firmware `$` settings with typed inputs (bitfield, axis mask, decimal, IP, password, etc.) | src/app/src/features/Config/components/EEPROMInputs/* | both |
| set-eeprom-reset-one | Reset one firmware setting to default | src/app/src/features/Config/components/EEPROMSettingRow.tsx | both |
| set-machine-profile | Choose machine profile (Sienci LongMill/AltMill/Mill One variants, Generic, Shapeoko, X-Carve, Onefinity, etc.) | src/app/src/features/Config/components/MachineProfileSelector.tsx; assets/MachineDefaults/defaultMachineProfiles.ts | both; many profiles Sienci |
| set-restore-defaults | Restore firmware defaults from selected machine profile | src/app/src/features/Config/components/RestoreDefaultDialog.tsx | both |
| set-eeprom-import-export | Import/export firmware settings to a file | src/app/src/features/Config/components/ProfileBar.tsx; utils/Settings.ts | both |
| set-app-import-export-reset | Import/export/reset gSender app preferences | src/app/src/features/Config/components/ApplicationPreferences.tsx | both |
| set-backup-schedule | Automatic settings backup (on update/daily/weekly/monthly) | SettingsMenu.ts (`workspace.backupFreq`); src/server/services/configstore/index.js | both; Electron |
| set-motors-axes | Per-axis steps/mm, max rate, accel, max travel; inline jog test per axis | SettingsMenu.ts "Motors"; components/wizards/X/Y/ZJogWizard.tsx | both |
| set-homing-limits | Homing/limits settings with live limit-switch indicators | SettingsMenu.ts "Homing/Limits"; components/wizards/LimitSwitchIndicators.tsx | both |
| set-advanced-motors | Advanced motor settings (`$0-$4`, `$29`, `$140+`, Trinamic/driver settings) | SettingsMenu.ts "Advanced Motors" | grblHAL-only for most |
| set-more-settings | Misc firmware settings (`$10-$19`, `$28`, `$39-$65`, `$341-$398`, ...) | SettingsMenu.ts "More Settings" | both / grblHAL-only per setting |
| set-ethernet | Ethernet/network firmware settings (`$70`, `$300-$308`, `$535`) | SettingsMenu.ts "Ethernet" | grblHAL-only |
| set-status-lights | Status light settings (`$664/$665`) | SettingsMenu.ts "Status Lights" | grblHAL-only; Sienci SLB |
| set-action-buttons | Physical action-button mapping (`$450-$455` remapped) | SettingsMenu.ts "Action Buttons" | grblHAL-only; Sienci SLB |
| set-grblcore-remap | Map renumbered settings on newer grblHAL core (e.g. `$450`→`$590`), board-aware | src/app/src/features/Config/utils/grblCoreMigration.ts; assets/MachineDefaults/boardProfiles.ts | grblHAL-only; SLB Lite exception |
| set-firmware-reset | Reset firmware settings to firmware defaults (`$FM`/`$RST`) | GrblHalController.js (`runner:resetSettings`) | grblHAL-only |
| set-not-connected-warning | Firmware settings disabled with warning when disconnected | src/app/src/features/Config/components/EEPROMNotConnectedWarning.tsx | both |

## 17. Firmware flashing

| ID | Feature | gSender evidence | Notes |
|---|---|---|---|
| flash-dialog | Flash firmware dialog: pick port and firmware type | src/app/src/features/Config/components/FlashDialog.tsx | both |
| flash-grbl-avr | Flash grbl to Arduino Uno with bundled LongMill MK1/MK2 image | src/server/lib/Firmware/Flashing/firmwareflashing.js (*.hex) | grbl-only; Sienci LongMill |
| flash-grblhal-dfu | Flash grblHAL via STM32 DFU (sends `$DFU` first) | src/server/lib/Firmware/Flashing/DFU.js, DFUFlasher.js, STM32Loader.js | grblHAL-only; Sienci SLB |
| flash-grblhal-uf2 | Flash RP2350 boards via UF2 (sends `$UF2` first) | src/server/lib/Firmware/Flashing/UF2Flasher.js | grblHAL-only; SLB Lite |
| flash-custom-file | Flash a user-supplied `.hex` or `.uf2` file | src/app/src/features/Config/components/FlashDialog.tsx (accept=".hex,.uf2") | both |
| flash-progress | Flashing progress and error display | src/app/src/features/Config/components/FlashingProgress.tsx | both |

## 18. Calibration tools

| ID | Feature | gSender evidence | Notes |
|---|---|---|---|
| cal-movement-tuning | Movement Tuning wizard: move axis, measure, compute and apply new steps/mm (`$100-$102`) | src/app/src/features/MovementTuning | both |
| cal-xy-squaring | XY Squaring wizard: mark triangle, measure diagonals, report skew and fixes | src/app/src/features/Squaring | both |
| cal-squaring-from-config | Launch squaring from Config Motors section | src/app/src/features/Config/components/wizards/SquaringToolWizard.tsx | both |
| cal-jog-in-wizard | Inline jog controls within calibration wizards | src/app/src/features/Squaring/components/ShowJogControls.tsx | both |

## 19. Surfacing and generators

| ID | Feature | gSender evidence | Notes |
|---|---|---|---|
| gen-surfacing | Surfacing generator: width/length, depth & max depth, bit, stepover, feed, RPM | src/app/src/features/Surfacing; utils/surfacingGcodeGenerator.js | both |
| gen-surfacing-pattern | Zig-zag or spiral pattern, start position, cut direction | src/app/src/features/Surfacing/index.tsx; definitions.ts | both |
| gen-surfacing-options | Spindle dwell, mist/flood coolant options | src/app/src/features/Surfacing/index.tsx | both |
| gen-surfacing-preview | Preview toolpath and G-code; copy G-code; load into main view and run | src/app/src/features/Surfacing/components/VisualizerPreview.tsx, GcodeViewer.tsx | both |
| gen-surfacing-machine-pos | Use current machine position as surfacing start | src/app/src/features/Surfacing/components/MachinePosition.tsx | both |

## 20. Rotary

| ID | Feature | gSender evidence | Notes |
|---|---|---|---|
| rot-mode-toggle | Toggle rotary mode (workspace switches to A-axis behaviour; Ctrl+5) | src/app/src/features/Rotary/Toggle.tsx; Jogging/index.tsx (`SWITCH_WORKSPACE_MODE`) | both |
| rot-tab-toggle | Show/hide Rotary tab | SettingsMenu.ts (`widgets.rotary.tab.show`) | both |
| rot-y-to-a-translation | On grbl, translate A moves into Y (rotary on Y-axis port) | src/server/lib/gcode-translation.js; GrblController.js | grbl-only |
| rot-grbl-a-axis | Use real A-axis on 4-axis grbl builds | SettingsMenu.ts (`workspace.rotaryAxis.useAaxisForGrbl`) | grbl-only |
| rot-settings | Rotary resolution (steps/deg) and max speed; firmware swap on mode change | SettingsMenu.ts "Rotary" (`$103`, `$113`, `$376`, `$538`) | both; `$376`/`$538` grblHAL |
| rot-force-limits | Force soft/hard limits when entering rotary mode | SettingsMenu.ts ("Force soft/hard limits") | grbl-only |
| rot-probe-z | Rotary Z-axis probing routine | src/app/src/features/Rotary/Actions.tsx; utils/probeCommands.ts | both; Sienci rotary |
| rot-y-alignment | Rotary Y-axis alignment routine | src/app/src/features/Rotary/Actions.tsx | both; Sienci rotary |
| rot-mounting-setup | Mounting setup: generate drilling job for rotary track mounting holes | src/app/src/features/Rotary/MountingSetup.tsx; utils/mountingSetupMacros.ts | Sienci rotary (LongMill tracks) |
| rot-surfacing | Rotary surfacing: turn square stock round (length, start/final diameter, stepdown, rehoming) | src/app/src/features/Rotary/RotarySurfacing.tsx; utils/Generator.ts | both |
| rot-a-jog-config | A-axis jog test in Config | src/app/src/features/Config/components/wizards/AJogWizard.tsx | both |

## 21. SD card (grblHAL)

| ID | Feature | gSender evidence | Notes |
|---|---|---|---|
| sd-mount-list | Mount SD card and list files | src/app/src/features/SDCard/utils/utils.ts; GrblHalLineParserResultSDCard.js | grblHAL-only |
| sd-run-file | Run a file from the SD card with progress | src/app/src/features/SDCard/hooks/useSDCard.ts; JobControl/SDCardProgress.tsx | grblHAL-only |
| sd-delete-file | Delete a file on SD | src/app/src/features/SDCard/components/FileList.tsx | grblHAL-only |
| sd-upload | Upload files to SD (YModem over USB, drag-and-drop, progress, cancel) | src/app/src/features/SDCard/components/UploadModal.tsx; src/server/lib/YModemUSB.js | grblHAL-only |
| sd-ftp | FTP file transfer to networked controllers | src/server/lib/GrblHALFTP.js | grblHAL-only; no UI wiring found |

## 22. Keyboard shortcuts and gamepad

| ID | Feature | gSender evidence | Notes |
|---|---|---|---|
| kb-shortcut-table | Shortcut table with category filter for ~90 actions | src/app/src/features/Keyboard/ShortcutsTable.jsx, CategoryFilter.jsx | both |
| kb-edit-shortcut | Assign, edit, delete a shortcut per action | src/app/src/features/Keyboard/Keyboard/EditArea.jsx | both |
| kb-enable-disable | Enable/disable individual shortcuts; enable all / disable all | src/app/src/features/Keyboard/index.jsx | both |
| kb-import-export | Import/export shortcut sets | src/app/src/features/Keyboard/index.jsx | both |
| kb-print | Print shortcut list | src/app/src/features/Keyboard/printableShortcuts.jsx | both |
| kb-toggle-all | Toggle all shortcuts on/off (`^`) | src/app/src/features/Visualizer/index.tsx (`TOGGLE_SHORTCUTS`) | both |
| kb-map-overlay | Keyboard map overlay showing bound keys | src/app/src/features/Helper/KeyboardMapOverlay.tsx; SettingsMenu.ts "Show keyboard shortcut map" | both |
| kb-default-bindings | Default bindings: zero (Shift+Q/W/E/R/Y), go-to-zero (Shift+A/S/D/F/T), views and zoom (Shift+B/N/P/O/I), lightweight (Shift+M), load/unload (Shift+L/K) | src/app/src/features/DRO/index.tsx; Visualizer/index.tsx; FileControl/ButtonControlGroup.tsx | both |
| kb-ui-shortcuts | Bindable UI actions: open notifications, machine info, helper, probe popup, rotary dialogs | NotificationsArea/index.tsx; MachineInfo/index.tsx; Helper/components/HelperToggle.tsx; Probe/Probe.tsx | both |
| gp-profiles | Gamepad profiles: add, delete, import, export; pre-made profiles | src/app/src/features/Gamepad/ProfileList.jsx, ProfileModal.jsx; src/app/src/store/defaultState/gamepad.ts | both |
| gp-button-mapping | Map gamepad buttons and combos to actions, with second action and lockout button | src/app/src/features/Gamepad/components/ButtonActionsTable; SetShortcut.jsx | both |
| gp-analog-jog | Analog stick jogging with per-axis assignment, invert, dead zone, distance override | src/app/src/features/Gamepad/JoystickOptions.jsx; Jogging/JoystickLoop.js | both |
| gp-mpg-mode | Stick rotation as MPG-style handwheel jogging | src/app/src/features/Jogging/MPGJogManager.ts | both |
| gp-availability | Detect connected gamepad; button press indicator; help | src/app/src/features/Gamepad/Availability.jsx, HelpModal.jsx | both |

## 23. Remote, headless and server

| ID | Feature | gSender evidence | Notes |
|---|---|---|---|
| remote-enable | Enable wireless/remote control on a chosen IP and port (app restarts) | src/app/src/features/RemoteMode/index.tsx; src/server/api/api.remote.js; src/main.js (`remoteMode-restart`) | both; Electron |
| remote-qr | QR code to open remote UI on a phone | src/app/src/features/RemoteMode/components/QRCode.tsx | both |
| remote-mobile-ui | Mobile UI with Control (DRO, jog, WCS), Workflow (file/job), Tools (probe, macros, spindle, coolant, rotary), Info, Config | src/app/src/react-routes.tsx (`/remote/*`); RemoteMode/components/BottomNav.tsx | both |
| remote-indicator | Remote-active indicator in top bar | src/app/src/features/RemoteMode/components/RemoteIndicator.tsx; StatusIcons/index.tsx | both |
| headless-cli | Run headless server with `--host`, `--port`, `--remote`, `--allow-remote-access`, `--controller`, `--kiosk`, `--mount` | src/server-cli.js; bin/gsender | both |
| headless-docker-pi | Docker images incl. Raspberry Pi | Dockerfile; DockerfilePi | both |
| remote-auth | Optional user accounts and JWT sign-in for remote access | src/server/api/api.users.js; src/server/app.js | both |
| remote-multi-client | Multiple clients see shared state over Socket.IO | src/server/services/cncengine/CNCEngine.js | both |

## 24. Job history, stats and maintenance

| ID | Feature | gSender evidence | Notes |
|---|---|---|---|
| stats-overview | Totals: jobs run, cutting time, average and longest job | src/app/src/features/Stats/index.tsx | both |
| stats-per-cnc | Jobs and run time per CNC (by port) | src/app/src/features/Stats/components/JobsPerComPort.tsx, RunTimePerComPort.tsx | both |
| stats-job-history | Job history table with completed/cancelled pie chart; clear history | src/app/src/features/Stats/Jobs.tsx, JobResultsChart.tsx; src/server/api/api.jobstats.js | both |
| stats-alarm-history | Alarm and error history; clear | src/app/src/features/Stats/Alarms.tsx; src/server/api/api.alarmList.js | both |
| stats-maintenance | Maintenance tasks: add, edit, delete, reset timer, track run-time | src/app/src/features/Stats/Maintenance.tsx, components/Maintenance*.tsx; src/server/api/api.maintenance.js | both |
| stats-maintenance-alert | Maintenance due alert at job end | src/app/src/workspace/Alerts/MaintenanceAlert.tsx; SettingsMenu.ts (`maintenanceTaskNotifications`) | both |
| stats-machine-summary | Machine config summary (axes, soft limits, homing, home location) | src/app/src/features/Stats/components/Configuration.tsx | both |
| stats-report-inches | Machine config summary: whether the board reports in inches | src/app/src/features/Stats/components/Configuration.tsx | both |
| stats-diagnostics | Generate diagnostics ZIP (PDF report, EEPROM, settings, recent alarms, loaded G-code) | src/app/src/lib/diagnostics.tsx; Stats/components/Diagnostic.tsx | both |
| stats-about | About page: version, release notes, resource/community/GitHub links | src/app/src/features/Stats/About.tsx; src/server/api/api.releasenotes.js | both |

## 25. Alarms, errors, help and recovery

| ID | Feature | gSender evidence | Notes |
|---|---|---|---|
| help-alarm-error-text | Built-in alarm/error code descriptions for grbl and grblHAL | src/app/src/definitions/alarms_errors.ts; src/server/controllers/Grblhal/GrblHalErrorDescription.js | both |
| help-grblhal-alarm-details | Read alarm/error descriptions from firmware | src/server/controllers/Grblhal/GrblHalLineParserResultAlarmDetails.js | grblHAL-only |
| help-info-helper | Info helper panel with contextual tips (alarms, visualizer issues) | src/app/src/features/Helper/HelperInfo.tsx, HelperWrapper.tsx | both |
| help-limit-reset | Clear limit alarm (soft reset + `$X`) | GrblHalController.js (`reset:limit`) | both |
| help-confirm-dialog | Generic confirmation dialog for risky actions | src/app/src/components/ConfirmationDialog | both |
| help-tooltips | Tooltips with descriptions and defaults on controls and settings | src/app/src/components/Tooltip; SettingsDescriptions.ts | both |

## 26. Notifications

| ID | Feature | gSender evidence | Notes |
|---|---|---|---|
| notif-center | Notification centre with tabs All / Errors / Info / Success; clear all | src/app/src/features/NotificationsArea | both |
| notif-toasts | Pop-up toasts with configurable duration (or until closed / disabled) | src/app/src/lib/toaster; SettingsMenu.ts (`workspace.toastDuration`) | both |
| notif-audio-cues | Audio cues for job complete, alarm, tool change, probe success | SettingsMenu.ts "Audio Cues" | both |

## 27. UI, units, themes and preferences

| ID | Feature | gSender evidence | Notes |
|---|---|---|---|
| ui-dark-mode | Dark mode for the app | SettingsMenu.ts (`workspace.enableDarkMode`) | both |
| ui-units | Carve screen units mm/inch (Config always metric) | SettingsMenu.ts (`workspace.units`) | both |
| ui-tool-tabs | Tools area tabs: Probe, Macros, Spindle/Laser, ATC, Coolant, Rotary, Console (hidden by feature toggles) | src/app/src/features/Tools/index.tsx | both |
| ui-navbar | Pages: Carve, Stats, Tools, Config; collapsible sidebar | src/app/src/features/navbar/index.tsx | both |
| ui-tools-hub | Tools page with cards for each tool/wizard | src/app/src/react-routes.tsx (`/tools`) | both |
| ui-prompt-exit | Confirm before exiting the app | SettingsMenu.ts (`workspace.promptExit`) | Electron |
| ui-power-saving | Allow/prevent screen sleep | SettingsMenu.ts (`workspace.powerSaving`) | Electron |
| ui-display-scale | App display scale | SettingsMenu.ts "App display scale" | both |
| ui-a11y-announcements | Screen-reader announcements for machine status and job progress (with increment) | src/app/src/features/Helper/AccessibilityAnnouncer.tsx; SettingsMenu.ts "Accessibility" | both |
| ui-a11y-focus | Focus rings, focus trapping, reduced motion | SettingsMenu.ts "Navigation & Visuals"; Helper/AccessibilitySettingsHandler.tsx | both |
| ui-a11y-visualizer-keys | Keyboard control of the visualizer and text job summary | SettingsMenu.ts "Visualizer" (accessibility) | both |
| ui-responsive-portrait | Portrait/tablet layout | src/app/src/workspace/PortraitMacroBar; workspace/index.tsx | both |

## 28. Updates and telemetry

| ID | Feature | gSender evidence | Notes |
|---|---|---|---|
| upd-auto-update | Check for updates, download with progress, install | src/main.js (`electron-updater`); src/app/src/features/Stats/components/UpdateGSender.tsx | Electron; cloud |
| upd-badge | Update-available badge linking to About | src/app/src/features/IconUpdater/index.tsx | Electron |
| upd-version-check | Latest-version check API | src/server/api/api.version.js | cloud |
| tel-usage-consent | Usage data opt-in dialog and setting | src/app/src/features/DataCollection/index.tsx; SettingsMenu.ts (`collectUsageDataStatus`) | cloud |
| tel-posthog | Product analytics events (PostHog) | src/app/src/posthog-config.tsx | cloud |
| tel-sentry | Crash/error reporting (Sentry) in production builds | src/app/src/sentry-config.ts | cloud; always on in production |
| tel-usage-metrics | Send machine/usage metrics when opted in | src/server/api/api.metrics.js; src/app/src/lib/heatmap.ts | cloud |

## 29. Plugins

| ID | Feature | gSender evidence | Notes |
|---|---|---|---|
| plugin-sdk | Plugin SDK package placeholder (no source, only lockfile) | packages/plugin-sdk | not a user feature in v1.6.6 |
