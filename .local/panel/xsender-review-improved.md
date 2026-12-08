# xsender vs gSender – expert panel review and improvement plan

Date: 2026-12-09. Target: the whole repository at `c4aaefa`, compared with gSender v1.6.6 (`.refs/gsender`, commit 19b19e3).

## Bottom line

On the simulator, xsender does what its tests check. Measured against gSender's code, though, about 30 rows marked done in `docs/parity.md` behave differently. A larger group of problems would only show up on a real Grbl 1.1 board such as the TwoTrees TTC450 Ultra:

- **Classic grbl never counts as homed.** Most crash guards switch off as a result.
- **Silence is treated as a lost link.** Homing (and probably limit alarms) make the board go quiet, and xsender drops the connection.
- **The serial port is never released.** Reconnecting may fail.
- **Units are not forced.** If the controller is in inch mode, moves are 25.4 times off.

Agents also have several ways around the approval rule. **Do not connect xsender to the real machine until work packages 1, 2 and 4 are done and pass the Grbl 1.1 test matrix (WP10).**

## Panel and method

| Role | Scope | Raw findings |
|---|---|---|
| Parity auditor A | `docs/parity.md` sections 1–9 | 25 |
| Parity auditor B | Sections 10–20 | 30 |
| Parity auditor C | Sections 21–29, plus gaps in the inventory | 25 |
| Grbl/grblHAL link engineer | `controller.rs`, protocol, streaming | 29 |
| Failure analyst | Real-machine failure paths, H1–H25 | 33 |

- **Merging:** the 142 raw findings came down to 118 (M1–M118) after duplicates were merged. The full list with locations is in `.local/panel/findings.md`.
- **Quote check:** 49 quotes were spot-checked against the code. All 49 exist; one had the wrong file (M3 is in `safety.rs:108`).
- **Independent check:** 15 `finding-verifier` batches ruled on every finding.

**Counts:** 118 found · **106 confirmed** · 5 not proven · 7 rejected · 0 not checked.

## Owner decisions taken (2026-12-09)

| # | Decision | Effect |
|---|---|---|
| OD1 | Reopen parity rows that the review proved not done | See "Parity rows to reopen" below |
| OD2 | Default shortcuts copy gSender exactly | M10, M45: `~ ! @ $ % *` for job and machine keys; Shift+Q/W/E/R/Y for zero; Shift+A/S/D/F/T for go-to-zero; Space and Escape no longer control jobs |
| OD3 | Keep xsender's stricter safety defaults and record them as owner decisions | `block_out_of_bounds` on, plus the travel clamp on jogs. The calculation bugs under them (M1–M3) are fixed. gSender's pin-based "prevent jogging past a triggered limit" is added as its own feature (M9) |
| OD4 | Reword the remote-control reason: local and SSH only | M47: phone and web control stay out of scope |

## Improved plan – work packages in order

Each step names the findings it fixes. "Test" is the proof that must fail before the fix and pass after it.

### WP1 – Real Grbl 1.1 link (before any real-machine use)

1. Do not close the link on silence alone (M18; M19 not proven). Show the machine as "not answering" and keep the writer open. Pause the silence timer while `$H` waits and in critical-alarm mode (`[MSG:Reset to continue]`). Close only on a read error, a write error or end of stream.
2. Release the serial port on every close: stop the reader task and wait for it to end (M20).
3. One `reset_link_state()` on every connect and every startup banner. It resets:
   - `rx_limit` to 127 (M21);
   - `homed`, `modal` and offsets;
   - the job: it fails a job that was paused when the controller restarted (M62).
4. Send the startup queries only in Idle, Check or a non-locking Alarm. Retry any that failed (M61).
5. Read the alarm code at connect: from the `Alarm:n` sub-state, or from 0x87 on grblHAL (M68).
6. Handle `$13=1`: convert positions to mm, or refuse to connect (M69).
7. On Grbl, send lines that write EEPROM as barriers: wait until nothing is in flight, send the line alone, and wait for its `ok` (M63).
8. Lost-ok watchdog: if the machine is Idle with lines in flight and `Bf:` shows the buffer free for 2 s, pause and report it. Log every `ok` that matches no sent line (M64).
9. After a resume, ignore any "Hold" report older than the resume (M66).
10. Buffer handling:
    - keep an 8-byte margin, like gSender (M101);
    - check Grbl's 80-character line limit in the pre-run check (M102);
    - check the length of every queued line, including the preamble and tool-change code (M103);
    - mark an empty program Completed (M104).
