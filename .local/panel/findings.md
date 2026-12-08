# Merged panel findings (xsender vs gSender)

Repo: /Users/marcinobel/Projects/xsender. gSender reference: /Users/marcinobel/Projects/xsender/.refs/gsender. Paths are relative to the repo unless they start with .refs/.
Each finding: severity, location, claim. Verify the claim against the code.

M1 high – crates/xsender-core/src/protocol.rs:119, controller.rs:1172, service.rs:1155-1161, safety.rs:108. "Homed" is only set from grblHAL's `H:` status field; nothing sets it after a successful `$H`. On classic Grbl 1.1 (never sends H:) with $22=1, limits() returns None: no jog clamping, goto lift_to_safe does nothing, goto_corner refuses, continuous jog falls back to a 1000 mm move. gSender tracks homing itself (.refs/gsender/src/server/controllers/Grbl/GrblController.js ~748-756, DRO/component/Parking.tsx:49-52).
M2 high – crates/xsender-core/src/safety.rs:28-33. machine_limits uses 0..travel for axes whose $23 bit is set; stock grbl (and gSender, src/app/src/features/DRO/utils/RapidPosition.ts:58-61, src/server/lib/homing.js) uses -travel..0 unless the grblHAL $22 bit 3 origin flag is set. Result: wrong travel box, wrong jog clamps and preflight blocks on machines that home to the low end.
M3 high – crates/xsender-core/src/safety.rs:108 (preflight) and service.rs:1155-1161 (limits()). With homing disabled ($22=0) machine_limits is still applied, although machine zero is arbitrary; positive jogs get clamped to 0 and jobs can be blocked. gSender does not clamp/block in this case. The warning text at safety.rs ~96 says the check cannot run.
M4 high – crates/xsender-core/src/service.rs ~1176 (lift `G53 G0 Z`), ~1530-1540 (goto), ~1601-1608 (park), ~1763 (laser offset G10). Generated motion and G10 lines carry mm values but never force G21; if the controller is in G20 (after an inch job or console G20) values are interpreted as inches. gSender forces G21 for these (DRO/utils/DRO.ts, Parking.tsx `G53 G21 G0`). Also probing/outline leave the controller in G21/G90 without restoring (generators.rs:196,283).
M5 high – crates/xsender-gcode/src/interp.rs:75,90; service.rs ~1858. Start-from-line preamble emits G54 when the file never names a work offset (default wcs=1), switching a user working in G55 to G54. gSender keeps the current offset (.refs/gsender/src/server/controllers/Grblhal/GrblHalController.js ~2420-2424).
M6 high – apps/xsender-ui/src/app/probe.rs:128-157. Start probing is enabled without a successful probe circuit check; gSender keeps Start disabled until the probe pin fires once when connectivityTest is on (default true) (.refs/gsender/src/app/src/features/Probe/RunProbe.tsx:72-78,220-227).
M7 high – service.rs ~1560-1574, apps/xsender-ui/src/app/control.rs:249. Park/corner moves: xsender allows Park whenever Idle (not only when homed), lifts only to safe_height below top (not G53 Z-1/-pulloff), fixed 2 mm corner inset. gSender Parking.tsx:30-52 and RapidPosition.ts:133-163 differ.
M8 high – docs/parity.md row job-outline-style marked done; crates/xsender-core/src/generators.rs ~171-176 has only Square and Detailed (no Rapidless Square); default Square vs gSender Detailed, not persisted (gSender src/app/src/workers/Outline.worker.ts).
M9 high – docs/parity.md row jog-prevent-past-limits; config.rs:64-75; service.rs ~1415,1463. gSender's setting prevents jogging toward an already-triggered limit pin (Jogging/utils/Jogging.ts:22-47, off by default). xsender implements a travel clamp on by default, no pin-based block; continuous jog ignores the clamp_to_limits checkbox.
M10 high – crates/xsender-core/src/config.rs ~348-400; apps/xsender-ui/tests/ui_keys.rs. Default shortcut map for zero / go-to-zero / view keys differs from gSender (gSender: Shift+Q zero all, Shift+W/E/R zero X/Y/Z, Shift+A go XY zero, Shift+S/D/F go X/Y/Z zero; DRO/index.tsx:185-334). The test asserts the xsender map.
M11 high – crates/xsender-core/src/codes.rs:24,77-84. One alarm/error table used for both firmwares; grblHAL meanings differ (alarm 10 = E-stop, errors 40-47 differ, 48+ missing) per .refs/gsender/src/server/controllers/Grblhal/constants.js; inventory cites alarms_errors.ts which holds only a type.
M12 high – apps/xsender-ui/src/app/stats.rs:27-33,100; backend.rs:194. With no machine connected, machine_summary fails, slot stays empty and is re-requested every frame, each failure adds an error toast (notification flood).
M13 high – apps/xsender-ui/src/app/keys.rs:124. goto_zero_a key sends raw `G90 G0 A0` via console_send, skipping safe-Z lift and the goto_zero path; gSender lifts first (DRO/utils/DRO.ts:100-130).
M14 high – crates/xsender-core/src/service/rotary.rs:417-433. Y-port rotary toggle sends G10 L20 P1 Y0 before changing $101 and only G4 P0.5 after, without gSender's `G0 G90 Y[posy]` re-sync (.refs/gsender/src/app/src/constants/index.ts:329-332, lib/rotary.tsx). On Grbl 1.1 position is not rescaled when $101 changes.
M15 high – service.rs ~1760-1765; tests/parity_spindle.rs:54. Entering laser mode sets wpos - offset; gSender sets wpos + offset (Spindle/index.tsx:374-386, 697-713). Test asserts xsender's sign.
M16 high – service.rs ~1760-1765. The laser offset G10 is applied outside `if was != x.enabled`, so calling laser_mode enabled:true twice shifts the zero twice.
M17 high – apps/xsender-ui/src/app/keys.rs:138-140. Spindle CW/CCW shortcuts send M3/M4 at spindle rpm regardless of laser mode and machine state; gSender maps them to laser on/test in laser mode and gates on Idle (Spindle/index.tsx:328-343,731-758).
M18 high – controller.rs ~811-812. No status report for lost_after() (5 s) closes the link. Grbl 1.1 sends no status during a homing seek, so a long homing cycle would be treated as link lost. gSender never disconnects on silence.
M19 high – controller.rs ~938-951 with ~811. After ALARM:1/2 Grbl 1.1 waits for reset and answers nothing; the silence timer then closes the link and drops the writer.
M20 high – controller.rs ~464, ~496-519; transport.rs:102. on_closed drops only the writer; the reader task keeps the read half of the serial port open (timeouts loop with continue), so the port is not released and reconnecting may fail.
M21 high – controller.rs:311, ~487, ~996. rx_limit is set from [OPT:] but not reset on a new Connect, so a later board without [OPT:] inherits a 1023-byte limit.
M22 high – service/toolchange.rs:115-123,202-210; service.rs ~2680-2687. Tool change and probing use st.modal, which is only refreshed by $G at connect, wcs_select and job end; stale modes are restored after M6 (units/WCS/spindle), and the WCS used for G10 L2 may be wrong. The parity_toolchange test job has no M3, so the spindle restart is unproven.
M23 high – controller.rs ~770-777; service.rs ~1348-1351, ~1918; ui job.rs:190-192; config.rs ("job_pause","Space"). Resume / cycle_start / Space resume a tool-change pause directly via ctl.resume(), bypassing tc_continue's "set Z first" check; cycle_start on a paused job also skips the resume automation code.
M24 high – service.rs ~947, ~1367-1369; safety.rs ~226-236; xsender-gcode parse.rs:54. A console line "~" (or a line with embedded realtime bytes) is classified Safe for agents, so an agent can cycle-start a held machine without approval; realtime characters inside G-code text are not stripped.
M25 high – apps/xsender/src/main.rs:213,286,294-297; rpc.rs:43-45. All CLI calls use Origin::Cli (treated as a person), so an agent with shell access gets no approval; `xsender call policy_set` disables approval without the terminal confirm of policy-off.
M26 high – service.rs ~983-987, ~1029, ~1072-1079. Approvals match only op+args; the loaded file/macro content can change after approval; approved requests do not expire.
M27 high – service.rs ~482-537 (op! table); safety.rs ~229-230. Agent-callable Safe ops (set_position, G10 lines, override, spindle off, macro_save, park_set, disconnect) change where/how an approved job cuts without approval.
M28 high – generators.rs:283; rpc.rs:117-118. Each RPC runs as its own task with no motion lock; multi-line relative (G91) sequences from one client can interleave with absolute moves from another.
M29 high – controller.rs:570. Manual lines are refused only in Running/Stopping; while Paused they are queued (behind job lines still in the planner) and modal changes (G91, M5) can affect the rest of the job.
M30 medium – service.rs ~1860-1876. Start-from-line: lifts to max(file top, safe_height) instead of file zmax + its own safe height; never restores motion mode (G0/G1/G2/G3) or the A axis position (gSender GrblHalController.js ~2339-2468).
M31 medium – generators.rs ~195-201; tests/sim_service.rs ~266. Outline moves to absolute work Z max(top,5) and ends at the first corner; gSender lifts relative 5 mm, returns to start XY and lowers again (Outline.worker.ts:51-80).
M32 medium – generators.rs ~307-336. XY/X/Y probing adds a 15 mm move-out and 5 mm drop and ends beside the wall; gSender's routines start beside the plate with no Z moves and XYZ ends with G0 X0Y0; final lift 5 vs 2 mm (lib/Probing.ts:254-283).
M33 medium – controller.rs ~1184-1185. M0/M1 rely on firmware; Grbl 1.1 ignores M1, so M1 never pauses. gSender intercepts M0/M1 (GrblHalController.js ~600-629).
M34 medium – service.rs ~1496-1499. Jog Stop always sends 0x85; gSender sends soft reset when the machine is not in Jog state (Jogging.ts:109-125), so xsender's Stop cannot stop a goto/park move.
M35 medium – service.rs ~1550-1552, ~1586, ~145-150; ui control.rs:192-216. A axis: go-to-zero A errors, typed A value unsupported, Zero all skips A.
M36 medium – xsender-gcode interp.rs:216-221. Time estimate uses distance/feed only (no acceleration or per-axis max rates); gSender uses them (lib/GCodeVirtualizer.ts).
M37 medium – config.rs:40. block_out_of_bounds defaults true; gSender only warns and that warning is off by default; no owner decision recorded in docs/parity.md.
M38 medium – docs/parity.md proofs and tests/hazards_doc.rs:34. Many parity/hazard proofs run only on a homed grblHAL sim in mm and G54, and hazards_doc only checks the test name exists; several rows (outline style, A go-to zero, probe connectivity, M1, start-from-line in G55, laser offset sign) are not proven by their tests.
M39 medium – service.rs ~821-825. Maintenance alert fires once when a task crosses due; gSender shows a dialog at every job end while due, with Reset Timers and an on/off setting.
M40 medium – ui stats.rs:182-225; config.rs:503-526. Maintenance tasks: single interval vs gSender start/end range; no edit of name/description, no reset-all, no confirmation; different default tasks; tasks keyed by name.
M41 medium – service.rs ~775-784. History only records kind "alarm"; errors (error:N with line) are never recorded, unlike gSender controllerSagas.tsx:439-458.
M42 medium – ui stats.rs:117,144-153. Job history: no search, sort or line count column; capped 200; times shown in UTC without a label.
M43 medium – apps/xsender-ui/src/keymap.rs:56-60. Bindable actions omit several gSender bindable actions (notifications, helper, rotary dialogs, run outline, park, corners, reset view, spindle/laser toggle, probe routine/diameter).
M44 medium – apps/xsender-ui/src/app/keys.rs:26-60. Recording a shortcut does not check for a key already bound to another action; gSender refuses (Keyboard/EditArea.jsx:113-148).
M45 medium – config.rs ~359-379; ui keys.rs:128-137. Job/machine keys differ from gSender (~ ! @ $ % *); Ctrl+X soft reset works in any state (gSender only Idle/Alarm); Space/Escape are bound to job pause/stop.
M46 medium – ui display.rs:96-108. Keep-awake only during a job, in the window process, not on Windows; gSender keeps display awake while open by default (powerSaving false).
M47 medium – docs/parity.md ~384-390; rpc.rs:23,58. Out-of-scope reason says daemon/CLI/MCP cover remote control, but the daemon only listens on a local Unix socket; no control from another device.
M48 medium – docs/gsender-inventory.md. Missing user-facing gSender features: [\xNN] realtime tokens in macros/G-code (src/server/lib/extract-realtime-commands.js), opening files from the OS with single-instance hand-off (src/main.js:83-127), corrupt settings file recovery, window position memory, visualizer visibility toggles, ignoring M0 in first 10 lines, grblHAL rotary A/Y settings swap, grblHAL laser settings $730/$741, live S update while spindle on, surfacing M3/M4 choice, squaring steps correction.
M49 medium – ui spindle.rs:59-60. "Laser on" sends M3 S without G1; in G0 mode grbl laser mode does not fire. gSender sends G1F1 M3 S (Spindle/index.tsx:558-567).
M50 medium – ui spindle.rs:26-135; service.rs ~1673-1767. Spindle, coolant, laser controls work in Hold/paused/Alarm; gSender allows only Idle without a job.
M51 medium – service.rs ~1747-1760. Laser range swap overwrites $30/$31 on every board; gSender on grblHAL uses $730/$731 and offset $741/$742.
M52 medium – service.rs ~2133-2140. Macros (and automation/tool-change code) are sent without the A→Y rewrite in Y-port rotary mode.
M53 medium – service/rotary.rs:75-81,404-446; config.rs:692. Rotary enabled flag and saved Y values are global, wiring re-decided per connection; switching boards can strand or overwrite saved $101/$111; config.toml parse failure falls back to defaults.
M54 medium – ui rotary.rs:132-154. Turning rotary mode on/off writes firmware settings and zeroes Y on one click / Ctrl+5 without a confirmation; gSender asks first (lib/rotary.tsx:109-250).
M55 medium – service/rotary.rs ~104,172,186-188. Rotary surfacing: no rehoming/unwind option, ramp at full feed (gSender 20%), mm only.
M56 medium – service/rotary.rs ~247,277. Track holes bore a straight 12 mm hole 15.24 deep; gSender cuts a stepped hole (Rotary/utils/mountingSetupMacros.ts:17-60,222-253).
M57 medium – generators.rs:17-24. Surfacing supports only lower-left start; gSender has 5 start positions, default back-left.
M58 medium – generators.rs:129-137. Surfacing plunges vertically at feed/2; gSender ramps in; area semantics differ; stepover cap 95 vs 80%.
M59 medium – docs/parity.md set-machine-profile row; profiles.rs:65-137. Row claims Shapeoko, X-Carve, Onefinity etc.; xsender has only Generic and TwoTrees profiles.
M60 medium – service.rs ~568-569, ~907-916. "Changed only" and "reset one" compare to the first-connect snapshot, not firmware defaults; no owner decision recorded.
M61 medium – controller.rs ~1202-1206. Startup queries $I $$ $# $G sent regardless of machine state; errors ignored so connect reports success without settings.
M62 medium – controller.rs ~956-959. An unexpected startup banner fails the job only if lines are in flight; a reset during a pause leaves the job Paused.
M63 medium – controller.rs ~872-907. EEPROM-writing lines ($x=, G10 L2/L20, G28.1, G30.1) are streamed with character counting; Grbl docs say not to.
M64 medium – controller.rs ~1026. A lost ok stalls a job forever with no watchdog; unmatched oks dropped silently.
M65 medium – controller.rs ~648-651. Stop outside a job sends hold, sleeps 300 ms inside the controller task, then resets, which can reset a moving machine; Jog state should use 0x85 only.
M66 medium – controller.rs ~1185. A status report still saying Hold just after resume re-pauses the job.
M67 medium – service.rs ~2746; controller.rs ~699-705. Check-mode runs keep the M6 tool-change handling, so they pause at tool changes; gSender comments M6 out in Check state.
M68 medium – controller.rs ~1180-1182; service.rs ~1328. Connecting to a machine already in alarm gives code 0, so unlock skips the reset needed for alarms 1/2/10.
M69 medium – controller.rs ~1139; service.rs. $13=1 (report inches) is ignored; positions are used as mm.
M70 medium – service.rs ~1278, ~807; controller.rs ~460-468; tests/sim_controller.rs:132. H4 connection-lost warning is cleared by reconnect (ZeroTracker reset) so it never shows; no hold/reset attempted on a silent link; the test only kills the simulator.
M71 medium – controller.rs ~816-825. Job stop judges Idle/Hold:0 from a status report that may predate the hold.
M72 medium – safety.rs:135. H1 zero-not-set warning only fires when the work offset is exactly 0; any G10 marks axes zeroed (service.rs ~1386).
M73 medium – service/rotary.rs:70-72, ~296-301; config.rs:660,701. Rotary Auto decides wiring from AXS or a status A value (not $103 as docs say) and the rewrite is applied at file load, not run; check_mode_run reloads raw lines.
M74 medium – service/rotary.rs:436-441; profiles.rs:47. Turning rotary mode on (A-axis board) writes the preset $103/$113 even when the preset resolution is marked estimated, overwriting the board value without confirmation; conflicts with hazard H24's text.
M75 low – service.rs ~2329-2340. Shortcut import accepts unknown actions/keys; missing `disabled` list clears user's disabled shortcuts.
M76 low – service.rs ~2316-2319. Printable shortcut list uses internal action ids, not labels.
M77 low – ui backend.rs:234-246. Sound cues: alarm sound on every error, probe sound per touch, job-done only on Completed; gSender differs.
M78 low – config.rs ~288-308. Default prefs differ from gSender (sounds on, ask on exit on, dark theme) without owner decision.
M79 low – ui display.rs:162. App scale 85-150%; gSender 50-200%.
M80 low – ui display.rs:37-48,136-145. Screen reader announcements simplified vs gSender AccessibilityAnnouncer.
M81 low – service.rs ~2552-2562. Machine summary lacks profile name and connection line.
M82 low – ui display.rs:51-80. Info helper is a fixed tip list; gSender shows event-triggered helper pop-ups; row has no note.
M83 low – apps/xsender/src/main.rs:156-162. --firmware saves the fallback permanently; gSender --controller is per run.
M84 low – ui notices.rs:10-16. Notification badge counts all notices, not unread errors.
M85 low – config.rs ~71-314. Defaults differ (precise jog feed 500 vs 1000, A steps, fallback grbl vs grblHAL, DRO decimals, safe height 5 vs 0, probe lift 5 vs 2); safe height 0 sends G53 Z0.
M86 low – service.rs ~1637-1650; ui control.rs:374. Override set resets to 100% then steps; slider 10-200 step 1; rapid 0 means 25%.
M87 low – service.rs ~831, ~2750. After check mode the WCS is restored only when revert_wcs_at_end is off.
M88 low – config.rs:106. One Z plate thickness shared by all plate types.
M89 low – service.rs ~1734. Laser test power is raw S, capped 10 s, leaves G1 F1 active.
M90 low – ui spindle.rs:81. Spindle speed not clamped to $31..$30; no live S update while running.
M91 low – controller.rs ~727; config.rs:278. Spindle dwell also after buttons and even when file has G4.
M92 low – service/rotary.rs ~417,329. Rotary zero writes P1 (G54) instead of the active offset.
M93 low – service/rotary.rs ~519,585. Rotary probe / centre finder leave machine in G21.
M94 low – service.rs ~2398-2413. XY squaring: no steps-per-mm correction; different thresholds.
M95 low – config.rs ~739. Tool change default Pause; gSender default Ignore.
M96 low – config.rs ~760. Code strategy with passthrough sends M6 on grblHAL; gSender comments it out.
M97 low – service/toolchange.rs ~201-210. Tool Z set via G10 L2 ignores G92 and non-G54..59 offsets.
M98 low – service/toolchange.rs ~112-131. 30 s wait for Idle result ignored; position could be recorded mid-move.
M99 low – ui macros.rs:65. Macros cannot run while a job is paused; gSender allows.
M100 low – controller.rs ~526-527. The newline sent at connect produces an ok that can be matched to $I.
M101 low – controller.rs ~996. rx limit uses rx-1 with no margin; gSender rx-8 after Bf check.
M102 low – controller.rs ~722. Grbl 1.1 per-line limit (~80 chars) not checked; spaces not stripped.
M103 low – controller.rs ~692-716, ~902. Some inserted lines skip the length check; an over-long line stalls the job.
M104 low – controller.rs ~833. An empty program never completes.
M105 low – protocol.rs ~150. Banner detection requires "Grbl " at line start.
M106 low – controller.rs ~800-803. Automatic soft reset at connect after 2.5 s silence can abort a homing machine.
M107 low – controller.rs ~1104; protocol.rs ~65. G59.1-G59.3 fall back to G54; single-value TLO rejected.
M108 low – controller.rs ~46,700. Passthrough/PauseAndSend tool-change modes send M6 that Grbl 1.1 rejects.
M109 low – transport.rs:16. Docs suggest /dev/tty.* on macOS instead of /dev/cu.*.
M110 low – service.rs ~1416. Jog clamp uses last reported position; queued jogs can overshoot.
M111 low – service.rs ~2214-2220. settings_set_many continues after a rejected value (half-applied set via CLI/MCP).
M112 low – service.rs ~1188. File analysis assumes G21/G90; nothing sets them before a run.
M113 low – safety.rs ~105-107. Preflight uses the current WCO even if the file switches to G55.
M114 low – safety.rs ~227-231. Agent console classification misses M6 (grblHAL), G65, M62-M65, M2/M30.
M115 low – apps/xsender/src/mcp.rs:48. approval_id not exposed for console_send in the MCP schema.
M116 low – service/toolchange.rs ~170; service.rs ~2705. Probe result not cleared before G38; old result can be reused.
M117 low – profiles.rs:102. Ultra profile writes $122=500 and travel equal to published work area.
M118 low – service.rs ~1901-1902. Pause with a pause code uses a soft pause; machine keeps cutting buffered lines until drained (up to 120 s).
