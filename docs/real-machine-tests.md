# Tests for the real TTC450 Ultra

A plan for the next sessions on the owner's TwoTrees TTC450 Ultra
([`twotrees.md`](twotrees.md)). Each test looks for a fault that the simulator
and the fake boards cannot show. What was checked already is in `twotrees.md`,
"Checked on a real machine".

## Rules for every session

- The owner gives the go-ahead for the session, and approves every move in the
  xsender window. Agents never approve, and move the machine only through the
  MCP tools (`CLAUDE.md`).
- Build from green code first. Open the window (`target/debug/xsender-ui`)
  before the first move.
- One camera on the bed (`twotrees.md`, "Real-machine sessions"). Keep the
  owner's hand near the machine's emergency button in every test with risk
  "medium" or "high".
- Begin each session with `status`, `firmware_info` and `$#`. Write down any G92
  shift or tool length offset that is on the board.
- An xsender probe sets work Z 0 at the top of the stock under the plate,
  not at the top of the plate. Before a go-to near work Z 0, take the puck or
  the block away, or go to the plate's thickness plus the gap.
- Write each result into `twotrees.md` the same day. A fault becomes a test on a
  fake board first (`SDLC.md`, a bug fix starts with a test), then a fix.

Risk: **low** – no motion, or slow motion in the air; **medium** – motion near
the stock, the limits or with the spindle on; **high** – cutting.

## The tests

Run them in this order: each one needs what the tests before it showed.

### 1. Soft limits after the board unlocked itself

- **Setup:** homed machine, spindle off, nothing on the bed.
- **Steps:** home. Stop during the next homing (as on 2026-12-15). After the
  `ALARM:8` and the self-unlock, jog X by +5 mm at 300 mm/min.
- **Expected:** xsender says the machine is not homed. Today the jog is still
  sent ([`core-followups.md`](core-followups.md), "Soft limits after the board
  unlocked itself"). Record whether the board refuses it (soft limit,
  `error:15`) or moves.
- **Can catch:** a jog that the board takes from a wrong position, a soft-limit
  alarm that xsender reads wrong.
- **Risk:** low. **Approvals:** home twice, one jog.

### 2. Jog to the soft limits

- **Setup:** homed, spindle off.
- **Steps:** jog towards the X maximum in 10 mm steps, then one step past it.
  The same for Y. Then a continuous jog towards the limit and `jog_stop`.
- **Expected:** xsender shortens a jog past the travel to the travel (its
  answer says `clamped`), or says the machine is already at the travel limit.
  The board stays Idle, with no alarm and no `error:15`. The continuous jog
  stops at the limit.
- **Can catch:** a travel in xsender that differs from `$130`–`$132`, a jog
  that ends in a limit alarm.
- **Risk:** medium (near the frame). **Approvals:** one per jog.

### 3. Go-to, park and corners while not homed

- **Setup:** a park position saved earlier with `park_set` (on a homed
  machine). Then the board switched off and on, not homed.
- **Steps:** `goto` X 50 Y 50; `park`; `goto_corner`. Then home and do the
  same again.
- **Expected:** before homing, each move sideways is refused, with the reason
  (hazard H4). After homing each one lifts Z first, then moves.
- **Can catch:** a move from an unknown position after a power-on.
- **Risk:** low. **Approvals:** one per move that is not refused.

### 4. The hand controller's G92, then the xsender probe

- **Setup:** puck (19 mm) under the bit, gap above 25 mm.
- **Steps:** probe Z with the board's hand controller. Do not clear G92. Then
  probe Z with xsender. Go to work Z 24 (19 mm puck plus 5 mm).
- **Expected:** after the xsender probe, work Z 0 is the top of the stock under
  the puck. The bit stops 5 mm above the puck (measure with a gauge or the
  camera). This proves the fix of 2026-12-15 (hazard H66) on the real board.
- **Can catch:** a G92 or tool length offset that the board reports in a form
  that xsender does not read.
- **Risk:** medium. **Approvals:** probe, go-to.

### 5. Probe X, Y and Z on a corner block

- **Setup:** the TwoTrees corner block, or a square block of known size,
  clamped at a bed corner.
- **Steps:** `probe_plan`, then a probe XYZ. Take the block away. Go to work
  X 0 Y 0 Z 5.
- **Expected:** the bit is 5 mm above the corner of the stock, within about
  0.1 mm (camera and gauge).
- **Can catch:** a wrong bit diameter in the X/Y math, a wrong direction on
  this machine, a G92 X or Y shift.
- **Risk:** medium. **Approvals:** probe, go-to.

### 6. A probe that touches nothing

- **Setup:** no puck under the bit.
- **Steps:** probe Z with a short travel (10 mm) above an empty bed.
- **Expected:** the board answers `ALARM:5`. xsender says the probe did not
  touch, sets no offset and needs an unlock.
