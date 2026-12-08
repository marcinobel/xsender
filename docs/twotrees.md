# TwoTrees machines

xsender has machine profiles for TwoTrees CNC routers. Choose one in
Settings > Machine, or with `machine_profile_set` (CLI and MCP). xsender also
suggests a profile when the firmware travel ($130–$132) matches one.

| Profile | Work area (mm) | Controller | Rotary wiring |
|---|---|---|---|
| TTC450 | 450 × 450 × 80 | MKS DLC32, Grbl_ESP32, CH340 115200 | Auto (4-pin port) |
| TTC450 Pro | 450 × 450 × 80 | MKS DLC32, Grbl_ESP32; soft limits on | Auto (4-pin front port) |
| TTC450 Ultra | 460 × 460 × 100 | TwoTrees board, grbl, 115200; 3000 mm/min, 500 mm/s² | A axis (rear socket) |
| TTC6050 | 600 × 500 × 100 | TWO TREES CNC KIT V1.3 (DRV8825 X Y Z A) | A axis (rear port) |
| TTC3018 | 300 × 180 × 40 | 3-axis grbl | Y port |

## What a profile does

- Sets the rotary preset: wiring, steps per degree, maximum speed.
- With "Write these firmware values" (or `apply_settings: true`) it writes
  only values that are published or come from a stock settings dump. The old
  values come back in the reply (`before`), so you can put them back.
- It never writes steps per mm for the Ultra or the 6050: TwoTrees does not
  publish them. Calibrate them with Tools > Calibrate.

## TwoTrees rotary on the TTC450 Ultra

- 3-jaw chuck, 4:1 gear, stock 4–60 mm, rotation axis 50 mm above the bed.
- The Ultra has its own A axis. xsender sends A moves to A. (gSender's rewrite
  of A to Y on plain grbl moved the Ultra's Y motor instead – see hazard H23.)
- Steps per degree: 35.556 is an estimate (200 steps × 16 microsteps × 4 / 360°).
  Check it before the first job:
  1. Turn rotary mode on (Tools > Rotary, or Ctrl+5).
  2. Put a mark on the chuck. Jog A by 360°.
  3. If the mark does not come back to the same place, measure the real turn
     and set steps per degree = 35.556 × 360 / measured degrees.
- Zero Z on the axis: "Zero Z on the axis: touch the bed" touches the bed (or a
  plate on it; subtract its thickness) and sets Z so 0 is the axis.
- Or touch the top of round stock with "Probe rotary Z" and set "Surface above
  the axis" to half the stock diameter.

## Not checked on a real machine

All of this is tested on the grblHAL simulator only (4-axis build for the A
axis). The Ultra's firmware build and its $103 value are not known.
