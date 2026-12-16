# TwoTrees machines

xsender has machine profiles for TwoTrees CNC routers. Choose one in
Settings > Machine, or with `machine_profile_set` (CLI and MCP). xsender also
suggests a profile: first from the machine name the board reports in `$I`
(the Ultra says `[MSG:mechine:LKS_TTC-450Ultra]`), else when the firmware
travel ($130–$132) matches one.

| Profile | Work area (mm) | Controller | Rotary wiring |
|---|---|---|---|
| TTC450 | 450 × 450 × 80 | MKS DLC32, Grbl_ESP32, CH340 115200 | Auto (4-pin port) |
| TTC450 Pro | 450 × 450 × 80 | MKS DLC32, Grbl_ESP32; soft limits on | Auto (4-pin front port) |
| TTC450 Ultra | 465 × 465 × 100 | TwoTrees board (firmware 1.0.41, Grbl 1.1h), CH340 115200; X/Y 3000, Z 800 mm/min, 500 mm/s² | A axis (rear socket) |
| TTC6050 | 600 × 500 × 100 | TWO TREES CNC KIT V1.3 (DRV8825 X Y Z A) | A axis (rear port) |
| TTC3018 | 300 × 180 × 40 | 3-axis grbl | Y port |

## What a profile does

- Sets the rotary preset: wiring, steps per degree, maximum speed.
- With "Write these firmware values" (or `apply_settings: true`) it writes
  only values that are published or come from a stock settings dump. The old
  values come back in the reply (`before`), so you can put them back.
- It never writes steps per mm for the Ultra or the 6050: TwoTrees does not
  publish them. Calibrate them with Tools > Calibrate. (A real Ultra ships with
  $100=533.33, $101=533, $102=800.)
- On a board with its own A axis, the board's $103 and $113 win: xsender shows
  them, takes them over when you turn rotary mode on, and writes A values only
  when you save new ones in Tools > Rotary (hazard H52).

## TwoTrees rotary on the TTC450 Ultra