11. Startup banner detection accepts any firmware word followed by a version, like gSender's regex (M105).
12. Accept G59.1–G59.3 and Grbl's single-value TLO (M107).
- Test: extend `tests/common/fake_grbl.rs` (`Kind::Grbl11` exists). It must be silent while homing, silent after a critical alarm, have a 128-byte buffer and no `H:` field, plus a serial reconnect test.

### WP2 – Homing, travel and units

1. On grbl, set `homed` when `$H` returns `ok`. Clear it on alarms 1/3/6–10, on an unexpected banner and on connect. Add a "homed unknown" state that blocks agent motion (M1).
2. Use positive travel only when the grblHAL `$22` bit 3 origin flag is set. Otherwise use `-travel..0` for every axis (M2).
3. With `$22=0`, return no limits at all: no jog clamp and no travel block (M3). This keeps OD3 honest.
4. Force G21 in every generated motion and G10 line, or wrap the sequence as G21 then the previous units. This covers lift, go-to, park, set-position, laser offset, probing and outline. Restore the units and distance mode afterwards (M4, M93).
5. Park and corners follow gSender (M7):
   - only when homed;
   - lift to `G53 Z-1` or `-$27`;
   - keep a pull-off margin;
   - `safe_height` does not apply.
6. Treat `safe_height` 0 as "no lift" (M85).
7. Warn H1 "zero not set" whenever the zero was not set since homing, whatever its value. Mark an axis zeroed only for G10 L20 P0 or L2 P(active) (M72).
8. Clamp jogs against the commanded end position, or refuse a new jog while in Jog state (M110).
9. Before line 1 of a file with no units or mode header, send `G21 G90 G17 G94`. Otherwise block when `$G` differs (M112). The pre-run check uses the offsets the file selects (M113).
- Test: a matrix with grbl 1.1 and grblHAL × homed and not homed × `$23` patterns × G20 and G21. Assert machine positions in mm.

### WP3 – Job control, pause, resume, tool change

1. Use one "continue the paused job" path. `job_resume`, `cycle_start`, Space and Ctrl+8 on a tool-change pause go through `tc_continue`. Cycle start runs the resume code (M23).
2. While paused, allow only jogs, only when Idle, and only with no job lines in the controller. Refuse modal and spindle changes (M29). Record the paused position and modes, and return to them on resume.
3. Read `$G` fresh at `tc_begin`, probing and job start; never restore cached modes. Use `G10 L20 P0` for the active offset (M22, M97). Fail the tool change if Idle does not come within 30 s (M98). Clear the old probe result before every `G38` (M116).
4. Start from line (M5, M30):
   - keep the active offset when the file names none;
   - lift to the file's top Z plus its own safe height;
   - restore the motion mode last;
   - restore A.
5. Outline (M31): lift relative to the current Z, return to the start XY, then lower again. Add Rapidless Square; the default is Detailed, and the choice is saved (M8).
6. Catch M0 and M1 in the streamer: `G4 P0`, then pause with a dialog. Ignore M0 in the first 10 lines, as gSender does (M33).
7. Jog Stop: send 0x85 in Jog state, otherwise soft reset, as gSender does (M34). Stopping a manual move waits for Hold:0, like a job stop, and does not sleep inside the controller task (M65). A stop decision needs a status report newer than the hold (M71).
8. Check mode:
   - comment out M6 (M67);
   - always restore the work offset afterwards (M87);
   - use the A→Y rewritten lines after a check-mode run (M73).
9. The Code tool-change strategy comments out M6 even when passthrough is on (M96).

### WP4 – Agent safety model

