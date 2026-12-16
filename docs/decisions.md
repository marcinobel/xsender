# Owner decisions

Decisions the owner made that the code alone does not show. Newest first.
Agents read this before changing scope, defaults or the way of working.

| Date | Decision |
|---|---|
| 2026-12-16 | The position mark does not yet hold console lines, macros, XY probing, rotary find-center, the window's tool-change helper steps or `toolchange_continue`: they are listed as "not held" in H70 and H81 and decided later (`docs/core-followups.md`). |
| 2026-12-16 | The first page of the Machine tab (was Info) is named "Overview", so the tab and its page do not share the name "Machine" (plan D6; lead's call, commit 6de937f). Settings keeps its grouped side list instead of the segmented sub-navigation: ten pages do not fit one row (plan E5). |
| 2026-12-16 | After an alarm that may lose position, the window locks every sideways move until a full homing or "I checked – run anyway": Run, Go to X0/Y0/XY0, the typed Go to panel with X or Y, the Go to keys, Park, the corners, Outline and "Measure tool length now"; the same rule holds in the agent Allow box. Z moves, jogging and homing stay open as the way out. Go to XY0 itself does not need homing switches; Park, the corners and the tool sensor (machine positions) do. |
| 2026-12-16 | Shop floor jog step buttons stay 48 wide (72 tall): at 72 wide the jog pad leaves the machine card while a job runs (plan E2). |
| 2026-12-16 | The fit-check block's "Go to start" uses the existing Go to XY0 (lift to safe height, then work X0 Y0, same gate); "Move work zero" only scrolls to Set 0. No new kind of motion (`docs/ui-plan-2026-12-16.md` C3). |
| 2026-12-16 | A fixed tool-length sensor takes the same "Before probing" circuit-test step as a touch plate, worded "press the sensor by hand"; "Measure tool length now" in Settings › Tool change gets the step too (plan A1). |
| 2026-12-16 | When the room for a calibration move cannot be checked (not homed since xsender linked up – the TTC450 sends no homed flag, so only a `$H` that xsender sent counts – or travel unknown), the move runs and the page says the room was not checked (plan D2). |
| 2026-12-16 | IBM Plex Mono SemiBold (OFL 1.1, same family as the bundled fonts) is added for the position digits (plan E1). |
| 2026-12-16 | After an alarm that may lose position (1, 2, 3, 6–11), the window marks the position as not trusted until a homing: Run is off with "Home first", and the banner offers "Home now" and "I checked – run anyway". Window only; the daemon does not change (`docs/ui-plan-2026-12-16.md` A6). |
| 2026-12-16 | "Reset preferences" (`config_reset`, also on the command line; agents (MCP) cannot call it) keeps machine setup – probe plate, tool change, rotary, machine profile, park, safe height, spindle and laser ranges, saved commands – and resets only look, notifications and keyboard. It saves an export first (plan A3). |
| 2026-12-16 | Idle is shown neutral (grey pill and rail). Green stays for Run and "Job finished" (plan E9; ISA-101: colour only where it means something). |
| 2026-12-16 | Position numbers show no leading zeros ("50.000", not "050.000") (plan E1). |
| 2026-12-13 | `.mcp.json` is committed to the repository, although it holds paths into the owner's home folder. |
| 2026-12-13 | Narrows the row below: a job in relative moves (G91) is not probed while it waits, because it would go on from wherever the probe leaves the tool. [Issue #8](https://github.com/marcinobel/xsender/issues/8) plans to convert G91 programs to G90 at load; then it is allowed. |
| 2026-12-13 | A probe may run in any pause of a job, also an M0 tool change. xsender asks the router for the modes of the job first and puts them back after the probe (feed mode and feed, mm, distance mode, G0 or G1), so the job goes on as before. While a job waits only Z may be probed (`docs/hazards.md` H38). |
| 2026-12-13 | Metric only: inch support is removed and will not come back. xsender shows and sends millimetres only. It refuses programs and commands in inches (G20) and does not move a machine that reports in inches (`$13=1`). If xsender ever shows a temperature, it is in Celsius only. |
| 2026-12-13 | Go-to refuses to move sideways when the machine is not homed (it does not only warn). A board can forget its homing when the travel settings change, so home again after that. A machine without homing (`$22=0`) lifts to the safe height first instead (`docs/hazards.md` H4). |
| 2026-12-12 | After a review the reviewer checks the fixes, and checks again until no serious finding is left (`SDLC.md`, Reviews). |
| 2026-12-12 | Reviews are part of every change, and their types depend on what the change touches (`SDLC.md`, Reviews). In this project that goes ahead of any general rule that says to review only when asked. |
| 2026-12-12 | Project knowledge lives in the repository, mostly in `docs/`, never in an agent's private memory. |
| 2026-12-12 | Test-driven development is the standard way of working: tests are specified and written first, shown failing for the right reason, then the code is written. Tests are never weakened to pass. The rules are in `SDLC.md`, in the project root, named first in `CLAUDE.md`. |
| 2026-12-12 | New xsender-only feature: agents generate cut-out jobs (rectangle, circle) through MCP – issue #3. |
| 2026-12-08 | The three Sienci-track rotary tools are in scope: Y alignment, track mounting holes, rotary surfacing. |
| 2026-12-08 | Full TwoTrees machine support is in scope: profiles, rotary wiring and firmware habits (see `docs/twotrees.md`). |
| 2026-12-08 | Full rotary support is in scope, including the rotary on the Y port of 3-axis grbl boards. The owner's machine is a TTC450 Ultra with the TwoTrees rotary; keep small grbl hobby machines in mind when choosing defaults. |