- 3-jaw chuck, 4:1 gear, stock 4–60 mm, rotation axis 50 mm above the bed.
- The Ultra has its own A axis. xsender sends A moves to A. (gSender's rewrite
  of A to Y on plain grbl moved the Ultra's Y motor instead – see hazard H23.)
- Steps per degree: the board ships with $103=35.556 (200 steps × 16
  microsteps × 4 / 360°) and $113=4000 °/min. A 90° jog and back matched on the
  real machine (camera check). Check a full turn before the first job:
  1. Turn rotary mode on (Tools > Rotary, or Ctrl+5).
  2. Put a mark on the chuck. Jog A by 360°.
  3. If the mark does not come back to the same place, measure the real turn
     and set steps per degree = 35.556 × 360 / measured degrees.
- Steps per degree or speed saved while not connected are kept until you save
  new ones or choose a machine profile with a rotary (hazard H52):
  - Board with its own A axis: Tools > Rotary shows them as "not on the board".
    To write them, connect, type them in again and save.
  - Rotary on the Y port: they are written when you turn rotary mode on.
    xsender does not know which machine they were for, so check them first.
- Zero Z on the axis: "Zero Z on the axis: touch the bed" touches the bed (or a
  plate on it; subtract its thickness) and sets Z so 0 is the axis.
- Or touch the top of round stock with "Probe rotary Z" and set "Surface above
  the axis" to half the stock diameter.

## Checked on a real machine (2026-12-11)

A real TTC450 Ultra on USB (`/dev/cu.usbserial-…`, CH340, 115200):

| What | Result |
|---|---|
| Connect, read `$I`, `$$`, `$#`, `$G` | Works; board firmware 1.0.41, Grbl 1.1h, 4 axes in status reports |
| Home (`$H`) | Works since hazard H4's homing allowance: the board sends no status for several seconds while homing |
| Jog X and Y by 10 mm, A by ±90° | Works (agent tools, each move approved in the window) |

Board habits the grblHAL simulator does not have, so tests use a fake board
built from the traffic of both sessions (`crates/xsender-core/tests/common/fake_ttc450.rs`,
tests in `parity_ttc450.rs`):

- No banner on connect: the board is already running.
- Silent while homing: no answer to `?` until `$H` ends.
- No homed flag in its status reports.
- `[OPT:VMPH,63,511]`: three fields, as classic Grbl.
- A reset during homing: `ALARM:8`, then the board unlocks itself and
  reports Idle at a position nobody knows. A reset at rest: the banner.
- The probe works (`[PRB:…:1]`), but the status never shows `Pn:P`.
- G54 and G92 stay on the board; its own hand controller can leave a G92
  shift after it probes.

## Checked on a real machine (2026-12-15)

Same machine, through a USB hub (`/dev/cu.usbserial-2140`). Spindle off in every test; each move approved by the owner in the window.

| What | Result |
|---|---|
| Stop at rest | Works: hold, jog cancel, reset; Idle, no alarm, position kept |
| Rotary mode on and off | Works; nothing written to the board (`sent: []`, hazard H52) |
| A full 360° turn at 1000 °/min | Works: the mark came back within about 1° (camera check); $103=35.556 is right |
| Home | Works, about 11 s, silent board (hazard H4) |
| Stop in a hand move (Y, 300 mm/min) | Works: stopped after 5.3 mm, reset 0.6 s later at rest, no alarm, still homed |
| Stop while homing | Works: reset 0.16 s after the hold. The board answers `ALARM:8`, then unlocks itself and reports Idle; xsender forgets the homing (hazard H67) |
| Probe touch test (`probe_test`) | Cannot pass: the board never shows `Pn:P`. The probe itself works. `probe_test` and the window now say so |
| Probe Z (z_only plate, 19 mm) | The board stops at the touch. Work Z zero was wrong by a G92 shift the hand controller left; fixed since (hazard H66) |
| Job (square at Z 20 in the air): pause, resume, stop | Works: Hold:0 at once; an agent's resume could not be allowed (fixed since, hazard H68), so the person resumed in the window; stop reset 0.55 s later at rest, no alarm, still homed. After the reset the board sends `[MSG:Pgm End]` before its banner |

Not yet checked on the real machine: cutting with the spindle on, a stop while
cutting, and a tool change.
The plan for the next sessions is in [`real-machine-tests.md`](real-machine-tests.md).

## Real-machine sessions

- The owner's TTC450 Ultra (with its TwoTrees rotary) is sometimes connected to
  the development Mac, on a data-capable USB cable. It shows up as
  `/dev/cu.usbserial-…` (CH340, 115200): `-210` straight into the Mac, `-2140`
  through the USB hub. Check with `ports_list`.
- Connect with `xsender daemon --connect /dev/cu.usbserial-210@115200` (or the
  port `ports_list` shows).
- The window must be open (`target/debug/xsender-ui`) before an agent moves the
  machine: without it nobody sees the Allow box, and `xsender approve` works
  only in a real terminal, not through Claude Code's `!` prompt.
- A webcam looks at the bed: the `webcam` MCP server in `.mcp.json` (in git; its
  paths point into the owner's home folder, so on another computer register
  your own with a local-scope MCP setting instead of editing the file). Two
  EMEET cameras: `emeet-smartcam-s600` (left side, close to the rotary) and
  `emeet-smartcam-s600-4` (front, whole machine); the names change when the
  USB port changes, so check `list_cameras`. On the same USB 2.0 hub only one
  streams at a time: close one before you use the other. Open a camera with
  `exposure_auto: true`, or the first picture can be black; a black picture
  can also mean the privacy cover is closed.
- `.mcp.json` also registers `xsender`: the debug build, on the default socket,
  which is the socket of a daemon on the real machine. Build from green code
  before a session; for the simulator, set `XSENDER_SOCKET`.
- Every session needs the owner's go-ahead before any motion, and each move is
  approved by the owner in the xsender window. Agents never approve.
- Agents move the real machine only through the MCP tools. A shell command such
  as `xsender jog` or `xsender home` counts as a person: it moves the machine
  without asking for approval.