1. Console lines: refuse `!`, `~`, `?`, 0x18 and bytes of 0x80 and above for every caller; real-time actions have their own operations. Strip real-time characters from file lines outside comments (M24).
2. CLI calls count as agent calls unless a person confirms on the terminal. `policy_set`, `config_set` and `config_import` from the CLI need the terminal confirm (M25).
3. Tie each approval to a fingerprint of: the operation, its arguments, the file revision and content, the macro text, the active offset, the position and the policy. Any change cancels it. Approved requests expire after 60 s. The request shows the G-code that will run (M26).
4. Agents need approval to (M27):
   - change work offsets (`set_position`, G10);
   - change overrides during a job;
   - save a macro, MDI command or park position;
   - disconnect or switch the spindle off during a job.
5. Add a motion lease in the core: one sequence owns the machine. Hold and stop are exempt (M28).
6. Console classification uses a list of allowed lines. M6, G65 and M62–M65 need approval (M114). Show `approval_id` in the MCP schema for console_send (M115).
7. H4: keep the connection-lost flag per machine until the next `$H`. On a silent link, try `!` and then 0x18 before closing. The test makes the link go silent mid-job, not only close (M70).

### WP5 – Spindle and laser

1. Laser offset (M15, M16, M51):
   - the sign follows gSender: `wpos + offset` going into laser mode;
   - apply it only when the mode actually changes;
   - on grblHAL, use `$730/$731` and `$770/$771`, falling back to `$741/$742`, and leave `$30/$31` alone.
2. Laser on sends `G1 F1 M3 S…` (M49). Laser test: power as % of `$30`, restore the motion mode afterwards; record the 10 s cap (M89).
3. Spindle and laser shortcuts follow the mode (CW = laser on, CCW = test fire) and work only in Idle (M17). Buttons are enabled only in Idle with no job (M50).
4. Clamp the speed box to `$31..$30`, and send a live S update while the spindle runs (M90). The spindle dwell skips the delay when the file already has a G4 (M91).

### WP6 – Rotary (owner's TTC450 Ultra)

1. Never write an estimated `$103/$113` without a confirm that shows the old and new values (M74). Auto wiring uses AXS, then `$103`, then a status value for A. Rewrite at run time, not at load (M73).
2. Store rotary state and saved Y settings per machine. On connect, compare `$101/$111` with the saved state and block on a mismatch. A config file that fails to parse is an error, not a silent fall back to defaults (M53).
3. Y-port toggle (M14):
   - write the settings first;
   - wait with `G4 P0`;
   - re-sync with `G53 G0 Y<mpos>`;
   - then zero Y.
4. Ask for a confirm before turning rotary mode on, listing every write and a wiring reminder (M54).
5. Every non-job line goes through one function that applies A→Y in Y-port mode (M52). The A axis works in go-to, go-to-zero, set-position and zero-all. The goto_zero_a key uses the core path with a safe lift (M13, M35).
6. Rotary surfacing: add a rehoming/unwind option, ramp at 20% feed, and accept inch input (M55). Track holes cut the stepped profile from `mountingSetupMacros.ts` (M56).

### WP7 – Keys and window

1. Copy gSender's default key map (OD2) and generate the test from gSender's `keys:` values (M10, M45). Reset, unlock and home from the keyboard only in Idle or Alarm.
2. Refuse a key that is already bound, and say which action owns it (M44). Add the missing bindable actions (M43). Check shortcut imports and keep the `disabled` list (M75). The printable list uses action labels (M76).
3. Fetch the Statistics page only when connected, and cache errors so they are not re-requested every frame (M12).
4. Smaller items:
   - sound cues follow gSender's triggers (M77);
   - app scale 50–200% (M79);
   - two screen-reader channels, each with its own switch (M80);
   - helper pop-ups triggered by events, or a note on the row (M82);
   - the badge counts unread errors (M84);
   - keep-awake while a job runs, held in the daemon (M46).

### WP8 – Probing and generators