- **Can catch:** an offset set from a probe that missed.
- **Risk:** low (slow, short). **Approvals:** probe, unlock.

### 7. Hold and resume timing in an air job

- **Setup:** homed; `air-square-test.nc` (60 mm square at Z 20) or a longer
  air job with arcs.
- **Steps:** run it. Pause and resume 5 times, at a corner, on a straight line
  and on an arc. Then let an agent ask to resume and allow it in the window.
- **Expected:** Hold:0 each time; the job goes on from the same place. The
  agent's Allow button is active (hazard H68).
- **Can catch:** a lost line after a resume, an Allow box that stays grey.
- **Risk:** low. **Approvals:** job run, the agent's resume.

### 8. Feed and spindle overrides

- **Setup:** air job as in test 7, spindle off.
- **Steps:** set feed override to 50 %, 150 % and back to 100 % in a job.
  Watch the speed in `status`.
- **Expected:** the board reports `Ov:` with the new value at once, and the
  speed in `status` follows it. The time left in `job_status` does not count
  overrides today: record how far it is off.
- **Can catch:** overrides that the board ignores or reports late.
- **Risk:** low. **Approvals:** job run.

### 9. Spindle on, in the air

- **Setup:** a bit in the spindle, nothing on the bed, safety glasses.
- **Steps:** `spindle` on at a low speed, then a higher one, then off. Then a
  stop with the spindle on.
- **Expected:** the spindle starts and stops; after Stop the spindle is off
  and xsender says so.
- **Can catch:** a spindle that stays on after Stop, a wrong `$30` maximum.
- **Risk:** medium. **Approvals:** each spindle change.

### 10. A axis in a job

- **Setup:** rotary on the bed, a marked dowel, rotary mode on.
- **Steps:** run a short air job that turns A by 90°, 180° and 360° in G1
  moves with X. Stop in the middle of a turn once.
- **Expected:** the mark comes back to the start within about 1° (camera).
  The stop ends the turn at once.
- **Can catch:** a wrong A feed in a combined move, a lost A position after a
  stop.
- **Risk:** low. **Approvals:** rotary mode, job run.

### 11. A long job streaming

- **Setup:** an air job of 20 000 short lines or more (for example a
  surfacing program at Z 20).
- **Steps:** run it to the end. Move the window, open other pages.
- **Expected:** no pause in motion (the camera shows a steady speed), no
  `error:` lines, the line count at the end equals the file.
- **Can catch:** a slow stream on a CH340 link, a lost or repeated line.
- **Risk:** low. **Approvals:** job run.

### 12. A lost USB link in a job

- **Setup:** air job as in test 11.
- **Steps:** pull the USB cable in the middle of the job. Wait 10 s. Put it
  back and connect.
- **Expected:** xsender says the link is lost within 5 s and the job failed
  (hazard H4). The board goes on with what it has, then stops. After the new
  link the pre-run check says `connection_lost` until the machine is homed.
- **Can catch:** a hang of the window or the daemon, a job that xsender thinks
  still runs.
- **Risk:** medium (the board moves on with nobody stopping it): keep the
  hand on the emergency button. **Approvals:** job run.

### 13. A tool change, for each strategy

- **Setup:** two bits, the puck, a job with `M6 T2` in the air.
- **Steps:** run the job once each with Pause, Standard (plate) and Run code.
  Follow the steps in the window.
- **Expected:**
  - Standard: xsender stops the spindle and lifts before the change. Z after
    the change is right: take the puck away and go to work Z 5, then measure.
    The job goes on at its old feed, and the spindle starts again at its old
    speed before it moves down (hazards H19, H65, H66).
  - Pause and Run code: xsender sends no spindle stop of its own and does not
    set Z; the person (or the code) does. Continue job opens only after Z is
    set. With Run code, the code after the change runs before the job goes
    on (hazard H68).
- **Can catch:** a step that the TTC450 board answers differently than the
  fake board.
- **Risk:** medium. **Approvals:** each step.

### 14. A stop while cutting

- **Setup:** soft stock (foam or MDF), clamped; a short pocket job; spindle on.
- **Steps:** run the job. Stop in the middle of a cut.
- **Expected:** the feed stops at once, the spindle stops, Z stays where it
  was; xsender says the job was stopped and the position is still known.
- **Can catch:** a spindle that turns on after the reset, the board's
  `[MSG:Pgm End]` read as a fault.
- **Risk:** high. **Approvals:** job run, spindle.

### 15. Sleep and wake

- **Setup:** homed, Idle.
- **Steps:** `sleep`. Then try a jog. Then reset and connect.
- **Expected:** the board reports Sleep. xsender does not check for Sleep
  before a jog, so record what the board answers. After the reset the board
  is in alarm and needs homing.
- **Can catch:** a jog sent to a sleeping board, a state that xsender does not
  know.
- **Risk:** low. **Approvals:** jog.

A door switch is not fitted on this machine, as far as the sessions showed, so
no door test is planned.