1. Keep Start probing disabled until the circuit check passes, with a setting that is on by default (M6).
2. Match XY/X/Y probing's start and end positions, or record it as an owner decision (M32).
3. Time estimate: model acceleration and maximum rates. Extend `gsender_oracle.rs` to compare estimated seconds within a tolerance (M36).
4. Surfacing:
   - add back-left (the gSender default), back-right and front-right starts (rejected M57 noted the narrower gap);
   - ramp in;
   - stepover cap 80%;
   - document what width and length mean (M58).
5. Squaring: add the steps-per-mm correction (M94).

### WP9 – History, settings and profiles

1. Use separate grbl and grblHAL alarm and error tables from gSender's `constants.js`, and prefer the firmware's own text (M11).
2. History:
   - record errors (M41);
   - job history uses local time, search, sort and a line-count column (M42).
3. Maintenance:
   - start/end range;
   - edit name and description, reset all, confirm on Done;
   - tasks keyed by id;
   - gSender's default tasks;
   - an alert at every job end while due, with an on/off setting (M39, M40).
4. Settings:
   - "changed" and "reset" use firmware defaults where known, or record the snapshot design as an owner decision (M60);
   - `settings_set_many` checks all values first and rolls back on error (M111);
   - the override slider is 20–200 in steps of 10, steps from the current value, and 0 means reset (M86).
5. Machine summary adds the profile name and the connection line (M81). `--firmware` applies to one run only (M83).
6. Add the non-Sienci size profiles (Shapeoko, X-Carve, Onefinity and others), and mark the Sienci ones out of scope (M59).

### WP10 – Docs and proof

1. Reopen the rows listed below (OD1). Mark each done again only with a test that fails on the old behaviour.
2. Proof quality (M38):
   - every simulator proof for motion runs on grbl 1.1 and grblHAL, in G20 and G21, in G54 and G55, homed and not homed;
   - `hazards_doc.rs` gets a mutation check: remove each guard and expect its named test to fail, at least for H1–H6, H12, H18 and H19.
3. Add inventory rows (M48):
   - `[\xNN]` real-time tokens;
   - opening files from the operating system with single-instance hand-off;
   - recovery from a corrupt settings file;
   - window position;
   - visualizer visibility toggles;
   - M0 ignored in the first 10 lines;
   - grblHAL laser settings;
   - live S update;
   - surfacing M3/M4;
   - squaring correction;
   - grblHAL rotary A/Y settings swap (check against `rot-settings` first).

   Correct the evidence paths for `help-alarm-error-text` and `kb-print`.
4. Record the owner decisions in `docs/parity.md`:
   - OD3: blocking out-of-bounds jobs and the travel clamp;
   - OD4: the remote reason;
   - the defaults that intentionally differ (see the open decisions).
5. Fix the docs:
   - `config.rs:660` and `docs/hazards.md` H23 should not claim a `$103` check until WP6.1 adds it;
   - the macOS port examples should use `/dev/cu.*` (M109).
6. Add docs/hazards rows for the new guards in WP1–WP4, each with its test.

## Parity rows to reopen (OD1)

| Row | Findings |
|---|---|
| jog-stop-button | M34 |
| jog-prevent-past-limits | M9 (gSender's pin-based block is missing) |
| zero-goto-axis-zero | M13, M35 |
| probe-connection-test | M6 |
| file-time-estimate | M36 |
| job-start-from-line | M5, M30 |
| job-outline | M31 |
| job-outline-style | M8 |
| job-m0-m1-pause | M33 |
| spindle-cw-ccw-stop | M17 |
| laser-mode-toggle | M16, M51 |
| laser-power | M49 |
| laser-offset | M15 |
| set-modified-filter | M60 |
| set-eeprom-reset-one | M60 |
| set-machine-profile | M59 |
| gen-surfacing | M58 |
| gen-surfacing-pattern | M57 (narrower gap: 3 start corners missing) |
| rot-mode-toggle | M14, M54 |
| rot-y-to-a-translation | M52 |
| rot-mounting-setup | M56 |
| rot-surfacing | M55 |
| kb-edit-shortcut | M44 |
| kb-default-bindings | M10 |
| kb-ui-shortcuts | M43 |
| stats-job-history | M42 |
| stats-alarm-history | M41 |
| stats-maintenance | M40 |
| stats-maintenance-alert | M39 |
| help-alarm-error-text | M11 |
| help-info-helper | M82 |

That is 31 rows. After reopening, parity would be about 217 done / 31 open / 50 out of scope.

## Findings table

Severity is the reviewer's, adjusted where the checker gave a reason. "Planned" means the finding is in the work package named.

| ID | Sev | Short claim | Ruling | Action |
|---|---|---|---|---|
| M1 | high | grbl never marked homed; guards off | confirmed | Planned WP2.1 |
| M2 | high | Travel direction wrong without origin flag | confirmed | WP2.2 |
| M3 | high | Limits applied with homing off | confirmed | WP2.3 |
| M4 | high | Motion and G10 lines don't force G21 | confirmed | WP2.4 |
| M5 | high | Start from line forces G54 | confirmed | WP3.4 |
| M6 | high | Probe start not gated by the circuit check | confirmed | WP8.1 |
| M7 | high | Park and corner differ from gSender | confirmed | WP2.5 |
| M8 | high | Rapidless Square missing; row done | confirmed | WP3.5 + reopen |
| M9 | high | Jog limit is a different feature | confirmed | WP2 + OD3 + reopen |
| M10 | high | Default keys shifted | confirmed | WP7.1 (OD2) |
| M11 | high | grblHAL alarm and error texts wrong | confirmed | WP9.1 |
| M12 | high | Statistics page floods notifications | confirmed | WP7.3 |
| M13 | high | goto_zero_a key: raw move, no lift | confirmed | WP6.5 |
| M14 | high | Y-port toggle: no Y re-sync | confirmed | WP6.3 |
| M15 | high | Laser offset sign inverted | confirmed | WP5.1 |
| M16 | high | Laser offset applied twice | confirmed | WP5.1 |
| M17 | high | Spindle keys ignore laser mode and Idle | confirmed | WP5.3 |
| M18 | high | Link lost while homing on grbl | confirmed | WP1.1 |
| M19 | high | Link lost after a critical alarm | not proven | WP1.1 (cheap to cover); settle on hardware |
| M20 | high | Serial port not released | confirmed | WP1.2 |
| M21 | med (was high) | rx_limit carries over to the next connection | confirmed | WP1.3 |
| M22 | high | Stale modes used at tool change and probing | confirmed | WP3.3 |
| M23 | high | Resume skips the tool-change guard | confirmed | WP3.1 |
| M24 | high | `~` bypasses approval | confirmed | WP4.1 |
| M25 | high | CLI counts as a person; policy_set open | confirmed | WP4.2 |
| M26 | high | Approval not tied to content; never expires | confirmed | WP4.3 |
| M27 | high | Safe ops change how an approved job cuts | confirmed | WP4.4 |
| M28 | high | No motion lock between clients | confirmed | WP4.5 |
| M29 | high | Manual lines accepted while paused | confirmed | WP3.2 |
| M30 | med | Start from line: lift, motion mode, A | confirmed | WP3.4 |
| M31 | med | Outline: absolute Z, ends at a corner | confirmed | WP3.5 |
| M32 | med | XY probing start and end positions | confirmed | WP8.2 |
| M33 | med | M1 never pauses | confirmed | WP3.6 |
| M34 | med | Jog Stop can't stop go-to or park | confirmed | WP3.7 |
| M35 | med | A axis missing in go-to and zero | confirmed | WP6.5 |
| M36 | med | Time estimate ignores acceleration | confirmed | WP8.3 |
| M37 | med | Out-of-bounds blocked by default | rejected (stated design, H2) | Recorded as OD3 |
| M38 | med | Proofs too weak; hazards_doc checks names only | confirmed | WP10.2 |
| M39 | med | Maintenance alert fires only once | confirmed | WP9.3 |
| M40 | med | Maintenance tasks simplified | confirmed | WP9.3 |
| M41 | med | Errors never recorded in history | confirmed | WP9.2 |
| M42 | med | Job history thin, times in UTC | confirmed | WP9.2 |
| M43 | med | Bindable actions missing | confirmed | WP7.2 |
| M44 | med | Key clashes not refused | confirmed | WP7.2 |
| M45 | med | Job keys differ; Ctrl+X reset in any state | confirmed | WP7.1 (OD2) |
| M46 | med | Keep-awake narrower than gSender | confirmed | WP7.4 |
| M47 | med | Remote reason wrong | not proven (SSH works) | OD4 reword, WP10.4 |
| M48 | med | Inventory misses features | confirmed | WP10.3 |
| M49 | med | Laser on without G1 | confirmed | WP5.2 |
| M50 | med | Spindle and laser usable in Hold or Pause | confirmed (Alarm part overstated) | WP5.3 |
| M51 | med | grblHAL laser settings ignored | confirmed | WP5.1 |
| M52 | med | Macros not rewritten A→Y | confirmed | WP6.5 |
| M53 | med | Rotary state global, can be stranded | confirmed | WP6.2 |
| M54 | med | No confirm before rotary mode goes on | confirmed (on only) | WP6.4 |
| M55 | med | Rotary surfacing: rehoming, ramp | confirmed | WP6.6 |
| M56 | med | Track hole is not stepped | confirmed | WP6.6 |
| M57 | med | Surfacing only lower-left | rejected (Center exists) | Narrower gap kept in WP8.4 |
| M58 | med | Surfacing plunge, area, stepover | confirmed | WP8.4 |
| M59 | med | Profile row claims other brands | confirmed | WP9.6 |
| M60 | med | "Changed" compares to a snapshot | confirmed | WP9.4 |
| M61 | med | Startup queries in any state | confirmed | WP1.4 |
| M62 | med | Reset during a pause not noticed | confirmed | WP1.3 |
| M63 | med | EEPROM lines streamed | confirmed | WP1.7 |
| M64 | med | Lost ok stalls the job | confirmed | WP1.8 |
| M65 | med | Manual stop resets after 300 ms | confirmed | WP3.7 |
| M66 | low (was med) | Stale Hold re-pauses after resume | confirmed | WP1.9 |
| M67 | med | Check mode stops at M6 | confirmed | WP3.8 |
| M68 | med | Alarm code unknown at connect | confirmed | WP1.5 |
| M69 | med | `$13=1` ignored | confirmed | WP1.6 |
| M70 | med | H4 warning never shows | confirmed | WP4.7 |
| M71 | low (was med) | Stop uses a stale status report | confirmed | WP3.7 |
| M72 | med | H1 warns only when the offset is 0 | confirmed | WP2.7 |
| M73 | med | Rotary Auto: no `$103` check; rewrite at load | confirmed | WP6.1, WP3.8 |
| M74 | med | Estimated `$103` written without a confirm | confirmed | WP6.1 |
| M75 | low | Shortcut import not checked | confirmed | WP7.2 |
| M76 | low | Printable list uses internal ids | confirmed | WP7.2 |
| M77 | low | Sound cue triggers differ | confirmed | WP7.4 |
| M78 | low | Default prefs differ (sounds, ask on exit) | confirmed (theme part wrong) | Open decision D1 |
| M79 | low | App scale range | confirmed | WP7.4 |
| M80 | low | Screen-reader announcements | confirmed | WP7.4 |
| M81 | low | Machine summary rows missing | confirmed | WP9.5 |
| M82 | low | Info helper reinterpreted | confirmed | WP7.4 + reopen |
| M83 | low | `--firmware` saved permanently | confirmed | WP9.5 |
| M84 | low | Badge counts all notices | confirmed | WP7.4 |
| M85 | low | Defaults differ; safe height 0 sends `G53 Z0` | confirmed | WP2.6 + open decision D1 |
| M86 | low | Override steps through 100% | confirmed | WP9.4 |
| M87 | low | Offset not restored after check mode | confirmed | WP3.8 |
| M88 | low | One plate thickness for all plates | rejected (3D probe has its own) | Declined; Standard and Z plate still share one value – optional |
| M89 | low | Laser test power and cap | confirmed | WP5.2 |
| M90 | low | Speed clamp, live S | confirmed | WP5.4 |
| M91 | low | Spindle dwell differences | confirmed | WP5.4 |
| M92 | low | Rotary zero writes G54 | rejected (gSender does the same) | Declined |
| M93 | low | Rotary probe leaves G21 | confirmed | WP2.4 |
| M94 | low | Squaring has no steps correction | confirmed | WP8.5 |
| M95 | low | Tool change default Pause vs Ignore | confirmed | Open decision D1 |
| M96 | low | Code strategy sends M6 | confirmed | WP3.9 |
| M97 | low | G10 L2 ignores G92 and G59.x | confirmed | WP3.3 |
| M98 | low | Tool change 30 s timeout ignored | confirmed | WP3.3 |
| M99 | low | Macros blocked while paused | rejected (matches gSender) | Declined |
| M100 | low | Connect newline `ok` mis-matched | not proven | Settle on hardware (D2) |
| M101 | low | No buffer margin | confirmed | WP1.10 |
| M102 | low | 80-character line limit | confirmed | WP1.10 |
| M103 | low | Over-long queued line stalls the job | confirmed | WP1.10 |
| M104 | low | Empty program never completes | confirmed | WP1.10 |
| M105 | low | Banner needs a "Grbl" prefix | confirmed | WP1.11 |
| M106 | low | Connect auto-reset can abort homing | not proven | Settle on hardware (D2) |
| M107 | low | G59.x and TLO parsing | confirmed | WP1.12 |
| M108 | low | M6 passthrough on grbl 1.1 | rejected (opt-in, matches gSender) | Declined |
| M109 | low | macOS port example `tty.*` | confirmed | WP10.5 |
| M110 | low | Jog clamp uses an old position | confirmed | WP2.8 |
| M111 | low | Settings can be half-applied | confirmed | WP9.4 |
| M112 | low | Run assumes G21/G90 | confirmed | WP2.9 |
| M113 | low | Pre-run check ignores a G55 switch | confirmed | WP2.9 |
| M114 | low | Console classification gaps | confirmed | WP4.6 |
| M115 | low | No `approval_id` in the console_send schema | confirmed | WP4.6 |
| M116 | low | Stale probe result reused | confirmed | WP3.3 |
| M117 | low | Ultra profile `$122` and travel values | not proven | Settle with the Ultra's `$$` dump (D2) |
| M118 | low | Pause with a pause code keeps cutting | rejected (matches gSender) | Declined |

### Rejected findings (you can overrule)

- **M37:** blocking is written up as hazard H2. Overruled into OD3 anyway: the decision is now recorded.
- **M57:** a Center start exists. The narrower gap (3 corners missing, different default) stays in WP8.4.
- **M88:** the 3D probe has its own value. The Standard plate and Z plate do share one thickness, unlike gSender.
- **M92:** gSender also writes `G10 L20 P1 Y0`.
- **M99:** macro gating matches gSender (Idle, or a tool-change pause with the machine Idle).
- **M108:** M6 passthrough is opt-in and off by default, like gSender.
- **M118:** the soft pause with a pause code matches gSender (`GrblController.js:1882`).

## Open decisions

| # | Decision | Recommended |
|---|---|---|
| D1 | Defaults that differ from gSender without a recorded decision: sounds on, ask on exit, precise jog feed 500, A jog steps, fallback firmware grbl, DRO decimals 3, safe height 5, probe lift 5, tool change Pause | Match gSender. Keep "tool change Pause" as an owner decision, because it is safer than Ignore |
| D2 | Hardware facts only the real machine can settle: M19 (silence after an alarm), M100, M106, M117, the Ultra's `$23` and `$103`, and the 35.556 steps/° | After WP1, WP2 and WP4 pass on the Grbl 1.1 emulator, read `$$`, `$I` and a homing trace from the Ultra with you present. The Ultra is read only, with no motion until you approve it |

## Not covered by the review

The visualizer rows (section 7) were spot-checked only. A list of other rows not checked is in each auditor's report. Nothing was run on hardware.
